//! The field directory selects an animation controller for each field.
//! Dozens of fields can share one controller. Read its parameters
//! directly so that changing a field's selection doesn't require
//! a second table of animations keyed by field.
use super::timelines;
use crate::pe::{self, Image};
use anyhow::{Result, bail, ensure};
use resonance_content::field::{
    FieldTextureAnimation as Track, FieldTextureWave,
    RenderValue::{self, Fixed, Setting, SettingOffset},
    TextureClock::{self, *},
    TextureControl,
    TextureMotion::{self, Atlas, Scroll},
    scenery_actor,
};

pub(super) struct Callback<'a> {
    pub image: &'a Image,
    pub address: u32,
}

impl Callback<'_> {
    // Most UV parameters refer to floating-point constants.
    // Small counter limits can also appear as a single byte.
    pub fn number(&self, offset: u32) -> Result<f32> {
        let row = self.image.slice(self.address + offset, 6)?;
        match row {
            [0xd9, 0xe8, ..] => Ok(1.),
            [0xd9 | 0xd8, _, ..] => self.image.float(pe::word(row, 2)?),
            [0xdd | 0xdc, _, ..] => self.image.double_as_float(pe::word(row, 2)?),
            [0x66, 0x83, 0xf8..=0xff, n, ..] => Ok(*n as f32),
            _ => bail!("expected a UV parameter at {:#x}", self.address + offset),
        }
    }

    // The scenario fills eight words before the callback runs. The full value
    // selects an actor, the low half selects a texture in that actor's model.
    pub fn slot(&self, offset: u32) -> Result<u8> {
        let row = self.image.slice(self.address + offset, 7)?;
        let at = match row {
            [0x66, 0xa1, ..] | [0x8b | 0x39 | 0x83, _, ..] => 2,
            [0x66, 0x8b, ..] | [0x0f, 0xb7, ..] => 3,
            _ => bail!("expected a UV setting at {:#x}", self.address + offset),
        };
        let addr = pe::word(row, at)?;
        ensure!(
            (0xad4a9c..0xad4abc).contains(&addr) && addr % 4 == 0,
            "unknown UV setting {addr:#x}"
        );
        Ok(((addr - 0xad4a9c) / 4) as u8)
    }

    pub fn setting(&self, at: u32) -> Result<RenderValue> {
        Ok(Setting(self.slot(at)?))
    }

    // Literal actor and texture IDs use a 32-bit value.
    // Slot zero usually has a separate, shorter encoding.
    pub fn literal(&self, at: u32) -> Result<RenderValue> {
        let row = self.image.slice(self.address + at, 5)?;
        ensure!(matches!(row[0], 0xb8..=0xbf), "missing field literal");
        Ok(Fixed(pe::word(row, 1)? as i32))
    }

    fn helper(&self, at: u32) -> Result<Self> {
        let row = self.image.slice(self.address + at, 5)?;
        ensure!(matches!(row[0], 0xe8 | 0xe9), "missing UV routine");
        Ok(Self {
            image: self.image,
            address: (self.address + at + 5).wrapping_add(pe::word(row, 1)?),
        })
    }

    // An actor loop loads the first actor from a script variable and increments
    // the ID for each iteration. Preserve that live selection in the output.
    fn actors(&self, start: u32, compare: u32) -> Result<impl Iterator<Item = RenderValue>> {
        let slot = self.slot(start)?;
        let count = self.image.byte(self.address + compare + 2)?;
        Ok((0..i32::from(count)).map(move |offset| {
            if offset == 0 {
                Setting(slot)
            } else {
                SettingOffset { slot, offset }
            }
        }))
    }
}

fn track(
    actor: RenderValue,
    texture: RenderValue,
    clock: TextureClock,
    motion: TextureMotion,
) -> Track {
    Track {
        actor,
        texture,
        clock,
        motion,
        control: None,
    }
}

