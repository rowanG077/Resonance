use super::{Clock, Mixer, NativeFrame, OutputFrame, SOURCE_BLOCK, SOURCE_RATE};
use anyhow::{Context, Result, ensure};
use crossbeam_queue::ArrayQueue;
use std::collections::VecDeque;
use std::{
    sync::{
        Arc, OnceLock,
        atomic::{
            AtomicU8, AtomicU64, AtomicUsize,
            Ordering::{Acquire, Relaxed, Release},
        },
    },
    thread::{self, JoinHandle},
    time::Duration,
};

pub const OUTPUT_BLOCK: usize = 256;
const CAPACITY: usize = 65_536;
pub(super) const MIN_DEVICE_RATE: u32 = 8_000;
// At the lowest supported rate, half of this budget covers the largest
// lookahead. The rest absorbs conversion and backend latency. If the device
// falls further behind, the producer waits without discarding unheard PCM.
pub(super) const HISTORY_FRAMES: usize =
    (CAPACITY * SOURCE_RATE as usize).div_ceil(MIN_DEVICE_RATE as usize);
fn lookahead(period: usize) -> usize {
    period
        .saturating_mul(3)
        .clamp(OUTPUT_BLOCK * 3, CAPACITY / 2)
}

const RUNNING: u8 = 0;
const STOP: u8 = 1;
const SUSPEND: u8 = 2;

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
            fn snapshot(&self, queue: &ArrayQueue<[f32; 2]>, p999_callback_us: u64) -> Diagnostics {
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
    queue: ArrayQueue<[f32; 2]>,
    pub clock: Arc<Clock>,
    target: AtomicUsize,
    counters: Counters,
    callback_histogram: [AtomicU64; 512],
    played: AtomicU64,
    request: AtomicU8,
    transport: OnceLock<Arc<super::mixer::Transport>>,
}
impl Output {
    pub fn new(clock: Arc<Clock>, callback_frames: usize) -> Arc<Self> {
        Arc::new(Self {
            queue: ArrayQueue::new(CAPACITY),
            clock,
            target: AtomicUsize::new(lookahead(callback_frames)),
            counters: Counters::default(),
            callback_histogram: std::array::from_fn(|_| AtomicU64::new(0)),
            played: AtomicU64::new(0),
            request: AtomicU8::new(RUNNING),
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
        output.target.store(lookahead(count), Relaxed);
        self.buffering = self.buffering && !output.ready();

        // The queue contains only contiguous PCM. Count consumed frames once
        // per callback; silence after an underrun has no clock position.
        let mut played = 0u64;
        for dest in data.chunks_exact_mut(channels) {
            let [left, right] = if !self.buffering
                && let Some(samples) = output.queue.pop()
            {
                played += 1;
                if self.silent {
                    [0.; 2]
                } else {
                    samples.map(|v| v.clamp(-1., 1.))
                }
            } else {
                // Wait for a full lookahead before attempting to resume playback.
                self.buffering = true;
                [0.; 2]
            };
            if channels == 1 {
                dest[0] = convert((left + right) * 0.5);
            } else {
                dest[0] = convert(left);
                dest[1] = convert(right);
                dest[2..].fill_with(|| convert(0.));
            }
        }
        let missing = count as u64 - played;
        let nanos = |frames| frames * 1_000_000_000 / u64::from(output.clock.rate());
        let delay = playback_delay.as_nanos() as u64;
        if played > 0 {
            let end = output.played.fetch_add(played, Relaxed) + played;
            output
                .clock
                .publish(OutputFrame(end), now + delay + nanos(played));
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
        stats.backend_delay_ns.store(delay, Relaxed);
        if elapsed > nanos(count as u64) {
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

    fn can_fill(&mut self) -> bool {
        if self.cursor.0 < self.mixer.frame {
            return true; // Replaying history needs no new space.
        }
        let first = self.mixer.frame - self.history.len() as u64;
        let audible = self.mixer.transport.clock.audible().0;
        let expired = audible.clamp(first, self.mixer.frame) - first;
        self.history.drain(..expired as usize);
        self.history.len() + SOURCE_BLOCK <= HISTORY_FRAMES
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
        self.cursor.0 = self.mixer.frame;
        Ok(SOURCE_BLOCK)
    }

    fn produce(&mut self, converter: &mut dyn Converter, output: &Output) -> Result<()> {
        let mut input = [[0.; 2]; SOURCE_BLOCK];
        let mut converted = Vec::with_capacity(2048);
        let mut position = 0u64;
        while output.request.load(Acquire) == RUNNING {
            if output.ready() || !self.can_fill() {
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
                output
                    .queue
                    .push(samples)
                    .map_err(|_| anyhow::anyhow!("output ring budget exceeded"))?;
            }
            position += converted.len() as u64;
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
            history: VecDeque::with_capacity(HISTORY_FRAMES),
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
                (shared.request.load(Acquire) == SUSPEND).then(|| {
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
        self.output.request.store(SUSPEND, Release);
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
        if let Some(worker) = self.thread.take() {
            self.output.request.store(STOP, Release);
            let _ = worker.join();
        }
    }
}
