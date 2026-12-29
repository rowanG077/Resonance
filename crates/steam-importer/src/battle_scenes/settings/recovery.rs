//! Stored support actions set a lifetime and apply their benefit
//! either at scene setup or on a later update.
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

/// Lucky healing uses a one-byte percentage and ordinary healing uses four bytes.
fn hp(image: &pe::Image, at: u32) -> Result<RecoveryBenefit> {
    let (percent, lucky) = match call(image, at)? {
        0x43ff60 => (image.byte(at - 1)?, true),
        0x440030 => (word(image, at - 4)?.try_into()?, false),
        other => bail!("unknown Steam HP helper {other:#x}"),
    };
    Ok(RecoveryBenefit::Hp { percent, lucky })
}

fn cure(image: &pe::Image, at: u32, barrier: Option<u32>) -> Result<Vec<RecoveryBenefit>> {
    ensure!(
        call(image, at)? == 0x440110,
        "missing Steam cure application"
    );
    let magical = image.byte(at - 3)? != 0;
    let mut benefits = vec![RecoveryBenefit::Cure { magical }];
    if let Some(at) = barrier {
        let timer = match (magical, image.byte(at - 5)?) {
            (false, 2) => 0x43db88,
            (true, 4) => 0x43dbea,
            _ => bail!("unknown Steam cure barrier"),
        };
        benefits.push(RecoveryBenefit::Barrier {
            magical,
            duration: word(image, timer)?.try_into()?,
        });
    }
    Ok(benefits)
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
    let (benefits, recipient, flash) = match init {
        // Nurse creates the first layer, then one consecutive model per ally.
        // The initial heading and angular step around the ring are in degrees.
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
            (vec![hp(image, init + 0x250)?], scene(0x22f)?, Some(0x28c))
        }
        // Heal / Cure.
        0x413f80 | 0x416b40 => {
            aid = Some(0x142);
            (vec![hp(image, init + 0xd4)?], scene(0xb6)?, Some(0x118))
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
            (vec![hp(image, init + at)?], None, Some(0x1e4))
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
        // Restore / Anti-Magic follow the cure with timed immunity.
        0x4144b0 | 0x414970 => {
            let (at, barrier, recipient, color) = if init == 0x4144b0 {
                (0x151, 0x167, 0x12c, 0x170)
            } else {
                placement = RecipientFacingCenterUnscaled;
                (0xce, 0xe4, 0xab, 0xf0)
            };
            let benefits = cure(image, init + at, Some(init + barrier))?;
            (benefits, scene(recipient)?, Some(color))
        }
        // Nullify, Acuteness and Field Barrier share the group cast.
        0x4147a0 | 0x414d30 | 0x4154f0 => {
            origin = RecoveryOrigin::CasterRoot;
            targets = LivingAllies;
            startup = Some(member(0x81)?);
            ticks[0] = member(0xcb)? + 1;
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
        0x415060 | 0x415820 => (vec![stat(image, init + 0xd5)?], scene(0xa5)?, Some(0x1b2)),
        // Resurrection binds a fallen ally at scene initialization.
        0x416f20 => {
            origin = RecoveryOrigin::Ground;
            targets = SceneTarget;
            startup = Some(member(0x124)?);
            ticks[0] = member(0x17b)? + 1;
            (
                vec![RecoveryBenefit::Resurrect {
                    percent: byte(0x1fb)?,
                }],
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
            (vec![hp(image, init + 0x190)?], scene(0x16f)?, Some(0x1cc))
        }
        // Revive branches to the same revival helper when the target has fallen.
        0x417470 => {
            targets = SceneTarget;
            ensure!(
                call(image, init + 0xce)? == 0x432440 && word(image, init + 0x11a)? == 1 << 25,
                "unknown Steam revival callback"
            );
            (
                vec![RecoveryBenefit::Revive {
                    fallen_hp: byte(0xcd)?,
                }],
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
                vec![RecoveryBenefit::DefenseDown {
                    chance: byte(0x131)?,
                    amount: i16::from(byte(0x14a)?),
                    // This path passes the successful roll's zero result as the override.
                    duration: stat_duration(image, byte(0x146)?, 0, 0x43d892)?,
                    tint: image.slice(init + 0x15c, 3)?.try_into()?,
                }],
                None,
                None,
            )
        }
        // Time Stop starts the clock at initialization. The late callback
        // freezes opponents using the same timer as Hourglass.
        0x417be0 => {
            let descriptor = word(image, 0x8e9b08 + 266 * 4)?;
            ensure!(
                word(image, descriptor + 8)? == 0x417d40
                    && word(image, 0x417cc0)? == 0x417ce0
                    && image.byte(0x417d0f)? == 0xba
                    && image.slice(0x417d14, 5)? == [0x66, 0x39, 0x56, 0x36, 0x75]
                    && image.slice(0x417d23, 5)? == [0xf6, 0xd1, 0x80, 0xe1, 1]
                    && call(image, 0x417d2c)? == 0x462610
                    && image.byte(0x462621)? == 0xb8
                    && image.slice(0x462626, 7)? == [0x66, 0x89, 0x81, 0xf8, 0x90, 0, 0],
                "unknown Steam time stop callback"
            );
            origin = RecoveryOrigin::Center;
            targets = LivingOpponents;
            startup = Some(member(0x94)?);
            placement = RecipientCenter;
            ticks[0] = (word(image, 0x417d10)? + 1).try_into()?;
            let duration = word(image, 0x462622)?.try_into()?;
            (vec![RecoveryBenefit::Stop { duration }], None, None)
        }
        // Fairy Circle heals first, clears ailments, then invokes the ordinary
        // stat helper three times.
        0x419a80 => {
            origin = RecoveryOrigin::Center;
            targets = LivingAllies;
            ticks[0] = (word(image, init + 0x500)? + 1).try_into()?;
            placement = RecipientCenter;
            let benefits = vec![
                RecoveryBenefit::Hp {
                    percent: byte(0x5c9)?,
                    lucky: true,
                },
                RecoveryBenefit::Cleanse,
                stat(image, init + 0x6b2)?,
                stat(image, init + 0x6c8)?,
                stat(image, init + 0x6de)?,
            ];
            (benefits, scene(0x5a9)?, Some(0x668))
        }
        _ => return Ok(()),
    };
    rules.recovery.push(Recovery {
        ticks,
        duration,
        benefits,
        defeat_caster: false,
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
