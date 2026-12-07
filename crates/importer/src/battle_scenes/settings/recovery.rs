//! Stored support actions set a lifetime and apply their benefit
//! either at scene setup or on a later update.
use super::Definition;
use crate::{
    battle_projectiles::{call, stat, stat_duration},
    prelude::*,
};
use resonance_content::battle_conditions::{Buff, Cure};
use resonance_content::battle_scene::{
    RecipientEffect, Recovery, RecoveryBenefit, RecoveryEffectPlacement, RecoveryOrigin,
    RecoveryRing, RecoveryTargets,
};

/// Lucky healing uses a one-byte percentage and ordinary healing uses four bytes.
fn hp(image: &PeImage, at: u32) -> Result<RecoveryBenefit> {
    let (percent, lucky) = match call(image, at)? {
        0x43ff60 => (image.byte(at - 1)?, true),
        0x440030 => (image.word(at - 4)?.try_into()?, false),
        other => bail!("unknown Steam HP helper {other:#x}"),
    };
    Ok(RecoveryBenefit::Hp { percent, lucky })
}

fn cure(image: &PeImage, at: u32, barrier: Option<u32>) -> Result<Vec<RecoveryBenefit>> {
    requirements!("missing Steam cure application" => call(image, at)? == 0x440110);
    let scope = image.cure_scope(at)?;
    let mut benefits = vec![scope.into()];
    if let Some(at) = barrier {
        let duration = |timer| -> Result<_> { Ok(Some(image.word(timer)?.try_into()?)) };
        let buff = match (scope, image.byte(at - 5)?) {
            (Cure::Physical, 2) => Buff::PhysicalBarrier {
                duration: duration(0x43db88)?,
            },
            (Cure::AntiMagic, 4) => Buff::MagicalBarrier {
                duration: duration(0x43dbea)?,
            },
            _ => bail!("unknown Steam cure barrier"),
        };
        benefits.push(buff.into());
    }
    Ok(benefits)
}

