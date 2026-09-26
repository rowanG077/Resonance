//! Steam's stored support actions pass lifetime in EAX, then either apply a
//! benefit during initialization or install an update callback on the scene.
use super::{Definition, Result, pe};
use crate::battle_projectiles::{call, stat, stat_duration};
use anyhow::{Context, bail, ensure};
use resonance_content::battle_scene::{
    RecipientEffect, Recovery, RecoveryBenefit, RecoveryEffectPlacement, RecoveryOrigin,
    RecoveryRing, RecoveryTargets,
};

fn word(image: &pe::Image, at: u32) -> Result<u32> {
    pe::word(image.slice(at, 4)?, 0)
}

/// The Lucky helper takes a pushed percentage. The plain helper takes ESI.
fn hp(image: &pe::Image, at: u32) -> Result<RecoveryBenefit> {
    let (percent, lucky) = match call(image, at)? {
        0x43ff60 => (image.byte(at - 1)?, true),
        0x440030 => (word(image, at - 4)?.try_into()?, false),
        other => bail!("unknown Steam HP helper {other:#x}"),
    };
    Ok(RecoveryBenefit::Hp { percent, lucky })
}

fn cure(image: &pe::Image, at: u32, barrier: Option<u32>) -> Result<RecoveryBenefit> {
    ensure!(
        call(image, at)? == 0x440110,
        "missing Steam cure application"
    );
    let magical = image.byte(at - 3)? != 0;
    let barrier_ticks = if let Some(at) = barrier {
        let timer = match (magical, image.byte(at - 5)?) {
            (false, 2) => 0x43db88,
            (true, 4) => 0x43dbea,
            _ => bail!("unknown Steam cure barrier"),
        };
        Some(word(image, timer)?.try_into()?)
    } else {
        None
    };
    Ok(RecoveryBenefit::Cure {
        magical,
        barrier_ticks,
    })
}

