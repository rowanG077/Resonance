//! Streamed music over retained file handles. Players have independent decoders.
use crate::{
    flac::{Format, Reader},
    stream::StreamReader,
};
use anyhow::{Context, Result, ensure};
use std::{collections::VecDeque, fs::File, io::Seek, ops::Range, sync::Arc};

struct Page {
    start: u32,
    stereo: bool,
    pcm: Vec<i16>,
}

impl Page {
    fn sample(&self, index: u32) -> Option<[i16; 2]> {
        let offset = index.checked_sub(self.start)? as usize;
        if self.stereo {
            self.pcm.as_chunks::<2>().0.get(offset).copied()
        } else {
            self.pcm.get(offset).map(|&sample| [sample; 2])
        }
    }

    fn read(reader: &mut Reader<'_>, index: u32) -> Result<Self> {
        let mut pcm = Vec::new();
        let start = reader.append_block(index, &mut pcm)?;
        Ok(Self {
            start,
            stereo: reader.format().channels == 2,
            pcm,
        })
    }
}

pub struct Prepared {
    file: StreamReader,
    format: Format,
    repeat: Option<Range<u32>>,
    pages: VecDeque<Page>,
}

impl Prepared {
    pub fn new(file: File) -> Result<Arc<Self>> {
        Self::from_source(StreamReader::new(file)?)
    }

    pub fn from_source(mut source: StreamReader) -> Result<Arc<Self>> {
        source.rewind()?;
        let mut reader = Reader::new(source.clone())?;
        let format = reader.format();
        ensure!(
            format.frames <= format.sample_rate * 3600,
            "music exceeds one hour"
        );
        let repeat = reader.repeat()?;
        let mut pages = VecDeque::from([Page::read(&mut reader, 0)?]);
        if let Some(range) = &repeat
            && pages[0].sample(range.start).is_none()
        {
            pages.push_back(Page::read(&mut reader, range.start)?);
        }
        Ok(Arc::new(Self {
            file: source,
            format,
            repeat,
            pages,
        }))
    }

    pub fn frames(&self) -> u32 {
        self.format.frames
    }
    pub fn sample_rate(&self) -> u32 {
        self.format.sample_rate
    }
    pub fn repeat(&self) -> Option<Range<u32>> {
        self.repeat.clone()
    }

    pub fn start(self: &Arc<Self>, output_rate: u32) -> Result<Player> {
        ensure!(
            (8000..=192000).contains(&output_rate),
            "unsupported music output rate"
        );
        Ok(Player {
            source: self.clone(),
            reader: None,
            pages: VecDeque::new(),
            position: 0,
            output_rate,
            paused: false,
        })
    }
}

pub struct Player {
    source: Arc<Prepared>,
    reader: Option<Box<Reader<'static>>>,
    pages: VecDeque<Page>,
    // Rational source position; preserve resampling overshoot when wrapping.
    position: u64,
    output_rate: u32,
    paused: bool,
}

impl Player {
    pub fn pause(&mut self, paused: bool) {
        self.paused = paused;
    }
    pub fn position(&self) -> u64 {
        self.position / u64::from(self.output_rate)
    }

    fn sample(&mut self, index: u32) -> Result<[i16; 2]> {
        // Keep the intro and loop entry ready even after hours of streaming.
        for page in self.pages.iter().chain(&self.source.pages) {
            if let Some(sample) = page.sample(index) {
                return Ok(sample);
            }
        }
        let reader = match &mut self.reader {
            Some(reader) => reader,
            None => {
                let reader =
                    Reader::new(self.source.file.clone()).context("read music PCM page")?;
                ensure!(
                    reader.format() == self.source.format,
                    "music format changed during playback"
                );
                self.reader.insert(Box::new(reader))
            }
        };
        let page = Page::read(reader, index).context("read music PCM page")?;
        let sample = page
            .sample(index)
            .context("missing sample in decoded FLAC block")?;
        self.pages.truncate(1);
        self.pages.push_front(page);
        Ok(sample)
    }

    /// PCM units before volume controls and final mix/clipping. None means a
    /// completed one-shot. Pausing emits silence without consuming the recording.
    pub fn next_frame(&mut self) -> Result<Option<[f32; 2]>> {
        if self.paused {
            return Ok(Some([0.; 2]));
        }
        let denominator = u64::from(self.output_rate);
        let end = self
            .source
            .repeat
            .as_ref()
            .map_or(self.source.frames(), |repeat| repeat.end);
        if self.position >= u64::from(end) * denominator {
            let Some(repeat) = &self.source.repeat else {
                return Ok(None);
            };
            let start = u64::from(repeat.start) * denominator;
            let length = u64::from(repeat.end - repeat.start) * denominator;
            self.position = start + (self.position - start) % length;
        }
        let index = (self.position / denominator) as u32;
        let next = if index + 1 == end {
            self.source
                .repeat
                .as_ref()
                .map_or(index, |repeat| repeat.start)
        } else {
            index + 1
        };
        let fraction = (self.position % denominator) as f32 / self.output_rate as f32;
        let a = self.sample(index)?;
        // At the native rate each output frame uses exactly one source frame.
        let b = if fraction == 0. {
            a
        } else {
            self.sample(next)?
        };
        let gain = if self.source.format.channels == 1 {
            std::f32::consts::FRAC_1_SQRT_2
        } else {
            1.
        };
        let result = std::array::from_fn(|channel| {
            let a = f32::from(a[channel]);
            (a + (f32::from(b[channel]) - a) * fraction) * gain
        });
        self.position += u64::from(self.source.sample_rate());
        Ok(Some(result))
    }
}

#[cfg(test)]
mod tests;
