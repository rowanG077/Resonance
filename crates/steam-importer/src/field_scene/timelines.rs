//! Steam field callbacks with pauses, one-shot endings or column-major atlases.
use super::controllers::Callback;
use crate::pe;
use anyhow::{Result, ensure};
use resonance_content::{
    TextureAnimation, TextureInterpolation,
    field::{
        FieldTextureAnimation, RenderValue, TextureClock, TextureControl, TextureMotion,
        scenery_actor,
    },
};

fn steps(offsets: Vec<[f32; 2]>) -> TextureAnimation<()> {
    TextureAnimation {
        texture: (),
        delay_ticks: 0,
        loop_start: 0,
        offsets,
        interpolation: TextureInterpolation::Step,
    }
}

// These counters advance V before U. The last column can be incomplete.
fn columns(rows: u8, length: u8, step: f32) -> Result<TextureAnimation<()>> {
    ensure!(rows > 0, "empty field atlas");
    Ok(steps(
        (0..length)
            .map(|frame| {
                [
                    f32::from(frame / rows) * step,
                    f32::from(frame % rows) * step,
                ]
            })
            .collect(),
    ))
}

fn vertical(length: u32, interval: u32, step: f32) -> TextureAnimation<()> {
    steps(
        (0..length)
            .map(|t| [0., (t / interval) as f32 * step])
            .collect(),
    )
}

// Steam stores each sum as f32, draws it, then resets after crossing one
// repeat. Include that last draw when the step doesn't divide evenly.
pub(super) fn accumulated_scroll(velocity: [f32; 2]) -> Result<TextureAnimation<()>> {
    let mut offsets = vec![[0., 0.]];
    let mut offset = [0., 0.];
    while offset[0] < 1. {
        ensure!(offsets.len() < 36000, "field scroll never wraps");
        offset[0] += velocity[0];
        offset[1] += velocity[1];
        offsets.push(offset);
    }
    let mut scroll = steps(offsets);
    scroll.loop_start = 1;
    scroll.interpolation = TextureInterpolation::Scroll;
    Ok(scroll)
}

