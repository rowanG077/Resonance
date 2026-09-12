//! Steam projectiles and contacts used by resident spells and stored scenes.
use crate::{
    audio_effects, output,
    package::Package,
    pe::{self, half, word},
    source::Source,
};
use anyhow::{Context, Result, bail, ensure};
use resonance_content::{
    battle_action::ActionHit,
    battle_conditions::{Condition, Duration},
    battle_projectile::{
        self, DamageKind, ResidentRelease, ResidentSpell, SupportBenefit, SupportSpell, Table,
    },
};
use resonance_importer::battle_projectiles::scene_record;
use std::{collections::BTreeMap, path::Path};
use symphonia_constants::{
    FIRST_SPELL_ACTION, ResidentProjectile, ResidentSpellId, SupportSpellId,
};

pub(crate) fn cook(source: &Source, library: &Path) -> Result<()> {
    let image = source.executable.as_ref();
    let usual = source.require("btlusual.pac")?;
    output::json(
        &library.join(battle_projectile::PATH),
        &read(image, &usual)?,
    )
}

pub(crate) fn read(image: &pe::Image, usual: &[u8]) -> Result<Table> {
    let package = Package::parse(usual)?;
    let source = package.member(7)?.context("missing resident projectiles")?;
    let length = source.len() / 400 * 400;
    ensure!(
        length > 0
            && source.len() == length.next_multiple_of(64)
            && source[length..].iter().all(|&b| b == 0),
        "invalid resident projectile padding"
    );
    let reset_scale = image.double_as_float(0x882b38)?;
    ensure!(reset_scale.is_finite(), "non-finite projectile reset scale");
    let rows = source[..length].as_chunks::<400>().0;
    let records = rows
        .iter()
        .enumerate()
        .map(|(index, row)| {
            scene_record(row, reset_scale).with_context(|| format!("resident projectile {index}"))
        })
        .collect::<Result<_>>()?;
    let parameters = Package::parse(
        package
            .member(9)?
            .context("missing resident spell parameters")?,
    )?;
    let spell = |id: u16| parameters.member(usize::from(id - FIRST_SPELL_ACTION));
    let mut resident_spells = BTreeMap::new();
    for action in ResidentSpellId::ALL {
        let id = action.raw();
        let source = spell(id)?.context("missing resident attack parameters")?;
        let rules = source
            .get(pe::word(source, 0)? as usize..pe::word(source, 4)? as usize)
            .context("missing resident hit rules")?;
        resident_spells.insert(
            id,
            resident_spell(image, rows, action, slot_duration(source)?, rules)?,
        );
    }
    let support_spells = SupportSpellId::ALL
        .into_iter()
        .map(|action| {
            let id = action.raw();
            // Purgatory Seal has no row and occupies only the release visit.
            let duration = spell(id)?.map(slot_duration).transpose()?.unwrap_or(1);
            Ok((id, support_spell(image, action, duration)?))
        })
        .collect::<Result<_>>()?;
    Ok(Table {
        version: battle_projectile::VERSION,
        records,
        resident_spells,
        support_spells,
    })
}

/// Release occupies age zero. The first update compares callback age zero
/// against the row's limit, so the slot clears one visit past that limit.
fn slot_duration(row: &[u8]) -> Result<u16> {
    half(row, 16)?
        .checked_add(1)
        .context("resident spell duration overflow")
}

