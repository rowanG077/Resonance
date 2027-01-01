//! Translate native constructor and delayed commands into ordinary particle edits.
use super::{NativeBank, ParticleBlend, Row};
use crate::prelude::*;
use resonance_content::battle_effect::{
    ModelAnimation, MotionChange, Parameter, ParticleBirth, PolarSpread, ValueRange,
};

/// Native arithmetic can address a single controller setting or a channel
/// that supports independent terms. The latter owns its ordered sum directly.
enum Slot<'a> {
    Scalar(&'a mut Option<ValueRange>),
    Channel(&'a mut Option<Parameter>),
}
use Slot::*;

impl Slot<'_> {
    fn range(&self) -> Option<ValueRange> {
        match self {
            Scalar(slot) => **slot,
            Channel(slot) => slot.as_ref()?.as_range(),
        }
    }

    fn set(self, value: ValueRange) -> Result<()> {
        match self {
            Scalar(slot) => *slot = Some(value),
            Channel(Some(Parameter::Sum(_))) => bail!("invalid or overlapping particle sum"),
            Channel(slot) => *slot = Some(value.into()),
        }
        Ok(())
    }

    fn accumulate(&mut self, mut value: ValueRange, subtract: bool) -> bool {
        let Channel(Some(before)) = self else {
            return false;
        };
        if subtract {
            (value.min, value.max) = (-value.max, -value.min);
            value.reverse = !value.reverse;
        }
        match before {
            Parameter::Sum(terms) => terms.push(value),
            Parameter::Value(term)
                if term.min != term.max && value.min != value.max && term.draw != value.draw =>
            {
                *before = Parameter::Sum(vec![*term, value])
            }
            _ => return false,
        }
        true
    }
}

fn scaled(mut range: ValueRange, factor: f32) -> ValueRange {
    let a = range.min * factor;
    let b = range.max * factor;
    range.min = a.min(b);
    range.max = a.max(b);
    range.step *= factor.abs();
    range.reverse ^= factor.is_sign_negative();
    range
}

/// Two contiguous runs of xyz vectors in a native actor record. Both
/// constructor and delayed commands address individual floats by byte offset.
fn vector_field(target: u16) -> Option<(u16, usize)> {
    let start = match target {
        0x34..=0x78 => 0x34,
        0x98..=0x10c => 0x98,
        _ => return None,
    };
    let offset = (target - start) % 12;
    offset
        .is_multiple_of(4)
        .then_some((target - offset, usize::from(offset / 4)))
}

pub(super) struct EditState {
    scratch: [Option<ValueRange>; 4],
    integers: [Option<ValueRange>; 4],
    pub(super) draws: i64,
}

impl Default for EditState {
    fn default() -> Self {
        Self {
            scratch: [Some(ValueRange::fixed(0.)); 4],
            integers: [Some(ValueRange::fixed(0.)); 4],
            draws: 0,
        }
    }
}

impl EditState {
    fn draw(&self, birth: &mut ParticleBirth) -> i64 {
        let draw = self.draws + i64::from(birth.random_draws);
        birth.random_draws += 1;
        draw
    }

    /// Opcodes 26 and 27 form a single held-frame command.
    fn held_frame(
        &self,
        edit: Edit<'_>,
        second: Edit<'_>,
        actor: &Row<'_>,
    ) -> Result<ModelAnimation> {
        let first = edit.data;
        let source = first.short(8) as u16;
        (edit.target == 0x40
            && first.word(4) == 0
            && (0x7ff8..=0x7ffb).contains(&source)
            && first.short(10) == 0
            && second.opcode == 27
            && second.target == 0x40
            && second.data.word(4) == 0
            && second.data.word(8) == 0
            && actor[0] == 3
            && actor.word(20) & 0x4000_0004 == 0x4000_0004
            && actor[145] & 2 != 0)
            .require("unsupported held model frame")?;
        let frame = self.scratch[usize::from(source - 0x7ff8)]
            .context("held model frame scratch is empty")?;
        (frame.min == frame.max).require("held model frame is variable")?;
        Ok(ModelAnimation {
            model: actor[212],
            clip: u16::from(actor[213]),
            frame: frame.min,
            blend_ticks: 0,
            rate: 0.,
            repeat: true,
        })
    }