// Field counters round to float after each addition and clear after passing
// one full turn. 1 / step would wrap early for e.g. a step of 0.001.
fn scroll(u: f32, v: f32) -> Result<TextureMotion> {
    let step = if u == 0. { v.abs() } else { u.abs() };
    let mut value = 0.;
    let ticks = (1..=65536).find(|_| {
        value += step;
        value > 1.
    });
    ensure!(ticks.is_some(), "field texture scroll never wraps");
    Ok(Scroll {
        velocity: [u, v],
        wave: None,
        restart_ticks: ticks,
    })
}

fn flow(divisor: f32) -> TextureMotion {
    Scroll {
        velocity: [0., -divisor.recip()],
        wave: None,
        restart_ticks: None,
    }
}

fn drift(speed: f32) -> Result<TextureMotion> {
    scroll(speed, 2. * speed)
}

fn sea(period: f32, amplitude: f32, horizontal: bool) -> TextureMotion {
    // Sea waves advance two degrees per tick. Convert the angle
    // to radians before evaluating the sine.
    let sign = if horizontal { 1. } else { -1. };
    Scroll {
        velocity: [sign / period; 2],
        wave: Some(FieldTextureWave {
            amplitude: sign / amplitude,
            degrees_per_tick: 2.,
            horizontal,
        }),
        restart_ticks: None,
    }
}

// The effect counter's low byte indexes a single 256-texel strip.
fn strip(step: [f32; 2]) -> TextureMotion {
    Atlas {
        frames: u8::MAX as u32 + 1,
        interval: 1,
        step,
    }
}

impl Callback<'_> {
    fn atlas(
        &self,
        interval: u32,
        frames: u32,
        step: u32,
        horizontal: bool,
    ) -> Result<TextureMotion> {
        let interval = self.number(interval)? as u32;
        let frames = self.number(frames)? as u32;
        let step = self.number(step)?;
        Ok(Atlas {
            interval,
            frames,
            step: if horizontal { [step, 0.] } else { [0., step] },
        })
    }

    fn layer_scrolls(&self, tracks: &mut Vec<Track>) -> Result<()> {
        let address = self.address;
        let callback = self;
        let n = |at| callback.number(at);
        let s = |at| callback.setting(at);
        let third = || Fixed(scenery_actor(2));
        let mut add =
            |actor, texture, clock, motion| tracks.push(track(actor, texture, clock, motion));
        match address {
            // The helper applies three scrolls to the layer, or to each live actor.
            0x4eba60 | 0x4ebbb0 | 0x4ebc40 => {
                if address != 0x4ebbb0 {
                    add(third(), s(0x8d)?, Field, scroll(0., -n(0x7d)?)?);
                }
                if address != 0x4ebc40 {
                    let helper = callback.helper(if address == 0x4eba60 { 0x131 } else { 0x7e })?;
                    for (slot, speed) in [(0xf, 0x16), (0xcf, 0x16), (0x156, 0x15d)] {
                        add(
                            third(),
                            helper.setting(slot)?,
                            Field,
                            scroll(0., -helper.number(speed)?)?,
                        );
                    }
                }
            }
            0x4ebd80 => {
                let actors = vec![s(0x6e)?, s(0x9c)?];
                let helper = callback.helper(0x97)?;
                for actor in &actors {
                    for (slot, speed) in [(0x2a, 0xc), (0xcc, 0xc), (0x170, 0x154)] {
                        let clock = SharedActors {
                            actors: actors.clone(),
                        };
                        add(
                            actor.clone(),
                            helper.setting(slot)?,
                            clock,
                            scroll(0., -helper.number(speed)?)?,
                        );
                    }
                }
            }
            _ => {}
        }

        Ok(())
    }
}

