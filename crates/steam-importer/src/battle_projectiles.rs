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
        self, DamageKind, HitShape, ProjectileTurn, RecoilDirection, ResidentSpell,
        ResidentStartup, ResidentVolume, SupportBenefit, SupportSpell, Table,
    },
    battle_scene::{PatternAim, PatternContact, PatternEffect, PatternOrigin, PatternPlacement},
};
use resonance_importer::battle_projectiles::scene_record;
use std::{collections::BTreeMap, path::Path};
use symphonia_constants::{
    BattleCue, FIRST_SPELL_ACTION, ResidentProjectile, ResidentSpellId, SupportSpellId,
};

pub(crate) fn cook(source: &Source, library: &Path) -> Result<()> {
    let usual = source.require("btlusual.pac")?;
    let package = Package::parse(&usual)?;
    let reset_scale = source.executable.double_as_float(0x882b38)?;
    ensure!(reset_scale.is_finite(), "non-finite projectile reset scale");
    let records = rows(&package)?
        .iter()
        .enumerate()
        .map(|(index, row)| {
            scene_record(row, reset_scale).with_context(|| format!("resident projectile {index}"))
        })
        .collect::<Result<_>>()?;
    output::json(
        &library.join(battle_projectile::PATH),
        &Table {
            version: battle_projectile::VERSION,
            records,
        },
    )
}

fn rows<'a>(package: &Package<'a>) -> Result<&'a [[u8; 400]]> {
    let source = package.member(7)?.context("missing resident projectiles")?;
    let length = source.len() / 400 * 400;
    ensure!(
        length > 0
            && source.len() == length.next_multiple_of(64)
            && source[length..].iter().all(|&b| b == 0),
        "invalid resident projectile padding"
    );
    Ok(source[..length].as_chunks::<400>().0)
}

/// Imported actions receive their own copies of these spell schedules.
pub(crate) struct Spells {
    pub(crate) resident_spells: BTreeMap<u16, ResidentSpell>,
    pub(crate) support_spells: BTreeMap<u16, SupportSpell>,
}

