//! Steam ADX streams retain their authored sample clock and loop boundaries.
use crate::prelude::lookup;
use anyhow::{Context, Result, ensure};
use resonance_content::field_audio::speech::Clock;
use std::ops::Range;

pub(super) struct Adx<'a> {
    pub clock: Clock,
    encoding: u8,
    cutoff: u16,
    history: [[i32; 2]; 2],
    loop_record: Option<&'a [u8]>,
    data: &'a [u8],
}

impl<'a> Adx<'a> {
    /// Muted recordings need a validated clock and payload extent, without PCM.
    pub fn parse(bytes: &'a [u8]) -> Result<Self> {
        ensure!(
            bytes.len() >= 20 && bytes[..2] == [0x80, 0],
            "invalid ADX header"
        );
        let start = usize::from(u16::from_be_bytes(bytes[2..4].try_into()?)) + 4;
        let clock = Clock {
            channels: u16::from(bytes[7]),
            sample_rate: u32::from_be_bytes(bytes[8..12].try_into()?),
            frames: u32::from_be_bytes(bytes[12..16].try_into()?),
        };
        clock.validate()?;
        let encoding = bytes[4];
        let cutoff = u16::from_be_bytes(bytes[16..18].try_into()?);
        let version = u16::from_be_bytes(bytes[18..20].try_into()?);
        ensure!(
            (2..=4).contains(&encoding)
                && bytes[5..7] == [18, 4]
                && matches!(version, 0x0300 | 0x0400 | 0x0500)
                && u32::from(cutoff) < clock.sample_rate / 2,
            "unsupported ADX profile"
        );
        let minimum = if version == 0x0400 { 0x20 } else { 0x14 };
        ensure!(
            start >= minimum + 6 && bytes.get(start - 6..start) == Some(b"(c)CRI"),
            "invalid ADX data offset"
        );
        let header = &bytes[..start - 6];
        let mut history = [[0; 2]; 2];
        if version == 0x0400 {
            for (values, pair) in history.iter_mut().zip(header[0x18..].as_chunks::<4>().0) {
                values[0] = i32::from(i16::from_be_bytes([pair[0], pair[1]]));
                values[1] = i32::from(i16::from_be_bytes([pair[2], pair[3]]));
            }
        }
        let loop_record = if version == 0x0500 {
            None
        } else {
            header.get(minimum..minimum + 24)
        };
        let size = (clock.frames as usize).div_ceil(32) * usize::from(clock.channels) * 18;
        let data = lookup!(bytes[start..start + size] => "truncated ADX audio")?;
        Ok(Self {
            clock,
            encoding,
            cutoff,
            history,
            loop_record,
            data,
        })
    }

    pub fn repeat(&self) -> Result<Option<Range<u32>>> {
        let Some(row) = self.loop_record else {
            return Ok(None);
        };
        if row[4..8] == [0; 4] {
            return Ok(None);
        }
        let start = u32::from_be_bytes(row[8..12].try_into()?);
        let end = u32::from_be_bytes(row[16..20].try_into()?);
        ensure!(
            start < end && end <= self.clock.frames,
            "ADX loop outside recording"
        );
        Ok(Some(start..end))
    }

    pub fn decode(mut self) -> Result<Vec<i16>> {
        let channels = usize::from(self.clock.channels);
        let z =
            (std::f32::consts::TAU * f32::from(self.cutoff) / self.clock.sample_rate as f32).cos();
        let a = std::f32::consts::SQRT_2 - z;
        let b = std::f32::consts::SQRT_2 - 1.;
        let c = (a - ((a + b) * (a - b)).sqrt()) / b;
        let coefficients = [(c * 8192.) as i16 as i32, (c * c * -4096.) as i16 as i32];
        let mut samples = vec![0; self.clock.frames as usize * channels];
        let mut frames = self.data.as_chunks::<18>().0.iter();
        for block in samples.chunks_mut(32 * channels) {
            for (channel, history) in self.history[..channels].iter_mut().enumerate() {
                let frame = frames.next().context("missing ADX frame")?;
                let header = u16::from_be_bytes([frame[0], frame[1]]);
                let (scale, [c1, c2]) = match self.encoding {
                    2 => {
                        const FILTERS: [[i32; 2]; 4] =
                            [[0, 0], [0x0f00, 0], [0x1cc0, -0x0d00], [0x1880, -0x0dc0]];
                        let filter = *FILTERS
                            .get(usize::from(header >> 13))
                            .context("invalid ADX predictor")?;
                        (i32::from(header & 0x1fff) + 1, filter)
                    }
                    4 => {
                        ensure!(header <= 12, "invalid ADX scale");
                        (1 << (12 - header), coefficients)
                    }
                    _ => {
                        ensure!(header < 0x8000, "early ADX end marker");
                        (i32::from(header) + 1, coefficients)
                    }
                };
                let [mut h1, mut h2] = *history;
                for (index, out) in block[channel..].iter_mut().step_by(channels).enumerate() {
                    let nibble = (frame[2 + index / 2] >> (4 * (1 - index % 2))) & 15;
                    let sample = i32::from((nibble << 4) as i8) >> 4;
                    let prediction = (c1 * h1 + c2 * h2) >> 12;
                    h2 = h1;
                    h1 = (sample * scale + prediction)
                        .clamp(i32::from(i16::MIN), i32::from(i16::MAX));
                    *out = h1 as i16;
                }
                *history = [h1, h2];
            }
        }
        Ok(samples)
    }
}
