//! Streamed music over retained file handles. Players have independent decoders.
use crate::{
    flac::{Format, Reader},
    stream::StreamReader,
};
use anyhow::{Context, Result, ensure};
use std::{collections::VecDeque, fs::File, io::Seek, ops::Range, sync::Arc};

/// A rational source position shared by streaming music and resident effects.
/// A loop preserves fractional overshoot. Its last sample blends into the loop
/// entry, while a one-shot holds its last sample until the clock runs out.
struct Point {
    pub index: u32,
    pub next: u32,
    fraction: f32,
}
impl Point {
    pub fn at(
        position: &mut u64,
        output_rate: u32,
        frames: u32,
        repeat: Option<Range<u32>>,
    ) -> Option<Self> {
        let denominator = u64::from(output_rate);
        let end = repeat.as_ref().map_or(frames, |r| r.end);
        if *position >= u64::from(end) * denominator {
            let start = u64::from(repeat.as_ref()?.start) * denominator;
            *position = start + (*position - start) % (u64::from(end) * denominator - start);
        }
        let index = (*position / denominator) as u32;
        let fraction = (*position % denominator) as f32 / output_rate as f32;
        // Exact-rate playback never asks the decoder for an extra page.
        let next = if fraction == 0. {
            index
        } else if index + 1 == end {
            repeat.map_or(index, |r| r.start)
        } else {
            index + 1
        };
        Some(Self {
            index,
            next,
            fraction,
        })
    }

    pub fn blend(&self, a: [i16; 2], b: [i16; 2]) -> [f32; 2] {
        std::array::from_fn(|i| {
            let first = f32::from(a[i]);
            first + (f32::from(b[i]) - first) * self.fraction
        })
    }
}

/// One pinned FLAC block for a streaming player, or an entire resident effect.
pub struct Page {
    start: u32,
    pub format: Format,
    pub pcm: Vec<i16>,
}
impl Page {
    pub fn resident(format: Format, pcm: Vec<i16>) -> Self {
        Self {
            start: 0,
            format,
            pcm,
        }
    }

    fn sample(&self, index: u32) -> Option<[i16; 2]> {
        let at = index.checked_sub(self.start)? as usize;
        if self.format.channels == 2 {
            self.pcm.as_chunks::<2>().0.get(at).copied()
        } else {
            self.pcm.get(at).map(|&v| [v; 2])
        }
    }

    fn read(reader: &mut Reader<'_>, index: u32) -> Result<Self> {
        let mut pcm = Vec::new();
        let start = reader.append_block(index, &mut pcm)?;
        Ok(Self {
            start,
            format: reader.format(),
            pcm,
        })
    }

    /// Sample a resident page on a rational clock. Only forward playback
    /// advances the caller's cursor; a voice may override the recorded rate.
    pub fn frame(
        &self,
        position: &mut u64,
        output_rate: u32,
        repeat: Option<Range<u32>>,
    ) -> Option<[f32; 2]> {
        let point = Point::at(position, output_rate, self.format.frames, repeat)?;
        let pcm = if self.pcm.is_empty() {
            [0.; 2] // A silent placeholder owns only a frame clock.
        } else {
            point.blend(self.sample(point.index)?, self.sample(point.next)?)
        };
        *position += u64::from(self.format.sample_rate);
        Some(pcm)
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

    /// Fill a mixer block at control-quantum gain. The caller owns the
    /// silence after a one-shot and its exact retirement on the mixer clock.
    pub fn block(
        &mut self,
        output: &mut [[f32; 2]; crate::BLOCK_FRAMES],
        mix: impl Fn([f32; 2], usize) -> [f32; 2],
    ) -> Result<usize> {
        for (index, frame) in output.iter_mut().enumerate() {
            let Some(pcm) = self.next_frame()? else {
                return Ok(index);
            };
            *frame = mix(pcm, index / crate::CONTROL_FRAMES);
        }
        Ok(output.len())
    }

    /// PCM units before volume controls and final mix/clipping. None means a
    /// completed one-shot. Pausing emits silence without consuming the recording.
    pub fn next_frame(&mut self) -> Result<Option<[f32; 2]>> {
        if self.paused {
            return Ok(Some([0.; 2]));
        }
        let Some(point) = Point::at(
            &mut self.position,
            self.output_rate,
            self.source.frames(),
            self.source.repeat(),
        ) else {
            return Ok(None);
        };
        let a = self.sample(point.index)?;
        let b = if point.index == point.next {
            a
        } else {
            self.sample(point.next)?
        };
        let gain = if self.source.format.channels == 1 {
            std::f32::consts::FRAC_1_SQRT_2
        } else {
            1.
        };
        self.position += u64::from(self.source.sample_rate());
        Ok(Some(point.blend(a, b).map(|sample| sample * gain)))
    }
}

#[cfg(test)]
mod tests;
