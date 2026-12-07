//! Device-independent playback and mixing. The optional CPAL adapter only consumes the ring.
mod clock;
#[cfg(feature = "device")]
pub mod device;
mod mixer;
mod output;
mod pcm;
mod speed;
pub use crate::{BLOCK_FRAMES as SOURCE_BLOCK, SOURCE_RATE};
pub use clock::{Clock, NativeFrame, OutputFrame};
pub use mixer::{Control, Handle, Mixer, Offline, State};
pub use output::{Callback, Converter, Diagnostics, OUTPUT_BLOCK, Output, Suspended, Worker};
pub use pcm::{Pcm, PcmSource};
pub use speed::Speed;

pub type SampleRate = std::num::NonZeroU32;
/// Native PCM providers run only on the mixer worker or the offline driver.
pub trait Source: Iterator<Item = [f32; 2]> + Send + 'static {
    fn sample_rate(&self) -> SampleRate {
        SampleRate::new(SOURCE_RATE).unwrap()
    }
    /// True when the last `next()` returned `None` awaiting more PCM rather
    /// than EOF. The mixer retries next block without advancing this source's
    /// timeline. Streaming sources must yield complete stereo frames.
    fn is_pending(&self) -> bool {
        false
    }
}
impl<F> Source for std::iter::FromFn<F> where F: FnMut() -> Option<[f32; 2]> + Send + 'static {}

/// A native-rate iterator whose end is final, without streaming stalls.
pub fn generated(mut frames: impl Iterator<Item = [f32; 2]> + Send + 'static) -> Box<dyn Source> {
    Box::new(std::iter::from_fn(move || frames.next()))
}

pub trait Decodable {
    type Decoder: Source;
    fn decoder(&self) -> Self::Decoder;
}

#[cfg(test)]
mod allocation_tests;
#[cfg(test)]
mod tests;
