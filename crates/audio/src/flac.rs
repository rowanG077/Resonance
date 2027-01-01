//! Native FLAC recordings, shared by streamed music and resident audio clips.
use crate::stream::StreamReader;
use anyhow::{Context, Result, ensure};
use std::io::{Cursor, ErrorKind, Seek, SeekFrom};
use std::ops::Range;
use symphonia::{
    core::{
        codecs::audio::AudioDecoder,
        errors::Error,
        formats::{FormatReader, SeekMode, SeekTo},
        io::{MediaSource, MediaSourceStream},
        units::Timestamp,
    },
    default::{codecs::FlacDecoder, formats::FlacReader},
};

impl MediaSource for StreamReader {
    fn is_seekable(&self) -> bool {
        true
    }
    fn byte_len(&self) -> Option<u64> {
        self.clone().seek(SeekFrom::End(0)).ok()
    }
}

/// Shared clock for streamed music, samples and authored speech silence.
#[symphonia_script::asset(strict, Copy, PartialEq, Eq)]
pub struct Format {
    pub sample_rate: u32,
    pub channels: u16,
    pub frames: u32,
}

/// Voice playback includes skit speed adjustments. Music can use higher rates.
pub const VOICE_RATES: std::ops::RangeInclusive<u32> = 8_000..=96_000;
pub const MAX_VOICE_FRAMES: u32 = 32_000_000;

impl Format {
    pub fn validate_speech(self) -> Result<()> {
        ensure!(
            (1..=MAX_VOICE_FRAMES).contains(&self.frames)
                && VOICE_RATES.contains(&self.sample_rate)
                && (1..=2).contains(&self.channels),
            "invalid speech silence clock"
        );
        Ok(())
    }

    pub fn samples(self) -> Result<usize> {
        (self.frames as usize)
            .checked_mul(usize::from(self.channels))
            .context("FLAC sample count overflow")
    }
}

#[derive(Clone)]
enum Source<'a> {
    File(StreamReader),
    Bytes(&'a [u8]),
}

pub struct Reader<'a> {
    input: FlacReader<'a>,
    source: Source<'a>,
    decoder: FlacDecoder,
    format: Format,
    next: u32,
}

impl<'a> Reader<'a> {
    pub fn from_bytes(bytes: &'a [u8]) -> Result<Self> {
        Self::open(Source::Bytes(bytes))
    }

    pub fn new(file: StreamReader) -> Result<Self> {
        Self::open(Source::File(file))
    }

