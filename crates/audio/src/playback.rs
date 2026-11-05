//! Device-independent playback and mixing. The optional CPAL adapter only consumes the ring.
mod clock;
#[cfg(feature = "device")]
pub mod device;
mod mixer;
mod output;
mod pcm;
mod source;
mod speed;
pub use crate::{BLOCK_FRAMES as SOURCE_BLOCK, SOURCE_RATE};
pub use clock::{Clock, NativeFrame, OutputFrame};
pub use mixer::{Control, Handle, Mixer, Offline, State};
pub use output::{Callback, Converter, Diagnostics, OUTPUT_BLOCK, Output, Suspended, Worker};
pub use pcm::{Pcm, PcmSource};
pub use source::{ChannelCount, Decodable, SampleRate, Source};
pub use speed::Speed;
#[cfg(test)]
mod allocation_tests;
#[cfg(test)]
mod tests;
