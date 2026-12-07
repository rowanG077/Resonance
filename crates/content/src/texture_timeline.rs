//! UV instructions remain editable all the way to the sampler. A cumulative
//! end tick per instruction allows random access without expanding the timeline.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize, Serializer};
use std::sync::Arc;

pub(crate) fn no_target<T>(_: &T) -> bool {
    std::mem::size_of::<T>() == 0
}
fn zero_offset(value: &[f32; 2]) -> bool {
    value.map(f32::to_bits) == [0; 2]
}

#[symphonia_script::asset(kind, strict, omit_none, sparse(first), PartialEq)]
pub enum TextureStep {
    Hold {
        ticks: u32,
        #[serde(default, skip_serializing_if = "zero_offset")]
        offset: [f32; 2],
    },
    Scroll {
        ticks: u32,
        step: [f32; 2],
        #[serde(default, skip_serializing_if = "zero_offset")]
        origin: [f32; 2],
    },
    /// Whole texture turns over a cycle, with exact rational phase positions.
    Cycle { ticks: u32, turns: [i32; 2] },
    /// Row-major cells. Row offsets can extend past the grid for wrapping art.
    Atlas {
        grid: [u32; 2],
        #[initial(1)]
        interval: u32,
        frames: Option<u32>,
        first: u32,
    },
    #[serde(untagged)]
    Offset([f32; 2]),
}

impl TextureStep {
    fn ticks(&self) -> Result<usize> {
        let ticks = match *self {
            Self::Offset(_) => 1,
            Self::Hold { ticks, .. } | Self::Scroll { ticks, .. } | Self::Cycle { ticks, .. } => {
                u64::from(ticks)
            }
            Self::Atlas {
                grid,
                interval,
                frames,
                ..
            } => {
                requirements!("empty texture atlas" =>
                    grid.into_iter().all(|n| n > 0), interval > 0
                );
                u64::from(interval)
                    .checked_mul(frames.map_or(u64::from(grid[0]) * u64::from(grid[1]), u64::from))
                    .context("texture atlas duration overflow")?
            }
        };
        ensure!(
            (1..=36000).contains(&ticks),
            "texture sequence duration must be 1..=36000 ticks"
        );
        // Only a linear scroll can overflow between authored positions. Its
        // extrema are the endpoints, including with a negative step.
        let ticks = ticks as usize;
        requirements!("nonfinite texture offset" =>
            self.offset(0)
                .into_iter()
                .chain(self.offset(ticks - 1))
                .all(f32::is_finite)
        );
        Ok(ticks)
    }

    fn offset(&self, tick: usize) -> [f32; 2] {
        match *self {
            Self::Offset(offset) | Self::Hold { offset, .. } => offset,
            Self::Scroll { step, origin, .. } => {
                std::array::from_fn(|axis| step[axis].mul_add(tick as f32, origin[axis]))
            }
            Self::Cycle { ticks, turns } => turns.map(|turns| {
                (tick as i64 * i64::from(turns)).rem_euclid(i64::from(ticks)) as f32 / ticks as f32
            }),
            Self::Atlas {
                grid,
                interval,
                first,
                ..
            } => {
                let frame = u64::from(first) + tick as u64 / u64::from(interval);
                [
                    (frame % u64::from(grid[0])) as f32 / grid[0] as f32,
                    (frame / u64::from(grid[0])) as f32 / grid[1] as f32,
                ]
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize, symphonia_script::AssetSchema)]
#[serde(try_from = "Vec<TextureStep>")]
pub struct TextureSequence(Arc<[(usize, TextureStep)]>);

impl TryFrom<Vec<TextureStep>> for TextureSequence {
    type Error = anyhow::Error;
    fn try_from(steps: Vec<TextureStep>) -> Result<Self> {
        ensure!(!steps.is_empty(), "empty texture sequence");
        let mut end = 0;
        let mut timeline = Vec::with_capacity(steps.len());
        for step in steps {
            end += step.ticks()?;
            ensure!(end <= 36000, "texture sequence is too long");
            timeline.push((end, step));
        }
        Ok(Self(timeline.into()))
    }
}

impl Serialize for TextureSequence {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.0.iter().map(|(_, step)| step))
    }
}

impl TextureSequence {
    /// Keep exact frame tables from native controllers, including accumulated
    /// rounding. Only identical samples are interchangeable with a hold.
    pub fn sampled(offsets: Vec<[f32; 2]>) -> Result<Self> {
        ensure!(offsets.len() <= 36000, "texture sequence is too long");
        offsets
            .chunk_by(|a, b| a.map(f32::to_bits) == b.map(f32::to_bits))
            .map(|run| match run {
                [offset] => TextureStep::Offset(*offset),
                _ => TextureStep::Hold {
                    ticks: run.len() as u32,
                    offset: run[0],
                },
            })
            .collect::<Vec<_>>()
            .try_into()
    }

    pub fn ticks(&self) -> usize {
        self.0.last().unwrap().0
    }

    pub(super) fn offset(&self, tick: usize) -> [f32; 2] {
        let index = self.0.partition_point(|(end, _)| *end <= tick);
        let begin = if index == 0 { 0 } else { self.0[index - 1].0 };
        self.0[index].1.offset(tick - begin)
    }
}

#[cfg(test)]
mod tests;