pub(super) fn bind(image: &pe::Image, init: u32, rules: &mut Definition) -> Result<()> {
    use RecoveryEffectPlacement::{
        RecipientCenter, RecipientFacingCenter, RecipientFacingCenterUnscaled,
    };
    use RecoveryTargets::{Area, LivingAllies, LivingOpponents, SceneTarget, Target};
    // Offsets are relative to the initializer selected by the scene directory.
    // Shared callback shapes use the same operands across multiple spells.
    let byte = |offset| image.byte(init + offset);
    let member = |offset| -> Result<u16> { Ok(u16::from(byte(offset)?)) };
    let mut ticks = vec![0];
    let mut duration = 1;
    let mut targets = Target;
    let mut origin = RecoveryOrigin::RecipientCenter;
    let mut placement = RecipientFacingCenter;
    let mut startup = None;
    let mut ring = None;
    let mut aid = None;
    let scene = |offset| -> Result<_> {
        Ok(Some(RecipientEffect::Scene {
            member: member(offset)?,
        }))
    };
    let techniques = |offset| -> Result<_> {
        Ok(Some(RecipientEffect::Techniques {
            member: member(offset)?,
        }))
    };
    let area = |operand| -> Result<_> {
        Ok(Area {
            radius: image.double_as_float(word(image, init + operand)?)?,
            inclusive: true,
        })
    };
    let (benefit, recipient, flash) = match init {
        // Nurse creates the first layer, then one consecutive model per ally.
        // The two fadd instructions reference the ring's degree offsets.
        0x413c30 => {
            origin = RecoveryOrigin::Center;
            targets = LivingAllies;
            ticks[0] = member(0x18b)? + 1;
            startup = Some(member(0x7c)?);
            ring = Some(RecoveryRing {
                first_member: member(0xe9)?,
                first_heading: image.double_as_float(word(image, init + 0xa4)?)?,
                heading_step: image.double_as_float(word(image, init + 0x124)?)?,
            });
            placement = RecipientCenter;
            aid = Some(0x2b8);
            (hp(image, init + 0x250)?, scene(0x22f)?, Some(0x28c))
        }
        // Heal / Cure.
        0x413f80 | 0x416b40 => {
            aid = Some(0x142);
            (hp(image, init + 0xd4)?, scene(0xb6)?, Some(0x118))
        }
        // Healing Stream / Wind / Circle. The repeating test is
        // (age - first) % interval == 0, with an exclusive upper bound.
        0x4166e0 | 0x416910 | 0x416cf0 => {
            let first = member(0xf8)?;
            let end = u16::try_from(word(image, init + 0x100)?)?;
            let interval = word(image, init + 0x113)? as usize;
            ensure!(interval > 0, "empty Steam healing interval");
            ticks = (first..end).step_by(interval).map(|age| age + 1).collect();
            origin = RecoveryOrigin::Ground;
            targets = area(0x18b)?;
            startup = Some(member(0x93)?);
            placement = RecipientCenter;
            let at = if byte(0x196)? == 0x6a { 0x198 } else { 0x19b };
            (hp(image, init + at)?, None, Some(0x1e4))
        }
        // Purify retests affected allies on every update through the upper bound.
        0x414260 => {
            let first = member(0x114)?;
            let last = u16::try_from(word(image, init + 0x11c)?)?;
            ticks[0] = first + 1;
            duration = last
                .checked_sub(first)
                .context("inverted Steam cure window")?
                + 1;
            targets = area(0x1a0)?;
            startup = Some(member(0x91)?);
            placement = RecipientFacingCenterUnscaled;
            (
                cure(image, init + 0x1fa, None)?,
                techniques(0x1d6)?,
                Some(0x209),
            )
        }
        // Restore / Anti-Magic combine a cure and timed immunity.
        0x4144b0 => (
            cure(image, init + 0x151, Some(init + 0x167))?,
            scene(0x12c)?,
            Some(0x170),
        ),
        0x414970 => {
            placement = RecipientFacingCenterUnscaled;
            (
                cure(image, init + 0xce, Some(init + 0xe4))?,
                scene(0xab)?,
                Some(0xf0),
            )
        }
        // Nullify.
        0x4147a0 => {
            origin = RecoveryOrigin::CasterRoot;
            targets = LivingAllies;
            startup = Some(member(0x81)?);
            ticks[0] = member(0xcb)? + 1;
            (
                cure(image, init + 0x181, None)?,
                techniques(0x15d)?,
                Some(0x18a),
            )
        }
        // Acuteness / Field Barrier and their single-target counterparts.
        0x414d30 | 0x4154f0 | 0x415060 | 0x415820 => {
            let (at, recipient, color) = if matches!(init, 0x414d30 | 0x4154f0) {
                origin = RecoveryOrigin::CasterRoot;
                targets = LivingAllies;
                startup = Some(member(0x81)?);
                ticks[0] = member(0xcb)? + 1;
                (0x198, techniques(0x167)?, 0x262)
            } else {
                (0xd5, scene(0xa5)?, 0x1b2)
            };
            let (condition, percent, duration) = stat(image, init + at)?;
            (
                RecoveryBenefit::Stat {
                    condition,
                    percent,
                    duration,
                },
                recipient,
                Some(color),
            )
        }
        // Resurrection binds a fallen ally at scene initialization.
        0x416f20 => {
            origin = RecoveryOrigin::Ground;
            targets = SceneTarget;
            startup = Some(member(0x124)?);
            ticks[0] = member(0x17b)? + 1;
            (
                RecoveryBenefit::Resurrect {
                    percent: byte(0x1fb)?,
                },
                Some(RecipientEffect::Common {
                    member: member(0x1da)?,
                }),
                Some(0x207),
            )
        }
        // Revitalize.
        0x417160 => {
            origin = RecoveryOrigin::Center;
            targets = LivingAllies;
            startup = Some(member(0x7d)?);
            ticks[0] = member(0xcb)? + 1;
            placement = RecipientCenter;
            aid = Some(0x1f8);
            (hp(image, init + 0x190)?, scene(0x16f)?, Some(0x1cc))
        }
        // Revive branches to the same revival helper when the target has fallen.
        0x417470 => {
            targets = SceneTarget;
            ensure!(
                call(image, init + 0xce)? == 0x432440 && word(image, init + 0x11a)? == 1 << 25,
                "unknown Steam revival callback"
            );
            (
                RecoveryBenefit::Revive {
                    fallen_hp: byte(0xcd)?,
                },
                scene(0x9d)?,
                Some(0x14b),
            )
        }
        // Acid Rain performs an ailment roll before applying the status and tint.
        0x417a30 => {
            origin = RecoveryOrigin::Center;
            targets = LivingOpponents;
            startup = Some(member(0x7d)?);
            ticks[0] = member(0xcb)? + 1;
            placement = RecipientCenter;
            ensure!(
                call(image, init + 0x153)? == 0x43d350 && word(image, init + 0x14d)? == 1 << 18,
                "unknown Steam defense reduction"
            );
            (
                RecoveryBenefit::DefenseDown {
                    chance: byte(0x131)?,
                    amount: i16::from(byte(0x14a)?),
                    // This path passes the successful roll's zero result as the override.
                    duration: stat_duration(image, byte(0x146)?, 0, 0x43d892)?,
                    tint: image.slice(init + 0x15c, 3)?.try_into()?,
                },
                None,
                None,
            )
        }
        // Fairy Circle heals first, clears ailments, then invokes the ordinary
        // stat helper three times.
        0x419a80 => {
            origin = RecoveryOrigin::Center;
            targets = LivingAllies;
            ticks[0] = (word(image, init + 0x500)? + 1).try_into()?;
            placement = RecipientCenter;
            let boost = |offset| -> Result<_> {
                let (condition, percent, duration) = stat(image, init + offset)?;
                Ok((
                    condition,
                    percent,
                    duration.context("untimed Fairy Circle stat")?,
                ))
            };
            let benefit = RecoveryBenefit::FairyCircle {
                percent: byte(0x5c9)?,
                stats: [boost(0x6b2)?, boost(0x6c8)?, boost(0x6de)?],
            };
            (benefit, scene(0x5a9)?, Some(0x668))
        }
        _ => return Ok(()),
    };
    rules.recovery = Some(Recovery {
        ticks,
        duration,
        benefit,
        targets,
        origin,
        recipient,
        placement,
        startup_member: startup,
        ring,
        aid_response: aid.map(|at| call(image, init + at)).transpose()? == Some(0x442010),
        flash: flash
            .map(|offset| -> Result<_> { Ok(image.slice(init + offset, 3)?.try_into()?) })
            .transpose()?,
    });
    Ok(())
}
