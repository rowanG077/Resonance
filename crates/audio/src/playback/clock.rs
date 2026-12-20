use std::{
    sync::atomic::{
        AtomicU64,
        Ordering::{AcqRel, Acquire, Relaxed, Release},
    },
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct NativeFrame(pub u64);
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct OutputFrame(pub u64);

// A frozen or offline cursor wins against any concurrent live fetch_max.
// The remaining 63 bits cover over nine million years of native audio.
const MANUAL: u64 = 1 << 63;

/// A device timestamp is the predicted DAC time, not the time mixing finished.
/// One writer (the callback); readers take a coherent, allocation-free snapshot.
pub struct Clock {
    origin: Instant,
    rate: AtomicU64,
    base: AtomicU64,
    version: AtomicU64,
    end: AtomicU64,
    due_ns: AtomicU64,
    last: AtomicU64,
}
impl Clock {
    pub fn new(rate: u32) -> Self {
        assert!(rate > 0);
        Self {
            origin: Instant::now(),
            rate: AtomicU64::new(u64::from(rate)),
            base: AtomicU64::new(0),
            version: AtomicU64::new(0),
            end: AtomicU64::new(0),
            due_ns: AtomicU64::new(0),
            last: AtomicU64::new(0),
        }
    }
    pub fn rate(&self) -> u32 {
        self.rate.load(Acquire) as u32
    }
    pub fn now_ns(&self) -> u64 {
        self.origin.elapsed().as_nanos() as u64
    }
    pub(crate) fn publish(&self, end: OutputFrame, due_ns: u64) {
        self.version.fetch_add(1, AcqRel);
        self.end.store(end.0, Relaxed);
        self.due_ns.store(due_ns, Relaxed);
        self.version.fetch_add(1, Release);
    }
    pub(crate) fn manual(&self, frame: NativeFrame) {
        self.last.store(frame.0 | MANUAL, Release);
    }
    pub fn freeze(&self) -> NativeFrame {
        // The worker can retire history up to any cursor it observes. Freeze
        // the latest such position atomically, even if it advances mid-call.
        self.audible();
        NativeFrame(self.last.fetch_or(MANUAL, AcqRel) & !MANUAL)
    }
    /// Reconfigure only while the old callback is stopped.
    pub fn rebase(&self, rate: u32, base: NativeFrame) {
        assert!(rate > 0);
        self.version.fetch_add(1, AcqRel);
        self.rate.store(u64::from(rate), Relaxed);
        self.base.store(base.0, Relaxed);
        self.end.store(0, Relaxed);
        self.due_ns.store(self.now_ns(), Relaxed);
        self.last.store(base.0, Relaxed);
        self.version.fetch_add(1, Release);
    }
    pub fn audible(&self) -> NativeFrame {
        let last = self.last.load(Acquire);
        if last & MANUAL != 0 {
            return NativeFrame(last & !MANUAL);
        }
        loop {
            let version = self.version.load(Acquire);
            if !version.is_multiple_of(2) {
                std::hint::spin_loop();
                continue;
            }
            let end = self.end.load(Relaxed);
            let due = self.due_ns.load(Relaxed);
            let base = self.base.load(Relaxed);
            let rate = self.rate.load(Relaxed);
            if version != self.version.load(Acquire) {
                continue;
            }
            let remaining = due.saturating_sub(self.now_ns());
            let ahead = (remaining as u128 * u128::from(rate) / 1_000_000_000) as u64;
            let frame = end.saturating_sub(ahead);
            let native = base + frame * u64::from(super::SOURCE_RATE) / rate;
            // Backend timestamp estimates may jitter, but transport time must
            // never move backwards when a new callback anchor arrives.
            return NativeFrame(self.last.fetch_max(native, AcqRel).max(native) & !MANUAL);
        }
    }
}
pub(crate) fn duration(frames: u64) -> Duration {
    Duration::from_secs_f64(frames as f64 / f64::from(super::SOURCE_RATE))
}