pub(super) fn read(image: &Image, id: u32, address: u32) -> Result<Vec<Track>> {
    let callback = Callback { image, address };
    let n = |at| callback.number(at);
    let s = |at| callback.setting(at);
    let literal = |at| callback.literal(at);
    let atlas = |interval, frames, step| callback.atlas(interval, frames, step, false);
    let waves = |period, amplitude| -> Result<_> { Ok(sea(n(period)?, n(amplitude)?, false)) };
    let horizontal = |interval, frames, step| callback.atlas(interval, frames, step, true);
    let main = || Fixed(scenery_actor(0));
    let second = || Fixed(scenery_actor(10));
    let third = || Fixed(scenery_actor(2));
    let fourth = || Fixed(scenery_actor(12));
    let mut tracks = Vec::new();
    let mut add = |actor, texture, clock, motion| tracks.push(track(actor, texture, clock, motion));
    match address {
        // Thoda Geyser. The waterfall and water surface use the effect clock.
        0x4e54a0 => {
            add(second(), s(0xa4)?, Effect, waves(0xab, 0x12c)?);
            add(s(0x126)?, s(0x194)?, Effect, flow(n(0x1d5)?));
            let foam = atlas(0x21c, 0x22a, 0x293)?;
            for at in [0x276, 0x338, 0x3fe] {
                add(third(), s(at)?, Field, foam.clone());
            }
            for actor in callback.actors(0x4c7, 0x552)? {
                add(actor, s(0x4e6)?, Field, foam.clone());
            }
        }
        0x4e5b80 => {
            add(second(), s(0x92)?, Effect, waves(0x8c, 0x10a)?);
            for at in [0x1bd, 0x29b] {
                add(third(), s(at)?, Field, atlas(0x171, 0x17f, 0x1c4)?);
            }
        }
        0x4e5eb0 => {
            add(second(), s(0x9e)?, Effect, waves(0xa5, 0x123)?);
            for (slot, speed) in [(0x129, 0x1c5), (0x11c, 0x23f), (0x130, 0x2b5)] {
                add(third(), s(slot)?, Effect, flow(n(speed)?));
            }
            for at in [0x361, 0x43f] {
                add(third(), s(at)?, Field, atlas(0x315, 0x323, 0x368)?);
            }
        }
        0x4e6380 => {
            add(second(), s(0x4c)?, Effect, waves(0x53, 0xd4)?);
            for at in [0xda, 0xcd] {
                add(third(), s(at)?, Effect, flow(n(0x13a)?));
            }
            for at in [0x280, 0x35e] {
                add(third(), s(at)?, Field, atlas(0x234, 0x242, 0x287)?);
            }
        }
        // Altamira. The last track waits for the selected actor to exist.
        0x4e9bb0 => {
            add(fourth(), s(0xe4)?, Field, atlas(0x94, 0xa4, 0xea)?);
            add(fourth(), s(0x1c2)?, Field, atlas(0x17a, 0x1a5, 0x1c9)?);
            add(second(), s(0x1cf)?, Field, scroll(0., -n(0x262)?)?);
            add(s(0x2fa)?, s(0x371)?, Actor, atlas(0x94, 0xa4, 0xea)?);
        }
        0x4e9fa0 | 0x4ea2b0 => {
            let layer = if address == 0x4e9fa0 {
                fourth()
            } else {
                third()
            };
            add(layer, s(0xda)?, Field, atlas(0x94, 0xbf, 0xe0)?);
            add(second(), s(0xe6)?, Field, scroll(0., -n(0x17a)?)?);
            add(s(0x212)?, s(0x294)?, Actor, atlas(0x23c, 0x269, 0x2b1)?);
        }
        0x4ea5c0 => {
            add(third(), s(0xa5)?, Effect, waves(0x9f, 0x116)?);
            add(third(), s(0x1c9)?, Field, atlas(0x17d, 0x1aa, 0x1d0)?);
        }
        0x4ea820 => {
            add(fourth(), s(0xe6)?, Field, atlas(0x9a, 0xc7, 0xec)?);
            add(second(), s(0x18c)?, Effect, waves(0x186, 0x204)?);
            add(s(0x2b2)?, s(0x2d2)?, Field, atlas(0x26c, 0x299, 0x2f3)?);
        }
        0x4eb220 | 0x4eb390 | 0x4eb500 | 0x4dc700 | 0x4e2360 => {
            add(third(), s(0xe5)?, Field, atlas(0x99, 0xc6, 0xeb)?)
        }
        0x4de4c0 => add(third(), s(0xe5)?, Field, horizontal(0x99, 0xc6, 0xeb)?),
        0x4eabf0 => {
            for at in [0x79, 0x13b] {
                add(third(), s(at)?, Field, scroll(0., -n(0x7f)?)?);
            }
            add(s(0x1e6)?, Fixed(0), Actor, scroll(0., n(0x200)?)?);
        }
        // Harbour callbacks use integer counters. Some also animate the ship.
        0x4e8800 | 0x4e89f0 | 0x4e7970 => {
            add(second(), Fixed(0), Effect, waves(0x83, 0x101)?);
            if address == 0x4e8800 {
                add(fourth(), s(0x107)?, Field, atlas(0x44, 0x5b, 0x16e)?);
            } else {
                let wakes = atlas(0x44, 0x5b, 0x176)?;
                add(fourth(), s(0x10c)?, Field, wakes.clone());
                add(literal(0x1f3)?, s(0x266)?, Field, wakes);
            }
        }
        0x4e8cd0 | 0x4df7c0 => {
            add(fourth(), s(0xe6)?, Field, atlas(0x9a, 0xc7, 0xec)?);
            add(second(), s(0x191)?, Effect, waves(0x183, 0x1fe)?);
        }
        0x4dce00 => {
            add(second(), s(0x417)?, Effect, waves(0x411, 0x48d)?);
            for at in [0xe7, 0x1bb] {
                add(fourth(), s(at)?, Field, atlas(0x99, 0xa9, 0xed)?);
            }
            add(fourth(), s(0x29b)?, Field, atlas(0x24b, 0xa9, 0xed)?);
            add(fourth(), s(0x375)?, Field, atlas(0x327, 0x99, 0x37b)?);
        }
        0x4e82b0 | 0x4e46e0 => {
            let (texture, amp) = if address == 0x4e82b0 {
                (Fixed(0), 0x18f)
            } else {
                (s(0x127)?, 0x194)
            };
            add(second(), texture, Effect, waves(0x119, amp)?);
            add(fourth(), s(0x73)?, Field, atlas(0x49, 0x61, 0x8f)?);
        }
        0x4e8490 => {
            add(fourth(), s(0xdf)?, Field, atlas(0x99, 0xc4, 0xe5)?);
            add(fourth(), s(0x1c1)?, Field, atlas(0x171, 0x19e, 0x1c8)?);
        }
        0x4e86e0 => add(second(), s(0x47)?, Effect, waves(0x41, 0xc2)?),
        0x4e7140 => add(third(), s(0x97)?, Effect, flow(n(0xda)?)),
        // A shared helper advances the two background UV matrices in Derris-Kharlan.
        0x4e09e0 | 0x4e10a0 | 0x4e0810 | 0x4e0a70 => {
            let site = match address {
                0x4e09e0 => 0x7e,
                0x4e0a70 => 0x91,
                _ => 0x86,
            };
            let helper = callback.helper(site)?;
            for (slot, speed) in [(0xf, 0x16), (0xcb, 0xb2)] {
                add(
                    main(),
                    helper.setting(slot)?,
                    Field,
                    scroll(0., helper.number(speed)?)?,
                );
            }
            if address == 0x4e10a0 {
                add(third(), s(0xee)?, Field, horizontal(0xa3, 0xd0, 0x119)?);
                add(third(), s(0x183)?, Field, scroll(n(0x172)?, 0.)?);
            }
            if address == 0x4e0810 {
                add(third(), s(0x9c)?, Field, scroll(0., n(0x96)?)?);
                add(third(), s(0x152)?, Field, scroll(0., n(0x139)?)?);
            }
        }
        0x4e0e00 => {
            add(s(0x6f)?, s(0xc3)?, Actor, scroll(0., n(0xaa)?)?);
            add(s(0x6f)?, s(0x164)?, Actor, scroll(0., n(0x148)?)?);
            add(s(0x1e1)?, s(0x20a)?, Field, scroll(0., n(0x1e7)?)?);
        }
        0x4e1ad0 => {
            add(third(), s(0xcc)?, Field, atlas(0x86, 0xb1, 0xd2)?);
            add(fourth(), s(0x1ab)?, Field, atlas(0x165, 0x190, 0x1b2)?);
            add(fourth(), s(0x28f)?, Field, atlas(0x23f, 0x26c, 0x296)?);
        }
        0x4dfb60 => {
            add(main(), s(0x89)?, Field, scroll(0., n(0x79)?)?);
            add(main(), s(0x122)?, Field, scroll(n(0x129)?, 0.)?);
        }
        0x4de630 => add(main(), s(0x8d)?, Field, scroll(0., -n(0x7d)?)?),
        0x4e6ac0 => {
            for actor in callback.actors(0xa6, 0x1a0)? {
                add(actor.clone(), Fixed(0), Field, scroll(-n(0x7f)?, 0.)?);
                add(actor, literal(0xa)?, Field, scroll(n(0x7f)?, 0.)?);
            }
        }
        0x4e6c80 => {
            add(third(), s(0x90)?, Field, scroll(n(0x85)?, 0.)?);
            add(main(), s(0x132)?, Field, scroll(0., -n(0x139)?)?);
            add(main(), s(0x1e1)?, Field, scroll(n(0x139)?, 0.)?);
        }
        0x4e1660 => {
            add(main(), s(0x76)?, Field, scroll(0., -n(0x7c)?)?);
            add(main(), s(0x17b)?, Field, atlas(0x131, 0x160, 0x182)?);
            add(main(), s(0x24d)?, Field, atlas(0x131, 0x131, 0x253)?);
            add(fourth(), s(0x33e)?, Field, atlas(0x131, 0x313, 0x338)?);
            add(third(), s(0x332)?, Field, scroll(0., -n(0x3ce)?)?);
        }
        0x4dd2e0 => add(main(), s(0x8d)?, Field, scroll(-n(0x7d)?, 0.)?),
        0x4de770 => {
            for at in [0xc4, 0x169] {
                add(s(0x72)?, s(at)?, Actor, scroll(0., -n(0xa7)?)?);
            }
        }
        0x4e4040 => add(s(0xa3)?, Fixed(0), Effect, waves(0x9d, 0x137)?),
        0x4e31f0 => {
            for (texture, mask, phase, speed) in
                [(Fixed(0), 0x28, 1, 0x31), (literal(0x65)?, 0x3e, 0, 0x47)]
            {
                let interval = u32::from(image.byte(address + mask)?) + 1;
                add(
                    third(),
                    texture,
                    EffectPulse {
                        interval,
                        phase,
                        unconditional: true,
                    },
                    scroll(-n(speed)?, 0.)?,
                );
            }
        }
        0x4e2730 => {
            for actor in callback.actors(0x11d, 0x1ae)? {
                add(
                    actor.clone(),
                    s(0x13f)?,
                    Effect,
                    Scroll {
                        velocity: [-n(0x107)?.recip(), 0.],
                        wave: None,
                        restart_ticks: None,
                    },
                );
                add(actor, s(0x13f)?, Field, atlas(0xaa, 0xaa, 0x115)?);
            }
            add(s(0x1b7)?, literal(0xc)?, Field, scroll(0., -n(0x1c7)?)?);
            for slot in [Fixed(0), literal(0xc)?] {
                add(s(0x269)?, slot, Field, scroll(n(0x26f)?, -n(0x26f)?)?);
            }
        }
        0x4e5330 => add(third(), s(0x97)?, Effect, waves(0x91, 0x112)?),
        0x4e92d0 => {
            add(second(), s(0xa0)?, Effect, sea(n(0x9a)?, n(0xf6)?, true));
            add(third(), Fixed(0), Field, atlas(0x17a, 0x1ab, 0x1cc)?);
        }
        0x4e9530 => {
            for (actor, trigger, speed) in [(0xef, 0x22f, 0x23e), (0x176, 0x2ee, 0x2fd)] {
                tracks.push(track(s(actor)?, Fixed(0), Field, atlas(0xa8, 0xd5, 0xfa)?));
                let mut belt = track(s(actor)?, literal(0xa)?, Actor, scroll(n(speed)?, 0.)?);
                belt.control = Some(TextureControl::ResetUnless {
                    setting: callback.slot(trigger)?,
                });
                tracks.push(belt);
            }
        }
        0x4e98c0 => add(third(), s(0x8d)?, Field, scroll(-n(0x7d)?, 0.)?),
        0x4e5a20 => add(third(), s(0x92)?, Effect, waves(0x8c, 0x10a)?),
        0x4df1d0 | 0x4df3e0 => {
            // The shorter callback omits five bytes before both UV controls.
            let shift = if address == 0x4df1d0 { 5 } else { 0 };
            add(second(), s(0x8d + shift)?, Field, scroll(n(0x82)?, 0.)?);
            add(
                second(),
                s(0x141 + shift)?,
                Effect,
                waves(0x13b + shift, 0x1b7 + shift)?,
            );
            if address == 0x4df3e0 {
                add(third(), s(0x264)?, Field, atlas(0x21e, 0x21e, 0x26b)?);
                add(third(), s(0x346)?, Field, atlas(0x21e, 0x327, 0x34d)?);
            }
        }
        0x4e2150 => {
            add(main(), s(0xe1)?, Field, atlas(0x95, 0xc2, 0xe7)?);
            add(second(), s(0xed)?, Field, scroll(n(0x17f)?, 0.)?);
        }
        0x4def50 | 0x4df090 => {
            let layer = if address == 0x4def50 {
                fourth()
            } else {
                third()
            };
            // Hima draws the rounded cloud offset on every tick, including
            // the last sample just past one repeat.
            let speed = n(0x7d)?;
            let animation = timelines::accumulated_scroll([speed, -speed])?;
            add(layer, s(0x8d)?, Field, TextureMotion::Sampled { animation });
        }
        0x4e24d0 => add(third(), s(0x89)?, Field, scroll(n(0x79)?, 0.)?),
        0x4e2600 => add(third(), s(0x89)?, Field, scroll(0., n(0x79)?)?),
        0x4e7c50 => {
            for (actor, texture, speed) in [
                (0x9e, 0xc8, 0x98),
                (0x128, 0x149, 0x98),
                (0x1aa, 0x1c7, 0x206),
            ] {
                add(s(actor)?, s(texture)?, Effect, flow(n(speed)?));
            }
        }
        0x4e2f60 => {
            add(second(), s(0xa4)?, Effect, strip([n(0xb0)?, 0.]));
            add(second(), s(0x16e)?, Field, atlas(0x11e, 0x14f, 0x175)?);
        }
        0x4e3c70 => {
            add(second(), s(0x88)?, Field, scroll(-n(0x7d)?, 0.)?);
            add(fourth(), s(0x18a)?, Field, atlas(0x140, 0x16f, 0x191)?);
            add(fourth(), s(0x25c)?, Field, atlas(0x140, 0x140, 0x263)?);
            add(fourth(), s(0x340)?, Field, atlas(0x2f4, 0x140, 0x263)?);
        }
        0x4e3590 => add(second(), s(0x67)?, Field, atlas(0x3e, 0x55, 0x7f)?),
        0x4e3690 => {
            add(second(), s(0x8f)?, Field, atlas(0x66, 0x7d, 0xb0)?);
            add(fourth(), s(0x14f)?, Field, atlas(0x122, 0x13a, 0x161)?);
            add(fourth(), s(0x239)?, Field, atlas(0x1e9, 0x21a, 0x240)?);
        }
        0x4e3960 => {
            add(fourth(), s(0x83)?, Field, atlas(0x58, 0x6f, 0x94)?);
            add(fourth(), s(0x16e)?, Field, atlas(0x11e, 0x14f, 0x174)?);
        }
        0x4e3b60 => add(fourth(), s(0x83)?, Field, atlas(0x58, 0x6f, 0x9b)?),
        0x4e2ec0 => add(
            main(),
            literal(0x18)?,
            UnconditionalEffect,
            strip([0., n(0x53)?]),
        ),
        0x4e77a0 => {
            add(third(), s(0x81)?, Field, atlas(0x58, 0x6f, 0x94)?);
            add(third(), s(0x143)?, Field, atlas(0x9a, 0x12e, 0x94)?);
        }
        0x4de960 => {
            for (actor, slots) in [
                (0x7e, [0xc4, 0x13e]),
                (0x1a5, [0x1c5, 0x23f]),
                (0x2a6, [0x2c7, 0x341]),
            ] {
                for at in slots {
                    add(s(actor)?, s(at)?, Field, scroll(0., -n(0x78)?)?);
                }
            }
        }
        0x4e3160 => add(
            second(),
            Fixed(0),
            UnconditionalEffect,
            strip([n(0x36)?, 0.]),
        ),
        0x4e3380 => {
            add(second(), s(0x89)?, Field, scroll(0., -n(0x7e)?)?);
            add(fourth(), s(0x186)?, Field, horizontal(0x13a, 0x167, 0x18d)?);
        }
        0x4e2ad0 => {
            add(third(), s(0x132)?, Field, scroll(0., -n(0x139)?)?);
            add(fourth(), s(0x89)?, Field, scroll(0., -n(0x7e)?)?);
        }
        0x4e2d40 => add(fourth(), s(0xe9)?, Field, atlas(0x99, 0xca, 0xef)?),
        0x4ded30 => {
            add(fourth(), s(0xe1)?, Field, atlas(0x95, 0xc2, 0xe7)?);
            add(second(), s(0xed)?, Field, scroll(0., -n(0x17f)?)?);
        }
        0x4dd420 => {
            let speed = n(0x75)?;
            add(s(0x7b)?, Fixed(0), Field, scroll(0., speed)?);
            add(s(0x7b)?, literal(0x137)?, Field, scroll(speed, 0.)?);
            add(s(0x7b)?, literal(0x160)?, Field, scroll(0., speed)?);
        }
        // Luin's rebuilding stages share the same water but select different falls.
        0x4e41b0 | 0x4e48d0 | 0x4e4eb0 => {
            add(second(), s(0x92)?, Effect, waves(0x8c, 0x10a)?);
            add(fourth(), s(0x1b9)?, Field, atlas(0x171, 0x17b, 0x1c0)?);
            add(fourth(), s(0x1c6)?, Field, scroll(0., -n(0x253)?)?);
            if address == 0x4e48d0 {
                for (slot, speed) in [(0x2f2, 0x2f8), (0x39d, 0x3a4), (0x44a, 0x451)] {
                    add(fourth(), s(slot)?, Field, scroll(0., -n(speed)?)?);
                }
                add(fourth(), s(0x551)?, Field, atlas(0x505, 0x17b, 0x1c0)?);
            } else {
                add(fourth(), s(0x34c)?, Field, atlas(0x300, 0x17b, 0x1c0)?);
                if address == 0x4e41b0 {
                    add(fourth(), s(0x354)?, Field, scroll(0., -n(0x3dc)?)?);
                    add(fourth(), s(0x47b)?, Field, scroll(0., n(0x482)?)?);
                } else {
                    add(fourth(), s(0x354)?, Field, scroll(0., -n(0x3e3)?)?);
                }
            }
        }
        0x4e12b0 => {
            // The first field of the three negates its V offset a second time.
            let reverse = image.word(address + 0x78)?;
            let speed = n(0x82)?;
            add(
                second(),
                s(0x92)?,
                Field,
                scroll(0., if id == reverse { speed } else { -speed })?,
            );
            add(third(), s(0x146)?, Field, scroll(0., -n(0x14d)?)?);
            for slot in [0x24b, 0x327] {
                add(third(), s(slot)?, Field, atlas(0x1ff, 0x20d, 0x252)?);
            }
        }
        0x4e6770 => {
            let speed = n(0x77)?;
            add(s(0x7d)?, literal(0xc8)?, Field, scroll(0., speed)?);
            add(s(0x7d)?, Fixed(0), Field, scroll(speed, speed)?);
            add(third(), s(0x1c1)?, Effect, flow(n(0x21d)?));
            add(s(0x2a6)?, s(0x2c7)?, Field, atlas(0x24e, 0x28d, 0x2e8)?);
        }
        0x4e6f10 => {
            add(third(), s(0x76)?, Effect, flow(n(0xdc)?));
            add(s(0x183)?, s(0x1a7)?, Field, atlas(0x12a, 0x169, 0x1c5)?);
        }
        0x4e73c0 => {
            add(fourth(), s(0x27)?, Effect, flow(n(0x7e)?));
            add(third(), s(0x84)?, Effect, flow(n(0x109)?));
        }
        0x4e7520 => add(second(), s(0x8d)?, Field, scroll(0., -n(0x7d)?)?),
        0x4e7660 => add(fourth(), s(0x8d)?, Field, scroll(0., -n(0x7d)?)?),
        0x4e7270 => add(s(0x72)?, s(0xbe)?, Actor, scroll(0., n(0xa5)?)?),
        0x4e9040 => add(fourth(), s(0xa2)?, Field, atlas(0x6c, 0x88, 0xc4)?),

        0x4dd650 => add(s(0x74)?, Fixed(0), Actor, drift(n(0xa9)?)?),
        0x4dd7a0 => {
            add(third(), s(0x7c)?, Field, scroll(0., -n(0x82)?)?);
            add(s(0x13f)?, s(0x175)?, Actor, scroll(0., -n(0x82)?)?);
            add(s(0x13f)?, s(0x20f)?, Actor, scroll(0., -n(0x1f6)?)?);
            for actor in callback.actors(0x2f8, 0x385)? {
                add(actor, s(0x31a)?, Field, atlas(0x2a6, 0x2d7, 0x2f0)?);
            }
            add(s(0x38e)?, Fixed(0), Actor, drift(n(0x3ad)?)?);
        }
        0x4ddc00 => {
            add(third(), s(0x7a)?, Field, scroll(0., -n(0x80)?)?);
            add(second(), s(0x137)?, Field, scroll(0., -n(0x13e)?)?);
            add(s(0x2a7)?, s(0x2d2)?, Field, scroll(0., n(0x2ad)?)?);
            add(s(0x352)?, Fixed(0), Field, scroll(0., -n(0x358)?)?);
            for actor in callback.actors(0x1f4, 0x27f)? {
                add(actor, s(0x213)?, Field, scroll(0., n(0x1e5)?)?);
            }
        }
        0x4de000 => {
            add(third(), s(0x7c)?, Field, scroll(0., -n(0x82)?)?);
            add(s(0x1ff)?, s(0x227)?, Field, scroll(0., n(0x205)?)?);
            for actor in callback.actors(0x152, 0x1d9)? {
                add(actor, s(0x174)?, Field, scroll(0., n(0x82)?)?);
            }
            add(s(0x2a4)?, Fixed(0), Actor, drift(n(0x2bf)?)?);
        }
        0x4de370 => add(s(0x78)?, Fixed(0), Field, scroll(0., -n(0x7e)?)?),
        0x4dc870 => {
            add(second(), s(0x91)?, Field, scroll(0., -n(0x7d)?)?);
            add(second(), s(0x134)?, Field, scroll(n(0x7d)?, 0.)?);
        }
        _ => callback.layer_scrolls(&mut tracks)?,
    }
    // Tower machinery can be combined with either background controller.
    let machinery = match address {
        0x4e0a70 => Some((0xa2, 0xcd, 0x9c, 0x14f, 0x155)),
        0x4e0250 => Some((0x81, 0xc8, 0x7b, 0x14a, 0x150)),
        0x4e0060 => Some((0x78, 0xc1, 0x7e, 0x143, 0x149)),
        0x4dfd30 => Some((0x1d9, 0x200, 0x1d3, 0x27c, 0x282)),
        _ => None,
    };
    if let Some((a, texture, x, b, y)) = machinery {
        tracks.push(track(s(a)?, literal(texture)?, Field, scroll(0., n(x)?)?));
        tracks.push(track(s(b)?, Fixed(0), Field, scroll(0., -n(y)?)?));
    }
    if address == 0x4dfd30 {
        tracks.push(track(main(), s(0x74)?, Field, scroll(0., n(0x7a)?)?));
        tracks.push(track(main(), s(0x128)?, Field, scroll(n(0x12f)?, 0.)?));
    }
    timelines::append(&callback, &mut tracks)?;
    // Flying Dragon also drives a separate actor after the main scenery
    // update, including while the field animation switch is off.
    if address == 0x4dcb90 {
        tracks.push(track(
            s(0x179)?,
            Fixed(0),
            UnconditionalActor,
            atlas(0x1a4, 0x1d1, 0x215)?,
        ));
    }
    Ok(tracks)
}
