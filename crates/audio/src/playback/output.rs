use super::{Clock, Mixer, NativeFrame, OutputFrame, SOURCE_BLOCK, SOURCE_RATE};
use anyhow::{Context, Result, ensure};
use crossbeam_queue::ArrayQueue;
use std::collections::VecDeque;
use std::{
    sync::{
        Arc, OnceLock,
        atomic::{
            AtomicBool, AtomicU64, AtomicUsize,
            Ordering::{Acquire, Relaxed, Release},
        },
    },
    thread::{self, JoinHandle},
    time::Duration,
};

pub const OUTPUT_BLOCK: usize = 256;
const CAPACITY: usize = 65_536;
#[derive(Clone, Copy)]
struct Frame {
    samples: [f32; 2],
    position: OutputFrame,
}
// Every callback counter has one lock-free atomic and a matching snapshot
// value. Queue length and the histogram percentile are computed at readout.
macro_rules! counters {
    ($($before:ident),+; $($after:ident),+) => {
        #[derive(Default)]
        struct Counters {
            $($before: AtomicU64,)+
            maximum_callback_frames: AtomicUsize,
            $($after: AtomicU64,)+
            callback_deadline_misses: AtomicU64,
            backend_delay_ns: AtomicU64,
        }
        #[derive(Debug, Clone, Default)]
        pub struct Diagnostics {
            $(pub $before: u64,)+
            pub maximum_callback_frames: usize,
            pub queued_frames: usize,
            $(pub $after: u64,)+
            pub p999_callback_us: u64,
            pub callback_deadline_misses: u64,
            pub backend_delay_ns: u64,
        }
        impl Counters {
            fn snapshot(&self, queue: &ArrayQueue<Frame>, p999_callback_us: u64) -> Diagnostics {
                Diagnostics {
                    $($before: self.$before.load(Relaxed),)+
                    maximum_callback_frames: self.maximum_callback_frames.load(Relaxed),
                    queued_frames: queue.len(),
                    $($after: self.$after.load(Relaxed),)+
                    p999_callback_us,
                    callback_deadline_misses: self.callback_deadline_misses.load(Relaxed),
                    backend_delay_ns: self.backend_delay_ns.load(Relaxed),
                }
            }
        }
    };
}
counters! {
    converted_frames, submitted_frames, callbacks, underrun_frames,
    underrun_callbacks, device_errors, backend_underruns, device_lost;
    maximum_render_ns, maximum_callback_ns
}

pub struct Output {
    queue: ArrayQueue<Frame>,
    pub clock: Arc<Clock>,
    target: AtomicUsize,
    counters: Counters,
    callback_histogram: [AtomicU64; 512],
    stopped: AtomicBool,
    retain_state: AtomicBool,
    transport: OnceLock<Arc<super::mixer::Transport>>,
}
impl Output {
    pub fn new(clock: Arc<Clock>, callback_frames: usize) -> Arc<Self> {
        Arc::new(Self {
            queue: ArrayQueue::new(CAPACITY),
            clock,
            target: AtomicUsize::new((callback_frames * 3).clamp(OUTPUT_BLOCK * 3, CAPACITY / 2)),
            counters: Counters::default(),
            callback_histogram: std::array::from_fn(|_| AtomicU64::new(0)),
            stopped: AtomicBool::new(false),
            retain_state: AtomicBool::new(false),
            transport: OnceLock::new(),
        })
    }
    pub fn diagnostics(&self) -> Diagnostics {
        let target = (self.counters.callbacks.load(Relaxed) * 999).div_ceil(1000);
        let mut total = 0;
        let p999 = self
            .callback_histogram
            .iter()
            .position(|bucket| {
                total += bucket.load(Relaxed);
                total >= target
            })
            .unwrap_or(0);
        self.counters.snapshot(&self.queue, p999 as u64)
    }
    pub fn check(&self) -> Result<()> {
        if let Some(transport) = self.transport.get() {
            transport.check()?;
        }
        ensure!(
            self.counters.device_errors.load(Acquire) == 0,
            "audio output device failed: {:?}",
            self.diagnostics()
        );
        Ok(())
    }
    pub fn device_error(&self, underrun: bool, lost: bool) {
        let counters = &self.counters;
        if underrun {
            counters.backend_underruns.fetch_add(1, Relaxed);
            // CPAL recovers backend xruns; an audio glitch is not device loss.
            if !lost {
                return;
            }
        }
        if lost {
            counters.device_lost.fetch_add(1, Relaxed);
        }
        counters.device_errors.fetch_add(1, Release);
    }
    pub fn ready(&self) -> bool {
        self.queue.len() >= self.target.load(Relaxed)
    }
}