    fn open(source: Source<'a>) -> Result<Self> {
        let input: Box<dyn MediaSource + 'a> = match &source {
            Source::File(file) => Box::new(file.clone()),
            Source::Bytes(bytes) => Box::new(Cursor::new(*bytes)),
        };
        let stream = MediaSourceStream::new(input, Default::default());
        let input = FlacReader::try_new(stream, Default::default())?;
        let track = &input.tracks()[0];
        let params = track
            .codec_params
            .as_ref()
            .and_then(|p| p.audio())
            .context("missing FLAC parameters")?;
        let format = Format {
            sample_rate: params.sample_rate.context("missing FLAC rate")?,
            channels: params
                .channels
                .as_ref()
                .context("missing FLAC channels")?
                .count()
                .try_into()?,
            frames: track
                .num_frames
                .context("missing FLAC sample count")?
                .try_into()?,
        };
        ensure!(
            params.bits_per_sample == Some(16)
                && (1..=2).contains(&format.channels)
                && (8000..=192000).contains(&format.sample_rate)
                && format.frames > 0,
            "expected nonempty mono or stereo 16-bit FLAC at 8000–192000 Hz"
        );
        let decoder = FlacDecoder::try_new(params, &Default::default())?;
        Ok(Self {
            input,
            source,
            decoder,
            format,
            next: 0,
        })
    }

    pub fn format(&self) -> Format {
        self.format
    }

    /// Loop points count sample frames. The end is exclusive.
    pub fn repeat(&mut self) -> Result<Option<Range<u32>>> {
        let (mut start, mut end) = (None, None);
        if let Some(meta) = self.input.metadata().current() {
            for tag in &meta.media.tags {
                let key = &tag.raw.key;
                let slot = if key.eq_ignore_ascii_case("LOOPSTART") {
                    &mut start
                } else if key.eq_ignore_ascii_case("LOOPEND") {
                    &mut end
                } else {
                    continue;
                };
                ensure!(slot.is_none(), "duplicate FLAC {key}");
                *slot = Some(tag.raw.value.to_string().parse::<u32>()?);
            }
        }
        match (start, end) {
            (None, None) => Ok(None),
            (Some(start), Some(end)) if start < end && end <= self.format.frames => {
                Ok(Some(start..end))
            }
            _ => anyhow::bail!("invalid FLAC loop points"),
        }
    }

    fn restart(&mut self) -> Result<()> {
        let reader = Self::open(self.source.clone())?;
        ensure!(
            reader.format == self.format,
            "music format changed during playback"
        );
        *self = reader;
        Ok(())
    }

    fn seek(&mut self, frame: u32) -> Result<()> {
        let target = SeekTo::Timestamp {
            ts: Timestamp::new(i64::from(frame)),
            track_id: 0,
        };
        match self.input.seek(SeekMode::Accurate, target) {
            Ok(at) => {
                self.next = at.actual_ts.get().try_into()?;
                self.decoder.reset();
            }
            // Symphonia can probe inside the final packet and find no later
            // sync marker. Restart the pinned source and read forward.
            Err(Error::IoError(err)) if err.kind() == ErrorKind::UnexpectedEof => {
                self.restart()?;
            }
            Err(err) => return Err(err.into()),
        }
        Ok(())
    }

    /// Append the block containing a particular frame and return its actual start.
    pub fn append_block(&mut self, frame: u32, pcm: &mut Vec<i16>) -> Result<u32> {
        self.read_block(frame, Some(pcm))
    }

    fn read_block(&mut self, frame: u32, pcm: Option<&mut Vec<i16>>) -> Result<u32> {
        ensure!(frame < self.format.frames, "FLAC position beyond end");
        // An exact backward seek can leave Symphonia's packet parser checking
        // frame numbers against the previous loop's tail. Reset it before seeking.
        if frame < self.next {
            self.restart()?;
        }
        // Advance past one cached FLAC block and the largest resampling step
        // (192 kHz input at 8 kHz output) without a file seek.
        const FORWARD_WINDOW: u32 = u16::MAX as u32 + 192_000 / 8_000;
        if frame - self.next > FORWARD_WINDOW {
            self.seek(frame)?;
        }
        let (start, packet) = loop {
            let packet = self
                .input
                .next_packet()?
                .context("truncated FLAC recording")?;
            let start = u32::try_from(packet.pts.get())?;
            let end = start
                .checked_add(packet.dur.get().try_into()?)
                .context("FLAC frame overflow")?;
            ensure!(
                start == self.next && start <= frame && end > start && end <= self.format.frames,
                "inconsistent FLAC frame"
            );
            self.next = end;
            if frame < end {
                break (start, packet);
            }
        };
        let block = self.decoder.decode(&packet)?;
        ensure!(
            block.frames() == (self.next - start) as usize
                && block.spec().rate() == self.format.sample_rate
                && block.spec().channels().count() == usize::from(self.format.channels),
            "inconsistent FLAC frame"
        );
        if let Some(pcm) = pcm {
            let offset = pcm.len();
            pcm.resize(offset + block.samples_interleaved(), 0);
            block.copy_to_slice_interleaved(&mut pcm[offset..]);
        }
        Ok(start)
    }

    /// Validate loop points and decode every remaining block without retaining PCM.
    pub fn verify(mut self) -> Result<()> {
        self.repeat()?;
        self.decode_remaining(None)
    }

    /// Resident clips are admitted only after the caller applies its decoded budget.
    pub fn decode(self, max_samples: usize) -> Result<Vec<i16>> {
        let count = self.format.samples()?;
        ensure!(
            count <= max_samples,
            "FLAC recording exceeds decoded sample budget"
        );
        let mut samples = Vec::with_capacity(count);
        self.decode_remaining(Some(&mut samples))?;
        Ok(samples)
    }

    fn decode_remaining(mut self, mut samples: Option<&mut Vec<i16>>) -> Result<()> {
        while self.next < self.format.frames {
            self.read_block(self.next, samples.as_deref_mut())?;
        }
        ensure!(
            self.input.next_packet()?.is_none(),
            "FLAC data exceeds declared length"
        );
        Ok(())
    }
}