pub(super) fn append(
    callback: &Callback<'_>,
    tracks: &mut Vec<FieldTextureAnimation>,
) -> Result<()> {
    use RenderValue::Fixed;
    use TextureClock::{Actor, EffectPulse, Field};
    use TextureInterpolation::Scroll;
    let base = callback.address;
    let byte = |offset: u32| callback.image.byte(base + offset);
    let setting = |at| callback.setting(at);
    let number = |at| callback.number(at);
    let count = |at| -> Result<u32> {
        let n = number(at)?;
        ensure!((1.0..=255.0).contains(&n), "invalid timeline frame count");
        Ok(n as u32)
    };
    let layer = || Fixed(scenery_actor(2));
    let mut add = |actor, texture, clock, animation, control| {
        tracks.push(FieldTextureAnimation {
            actor,
            texture,
            clock,
            control,
            motion: TextureMotion::Sampled { animation },
        });
    };
    let pulse = |mask, phase| EffectPulse {
        interval: u32::from(mask) + 1,
        phase,
        unconditional: false,
    };
    let main = || Fixed(scenery_actor(0));
    match base {
        // Altamira's first pair runs on different phases of the same effect counter.
        0x4eae90 => {
            let first = columns(byte(0x78)?, byte(0x91)?, number(0xb7)?)?;
            let second = columns(count(0x17d)? as u8, count(0x1ae)? as u8, number(0x1d9)?)?;
            add(layer(), setting(0x4c)?, pulse(byte(0x62)?, 0), first, None);
            add(layer(), setting(0xc0)?, pulse(byte(9)?, 1), second, None);
        }
        0x4eb0f0 => {
            let strip = columns(byte(0x67)?, byte(0x80)?, number(0x9e)?)?;
            add(layer(), setting(0x38)?, pulse(byte(9)?, 0), strip, None);
        }
        0x4ebe40 => {
            let strip = columns(byte(0x68)?, byte(0x7d)?, number(0xa0)?)?;
            add(main(), setting(0x3d)?, Field, strip, None);
        }
        // Both actor slots sample the same frame table and advance together.
        0x4e0a70 | 0x4e0250 | 0x4e05e0 => {
            let (interval, frames, step, table, actors) = match base {
                0x4e0a70 => (0x209, 0x23a, 0x25e, 0x2a9, [0x253, 0x2ec]),
                0x4e0250 => (0x204, 0x235, 0x259, 0x2a4, [0x24e, 0x2e7]),
                _ => (0xa8, 0xd5, 0xfa, 0x143, [0xef, 0x182]),
            };
            let table = pe::word(callback.image.slice(base + table, 4)?, 0)?;
            let ticks = count(interval)? as usize;
            let step = number(step)?;
            let mut offsets = Vec::new();
            for frame in 0..count(frames)? {
                let v = callback.image.float(table + frame * 4)? * step;
                offsets.extend(std::iter::repeat_n([0., v], ticks));
            }
            let texture = callback.literal(0xa)?;
            for actor in actors {
                let cycle = steps(offsets.clone());
                add(setting(actor)?, texture.clone(), Field, cycle, None);
            }
        }
        // Flying Dragon clamps the frame counter on reaching the last row.
        0x4dcb90 => {
            let interval = count(0xa8)?;
            let end = count(0xe2)? * interval;
            let mut strip = vertical(end + 1, interval, number(0xfc)?);
            strip.loop_start = end as usize;
            let clear = TextureControl::ClearWhenDisabled;
            add(main(), setting(0xf6)?, Field, strip, Some(clear));
        }
        // The Triet Ruins strips start on different rows. Each holds row zero
        // longer than the other rows, even when it reaches zero mid-cycle.
        0x4e7fc0 => {
            let step = number(0xc9)?;
            for (texture, start, interval, frames, pause) in [
                (0xb6, 0, 0x7b, 0x92, 0x9c),
                (0x193, byte(0x22)?, 0x152, 0x16a, 0x17b),
                (0x255, byte(0x27)?, 0x21e, 0x232, 0x241),
            ] {
                let mut offsets = Vec::new();
                for frame in (start..byte(frames)?).chain(0..start) {
                    let ticks = byte(if frame == 0 { pause } else { interval })?;
                    offsets.extend(std::iter::repeat_n(
                        [0., f32::from(frame) * step],
                        ticks.into(),
                    ));
                }
                add(layer(), setting(texture)?, Field, steps(offsets), None);
            }
        }
        // The title and field controllers advance two atlas counters after
        // initializing their layers. Only the field also scrolls a middle strip.
        0x4ebf70 | 0x4ec260 => {
            let strip = |interval| -> Result<_> {
                let (rows, step) = if base == 0x4ebf70 {
                    (0xa5, 0xe9)
                } else {
                    (0xc5, 0x12d)
                };
                let ticks = count(interval)?;
                let mut strip = vertical(count(rows)? * ticks, ticks, number(step)?);
                strip.delay_ticks = 1;
                Ok(strip)
            };
            if base == 0x4ebf70 {
                add(layer(), setting(0xe3)?, Field, strip(0x99)?, None);
                let mut scroll = accumulated_scroll([number(0x179)?, 0.])?;
                scroll.delay_ticks = 1;
                add(layer(), setting(0xef)?, Field, scroll, None);
                add(layer(), setting(0x268)?, Field, strip(0x21a)?, None);
            } else {
                let actor = setting(0x72)?;
                add(actor.clone(), setting(0x10c)?, Actor, strip(0xb9)?, None);
                add(actor, setting(0x1ee)?, Actor, strip(0x192)?, None);
            }
        }
        // Linkite Tree jumps to its final offset when the script sets the flag.
        0x4dca50 => {
            let speed = number(0x9d)?;
            let limit = number(0x6e)?;
            let mut offsets = vec![[0., 0.]];
            let mut v = 0.;
            while v < limit {
                ensure!(offsets.len() < 36000, "field scroll never finishes");
                v = (v + speed).min(limit);
                offsets.push([0., v]);
            }
            let mut animation = steps(offsets);
            animation.loop_start = animation.offsets.len() - 1;
            animation.interpolation = Scroll;
            let finish = TextureControl::FinishWhen {
                setting: callback.slot(0x83)?,
                tick: animation.loop_start as u32,
            };
            add(layer(), setting(0x97)?, Field, animation, Some(finish));
        }
        _ => {}
    }
    Ok(())
}