/// Only fixed-size values and atomics cross the callback boundary. This object
/// owns no sources, codecs, locks, logging, or producer thread handle.
pub struct Callback {
    output: Arc<Output>,
    silent: bool,
    buffering: bool,
}
impl Callback {
    pub fn new(output: Arc<Output>, silent: bool) -> Self {
        Self {
            output,
            silent,
            buffering: false,
        }
    }
    pub fn render<T: Copy>(
        &mut self,
        data: &mut [T],
        channels: usize,
        playback_delay: Duration,
        convert: impl Fn(f32) -> T,
    ) {
        let output = &self.output;
        let count = data.len() / channels;
        let now = output.clock.now_ns();
        let stats = &output.counters;
        stats.maximum_callback_frames.fetch_max(count, Relaxed);
        // React to the actual backend period, rather than assuming its requested size.
        output
            .target
            .store((count * 3).clamp(OUTPUT_BLOCK * 3, CAPACITY / 2), Relaxed);
        if self.buffering && output.ready() {
            self.buffering = false;
        }
        let mut last = None;
        for (index, dest) in data.chunks_exact_mut(channels).enumerate() {
            let sample = if !self.buffering
                && let Some(frame) = output.queue.pop()
            {
                last = Some((frame.position.0 + 1, index + 1));
                if self.silent {
                    [0.; 2]
                } else {
                    frame.samples.map(|s| s.clamp(-1., 1.))
                }
            } else {
                // Keep this callback's PCM contiguous, then refill the normal
                // device lookahead before resuming. Silence has no PCM position,
                // so the audible clock stops when the preceding audio drains.
                self.buffering = true;
                [0.; 2]
            };
            if channels == 1 {
                dest[0] = convert((sample[0] + sample[1]) * 0.5);
            } else {
                dest[0] = convert(sample[0]);
                dest[1] = convert(sample[1]);
                for channel in &mut dest[2..] {
                    *channel = convert(0.);
                }
            }
        }
        let missing = (count - last.map_or(0, |(_, length)| length)) as u64;
        if let Some((end, length)) = last {
            let due = now
                + playback_delay.as_nanos() as u64
                + length as u64 * 1_000_000_000 / u64::from(output.clock.rate());
            output.clock.publish(OutputFrame(0), OutputFrame(end), due);
        }
        stats.submitted_frames.fetch_add(count as u64, Relaxed);
        stats.callbacks.fetch_add(1, Relaxed);
        if missing > 0 {
            stats.underrun_frames.fetch_add(missing, Relaxed);
            stats.underrun_callbacks.fetch_add(1, Release);
        }
        let elapsed = output.clock.now_ns().saturating_sub(now);
        stats.maximum_callback_ns.fetch_max(elapsed, Relaxed);
        output.callback_histogram[(elapsed.div_ceil(1000) as usize).min(511)].fetch_add(1, Relaxed);
        stats
            .backend_delay_ns
            .store(playback_delay.as_nanos() as u64, Relaxed);
        if elapsed > count as u64 * 1_000_000_000 / u64::from(output.clock.rate()) {
            stats.callback_deadline_misses.fetch_add(1, Relaxed);
        }
    }
}
/// Implemented by the codec adapter. Both conversion and allocations stay on
/// the mixer worker; the native DSP stream remains separately recordable.
pub trait Converter: Send {
    fn convert(&mut self, input: &[[f32; 2]], output: &mut Vec<[f32; 2]>) -> Result<()>;
}
/// Native PCM history allows a replaced device to resume at the estimated
/// audible cursor, including audio already rendered but not yet heard.
pub struct Suspended {
    mixer: Mixer,
    history: VecDeque<[f32; 2]>,
    cursor: NativeFrame,
}
impl Suspended {
    pub fn resume(
        self,
        rate: u32,
        period: usize,
        converter: Box<dyn Converter>,
    ) -> Result<(Worker, Arc<Output>)> {
        let first = self.mixer.frame.saturating_sub(self.history.len() as u64);
        ensure!(
            (first..=self.mixer.frame).contains(&self.cursor.0),
            "device latency exceeded retained native PCM history"
        );
        let clock = self.mixer.transport.clock.clone();
        clock.rebase(rate, self.cursor);
        let output = Output::new(clock, period);
        let worker = Worker::spawn(self, converter, output.clone())?;
        Ok((worker, output))
    }