/// Decode the simple contact rule used by resident and stored spell scenes.
/// The native effect-bank selector has no meaning when no effect is selected.
pub(crate) fn scene_hit(row: &[u8], recoil: u8, skill: bool) -> Result<ActionHit> {
    ensure!(row.len() >= 28, "truncated resident spell hit");
    let flags = half(row, 0)?;
    let condition = word(row, 8)?;
    ensure!(
        flags & !0x622f == 0 && row[13] == 1 && matches!(condition, 0 | 0x200),
        "unsupported resident spell hit"
    );
    ensure!(
        row[23] == 0
            && row[25..28] == [0; 3]
            && row[18..20] == [0; 2]
            && (matches!(row[24], 0 | 6) || (skill && row[24] == 8)),
        "unsupported resident spell effect"
    );
    let mut hit =
        resonance_importer::battle_party_native::decode_hit(row, DamageKind::Magic, recoil)?;
    hit.arte = true;
    hit.sound = hit.sound.map(audio_effects::id).transpose()?;
    Ok(hit)
}

fn resident_spell(
    image: &pe::Image,
    rows: &[[u8; 400]],
    action: ResidentSpellId,
    duration: u16,
    rules: &[u8],
) -> Result<ResidentSpell> {
    use ResidentSpellId::*;
    let operand = |address| image.byte(address).map(u16::from);
    let recoil = |member: ResidentProjectile| -> Result<u8> {
        Ok(rows
            .get(usize::from(member.raw()))
            .context("missing resident spell projectile")?[0x13])
    };
    // The first callback follows release. Its projectile first runs one visit later.
    let launch = |address| -> Result<u16> { Ok(operand(address)? + 2) };
    let volley = |first: u16, step: u16| [first, first + step, first + 2 * step];
    let (release, recoil) = match action {
        AquaEdge => (
            ResidentRelease::AquaEdge {
                blades: image.byte(0x4102d2)?,
                // The owner retires the blades before their last movement.
                lifetime: operand(0x4102e9)?
                    .checked_sub(1)
                    .context("empty Aqua Edge flight")?,
            },
            recoil(ResidentProjectile::AquaEdge)?,
        ),
        FireBall => {
            let forward = image.float(0x72f3b8)?;
            let small = image.float(0x882e7c)?;
            let wide = image.float(0x883068)?;
            // The callback tests (age - first) modulo a power of two.
            let interval = operand(0x4107ef)? + 1;
            (
                ResidentRelease::FireBall(battle_projectile::FireBall {
                    effect: operand(0x410743)?,
                    launches: volley(launch(0x4107d9)?, interval),
                    velocities: [
                        [small, wide, forward],
                        [image.float(0x883070)?, image.float(0x88306c)?, forward],
                        [wide, small, forward],
                    ],
                    height_offset: image.double_as_float(0x882b60)?,
                    center_height_scale: 2.,
                }),
                recoil(ResidentProjectile::FireBall)?,
            )
        }
        // Wind Blade, Stone Blast and Icicle pass the contact dimensions
        // and recoil directly to the shared spell-contact helper at 0x43dd00.
        WindBlade => (
            ResidentRelease::WindBlade {
                effect: operand(0x410e95)?,
                startup_at: operand(0x410e60)?,
                launches: volley(launch(0x410ebc)?, operand(0x410ecb)?),
                size: image.float(0x882e10)?,
            },
            image.byte(0x410edf)?,
        ),
        StoneBlast => {
            // The same register supplies the volley interval and the recoil argument.
            let interval = image.byte(0x4112cd)?;
            (
                ResidentRelease::StoneBlast {
                    effect: operand(0x411281)?,
                    launches: volley(launch(0x4112be)?, u16::from(interval)),
                    radius: image.float(0x8832a8)?,
                    height: image.float(0x882d94)?,
                },
                interval,
            )
        }
        Lightning => (
            ResidentRelease::Lightning {
                at: launch(0x41187b)?,
            },
            recoil(ResidentProjectile::Lightning)?,
        ),
        Icicle => (
            ResidentRelease::Icicle {
                effect: operand(0x411e31)?,
                launches: [launch(0x411e78)?, launch(0x411e82)?],
                radius: image.float(0x730444)?,
                height: image.float(0x882ea4)?,
            },
            image.byte(0x411e7c)?,
        ),
    };
    Ok(ResidentSpell {
        duration,
        release,
        hit: scene_hit(rules.get(..28).context("spell has no hit")?, recoil, false)?,
        followup_hit: (action == ResidentSpellId::Icicle)
            .then(|| {
                scene_hit(
                    rules.get(28..56).context("spell has no followup hit")?,
                    image.byte(0x411e86)?,
                    false,
                )
            })
            .transpose()?,
    })
}

