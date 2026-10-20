//! Bounded Rust movie codecs and device-rate conversion, independent of Bevy.
mod container;
mod decoder;
mod native;
pub mod output;
mod stream;
pub use stream::MovieStream;

use anyhow::{Context, Result, ensure};
use resonance_content::library::StreamReader;
use std::{
    fs::File,
    io::Seek,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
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

/// Facts from the current media headers. Unknown stream length is supported;
/// playback and preparation use EOF instead of a manually maintained count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Format {
    pub width: u32,
    pub height: u32,
    pub frame_duration: Duration,
    pub sample_rate: u32,
    pub audio_frames: Option<u64>,
}

impl Format {
    /// Keep up to ten frames, with a 64 MiB limit per queue for HD replacements.
    pub fn video_lookahead(&self) -> usize {
        let pixels = u64::from(self.width) * u64::from(self.height);
        (16 * 1024 * 1024 / pixels.max(1)).clamp(1, 10) as usize
    }
}

enum VideoReader {
    H4m(Box<native::Video>),
    Mjpeg(Box<container::Video>),
}

impl VideoReader {
    fn open(source: StreamReader) -> Result<Self> {
        if native::is_h4m(&source)? {
            Ok(Self::H4m(Box::new(native::Video::new(source)?)))
        } else {
            Ok(Self::Mjpeg(Box::new(container::Video::new(source)?)))
        }
    }

    fn next_frame(
        &mut self,
        position: Duration,
        cancelled: impl Fn() -> bool,
    ) -> Result<Option<VideoFrame>> {
        match self {
            Self::H4m(video) => video.next_frame(),
            Self::Mjpeg(video) => video.next_frame(position, cancelled),
        }
    }
}

struct Track<T> {
    receiver: Mutex<Option<Receiver<DecodeResult<T>>>>,
    cancelled: Arc<AtomicBool>,
}
impl<T: Send + 'static> Track<T> {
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
            receiver: Mutex::new(Some(receiver)),
            cancelled,
        })
    }
    fn complete(&self) -> bool {
        self.receiver
            .lock()
            .expect("movie receiver poisoned")
            .is_none()
    }
    fn try_next(&self) -> Result<Option<T>> {
        let mut receiver = self.receiver.lock().expect("movie receiver poisoned");
        let Some(queue) = receiver.as_ref() else {
            return Ok(None);
        };
        match queue.try_recv() {
            Ok(Ok(Some(frame))) => Ok(Some(frame)),
            Ok(Ok(None)) => {
                receiver.take();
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
        // Closing the receiver releases a worker blocked on its full queue.
        self.receiver
            .get_mut()
            .expect("movie receiver poisoned")
            .take();
    }
}

enum Timeline {
    H4m(u32),
    Matroska(StreamReader),
}

/// Independent local-file workers with bounded queues keep video backpressure
/// from holding up audio. Dropping a track cancels it without waiting for I/O.
pub struct MovieDecoder {
    video: Track<VideoFrame>,
    audio: Track<AudioChunk>,
    format: Format,
    timeline: Timeline,
    position: Arc<AtomicU64>,
}

impl MovieDecoder {
    pub fn open(path: &Path, audio_track: u16) -> Result<Self> {
        Self::from_file(
            File::open(path).with_context(|| format!("open movie {}", path.display()))?,
            audio_track,
        )
    }

    pub fn load(
        snapshot: &mut resonance_content::library::Snapshot,
        key: &resonance_content::movie::Key,
    ) -> Result<Self> {
        let file = resonance_content::movie::capture(snapshot, key)?;
        Self::from_source(file, 0).with_context(|| format!("movie {key}"))
    }

    pub fn from_file(file: File, audio_track: u16) -> Result<Self> {
        Self::from_source(StreamReader::new(file)?, audio_track)
    }

    pub fn from_source(mut source: StreamReader, audio_track: u16) -> Result<Self> {
        source.rewind()?;
        let reader = VideoReader::open(source.clone())?;
        let audio = decoder::AudioReader::new(source.clone(), audio_track, &reader)?;
        let (width, height, frame_duration, timeline) = match &reader {
            VideoReader::H4m(video) => {
                let header = video.header();
                (
                    u32::from(header.video().width()),
                    u32::from(header.video().height()),
                    Duration::from_micros(u64::from(header.microseconds_per_frame())),
                    Timeline::H4m(header.video_frames()),
                )
            }
            VideoReader::Mjpeg(video) => (
                video.width,
                video.height,
                video.frame_duration,
                Timeline::Matroska(source),
            ),
        };
        ensure!(
            (Duration::from_millis(10)..=Duration::from_millis(100)).contains(&frame_duration),
            "movie frame duration must be between 10 and 100 milliseconds"
        );
        let format = Format {
            width,
            height,
            frame_duration,
            sample_rate: audio.sample_rate,
            audio_frames: audio.frames,
        };
        let completion = decoder::Completion::default();
        let video_completion = completion.clone();
        let position = Arc::<AtomicU64>::default();
        let video_position = position.clone();
        let video = Track::start(
            "movie-video-decoder",
            format.video_lookahead(),
            move |stop, sender| {
                decoder::video(
                    reader,
                    format,
                    &video_position,
                    stop,
                    sender,
                    video_completion,
                )
            },
        )?;
        let audio = Track::start("movie-audio-decoder", 16, move |stop, sender| {
            audio.run(stop, sender, completion)
        })?;
        Ok(Self {
            video,
            audio,
            format,
            timeline,
            position,
        })
    }

    pub fn format(&self) -> Format {
        self.format
    }

    /// Offline capture planning only. Scan timestamps from the pinned stream,
    /// without decoding pixels or requiring a stored frame-count inventory.
    pub fn video_timestamps(&self) -> Result<Vec<Duration>> {
        match &self.timeline {
            Timeline::H4m(count) => Ok((0..*count)
                .map(|i| self.format.frame_duration * i)
                .collect()),
            Timeline::Matroska(source) => container::Video::new(source.clone())?.timestamps(),
        }
    }

    pub fn try_video(&self) -> Result<Option<VideoFrame>> {
        self.video.try_next()
    }
    pub fn try_audio(&self) -> Result<Option<AudioChunk>> {
        self.audio.try_next()
    }
    pub fn video_complete(&self) -> bool {
        self.video.complete()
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

    /// Read a deterministic frame for capture without starting audio playback.
    pub fn frame(path: &Path, index: u32) -> Result<VideoFrame> {
        ensure!(index < 100_000, "movie capture frame is out of range");
        let mut reader = VideoReader::open(StreamReader::new(File::open(path)?)?)?;
        loop {
            let frame = reader
                .next_frame(Duration::ZERO, || false)?
                .context("movie ended before capture frame")?;
            if frame.index == index {
                return Ok(frame);
            }
        }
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