pub(super) fn bind(image: &PeImage, init: u32, rules: &mut Definition) -> Result<()> {
    use RecoveryEffectPlacement::{
        RecipientCenter, RecipientFacingCenter, RecipientFacingCenterUnscaled,
    };
    use RecoveryTargets::{Area, LivingAllies, LivingOpponents, SceneTarget, Target};
    // Offsets are relative to the initializer selected by the scene directory.
    // Shared callback shapes use the same operands across multiple spells.
    let byte = |offset| image.byte(init + offset);
    let member = |offset| image.small(init + offset);
    let at = |offset| image.pulse(init + offset);
    let scene = |offset| member(offset).map(|member| Some(RecipientEffect::Scene { member }));
    let techniques =
        |offset| member(offset).map(|member| Some(RecipientEffect::Techniques { member }));
    let mut pulse = Recovery {
        ticks: vec![0],
        duration: 1,
        benefits: Vec::new(),
        defeat_caster: false,
        targets: LivingAllies,
        origin: RecoveryOrigin::Center,
        recipient: None,
        placement: RecipientCenter,
        startup_member: None,
        ring: None,
        aid_response: false,
        flash: None,
    };
    let single = |pulse: &mut Recovery| {
        pulse.origin = RecoveryOrigin::RecipientCenter;
        pulse.targets = Target;
        pulse.placement = RecipientFacingCenter;
    };
    let mut aid = None;
    let area = |operand| -> Result<_> {
        Ok(Area {
            radius: image.load_double(init + operand)?,
            inclusive: true,
        })
    };
    let healing = |call, effect, flash| -> Result<_> {
        Ok((vec![hp(image, init + call)?], scene(effect)?, Some(flash)))
    };
    let (benefits, recipient, flash) = match init {
        // Nurse creates the first layer, then one consecutive model per ally.
        // The initial heading and angular step around the ring are in degrees.
        0x413c30 => {
            pulse.ticks[0] = at(0x18b)?;
            pulse.startup_member = Some(member(0x7c)?);
            pulse.ring = Some(RecoveryRing {
                first_member: member(0xe9)?,
                first_heading: image.load_double(init + 0xa4)?,
                heading_step: image.load_double(init + 0x124)?,
            });
            aid = Some(0x2b8);
            healing(0x250, 0x22f, 0x28c)?
        }
        // Heal / Cure.
        0x413f80 | 0x416b40 => {
            single(&mut pulse);
            aid = Some(0x142);
            healing(0xd4, 0xb6, 0x118)?
        }
        // Healing Stream / Wind / Circle. The repeating test is
        // (age - first) % interval == 0, with an exclusive upper bound.
        0x4166e0 | 0x416910 | 0x416cf0 => {
            native! { pe image;
                first: small @ init + 0xf8;
                end: narrow @ init + 0x100;
                interval: offset @ init + 0x113 => interval > 0, "empty Steam healing interval";
            }
            pulse.ticks = (first..end).step_by(interval).map(|age| age + 1).collect();
            pulse.origin = RecoveryOrigin::Ground;
            pulse.targets = area(0x18b)?;
            pulse.startup_member = Some(member(0x93)?);
            let at = if byte(0x196)? == 0x6a { 0x198 } else { 0x19b };
            (vec![hp(image, init + at)?], None, Some(0x1e4))
        }
        // Purify retests affected allies on every update through the upper bound.
        0x414260 => {
            let first = member(0x114)?;
            let last = image.narrow(init + 0x11c)?;
            pulse.ticks[0] = first + 1;
            pulse.duration = last
                .checked_sub(first)
                .context("inverted Steam cure window")?
                + 1;
            pulse.origin = RecoveryOrigin::RecipientCenter;
            pulse.targets = area(0x1a0)?;
            pulse.startup_member = Some(member(0x91)?);
            pulse.placement = RecipientFacingCenterUnscaled;
            (
                cure(image, init + 0x1fa, None)?,
                techniques(0x1d6)?,
                Some(0x209),
            )
        }
        // Restore / Anti-Magic follow the cure with timed immunity.
        0x4144b0 | 0x414970 => {
            single(&mut pulse);
            let (at, barrier, recipient, color) = if init == 0x4144b0 {
                (0x151, 0x167, 0x12c, 0x170)
            } else {
                pulse.placement = RecipientFacingCenterUnscaled;
                (0xce, 0xe4, 0xab, 0xf0)
            };
            let benefits = cure(image, init + at, Some(init + barrier))?;
            (benefits, scene(recipient)?, Some(color))
        }
        // Nullify, Acuteness and Field Barrier share the group cast.
        0x4147a0 | 0x414d30 | 0x4154f0 => {
            pulse.placement = RecipientFacingCenter;
            pulse.origin = RecoveryOrigin::CasterRoot;
            pulse.startup_member = Some(member(0x81)?);
            pulse.ticks[0] = at(0xcb)?;
            if init == 0x4147a0 {
                (
                    cure(image, init + 0x181, None)?,
                    techniques(0x15d)?,
                    Some(0x18a),
                )
            } else {
                (
                    vec![stat(image, init + 0x198)?],
                    techniques(0x167)?,
                    Some(0x262),
                )
            }
        }
        // Their single-target stat boosts.
        0x415060 | 0x415820 => {
            single(&mut pulse);
            (vec![stat(image, init + 0xd5)?], scene(0xa5)?, Some(0x1b2))
        }
        // Resurrection binds a fallen ally at scene initialization.
        0x416f20 => {
            pulse.placement = RecipientFacingCenter;
            pulse.origin = RecoveryOrigin::Ground;
            pulse.targets = SceneTarget;
            pulse.startup_member = Some(member(0x124)?);
            pulse.ticks[0] = at(0x17b)?;
            let percent = byte(0x1fb)?;
            let member = member(0x1da)?;
            let target = Some(RecipientEffect::Common { member });
            (
                vec![RecoveryBenefit::Resurrect { percent }],
                target,
                Some(0x207),
            )
        }
        // Revitalize.
        0x417160 => {
            pulse.startup_member = Some(member(0x7d)?);
            pulse.ticks[0] = at(0xcb)?;
            aid = Some(0x1f8);
            healing(0x190, 0x16f, 0x1cc)?
        }
        // Revive branches to the same revival helper when the target has fallen.
        0x417470 => {
            single(&mut pulse);
            pulse.targets = SceneTarget;
            requirements!("unknown Steam revival callback" =>
                call(image, init + 0xce)? == 0x432440, image.word(init + 0x11a)? == 1 << 25
            );
            let fallen_hp = byte(0xcd)?;
            (
                vec![RecoveryBenefit::Revive { fallen_hp }],
                scene(0x9d)?,
                Some(0x14b),
            )
        }
        // Acid Rain performs an ailment roll before applying the status and tint.
        0x417a30 => {
            pulse.targets = LivingOpponents;
            pulse.startup_member = Some(member(0x7d)?);
            pulse.ticks[0] = at(0xcb)?;
            requirements!("unknown Steam defense reduction" =>
                call(image, init + 0x153)? == 0x43d350, image.word(init + 0x14d)? == 1 << 18
            );
            (
                vec![RecoveryBenefit::DefenseDown {
                    chance: byte(0x131)?,
                    amount: i16::from(byte(0x14a)?),
                    // This path passes the successful roll's zero result as the override.
                    duration: stat_duration(image, byte(0x146)?, 0, 0x43d892)?,
                    tint: *image.bytes::<3>(init + 0x15c)?,
                }],
                None,
                None,
            )
        }
        // Time Stop starts the clock at initialization. The late callback
        // freezes opponents using the same timer as Hourglass.
        0x417be0 => {
            let descriptor = image.word(0x8e9b08 + 266 * 4)?;
            requirements!("unknown Steam time stop callback" =>
                image.word(descriptor + 8)? == 0x417d40, image.word(0x417cc0)? == 0x417ce0,
                image.byte(0x417d0f)? == 0xba,
                image.matches(0x417d14, &[0x66, 0x39, 0x56, 0x36, 0x75])?,
                image.matches(0x417d23, &[0xf6, 0xd1, 0x80, 0xe1, 1])?,
                call(image, 0x417d2c)? == 0x462610,
                image.byte(0x462621)? == 0xb8,
                image.matches(0x462626, &[0x66, 0x89, 0x81, 0xf8, 0x90, 0, 0])?
            );
            pulse.targets = LivingOpponents;
            pulse.startup_member = Some(member(0x94)?);
            pulse.ticks[0] = (image.word(0x417d10)? + 1).try_into()?;
            let duration = image.word(0x462622)?.try_into()?;
            (vec![RecoveryBenefit::Stop { duration }], None, None)
        }
        // Fairy Circle heals first, clears ailments, then invokes the ordinary
        // stat helper three times.
        0x419a80 => {
            pulse.ticks[0] = (image.word(init + 0x500)? + 1).try_into()?;
            let benefits = vec![
                RecoveryBenefit::Hp {
                    percent: byte(0x5c9)?,
                    lucky: true,
                },
                Cure::Ailments.into(),
                stat(image, init + 0x6b2)?,
                stat(image, init + 0x6c8)?,
                stat(image, init + 0x6de)?,
            ];
            (benefits, scene(0x5a9)?, Some(0x668))
        }
        _ => return super::angel_support::bind(image, init, rules, pulse),
    };
    pulse.benefits = benefits;
    pulse.recipient = recipient;
    pulse.aid_response = aid.map(|at| call(image, init + at)).transpose()? == Some(0x442010);
    pulse.flash = flash
        .map(|offset| image.bytes(init + offset).copied())
        .transpose()?;
    rules.recovery.push(pulse);
    Ok(())
}