pub(crate) fn call(image: &pe::Image, at: u32) -> Result<u32> {
    ensure!(
        image.byte(at)? == 0xe8,
        "expected Steam support call at {at:#x}"
    );
    Ok((at + 5).wrapping_add(pe::word(image.slice(at + 1, 4)?, 0)?))
}

/// The condition helper receives a persistence flag separately from the
/// counter override. A zero override selects the condition's default timer.
pub(crate) fn stat_duration(
    image: &pe::Image,
    persistent: u8,
    ticks: u8,
    default: u32,
) -> Result<Option<u16>> {
    match (persistent, ticks) {
        (1, _) => Ok(None),
        (0, 0) => Ok(Some(word(image.slice(default, 4)?, 0)?.try_into()?)),
        (0, ticks) => Ok(Some(u16::from(ticks))),
        _ => bail!("invalid Steam stat persistence flag"),
    }
}

pub(crate) fn stat(image: &pe::Image, at: u32) -> Result<(Condition, u8, Option<u16>)> {
    let value = |at| word(image.slice(at, 4)?, 0);
    ensure!(
        call(image, at)? == 0x43d350,
        "missing Steam stat application"
    );
    let (condition, default) = match value(at - 6)? {
        0x1000 => (Condition::AttackUp, 0x43d6a0),
        0x2000 => (Condition::DefenseUp, 0x43d744),
        0x8000 => (Condition::MagicAttackUp, 0x43d786),
        mask => bail!("unknown Steam stat boost {mask:#x}"),
    };
    let duration = stat_duration(image, image.byte(at - 16)?, image.byte(at - 12)?, default)?;
    Ok((condition, image.byte(at - 10)?, duration))
}

