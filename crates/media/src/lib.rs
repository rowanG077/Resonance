//! Bounded Rust movie codecs and device-rate conversion, independent of Bevy.
mod decoder;
pub use decoder::Mpeg1;
pub mod output;
mod stream;
pub use stream::{MovieStream, VideoStream};

use anyhow::{Context, Result, ensure};
pub use plmpeg::FrameRate;
use resonance_audio::flac;
use resonance_content::{
    font::SubtitleCue,
    library::{Snapshot, StreamReader},
    movie,
};
use std::{
    collections::VecDeque,
    fs::File,
    io::Seek,
    path::Path,
    sync::{
        Arc, Mutex, MutexGuard,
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

#[derive(Debug)]
pub struct AudioChunk {
    pub start_frame: u64,
    pub timestamp: Duration,
    pub samples: Vec<f32>,
}

#[derive(Debug)]
pub enum MovieEvent {
    Video(VideoFrame),
    Audio(AudioChunk),
    End,
}

type DecodeResult<T> = std::result::Result<Option<T>, String>;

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

// Both tracks deliver prepared frames first, then drain the bounded worker
// queue. Only the worker completion event retires a queue.
struct Pending<T> {
    prepared: VecDeque<T>,
    receiver: Option<Receiver<DecodeResult<T>>>,
}
struct Track<T> {
    pending: Mutex<Pending<T>>,
    cancelled: Arc<AtomicBool>,
}
impl<T: Send + Sync + 'static> Track<T> {
    fn start(
        name: &str,
        capacity: usize,
        decode: impl FnOnce(&AtomicBool, &SyncSender<DecodeResult<T>>) -> Result<()> + Send + 'static,
    ) -> Result<Self> {
        let (sender, receiver) = mpsc::sync_channel(capacity);
        let cancelled = Arc::new(AtomicBool::new(false));
        let stop = cancelled.clone();
        thread::Builder::new().name(name.into()).spawn(move || {
            let result = decode(&stop, &sender);
            if !stop.load(Ordering::Acquire) {
                let _ = sender.send(result.map(|()| None).map_err(|error| format!("{error:#}")));
            }
        })?;
        Ok(Self {
            pending: Mutex::new(Pending {
                prepared: VecDeque::new(),
                receiver: Some(receiver),
            }),
            cancelled,
        })
    }
    // Both codecs are pull-based. Only the worker handles backpressure and
    // cancellation, including cancellation while blocked in a send.
    fn decode(
        name: &str,
        capacity: usize,
        mut next: impl FnMut() -> Result<Option<T>> + Send + 'static,
    ) -> Result<Self> {
        Self::start(name, capacity, move |stop, sender| {
            while !stop.load(Ordering::Acquire)
                && let Some(frame) = next()?
            {
                sender
                    .send(Ok(Some(frame)))
                    .context("movie consumer closed")?;
            }
            Ok(())
        })
    }

    fn queue(&self) -> MutexGuard<'_, Pending<T>> {
        self.pending.lock().expect("movie receiver poisoned")
    }
    fn complete(&self) -> bool {
        self.queue().receiver.is_none()
    }
    fn try_next(&self) -> Result<Option<T>> {
        let mut pending = self.queue();
        if let Some(frame) = pending.prepared.pop_front() {
            return Ok(Some(frame));
        }
        let Some(queue) = &pending.receiver else {
            return Ok(None);
        };
        match queue.try_recv() {
            Ok(Ok(Some(frame))) => Ok(Some(frame)),
            Ok(Ok(None)) => {
                pending.receiver.take();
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
impl<T> Drop for Track<T> {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
        // Dropping the receiver releases a worker blocked on its full queue.
    }
}

/// Independent local-file workers with bounded queues keep video backpressure
/// from holding up audio. Dropping a track cancels it without waiting for I/O.
pub struct MovieDecoder {
    video: VideoStream,
    audio: Track<AudioChunk>,
    format: Format,
    source: StreamReader,
}

impl MovieDecoder {
    pub fn open(video: &Path, audio: &Path) -> Result<Self> {
        let open = |path: &Path| {
            File::open(path)
                .and_then(StreamReader::new)
                .with_context(|| format!("open movie stream {}", path.display()))
        };
        Self::from_source(open(video)?, open(audio)?)
    }

    pub fn load(snapshot: &mut Snapshot, key: &movie::Key) -> Result<Self> {
        Ok(Self::load_with_subtitles(snapshot, key)?.0)
    }

    pub fn load_with_subtitles(
        snapshot: &mut Snapshot,
        key: &movie::Key,
    ) -> Result<(Self, Vec<SubtitleCue>)> {
        let captured = movie::capture(snapshot, key)?;
        let decoder = Self::from_source(captured.stream, captured.audio)
            .with_context(|| format!("movie {key}"))?;
        Ok((decoder, captured.subtitles))
    }

    pub fn from_source(source: StreamReader, mut audio: StreamReader) -> Result<Self> {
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
        let audio = Track::decode("movie-audio-decoder", 16, decoder::audio(audio))?;
        Ok(Self {
            video,
            audio,
            format,
            source,
        })
    }

    pub fn format(&self) -> Format {
        self.format
    }

    /// Offline capture planning only, without decoding any pixels.
    pub fn video_timestamps(&self) -> Result<Vec<Duration>> {
        decoder::timestamps(self.source.clone(), self.format.frame_rate)
    }

    pub fn try_video(&self) -> Result<Option<VideoFrame>> {
        self.video.track.try_next()
    }
    pub fn try_audio(&self) -> Result<Option<AudioChunk>> {
        self.audio.try_next()
    }
    pub fn video_complete(&self) -> bool {
        self.video.video_complete()
    }
    pub fn audio_complete(&self) -> bool {
        self.audio.complete()
    }
    /// Drain either track for file-only inspection. Track order is preserved;
    /// the independent workers do not impose cross-track timestamp ordering.
    pub fn try_next(&self) -> Result<Option<MovieEvent>> {
        if let Some(frame) = self.try_video()? {
            return Ok(Some(MovieEvent::Video(frame)));
        }
        if let Some(chunk) = self.try_audio()? {
            return Ok(Some(MovieEvent::Audio(chunk)));
        }
        Ok((self.video_complete() && self.audio_complete()).then_some(MovieEvent::End))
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
        let track = Track::<()>::start("cancel-test", 1, move |cancelled, queue| {
            // Fill the only slot before asking the caller to cancel playback.
            queue.send(Ok(Some(())))?;
            started.send(())?;
            release_rx.recv()?;
            let closed = matches!(
                queue.try_send(Ok(Some(()))),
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
