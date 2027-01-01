//! Bounded Rust movie codecs and device-rate conversion, independent of Bevy.
mod decoder;
pub use decoder::Mpeg1;
pub mod output;
mod stream;
use stream::Soundtrack;

use anyhow::{Context, Result, ensure};
pub use plmpeg::FrameRate;
use resonance_audio::{flac, stream::StreamReader};
use std::{
    fs::File,
    io::Seek,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender, TryRecvError},
    },
    thread,
    time::Duration,
};

#[derive(Debug)]
pub struct VideoFrame {
    pub index: u32,
    pub timestamp: Duration,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

type DecodeResult = std::result::Result<Option<VideoFrame>, String>;

/// Picture timing and soundtrack length from the two stream headers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Format {
    pub width: u32,
    pub height: u32,
    pub frame_rate: FrameRate,
    pub sample_rate: u32,
    pub audio_frames: u64,
}

impl Format {
    pub fn frame_duration(self) -> Duration {
        decoder::timestamp(self.frame_rate, 1)
    }

    /// Invert the display timestamp, allowing for rounding to the nearest nanosecond.
    pub fn frame_at(self, position: Duration) -> u32 {
        let rate = u128::from(self.frame_rate.numerator);
        let frame = (position.as_nanos() * rate + rate / 2)
            / (1_000_000_000 * u128::from(self.frame_rate.denominator));
        frame.min(u128::from(u32::MAX)) as u32
    }

    /// Keep up to ten frames, with a 64 MiB limit per queue for HD replacements.
    pub fn video_lookahead(&self) -> usize {
        let pixels = u64::from(self.width) * u64::from(self.height);
        (16 * 1024 * 1024 / pixels.max(1)).clamp(1, 10) as usize
    }
}

/// All video runs on a bounded worker. Dropping the receiver releases a blocked
/// send without waiting for any pending file I/O.
pub struct VideoStream {
    receiver: Mutex<Option<Receiver<DecodeResult>>>,
    cancelled: Arc<AtomicBool>,
}
impl VideoStream {
    fn spawn(
        capacity: usize,
        decode: impl FnOnce(&AtomicBool, &SyncSender<DecodeResult>) -> Result<()> + Send + 'static,
    ) -> Result<Self> {
        let (sender, receiver) = mpsc::sync_channel(capacity);
        let cancelled = Arc::new(AtomicBool::new(false));
        let stop = cancelled.clone();
        thread::Builder::new()
            .name("movie-video-decoder".into())
            .spawn(move || {
                let result = decode(&stop, &sender);
                if !stop.load(Ordering::Acquire) {
                    let _ =
                        sender.send(result.map(|()| None).map_err(|error| format!("{error:#}")));
                }
            })?;
        Ok(Self {
            receiver: Mutex::new(Some(receiver)),
            cancelled,
        })
    }
    pub fn video_complete(&self) -> bool {
        self.receiver
            .lock()
            .expect("movie receiver poisoned")
            .is_none()
    }
    pub fn try_video(&self) -> Result<Option<VideoFrame>> {
        let mut pending = self.receiver.lock().expect("movie receiver poisoned");
        let Some(queue) = &*pending else {
            return Ok(None);
        };
        match queue.try_recv() {
            Ok(Ok(Some(frame))) => Ok(Some(frame)),
            Ok(Ok(None)) => {
                pending.take();
                Ok(None)
            }
            Ok(Err(error)) => Err(anyhow::Error::msg(error)),
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => {
                anyhow::bail!("movie worker ended without a completion event")
            }
        }
    }
}
impl Drop for VideoStream {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
        // Dropping the receiver releases a worker blocked on its full queue.
    }
}

/// Independent local-file workers with bounded queues keep video backpressure
/// from holding up audio. Dropping a track cancels it without waiting for I/O.
pub struct MovieStream {
    pub video: VideoStream,
    audio: Arc<Soundtrack>,
    pub format: Format,
    source: StreamReader,
}

impl MovieStream {
    /// Pass no output rate to inspect native samples, or the mixer rate for playback.
    pub fn open(video: &Path, audio: &Path, output_rate: Option<u32>) -> Result<Self> {
        let open = |path: &Path| {
            File::open(path)
                .and_then(StreamReader::new)
                .with_context(|| format!("open movie stream {}", path.display()))
        };
        Self::from_source(open(video)?, open(audio)?, output_rate)
    }

    pub fn from_source(
        source: StreamReader,
        mut audio: StreamReader,
        output_rate: Option<u32>,
    ) -> Result<Self> {
        let reader = Mpeg1::new(source.clone())?;
        let [width, height] = reader.dimensions();
        audio.rewind()?;
        let audio = flac::Reader::new(audio)?;
        let soundtrack = audio.format();
        ensure!(
            soundtrack.channels == 2 && soundtrack.sample_rate <= 96_000,
            "movie playback requires stereo FLAC at 8000–96000 Hz"
        );
        let format = Format {
            width,
            height,
            frame_rate: reader.rate,
            sample_rate: soundtrack.sample_rate,
            audio_frames: u64::from(soundtrack.frames),
        };
        let duration = Duration::from_secs_f64(
            f64::from(soundtrack.frames) / f64::from(soundtrack.sample_rate),
        );
        let video = VideoStream::start(reader, format.video_lookahead(), Some(duration))?;
        let audio = Soundtrack::start(audio, output_rate.unwrap_or(soundtrack.sample_rate))?;
        Ok(Self {
            video,
            audio,
            format,
            source,
        })
    }

    /// Offline capture planning only, without decoding any pixels.
    pub fn video_timestamps(&self) -> Result<Vec<Duration>> {
        decoder::timestamps(self.source.clone(), self.format.frame_rate)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancelling_a_busy_decoder_returns_before_the_decode_finishes() {
        let (started, started_rx) = mpsc::channel();
        let (release, release_rx) = mpsc::channel();
        let (finished, finished_rx) = mpsc::channel();
        let track = VideoStream::spawn(1, move |cancelled, queue| {
            // Fill the only slot before asking the caller to cancel playback.
            queue.send(Ok(None))?;
            started.send(())?;
            release_rx.recv()?;
            let closed = matches!(
                queue.try_send(Ok(None)),
                Err(mpsc::TrySendError::Disconnected(_))
            );
            finished.send(cancelled.load(Ordering::Acquire) && closed)?;
            Ok(())
        })
        .unwrap();
        started_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let (dropped, dropped_rx) = mpsc::channel();
        let caller = thread::spawn(move || {
            drop(track);
            dropped.send(()).unwrap();
        });
        let returned = dropped_rx.recv_timeout(Duration::from_secs(1));
        release.send(()).unwrap();
        assert!(finished_rx.recv_timeout(Duration::from_secs(5)).unwrap());
        caller.join().unwrap();
        assert!(returned.is_ok(), "cancellation waited for the decoder");
    }
}