    fn polar(&self, polar: Row<'_>, birth: &mut ParticleBirth) -> Result<PolarSpread> {
        let angles = polar.vector(4);
        let radius = polar.float(16);
        (angles.into_iter().all(f32::is_finite) && radius.is_finite())
            .require("invalid effect polar modifier")?;
        let radius_jitter = polar.short(20);
        let angle_jitter = polar.short(22);
        Ok(PolarSpread {
            angles,
            radius,
            radius_jitter: f32::from(radius_jitter).abs() * 0.1,
            angle_jitter: f32::from(angle_jitter).abs() * 0.1,
            radius_draw: (radius_jitter != 0).then(|| self.draw(birth)),
            angle_draw: (angle_jitter != 0).then(|| self.draw(birth)),
        })
    }

    fn operand(&self, edit: Edit<'_>, birth: &mut ParticleBirth) -> Result<ValueRange> {
        let Edit { opcode, data, .. } = edit;
        if opcode == 11 {
            let range = data.short(4);
            let (min, max) = if range == 0 {
                (f32::from(i16::MIN) * 0.1, f32::from(i16::MAX) * 0.1)
            } else {
                let extent = (f32::from(range).abs() - 1.) * 0.1;
                (-extent, extent)
            };
            return Ok(ValueRange {
                min,
                max,
                step: if range.unsigned_abs() == 1 { 0. } else { 0.1 },
                draw: Some(self.draw(birth)),
                reverse: false,
            });
        }
        if let source @ 0x7ff8..=0x7ffb = data.short(8) as u16 {
            return self.scratch[usize::from(source - 0x7ff8)]
                .context("effect modifier reads empty scalar scratch");
        }
        (data.word(8) == 0).require("dynamic effect modifier needs decoding")?;
        let value = data.float(4);
        value.is_finite().require("non-finite effect modifier")?;
        Ok(ValueRange::fixed(value))
    }

    /// A native float offset identifies both the editable range and the
    /// optional field that can retain a sum of independent draws.
    fn scalar(
        &mut self,
        actor: &Row<'_>,
        birth: &mut ParticleBirth,
        edit: Edit<'_>,
        value: ValueRange,
    ) -> Result<()> {
        let Edit {
            opcode, target, at, ..
        } = edit;
        let mut slot = match target {
            0x7ff8..=0x7ffb if opcode != 1 => {
                Scalar(&mut self.scratch[usize::from(target - 0x7ff8)])
            }
            0x84 => Scalar(&mut birth.segment_angle_step),
            _ => {
                let invalid =
                    || anyhow::anyhow!("unsupported effect scalar destination {target:#x}");
                let (base, index) = vector_field(target).ok_or_else(invalid)?;
                match base {
                    0x34 => Channel(&mut birth.offset[index]),
                    0x40 => Channel(&mut birth.velocity[index]),
                    0x4c => Scalar(&mut birth.acceleration[index]),
                    0x58 => Scalar(&mut birth.angles[index]),
                    0x64 => Scalar(&mut birth.angular_velocity[index]),
                    0x70 => Scalar(&mut birth.segment_offset[index]),
                    0x98 => Scalar(&mut birth.orbit[index]),
                    0xa4 => Scalar(&mut birth.orbit_velocity[index]),
                    0xb0.. if actor[0] == 15 => {
                        let corner = usize::from((base - 0xb0) / 12) % 4;
                        let channels = if base < 0xe0 {
                            &mut birth.vertices
                        } else {
                            &mut birth.vertex_velocity
                        };
                        Channel(&mut channels[corner][index])
                    }
                    0xb0 => Channel(&mut birth.size[index]),
                    0xbc => Scalar(&mut birth.size_velocity[index]),
                    0xc8 => Scalar(&mut birth.size_acceleration[index]),
                    _ => return Err(invalid()),
                }
            }
        };
        // A whole-vector write does not adjust the model's yaw multiplier.
        if opcode == 1 {
            return slot.set(value);
        }
        let initial = || {
            slot.range().or_else(|| {
                (target < 0x7ff8).then(|| ValueRange::fixed(actor.float(usize::from(target))))
            })
        };
        let mut result = match opcode {
            7 | 11 => value,
            8 | 13 => {
                let initial = initial();
                if slot.accumulate(value, opcode == 13) {
                    return Ok(());
                }
                let initial = initial.context("effect scratch arithmetic before initialization")?;
                add_scalar(initial, value, opcode == 13, at, target)?
            }
            _ => {
                let initial = initial().context("effect scratch multiply before initialization")?;
                (value.min == value.max && (opcode != 15 || value.min != 0.))
                    .require("nonlinear effect variation needs decoding")?;
                let factor = if opcode == 15 {
                    1. / value.min
                } else {
                    value.min
                };
                scaled(initial, factor)
            }
        };
        // The native draw still advances `random_draws`, but a collapsed
        // range carries no randomness into the authored birth value.
        if result.min == result.max && result.draw.is_some() && !result.reverse {
            result = ValueRange::fixed(result.min);
        }
        result.validate()?;
        if actor[0] == 3 && target == 0x5c {
            let heading = if slot.range().is_some() {
                birth.yaw_heading
            } else {
                1.
            };
            birth.yaw_heading = match opcode {
                7 | 11 => 0.,
                14 => heading * value.min,
                15 => heading / value.min,
                _ => heading,
            };
            birth
                .yaw_heading
                .is_finite()
                .require("non-finite effect model yaw heading")?;
        }
        slot.set(result)
    }