pub(crate) fn spells(source: &Source) -> Result<Spells> {
    let image = source.executable.as_ref();
    let usual = source.require("btlusual.pac")?;
    let package = Package::parse(&usual)?;
    let rows = rows(&package)?;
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
    Ok(Spells {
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
    let (projectile, origin) = match action {
        AquaEdge => (ResidentProjectile::AquaEdge, PatternOrigin::CasterRoot),
        FireBall => (ResidentProjectile::FireBall, PatternOrigin::Caster),
        WindBlade => (ResidentProjectile::SpellContact, PatternOrigin::Target),
        StoneBlast | Icicle => (
            ResidentProjectile::SpellContact,
            PatternOrigin::GroundAtRelease { toward_caster: 1. },
        ),
        Lightning => (
            ResidentProjectile::Lightning,
            PatternOrigin::SceneGround { toward_caster: 1. },
        ),
    };
    let row = rows
        .get(usize::from(projectile.raw()))
        .context("missing resident spell projectile")?;
    let member = u8::try_from(projectile.raw())?;
    // The first callback follows release. Contacts start moving one tick after the callback.
    let callback = |address| -> Result<u16> { Ok(operand(address)? + 1) };
    let contact = |tick| PatternContact::new(tick, member, None);
    let volley = |first: u16, step: u16| [first, first + step, first + 2 * step].map(contact);
    let mut spell = ResidentSpell {
        duration,
        origin,
        heading_offset: 0.,
        sound: None,
        startup: None,
        effects: Vec::new(),
        contacts: Vec::new(),
        hits: Vec::new(),
        volume: None,
        lifetime: None,
        turn: None,
    };
    let recoil = match action {
        AquaEdge => {
            let blades = image.byte(0x4102d2)?;
            // The owner retires the blades before their last movement.
            spell.lifetime = Some(u32::from(
                operand(0x4102e9)?
                    .checked_sub(1)
                    .context("empty Aqua Edge flight")?,
            ));
            spell.turn = Some(ProjectileTurn {
                ticks: 30,
                braking: 0.5,
                acceleration: 0.75,
                rotate_spread: true,
            });
            for blade in 0..blades {
                let angle = f32::from(blade) * std::f32::consts::TAU / f32::from(blades);
                spell.contacts.push(PatternContact {
                    velocity: Some([angle.sin(), 0., angle.cos()]),
                    ..contact(1)
                });
            }
            row[0x13]
        }
        FireBall => {
            let forward = image.float(0x72f3b8)?;
            let small = image.float(0x882e7c)?;
            let wide = image.float(0x883068)?;
            // The callback tests (age - first) modulo a power of two.
            let interval = operand(0x4107ef)? + 1;
            let velocities = [
                [small, wide, forward],
                [image.float(0x883070)?, image.float(0x88306c)?, forward],
                [wide, small, forward],
            ];
            let aim = PatternAim::CasterAbove {
                center_height_scale: 2.,
                height_offset: image.double_as_float(0x882b60)?,
            };
            spell.sound = Some(BattleCue::FireBall.into());
            spell.startup = Some(ResidentStartup {
                tick: 0,
                member: operand(0x410743)?,
                deferred: false,
            });
            for (shot, velocity) in volley(callback(0x4107d9)?, interval)
                .into_iter()
                .zip(velocities)
            {
                spell.contacts.push(PatternContact {
                    velocity: Some(velocity),
                    aim,
                    ..shot
                });
            }
            row[0x13]
        }
        WindBlade => {
            let size = image.float(0x882e10)?;
            spell.startup = Some(ResidentStartup {
                tick: operand(0x410e60)?,
                member: operand(0x410e95)?,
                deferred: true,
            });
            spell.volume = Some(ResidentVolume {
                shape: None,
                radius: size,
                height: size,
                recoil_direction: RecoilDirection::AwayFromContact,
            });
            spell.contacts = volley(callback(0x410ebc)?, operand(0x410ecb)?).into();
            image.byte(0x410edf)?
        }
        StoneBlast | Icicle => {
            let (effect, radius, height, recoil) = if action == StoneBlast {
                // Stone Blast uses the volley interval as its recoil value.
                let interval = image.byte(0x4112cd)?;
                spell.contacts = volley(callback(0x4112be)?, u16::from(interval)).into();
                (0x411281, 0x8832a8, 0x882d94, interval)
            } else {
                spell.contacts = vec![
                    contact(callback(0x411e78)?),
                    PatternContact::new(callback(0x411e82)?, member, Some(1)),
                ];
                (0x411e31, 0x730444, 0x882ea4, image.byte(0x411e7c)?)
            };
            spell.volume = Some(ResidentVolume {
                shape: Some(HitShape::Cylinder),
                radius: image.float(radius)?,
                height: image.float(height)?,
                recoil_direction: RecoilDirection::AwayFromOwner,
            });
            spell.effects.push(PatternEffect {
                tick: Some(0),
                member: operand(effect)?,
                placement: PatternPlacement::Scene([0.; 3]),
                deferred: true,
                heading_offset: Some(0.),
            });
            recoil
        }
        Lightning => {
            spell.contacts.push(contact(callback(0x41187b)?));
            row[0x13]
        }
    };
    spell.hits.push(scene_hit(rules, recoil, false)?);
    if action == Icicle {
        spell.hits.push(scene_hit(
            rules.get(28..56).context("spell has no followup hit")?,
            image.byte(0x411e86)?,
            false,
        )?);
    }
    Ok(spell)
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
    use resonance_content::battle_scene::{
        RecipientEffect, RecoveryBenefit, RecoveryEffectPlacement::*,
    };
    let value = |address| word(image.slice(address, 4)?, 0);
    let boost = |at| -> Result<_> {
        let (condition, percent, duration) = stat(image, at)?;
        Ok(SupportBenefit::Recovery(RecoveryBenefit::Stat {
            condition,
            percent,
            duration,
        }))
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
        Ok(SupportBenefit::Recovery(RecoveryBenefit::HpByDistance {
            percent: percent(value(base)?)?,
            distance_step: step,
            penalty_per_step,
            maximum_penalty: percent(u32::from(
                cap.checked_div(step).context("empty distance step")?,
            ))?,
        }))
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
                SupportBenefit::Recovery(RecoveryBenefit::Hp {
                    lucky: true,
                    percent: image.byte(init + 0x82)?,
                }),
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
                SupportBenefit::Recovery(RecoveryBenefit::Cure {
                    magical: image.byte(cure - 3)? != 0,
                }),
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
                SupportBenefit::Recovery(RecoveryBenefit::Resurrect {
                    percent: image.byte(0x41e8ef)?,
                }),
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
    let member = u16::from(image.byte(effect)?);
    Ok(SupportSpell {
        duration,
        effect: if action == PurgatorySeal {
            RecipientEffect::Common { member }
        } else {
            RecipientEffect::Techniques { member }
        },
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
