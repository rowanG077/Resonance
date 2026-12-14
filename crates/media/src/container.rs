//! Motion JPEG video in Matroska replacement movies.
use crate::VideoFrame;
use anyhow::{Context, Result, ensure};
use matroska_demuxer::{MatroskaFile, TrackEntry, TrackType};
use std::{io::BufReader, time::Duration};
use zune_jpeg::{
    JpegDecoder,
    zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions},
};

pub(crate) type Input = MatroskaFile<BufReader<crate::StreamReader>>;
pub(crate) fn from_source(source: crate::StreamReader) -> Result<Input> {
    Ok(MatroskaFile::open(BufReader::new(source))?)
}

fn video_track(input: &Input) -> Result<&TrackEntry> {
    let mut tracks = input
        .tracks()
        .iter()
        .filter(|t| t.track_type() == TrackType::Video);
    let track = tracks.next().context("movie is missing a required track")?;
    ensure!(tracks.next().is_none(), "ambiguous movie tracks");
    ensure!(
        track.content_encodings().is_none(),
        "encoded container tracks are unsupported"
    );
    Ok(track)
}

pub(crate) fn timestamp(ticks: u64, scale: u64) -> Result<Duration> {
    ensure!(scale > 0, "invalid container timestamp scale");
    Ok(Duration::from_nanos(
        ticks
            .checked_mul(scale)
            .context("movie timestamp overflow")?,
    ))
}

pub(super) struct Video {
    input: Input,
    track: u64,
    scale: u64,
    packet: matroska_demuxer::Frame,
    peeked: Option<Duration>,
    jpeg: Vec<u8>,
    index: u32,
    previous: Option<Duration>,
    pub width: u32,
    pub height: u32,
    pub frame_duration: Duration,
}

impl Video {
    pub fn new(source: crate::StreamReader) -> Result<Self> {
        let input = from_source(source)?;
        let video = video_track(&input)?;
        ensure!(video.codec_id() == "V_MJPEG", "expected Motion JPEG video");
        let size = video.video().context("missing movie video dimensions")?;
        let width = u32::try_from(size.pixel_width().get())?;
        let height = u32::try_from(size.pixel_height().get())?;
        ensure!(
            (1..=3840).contains(&width) && (1..=2160).contains(&height),
            "invalid movie dimensions"
        );
        let track = video.track_number().get();
        let frame_duration = Duration::from_nanos(
            video
                .default_duration()
                .context("movie video requires a default frame duration")?
                .get(),
        );
        let scale = input.info().timestamp_scale().get();
        Ok(Self {
            input,
            track,
            scale,
            width,
            height,
            frame_duration,
            packet: Default::default(),
            peeked: None,
            jpeg: Vec::new(),
            index: 0,
            previous: None,
        })
    }

    fn next_packet(&mut self, cancelled: impl Fn() -> bool) -> Result<Option<Duration>> {
        while self.input.next_frame(&mut self.packet)? {
            ensure!(!cancelled(), "movie decoding cancelled");
            if self.packet.track != self.track {
                continue;
            }
            ensure!(
                !self.packet.is_invisible,
                "invisible video frame is unsupported"
            );
            let timestamp = timestamp(self.packet.timestamp, self.scale)?;
            ensure!(
                self.previous.is_none_or(|p| timestamp > p),
                "nonmonotonic movie video timestamps"
            );
            ensure!(
                self.index < 100_000 && timestamp < Duration::from_secs(3600),
                "movie video exceeds playback limits"
            );
            ensure!(
                self.index != 0 || timestamp == Duration::ZERO,
                "movie video must start at time zero"
            );
            self.index += 1;
            self.previous = Some(timestamp);
            return Ok(Some(timestamp));
        }
        Ok(None)
    }

    pub fn timestamps(mut self) -> Result<Vec<Duration>> {
        let mut times = Vec::new();
        while let Some(time) = self.next_packet(|| false)? {
            times.push(time);
        }
        ensure!(!times.is_empty(), "movie contains no video frames");
        Ok(times)
    }

    pub fn next_frame(
        &mut self,
        position: Duration,
        cancelled: impl Fn() -> bool,
    ) -> Result<Option<VideoFrame>> {
        // Keep the latest due JPEG until another is due, even across a gap
        // or at EOF. The first future packet stays compressed for the next call.
        let mut selected = None;
        loop {
            let next = match self.peeked.take() {
                Some(time) => Some(time),
                None => self.next_packet(&cancelled)?,
            };
            let Some(time) = next else { break };
            if selected.is_some() && time > position {
                self.peeked = Some(time);
                break;
            }
            selected = Some((self.index - 1, time));
            std::mem::swap(&mut self.jpeg, &mut self.packet.data);
            if time >= position {
                break;
            }
        }
        let Some((index, timestamp)) = selected else {
            return Ok(None);
        };
        let (width, height) = (self.width as usize, self.height as usize);
        let options = DecoderOptions::default()
            .set_max_width(width)
            .set_max_height(height)
            .set_strict_mode(true)
            .jpeg_set_out_colorspace(ColorSpace::RGBA);
        let mut decoder = JpegDecoder::new_with_options(ZCursor::new(&self.jpeg), options);
        decoder.decode_headers()?;
        ensure!(
            decoder.dimensions() == Some((width, height))
                && decoder.output_colorspace() == Some(ColorSpace::RGBA),
            "JPEG frame disagrees with movie format"
        );
        Ok(Some(VideoFrame {
            index,
            timestamp,
            width: self.width,
            height: self.height,
            rgba: decoder.decode()?,
        }))
    }
}

#[test]
fn catching_up_preserves_the_current_next_and_final_jpegs() -> Result<()> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/motion.mkv");
    let mut video = Video::new(crate::StreamReader::new(std::fs::File::open(&path)?)?)?;
    // At 500 ms, keep the 480 ms picture and save the 520 ms packet for later.
    let clock = Duration::from_millis(500);
    for (position, index) in [(clock, 12), (clock, 13), (Duration::MAX, 47)] {
        let frame = video.next_frame(position, || false)?.unwrap();
        let reference = crate::MovieDecoder::frame(&path, index)?;
        assert_eq!(frame.index, index);
        assert_eq!(frame.timestamp, reference.timestamp);
        assert_eq!(frame.rgba, reference.rgba);
    }
    assert!(video.next_frame(Duration::MAX, || false)?.is_none());
    Ok(())
}