    fn integer(
        &mut self,
        actor: &Row<'_>,
        birth: &mut ParticleBirth,
        edit: Edit<'_>,
        inherited: bool,
    ) -> Result<()> {
        let Edit { opcode, target, .. } = edit;
        let operand = edit.data.short(4) as u16;
        let value = if opcode == 2 {
            (1..0x7ff8)
                .contains(&operand)
                .require("invalid effect integer random range")?;
            ValueRange {
                min: 0.,
                max: f32::from(operand - 1),
                step: 1.,
                draw: Some(self.draw(birth)),
                reverse: false,
            }
        } else if (0x7ffc..=0x7fff).contains(&operand) {
            self.integers[usize::from(operand - 0x7ffc)]
                .context("effect integer scratch is empty")?
        } else {
            ValueRange::fixed(f32::from(operand as i16))
        };
        if (0x7ff8..=0x7ffb).contains(&target) {
            matches!(opcode, 0 | 2 | 3 | 5).require("unsupported effect scalar high-half edit")?;
            // A halfword write invalidates the float scratch value. The
            // operand's random draw above still advances draw order.
            self.scratch[usize::from(target - 0x7ff8)] = None;
            return Ok(());
        }
        if target == 0x60 && opcode == 3 {
            let before = birth.angles[2].unwrap_or(ValueRange::fixed(actor.float(0x60)));
            (before.min == before.max && value.min == value.max && value.draw.is_none())
                .require("variable effect roll halfword")?;
            let bits = before.min.to_bits();
            let high = i32::try_from(bits >> 16)? + value.min as i32;
            let high = u16::try_from(high).context("effect roll halfword overflows")?;
            let roll = f32::from_bits(u32::from(high) << 16 | bits & 0xffff);
            birth.angles[2] = Some(ValueRange::fixed(roll));
            return Ok(());
        }
        if target == 0x8c && opcode == 10 {
            (value.min == value.max && (0. ..=255.).contains(&value.min))
                .require("variable effect attachment index")?;
            if actor.word(20) & (0x4000_0000 | 0x2000_0000) != 0 {
                birth.attachment_bone = Some(value.min as u8);
            } else {
                (actor.word(20) & 0x200 != 0 && value.min < 16.)
                    .require("effect group is absent")?;
                birth.effect_group = Some(value.min as u8);
            }
            return Ok(());
        }
        let index = usize::from(target);
        let mut slot = match target {
            0x7ffc..=0x7fff => Scalar(&mut self.integers[index - 0x7ffc]),
            8 | 10 | 12 | 14 => Channel(&mut birth.uv[(index - 8) / 2]),
            0x18 | 0x1a | 0x1c | 0x1e => Scalar(&mut birth.color[(index - 0x18) / 2]),
            0x20 | 0x22 | 0x24 | 0x26 => Scalar(&mut birth.end_color[(index - 0x20) / 2]),
            3 if opcode == 3 => Scalar(&mut birth.alpha_palette),
            3 => Scalar(&mut birth.palette),
            0x10 => Scalar(&mut birth.lifetime),
            0x12 => Scalar(&mut birth.geometry_count),
            0x13 => Scalar(&mut birth.phase),
            0x28..=0x2b => Scalar(&mut birth.brighten[index - 0x28]),
            0x2c..=0x2f => Scalar(&mut birth.fade[index - 0x2c]),
            0x30 => Scalar(&mut birth.brighten_until),
            0x31 => Scalar(&mut birth.fade_from),
            0x8d => Channel(&mut birth.uv[1]),
            0xd4 => Scalar(&mut birth.model),
            _ => bail!("unsupported effect integer destination {target:#x}"),
        };
        if inherited
            && matches!(opcode, 3 | 4)
            && (8..=14).contains(&target)
            && slot.accumulate(value, opcode == 4)
        {
            return Ok(());
        }
        // UVs, colors and lifetime are signed halfwords. Other initialized
        // fields are bytes, with a different model slot in expanded actors.
        let initial = slot.range().unwrap_or_else(|| {
            let default = match target {
                8..=0x10 | 0x18..=0x26 => actor.short(index),
                0x30 | 0x8d | 0x7ffc..=0x7fff => 0,
                3 if opcode == 3 => i16::from(actor[4]),
                0xd4 if matches!(actor, Row::Actor(..)) && !matches!(actor[0], 3 | 25) => {
                    i16::from(actor[index + 3])
                }
                _ => i16::from(actor[index]),
            };
            ValueRange::fixed(f32::from(default))
        });
        let result = match opcode {
            3 | 12 | 4 | 23 => {
                let sign = if matches!(opcode, 4 | 23) { -1. } else { 1. };
                let step = if value.step == 0. {
                    initial.step
                } else {
                    value.step
                };
                ValueRange {
                    min: initial.min + sign * value.min,
                    max: initial.max + sign * value.max,
                    step,
                    draw: value.draw.or(initial.draw),
                    reverse: value.reverse ^ initial.reverse,
                }
            }
            5 => {
                (value.min == value.max || initial.min == initial.max)
                    .require("nonlinear integer variation needs decoding")?;
                let (range, factor) = if value.min == value.max {
                    (initial, value.min)
                } else {
                    (value, initial.min)
                };
                ValueRange {
                    draw: value.draw.or(initial.draw),
                    reverse: initial.reverse
                        ^ value.reverse
                        ^ (range.min * factor > range.max * factor),
                    ..scaled(range, factor)
                }
            }
            25 => {
                (initial.min == initial.max && value.min == value.max && value.min != 0.)
                    .require("varying effect integer division is unsupported")?;
                ValueRange::fixed((initial.min / value.min).trunc())
            }
            _ => value,
        };
        result.validate()?;
        (opcode != 3 || target != 3 || (result.min >= 0. && result.max <= 255.))
            .require("effect alpha palette edit crosses native byte range")?;
        slot.set(result)
    }
}

