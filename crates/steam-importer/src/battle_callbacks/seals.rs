//! Shared melee and Pinion handlers dispatch by action member, independent of
//! the catalogue row or the character executing the attack.
use super::{Attack, Callback, pe, projectile_hit, schedule};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    battle_conditions::{Duration, RecoveryKind},
    battle_martial::{CycloneCapture, Launch, Seal, SealChance, SealProjectile},
    battle_profile::Size,
};

pub(super) fn attach(
    image: &pe::Image,
    member: u16,
    bytes: &[u8],
    projectiles: &[u8],
    attack: &mut Attack,
) -> Result<()> {
    let script = Callback::read(image, member)?;
    let code = script.code;
    let rules = bytes
        .get(pe::word(bytes, 0)? as usize..pe::word(bytes, 4)? as usize)
        .context("missing seal hit rules")?;
    let mut release = |age| {
        attack.launches.push(Launch {
            at: age,
            secondary: !attack.launches.is_empty(),
            heading: 0.,
            offset: [0.; 3],
        });
    };
    // Only the member selected by CMP [actor + 1422], id emits a Pinion.
    // The following comparison applies the shared melee effect to all three.
    let pinion = member <= 71 && member == u16::from(code[0x16]);
    if member != 80 {
        release(script.age(code.len())?);
    }
    let mut projectile = |shot: &schedule::Launch| -> Result<_> {
        let row = projectiles
            .get(shot.offset..shot.offset + 400)
            .context("missing seal projectile")?;
        attack
            .callback_hits
            .insert(shot.hit, projectile_hit(rules, shot.hit, row)?);
        release(shot.age);
        Ok(SealProjectile {
            hit: shot.hit,
            member: u16::try_from(shot.offset / 400)?,
        })
    };
    attack.seal = Some(match member {
        63..=71 => {
            let projectile = pinion
                .then(|| projectile(&script.launches()?[0]))
                .transpose()?;
            stat(image, &script, projectile)?
        }
        72 | 73 => drain(&script)?,
        77 => Seal::RecoveryDown {
            effects: [
                script.initializer[0x42].into(),
                script.initializer[0x89].into(),
            ],
            duration: Duration {
                ticks: pe::half(code, 0x30)?,
                prolonged: pe::half(code, 0x53)?,
            },
        },
        80 => {
            let shots = script.launches()?;
            let [opening, finisher] = shots.as_slice() else {
                anyhow::bail!("missing Cyclone Seal launches")
            };
            let sizes = [Size::Small, Size::Medium, Size::Large, Size::Huge];
            Seal::Cyclone {
                marker: script.initializer[0x72].into(),
                capture: CycloneCapture {
                    radius: image.double_as_float(pe::word(code, 0x63)?)?,
                    resisted_from: *sizes
                        .get(usize::from(code[0x32]))
                        .context("unknown Cyclone size")?,
                },
                projectiles: [projectile(opening)?, projectile(finisher)?],
                effects: [code[0x102].into(), code[0x17a].into()],
            }
        }
        _ => unreachable!(),
    });
    Ok(())
}

fn stat(image: &pe::Image, script: &Callback<'_>, pinion: Option<SealProjectile>) -> Result<Seal> {
    let code = script.code;
    // The last CALL is shared with the projectile contact handler. Its
    // arguments to the status helper select the stat, magnitude and clocks.
    let apply = (script.address + 0x134).wrapping_add(pe::word(code, 0x130)?);
    let helper = image.slice(apply, 0xa0)?;
    let call = schedule::calls(helper, apply, 0x43d350)
        .next()
        .context("missing seal status helper")?;
    let effect = match helper[0x40] {
        0x68 => pe::half(helper, 0x41)?,
        0x6a => helper[0x41].into(),
        _ => anyhow::bail!("unknown seal effect selector"),
    };
    // The Absolute branch sets success directly. Both other branches
    // compare random % 100 + luck / divisor to a threshold.
    let chance = if script.member == u16::from(code[0x105]) {
        None
    } else {
        let threshold = if pinion.is_some() {
            code[0x116]
        } else {
            code[0xfd]
        };
        let multiplier = u64::from(pe::word(code, 0xce)?);
        let shift = code[0xd6];
        ensure!(multiplier > 0 && shift < 32, "invalid seal luck division");
        Some(SealChance {
            base_percent: u16::from(100 - threshold),
            // IMUL retains the high word before the final right shift.
            luck_divisor: (1u64 << (32 + shift)).div_ceil(multiplier).try_into()?,
        })
    };
    Ok(Seal::Stat {
        condition: resonance_importer::battle_party_native::hit_condition(pe::word(
            helper,
            call - 6,
        )?)?,
        percent: i16::from(helper[call - 10] as i8),
        duration: Duration {
            ticks: pe::half(helper, call - 0x32)?,
            prolonged: pe::half(helper, call - 0x14)?,
        },
        effect,
        chance,
        pinion,
    })
}

fn drain(script: &Callback<'_>) -> Result<Seal> {
    let code = script.code;
    let vital = script
        .calls(0x44e040)
        .next()
        .context("missing drain display")?;
    let skill = script
        .calls(0x442d90)
        .next()
        .context("missing drain EX check")?;
    // LEA ecx, [eax + scale*eax], optionally doubled by ADD ecx, ecx,
    // multiplies the damage before integer division by 100.
    let mut percent = 1 + (1 << (code[0x3c] >> 6));
    if code[0x3d..0x3f] == [0x03, 0xc9] {
        percent *= 2;
    }
    Ok(Seal::Drain {
        vital: match code[vital - 3] {
            0 => RecoveryKind::Hp,
            1 => RecoveryKind::Tp,
            _ => anyhow::bail!("unknown seal vital"),
        },
        percent,
        ex_bonus: code[skill + 14].into(),
    })
}