    /// The cursor trails the mixer only after a device switch. Replay directly
    /// from history without advancing sources or duplicating retained PCM.
    fn fill(&mut self, input: &mut [[f32; 2]; SOURCE_BLOCK]) -> Result<usize> {
        let replay = (self.mixer.frame - self.cursor.0) as usize;
        if replay != 0 {
            let count = replay.min(SOURCE_BLOCK);
            let start = self.history.len() - replay;
            for (dst, &frame) in input.iter_mut().zip(self.history.range(start..)) {
                *dst = frame;
            }
            self.cursor.0 += count as u64;
            return Ok(count);
        }
        self.mixer.render(input)?;
        self.history.extend(input.iter().copied());
        let expired = self.history.len().saturating_sub(SOURCE_RATE as usize / 2);
        self.history.drain(..expired);
        self.cursor.0 = self.mixer.frame;
        Ok(SOURCE_BLOCK)
    }

    fn produce(&mut self, converter: &mut dyn Converter, output: &Output) -> Result<()> {
        let mut input = [[0.; 2]; SOURCE_BLOCK];
        let mut converted = Vec::with_capacity(2048);
        let mut position = 0;
        while !output.stopped.load(Acquire) {
            if output.ready() {
                thread::sleep(Duration::from_micros(500));
                continue;
            }
            let started = std::time::Instant::now();
            let count = self.fill(&mut input)?;
            converted.clear();
            converter.convert(&input[..count], &mut converted)?;
            ensure!(
                converted.len() <= 8192,
                "output converter exceeded block budget"
            );
            for &samples in &converted {
                let frame = Frame {
                    samples,
                    position: OutputFrame(position),
                };
                output
                    .queue
                    .push(frame)
                    .map_err(|_| anyhow::anyhow!("output ring budget exceeded"))?;
                position += 1;
            }
            output.counters.converted_frames.store(position, Release);
            output
                .counters
                .maximum_render_ns
                .fetch_max(started.elapsed().as_nanos() as u64, Relaxed);
        }
        Ok(())
    }
}

pub struct Worker {
    output: Arc<Output>,
    thread: Option<JoinHandle<Option<Suspended>>>,
}
impl Worker {
    pub fn start(mixer: Mixer, converter: Box<dyn Converter>, output: Arc<Output>) -> Result<Self> {
        let state = Suspended {
            cursor: NativeFrame(mixer.frame),
            history: VecDeque::with_capacity(SOURCE_RATE as usize / 2 + SOURCE_BLOCK),
            mixer,
        };
        Self::spawn(state, converter, output)
    }
    fn spawn(
        mut state: Suspended,
        mut converter: Box<dyn Converter>,
        output: Arc<Output>,
    ) -> Result<Self> {
        ensure!(
            output.transport.set(state.mixer.transport.clone()).is_ok(),
            "audio output already owns a mixer worker"
        );
        let shared = output.clone();
        // Source initialization and decoding have no fixed CPU budget. Keep this
        // buffered producer on ordinary scheduling; only the device callback is real time.
        let worker = thread::Builder::new()
            .name("resonance-audio-mixer".into())
            .spawn(move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    state.produce(converter.as_mut(), &shared)
                }))
                .unwrap_or_else(|payload| {
                    let reason = payload
                        .downcast_ref::<String>()
                        .map(String::as_str)
                        .or_else(|| payload.downcast_ref::<&str>().copied())
                        .unwrap_or("non-string panic payload");
                    Err(anyhow::anyhow!(
                        "audio mixer panicked: {reason}; see crash report"
                    ))
                });
                if let Err(error) = result {
                    state.mixer.transport.fail(error);
                    return None;
                }
                // Ordinary teardown destroys all sources on their owner worker.
                shared.retain_state.load(Acquire).then(|| {
                    state.cursor = shared.clock.audible();
                    state
                })
            })
            .context("start audio mixer worker")?;
        Ok(Self {
            output,
            thread: Some(worker),
        })
    }
    /// Stop the device before calling this. Reconfiguration never enters its callback.
    pub fn suspend(mut self) -> Result<Suspended> {
        self.output.clock.freeze();
        self.output.retain_state.store(true, Release);
        self.output.stopped.store(true, Release);
        let suspended = self
            .thread
            .take()
            .context("audio worker already stopped")?
            .join()
            .map_err(|_| anyhow::anyhow!("audio worker panicked"))?;
        // A device fault is the reason for normal reconfiguration. Only a
        // worker failure should prevent its mixer from being resumed.
        if let Some(transport) = self.output.transport.get() {
            transport.check()?;
        }
        suspended.context("audio worker failed while suspending")
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.output.stopped.store(true, Release);
        if let Some(worker) = self.thread.take() {
            let _ = worker.join();
        }
    }
}