fn add_scalar(
    initial: ValueRange,
    value: ValueRange,
    subtract: bool,
    at: usize,
    target: u16,
) -> Result<ValueRange> {
    let correlated = initial.draw.is_some() && initial.draw == value.draw;
    (initial.min == initial.max || value.min == value.max || correlated).require_with(|| {
        format!("independent effect variations need decoding at {at:#x}, target {target:#x}")
    })?;
    let sign = if subtract { -1. } else { 1. };
    let endpoints = |v: ValueRange| {
        if v.reverse {
            (v.max, v.min, -v.step)
        } else {
            (v.min, v.max, v.step)
        }
    };
    let (value_start, value_end, value_step) = endpoints(value);
    let (start, end, initial_step) = endpoints(initial);
    let a = start + sign * value_start;
    let b = end + sign * value_end;
    Ok(ValueRange {
        min: a.min(b),
        max: a.max(b),
        step: match (initial.min == initial.max, value.min == value.max) {
            (true, _) => value.step,
            (_, true) => initial.step,
            _ => (initial_step + sign * value_step).abs(),
        },
        draw: value.draw.or(initial.draw),
        reverse: a > b,
    })
}

// Only ORs belonging to these two flags select a static visual before
// interning. All other effects stay in the birth program.
const STATIC_RENDER: u32 = 0x80000 | 0x2000;