fn support_spell(image: &pe::Image, action: SupportSpellId, duration: u16) -> Result<SupportSpell> {
    use SupportSpellId::*;
    use resonance_content::battle_scene::RecoveryEffectPlacement::*;
    let value = |address| word(image.slice(address, 4)?, 0);
    let boost = |at| -> Result<_> {
        let (condition, percent, duration) = stat(image, at)?;
        Ok(SupportBenefit::Stat {
            condition,
            percent,
            duration,
        })
    };
    let healing = |base| -> Result<_> {
        // The callbacks subtract full distance steps from the base, then
        // multiply the remaining units by five percentage points.
        let step = image.double_as_float(0x882d68)? as u16;
        let cap = image.double_as_float(0x882eb0)? as u16;
        let penalty_per_step = 5;
        let percent = |units: u32| -> Result<u8> {
            u8::try_from(units)?
                .checked_mul(penalty_per_step)
                .context("invalid healing percentage")
        };
        Ok(SupportBenefit::HpByDistance {
            percent: percent(value(base)?)?,
            distance_step: step,
            penalty_per_step,
            maximum_penalty: percent(u32::from(
                cap.checked_div(step).context("empty distance step")?,
            ))?,
        })
    };
    // Delayed recovery runs on the callback visit, one tick after release age zero.
    let pulse = |address| -> Result<u16> { Ok(u16::from(image.byte(address)?) + 1) };
    // Each callback selects a member, an optional flash and a possible
    // recipient response. Both types of spell use the same stat and aid calls.
    let mut at = 0;
    let mut aid = None;
    let mut placement = RecipientCenter;
    let (effect, color, benefit) = match action {
        FirstAid | ChiHealer => {
            let init = if action == FirstAid {
                0x413adb
            } else {
                0x41941b
            };
            at = pulse(init)?;
            aid = Some(init + 0xea);
            (
                init + 0x64,
                Some(init + 0xbf),
                SupportBenefit::Hp {
                    percent: image.byte(init + 0x82)?,
                },
            )
        }
        Inspect => {
            placement = CasterFacingCenter;
            (
                0x461def,
                Some(0x4179df),
                SupportBenefit::Inspect {
                    scan_effect: value(0x4179f5)?.try_into()?,
                },
            )
        }
        Recover | Dispel => {
            let cure = if action == Recover {
                placement = RecipientRoot;
                0x4141c7
            } else {
                placement = CasterFacingCenter;
                0x4146fe
            };
            aid = Some(cure + 0x2f);
            (
                cure - 0x24,
                Some(cure + 9),
                SupportBenefit::Cure {
                    magical: image.byte(cure - 3)? != 0,
                },
            )
        }
        Sharpness => (0x414b72, Some(0x414c82), boost(0x414ba3)?),
        Barrier => {
            placement = RecipientFacingCenter;
            (0x415332, Some(0x415442), boost(0x415363)?)
        }
        Charge => (
            0x416565,
            None,
            SupportBenefit::Charge {
                amount: u16::from(image.byte(0x416654)?),
                apex: image.float(0x883f78)?,
                speed: image.double_as_float(0x882b88)?,
            },
        ),
        PurgatorySeal => {
            placement = RecipientFacingCenter;
            (
                0x41e7e9,
                Some(0x41e80d),
                SupportBenefit::Resurrect {
                    percent: image.byte(0x41e8ef)?,
                },
            )
        }
        Healer | GrandHealer => {
            let age = if action == Healer { 0x41922b } else { 0x4195ab };
            at = pulse(age)?;
            aid = Some(age + 0x145);
            (age + 0x64, Some(age + 0x11a), healing(age + 0xc4)?)
        }
        SSeal | TSeal => {
            // EX Prolong substitutes a second duration before the condition call.
            let init = value(crate::techniques::spell_handler(image, action.raw())?)?;
            (
                init + 0xc9,
                Some(init + 0x117),
                SupportBenefit::Enchant {
                    duration: Duration {
                        ticks: value(init + 0xec)?.try_into()?,
                        prolonged: value(init + 0x109)?.try_into()?,
                    },
                },
            )
        }
    };
    Ok(SupportSpell {
        duration,
        effect: u16::from(image.byte(effect)?),
        at,
        benefit,
        placement,
        flash: color
            .map(|address| -> Result<_> { Ok(image.slice(address, 3)?.try_into()?) })
            .transpose()?,
        aid_response: aid.map(|at| call(image, at)).transpose()? == Some(0x442010),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use resonance_content::battle_action::Power;

    #[test]
    fn stored_spell_hit_keeps_armor_damage_separate_from_reserved_effect_bytes() -> Result<()> {
        // Wyrm Wrath's second native contact, in Steam storage.
        let mut row = [0u8; 28];
        row[..2].copy_from_slice(&0x28u16.to_le_bytes());
        row[2..8].copy_from_slice(&[10, 35, 10, 5, 1, 1]);
        row[13] = 1;
        row[14..16].copy_from_slice(&100u16.to_le_bytes());
        row[20] = 8;
        let hit = scene_hit(&row, 1, false)?;
        assert_eq!(hit.armor_damage, 8);
        assert_eq!(hit.power, Power::Percent(100));
        assert_eq!(hit.effect, None);
        for reserved in [18, 19] {
            row[reserved] = 1;
            assert!(scene_hit(&row, 1, false).is_err());
            row[reserved] = 0;
        }
        // An independently selected local contact effect still keeps its bank.
        row[22] = 3;
        row[24] = 6;
        let hit = scene_hit(&row, 1, false)?;
        assert_eq!(hit.armor_damage, 8);
        assert_eq!(hit.effect, Some(3));
        Ok(())
    }
}