#[derive(Clone, Copy)]
struct Edit<'a> {
    opcode: u16,
    target: u16,
    data: Row<'a>,
    at: usize,
}

impl<'a> Row<'a> {
    /// Validate every referenced Steam program, even if it is never played.
    /// Keep just its static flags. Birth and delayed edits read the same
    /// borrowed instructions in order, including shared suffixes.
    pub(super) fn render_flags(self, mut at: usize) -> Result<u32> {
        let mut flags = 0;
        while let Some(edit) = self.edit(&mut at)? {
            if edit.opcode == 21 {
                flags |= edit.data.word(4) & STATIC_RENDER;
            }
        }
        Ok(flags)
    }

    fn edit(self, cursor: &mut usize) -> Result<Option<Edit<'a>>> {
        let at = *cursor;
        let steam = matches!(self, Row::Steam(_));
        let error = if steam {
            "truncated Steam halfword"
        } else {
            "truncated executable halfword"
        };
        let bytes = self
            .tail(0)
            .get(at..)
            .filter(|b| b.len() >= 2)
            .context(error)?;
        let data = if steam {
            Row::Steam(bytes)
        } else {
            Row::Disc(bytes)
        };
        let opcode = data.short(0) as u16;
        let size = match opcode {
            u16::MAX => return Ok(None),
            0 | 2..=6 | 10..=12 | 21 | 23..=25 => 8,
            1 | 22 => 16,
            7 | 8 | 13..=15 | 18 | 26 | 27 | 30 => 12,
            9 => 24,
            _ if steam => bail!("Steam particle modifier {opcode} is not converted"),
            _ => bail!("unsupported effect modifier opcode {opcode}"),
        };
        (bytes.len() >= size).require_with(|| format!("{error}"))?;
        let mut target = data.short(2) as u16;
        if steam {
            // Targets are actor offsets, except the reserved scratch slots.
            target = match (opcode, target) {
                (21, _) => 0x14,
                (22, _) => 0x5c,
                (26 | 27, _) => 0x40,
                (_, 0..=0x13 | 0x7ff8..=0x7fff) => target,
                (_, 0x20..=0x167) => target - 8,
                _ => bail!("Steam particle destination {target:#x} is not converted"),
            };
        }
        *cursor += size;
        Ok(Some(Edit {
            at,
            opcode,
            target,
            data,
        }))
    }
}

impl Edit<'_> {
    fn model_animation(self) -> Result<ModelAnimation> {
        let Self { target, data, .. } = self;
        (target == 0x5c).require("unsupported effect animation destination")?;
        let model = u8::try_from(data.short(4) as u16)?;
        let clip = data.short(6) as u16;
        let blend_ticks = u8::try_from(data.short(8) as u16)?;
        let speed = data.short(10) as u16;
        let repeat = data.short(12);
        (matches!(repeat, 0 | 8) && data.short(14) == 0)
            .require("unsupported effect animation control")?;
        let animation = ModelAnimation {
            model,
            clip,
            frame: 0.,
            blend_ticks,
            rate: if speed == 0 {
                0.5
            } else {
                f32::from(speed) * 0.01
            },
            repeat: repeat == 0,
        };
        animation.validate()?;
        Ok(animation)
    }
}

impl NativeBank<'_> {
    pub(super) fn birth_edits(
        &self,
        actor: &Row<'_>,
        mut pointer: usize,
        birth: &mut ParticleBirth,
        state: &mut EditState,
        inherited: bool,
    ) -> Result<(Option<ParticleBlend>, Option<u8>)> {
        let (mut blend, mut palette) = (None, None);
        if pointer == 0 {
            return Ok((blend, palette));
        }
        let mut leading = true;
        while let Some(edit) = self.modifiers.edit(&mut pointer)? {
            let (opcode, target, data) = (edit.opcode, edit.target, edit.data);
            // Only a leading byte assignment selects the draw's blend or palette.
            if leading && opcode == 10 && matches!(target, 1 | 3) {
                let value = u8::try_from(data.short(4) as u16)?;
                if target == 1 {
                    blend = Some(match value {
                        0 => ParticleBlend::Alpha,
                        1 => ParticleBlend::Additive,
                        _ => bail!("unsupported effect blend"),
                    });
                } else {
                    palette = Some(value);
                }
                continue;
            }
            leading = false;
            match opcode {
                0 | 2..=5 | 10 | 12 | 23 | 25 => {
                    (opcode != 25 || (0x2c..=0x2f).contains(&target))
                        .require("unsupported effect integer division destination")?;
                    state.integer(actor, birth, edit, inherited)?;
                }
                1 => {
                    for (axis, value) in data.vector(4).into_iter().enumerate() {
                        value
                            .is_finite()
                            .require("non-finite effect vector modifier")?;
                        let component = Edit {
                            target: target + (axis * 4) as u16,
                            ..edit
                        };
                        state.scalar(actor, birth, component, ValueRange::fixed(value))?;
                    }
                }
                7 if target == 0x80 => {
                    (actor[0] == 4
                        && actor.word(20) & 0x4000_0000 != 0
                        && data.word(8) == 0
                        && data.float(4).is_finite())
                    .require("unsupported owner-bone auxiliary scalar")?;
                }
                7 | 8 | 11 | 13..=15 => {
                    let value = state.operand(edit, birth)?;
                    state.scalar(actor, birth, edit, value)?;
                }
                9 => {
                    let spread = state.polar(data, birth)?;
                    let (slot, vector) = match target {
                        0x34 => (&mut birth.offset_spread, &mut birth.offset),
                        0x40 => (&mut birth.velocity_spread, &mut birth.velocity),
                        _ => bail!("unsupported effect polar destination {target:#x}"),
                    };
                    *slot = Some(spread);
                    // Polar edits reset direct assignments but keep accumulated terms.
                    for axis in vector {
                        axis.take_if(|parameter| matches!(parameter, Parameter::Value(_)));
                    }
                }
                18 => {
                    let channels = match target {
                        0x18 => &mut birth.color,
                        0x20 => &mut birth.end_color,
                        _ => bail!("unsupported packed effect color destination"),
                    };
                    for (channel, value) in channels.iter_mut().enumerate() {
                        let raw = data.short(4 + channel * 2) as u16;
                        (raw < 0x7ff8).require("dynamic packed effect color is unsupported")?;
                        *value = Some(ValueRange::fixed(f32::from(raw as i16)));
                    }
                }
                21 => {
                    let flags = match data {
                        Row::Steam(_) => data.word(4) & !STATIC_RENDER,
                        _ => data.word(4),
                    };
                    (flags & !0x10400020 == 0).require("unsupported effect modifier flags")?;
                    if flags & 0x20 != 0 {
                        (actor[0] == 18).require("effect depth modifier requires a ribbon")?;
                        birth.ribbon_depth = true;
                    }
                    birth.cull_back |= flags & 0x10000000 != 0;
                    birth.element_tint |= flags & 0x400000 != 0;
                }
                22 => {
                    (actor[0] == 3 && actor.word(20) & 0x20 != 0)
                        .require("effect animation requires program-owned model playback")?;
                    birth
                        .animation
                        .replace(edit.model_animation()?)
                        .is_none()
                        .require("duplicate effect animation start")?;
                }
                26 => {
                    birth.animation = Some(
                        state.held_frame(
                            edit,
                            self.modifiers
                                .edit(&mut pointer)?
                                .context("truncated executable halfword")?,
                            actor,
                        )?,
                    );
                }
                _ => bail!("unsupported effect modifier opcode {opcode}"),
            }
        }
        if let Some(animation) = birth.animation {
            let model = birth
                .model
                .get_or_insert(ValueRange::fixed(f32::from(actor[212])));
            (model.min == f32::from(animation.model) && model.max == model.min)
                .require("effect animation selects a different model")?;
        }
        state.draws += i64::from(birth.random_draws);
        Ok((blend, palette))
    }

    pub(super) fn delayed_motion(
        &self,
        mut pointer: usize,
        state: &mut EditState,
    ) -> Result<MotionChange> {
        let mut motion = MotionChange::default();
        while let Some(edit) = self.modifiers.edit(&mut pointer)? {
            let (opcode, target, data) = (edit.opcode, edit.target, edit.data);
            if opcode == 22 {
                motion
                    .animation
                    .replace(edit.model_animation()?)
                    .is_none()
                    .require("duplicate delayed effect animation")?;
                continue;
            }
            (matches!(opcode, 7 | 8 | 14 | 30) && data.word(8) == 0)
                .require("unsupported delayed effect motion edit")?;
            let value = data.float(4);
            value
                .is_finite()
                .require("non-finite delayed effect motion")?;
            if (0x7ff8..=0x7ffb).contains(&target) {
                matches!(opcode, 7 | 8 | 14).require("unsupported delayed scratch edit")?;
                let slot = &mut state.scratch[usize::from(target - 0x7ff8)];
                let result = match opcode {
                    7 => ValueRange::fixed(value),
                    8 => {
                        let range = slot.context("delayed effect scratch is empty")?;
                        ValueRange {
                            min: range.min + value,
                            max: range.max + value,
                            ..range
                        }
                    }
                    _ => scaled(slot.context("delayed effect scratch is empty")?, value),
                };
                result.validate()?;
                *slot = Some(result);
                continue;
            }
            if opcode == 30 {
                let forward = motion.forward_motion.get_or_insert_default();
                match target {
                    0x40 => forward.velocity = Some(value),
                    0x4c => forward.acceleration = Some(value),
                    _ => bail!("unsupported delayed forward target {target:#x}"),
                }
                continue;
            }
            let invalid = || {
                let field = if opcode == 7 {
                    "motion"
                } else {
                    "velocity arithmetic"
                };
                anyhow::anyhow!("unsupported delayed effect {field} target {target:#x}")
            };
            let (base, axis) = vector_field(target).ok_or_else(invalid)?;
            let (vector, add) = match base {
                0x34 => (&mut motion.offset, None),
                0x40 => (&mut motion.velocity, Some(&mut motion.velocity_add)),
                0x4c => (&mut motion.acceleration, None),
                0x58 => (&mut motion.angles, Some(&mut motion.angles_add)),
                0x64 => (
                    &mut motion.angular_velocity,
                    Some(&mut motion.angular_velocity_add),
                ),
                0xb0 => (&mut motion.size, None),
                0xbc => (&mut motion.size_velocity, None),
                0xc8 => (&mut motion.size_acceleration, None),
                _ => return Err(invalid()),
            };
            match opcode {
                8 => add.ok_or_else(invalid)?.get_or_insert([0.; 3])[axis] += value,
                14 if base == 0x40 => {
                    motion.velocity_scale.get_or_insert([1.; 3])[axis] *= value;
                    if let Some(add) = &mut motion.velocity_add {
                        add[axis] *= value;
                    }
                }
                7 => {
                    vector[axis] = Some(value);
                    if let Some(Some(add)) = add {
                        add[axis] = 0.;
                    }
                    if base == 0x40
                        && let Some(scale) = &mut motion.velocity_scale
                    {
                        scale[axis] = 1.;
                    }
                }
                _ => return Err(invalid()),
            }
        }
        Ok(motion)
    }
}
