//! Steam projectiles and contacts used by resident spells and stored scenes.
use crate::le::signed;
use crate::{
    audio_effects, output,
    pe::{self, half, word},
    source::Source,
};
use anyhow::{Context, Result, bail, ensure};
use resonance_content::battle_projectile::{
    Contact, Effect, Projectile, ProjectileDeparture, ProjectileMotion, ProjectileResponse,
    ProjectileShadow, ProjectileSteering, ProjectileVelocityReset,
};
use resonance_content::{
    action::Release,
    battle_action::ActionHit,
    battle_conditions::{Condition, Duration, MAGIC_ATTACK_UP_PERCENT},
    battle_projectile::{
        self, DamageKind, HitShape, ProjectileTurn, RecoilDirection, ResidentSpell,
        ResidentStartup, ResidentVolume, SupportBenefit, SupportSpell, Table,
    },
    battle_scene::{
        PatternAim, PatternContact, PatternEffect, PatternOrigin, PatternPlacement, RecoveryBenefit,
    },
};
use std::{collections::BTreeMap, path::Path};
use symphonia_constants::{
    BattleCue, FIRST_SPELL_ACTION, ResidentProjectile, ResidentSpellId, SupportSpellId,
};

pub(crate) fn cook(source: &Source, library: &Path) -> Result<()> {
    let package = source.battle()?;
    let reset_scale = source.executable.double_as_float(0x882b38)?;
    ensure!(reset_scale.is_finite(), "non-finite projectile reset scale");
    let records = rows(package)?
        .iter()
        .enumerate()
        .map(|(index, row)| {
            scene_record(row, reset_scale).with_context(|| format!("resident projectile {index}"))
        })
        .collect::<Result<_>>()?;
    output::json(&library.join(battle_projectile::PATH), &Table { records })
}

fn rows(package: &crate::package::Resident) -> Result<&[Template]> {
    let source = package.data(7, "missing resident projectiles")?;
    let (rows, padding) = source.as_chunks::<400>();
    let length = source.len() - padding.len();
    ensure!(
        length > 0
            && source.len() == length.next_multiple_of(64)
            && padding.iter().all(|&b| b == 0),
        "invalid resident projectile padding"
    );
    Ok(rows)
}

/// Imported actions receive their own copies of these spell schedules.
pub(crate) fn spells(source: &Source) -> Result<BTreeMap<u16, Release>> {
    let image = source.executable.as_ref();
    let package = source.battle()?;
    let rows = rows(package)?;
    let parameters = package.nested(9, "missing resident spell parameters")?;
    let parameter = |id: u16| parameters.member(usize::from(id - FIRST_SPELL_ACTION));
    let mut releases = BTreeMap::new();
    for action in ResidentSpellId::ALL {
        let id = action.raw();
        let source = parameter(id)?.context("missing resident attack parameters")?;
        let rules = crate::le::section(source, 0, "missing resident hit rules")?;
        let spell = resident_spell(image, rows, action, slot_duration(source)?, rules)?;
        releases.insert(id, Release::Resident { spell });
    }
    for action in SupportSpellId::ALL {
        let id = action.raw();
        // Purgatory Seal has no row and occupies only the release visit.
        let duration = parameter(id)?.map(slot_duration).transpose()?.unwrap_or(1);
        let spell = support_spell(image, action, duration)?;
        releases.insert(id, Release::Support { spell });
    }
    Ok(releases)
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
    let mut hit = crate::battle_party_native::decode_hit(row, DamageKind::Magic, recoil)?;
    hit.arte = true;
    hit.sound = hit.sound.map(audio_effects::id).transpose()?;
    Ok(hit)
}

fn resident_spell(
    image: &pe::Image,
    rows: &[Template],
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
    let mut recoil = row[0x13];
    match action {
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
            spell.contacts = volley(callback(0x4107d9)?, interval).into();
            for (shot, velocity) in spell.contacts.iter_mut().zip(velocities) {
                shot.velocity = Some(velocity);
                shot.aim = aim;
            }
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
            recoil = image.byte(0x410edf)?;
        }
        StoneBlast | Icicle => {
            let (effect, radius, height) = if action == StoneBlast {
                // Stone Blast uses the volley interval as its recoil value.
                recoil = image.byte(0x4112cd)?;
                spell.contacts = volley(callback(0x4112be)?, u16::from(recoil)).into();
                (0x411281, 0x8832a8, 0x882d94)
            } else {
                recoil = image.byte(0x411e7c)?;
                spell.contacts = vec![
                    contact(callback(0x411e78)?),
                    PatternContact::new(callback(0x411e82)?, member, Some(1)),
                ];
                (0x411e31, 0x730444, 0x882ea4)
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
        }
        Lightning => spell.contacts.push(contact(callback(0x41187b)?)),
    }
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
    Ok((at + 5).wrapping_add(image.word(at + 1)?))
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
        (0, 0) => Ok(Some(image.word(default)?.try_into()?)),
        (0, ticks) => Ok(Some(u16::from(ticks))),
        _ => bail!("invalid Steam stat persistence flag"),
    }
}

pub(crate) fn stat(image: &pe::Image, at: u32) -> Result<RecoveryBenefit> {
    ensure!(
        call(image, at)? == 0x43d350,
        "missing Steam stat application"
    );
    let (condition, default) = match image.word(at - 6)? {
        0x1000 => (Condition::AttackUp, 0x43d6a0),
        0x2000 => (Condition::DefenseUp, 0x43d744),
        0x8000 => (Condition::MagicAttackUp, 0x43d786),
        mask => bail!("unknown Steam stat boost {mask:#x}"),
    };
    let duration = stat_duration(image, image.byte(at - 16)?, image.byte(at - 12)?, default)?;
    Ok(RecoveryBenefit::Stat {
        condition,
        percent: if condition == Condition::MagicAttackUp {
            MAGIC_ATTACK_UP_PERCENT
        } else {
            image.byte(at - 10)?
        },
        duration,
    })
}

fn support_spell(image: &pe::Image, action: SupportSpellId, duration: u16) -> Result<SupportSpell> {
    use SupportSpellId::*;
    use resonance_content::battle_scene::{RecipientEffect, RecoveryEffectPlacement::*};
    let boost = |at| stat(image, at).map(SupportBenefit::Recovery);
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
            percent: percent(image.word(base)?)?,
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
                    scan_effect: image.word(0x4179f5)?.try_into()?,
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
            let init = image.word(crate::techniques::spell_handler(image, action.raw())?)?;
            (
                init + 0xc9,
                Some(init + 0x117),
                SupportBenefit::Enchant {
                    duration: Duration {
                        ticks: image.word(init + 0xec)?.try_into()?,
                        prolonged: image.word(init + 0x109)?.try_into()?,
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

fn effect(row: &[u8], at: usize) -> Effect {
    Effect {
        bank: row[at],
        member: row[at + 1],
    }
}

/// Resident, skill and enemy tables share this record. Enemy callbacks
/// specialize the controller without rewriting a second copy of the row.
pub type Template = [u8; 400];

pub fn scene_record(row: &Template, reset_scale: f32) -> Result<Projectile> {
    let flags = word(row, 8)? & !0x10; // Native standard declaration bit.
    decode(row, reset_scale, flags, row[0x9c], false)
}

pub fn decode(
    row: &Template,
    reset_scale: f32,
    flags: u32,
    mode: u8,
    uses_bones: bool,
) -> Result<Projectile> {
    let values = crate::le::Floats(row, "projectile value");
    ensure!(
        [0..8, 0x10..0x11, 0x18..0x24, 0x58..0x5c, 0x9e..400]
            .into_iter()
            .all(|range| row[range].iter().all(|&byte| byte == 0)),
        "projectile has unsupported instance state"
    );
    let ground_lance = flags == 0xd0609 && mode == 4 && row[0x14..0x18] == [1, 0, 1, 0];
    let departure = flags == 0x0200_1049 && mode == 0 && row[0x14..0x18] == [1, 0, 0, 0];
    let clashing_flight = flags == 0x620a && mode == 2 && row[0x14] == 1;
    ensure!(
        // 0x4000 allocates native point history; authored birth/trail effects
        // already carry the editable visual and the history is never submitted.
        // Enemy-local records use the same clash, steering and ricochet bits
        // that the direct fields below already represent.
        flags & !(0x1f9_367f | 0x4000) == 0 || ground_lance || departure || clashing_flight,
        "unsupported projectile controller {flags:#x}"
    );
    ensure!(
        matches!(mode, 0 | 2 | 4) && (uses_bones || row[0x9a..0x9c] == [0; 2]),
        "unsupported projectile motion mode"
    );
    let active_start = signed(row, 0x84)?;
    let active_duration = signed(row, 0x86)?;
    ensure!(
        active_start >= 0 && active_duration >= 0,
        "invalid projectile active interval"
    );
    let trail = effect(row, 0x5e);
    let trail_interval = if trail.member != 0 {
        ensure!(row[0x92] == 4, "unsupported periodic effect mode");
        let interval = signed(row, 0x90)?;
        ensure!(interval > 0, "invalid periodic effect interval");
        Some(interval as u32)
    } else {
        None
    };
    let lifetime = signed(row, 0xc)?;
    ensure!(lifetime >= 0, "invalid projectile lifetime");
    let radius = values.get(0x44)?;
    let shape = match row[0x15] {
        0 => HitShape::Box,
        1 => HitShape::Cylinder,
        3 => HitShape::Ring {
            width: values.get(0x4c)?,
        },
        4 => HitShape::Sphere,
        kind => anyhow::bail!("unsupported projectile contact shape {kind}"),
    };
    let response = (flags & 0x101020 != 0 && !departure)
        .then(|| -> Result<_> {
            Ok(ProjectileResponse {
                bounce: flags & 0x20 != 0,
                ricochet: flags & 0x1000 != 0,
                ricochet_on_deflect: flags & 0x100000 != 0,
                ground_ricochet: false,
                restitution: values.get(0x40)?,
            })
        })
        .transpose()?;
    let steering = (flags & 0x400004 != 0)
        .then(|| -> Result<_> {
            Ok(ProjectileSteering {
                blend: values.get(0x94)?,
                start: u32::from(row[0x99]),
                end: (row[0x98] != 0).then_some(u32::from(row[0x98])),
                planar: flags & 0x400000 != 0,
            })
        })
        .transpose()?;
    let velocity_reset = (row[0x9d] != 0).then_some(ProjectileVelocityReset {
        age: u32::from(row[0x9d]),
        acceleration_scale: reset_scale,
    });
    let recoil_direction = match row[0x16] {
        0 => RecoilDirection::Travel,
        1 => RecoilDirection::AwayFromOwner,
        2 => RecoilDirection::AwayFromContact,
        3 => RecoilDirection::TowardContact,
        4 => RecoilDirection::None,
        kind => anyhow::bail!("unsupported projectile recoil direction {kind}"),
    };
    Ok(Projectile {
        lifetime: (lifetime > 0).then_some(lifetime as u32),
        velocity: values.vector(0x24)?,
        acceleration: values.vector(0x30)?,
        clamp_ground: flags & 0x40 != 0,
        active: (active_duration > 0)
            .then_some([active_start as u32, (active_start + active_duration) as u32]),
        motion: ProjectileMotion {
            departure: departure.then_some(ProjectileDeparture {
                return_speed: 4.,
                jump_speed: 10.,
                ground_speed: 12.,
                ground_reference: [1., 0.],
            }),
            velocity_jitter: values.vector(0x6c)?,
            speed: (flags & 0x10000 != 0)
                .then(|| values.get(0x3c))
                .transpose()?,
            steering,
            response,
            velocity_reset,
            aim_at_target: ground_lance,
            face_velocity: flags & 0x200 != 0,
            world_direction: flags & 0x200000 != 0,
            stop_on_ground: flags & 0x80000 != 0,
            unlimited_range: flags & 0x1000000 != 0,
            ..ProjectileMotion::default()
        },
        contact: Contact {
            bypass_guard: row[0x12] == 0,
            repeat_limit: row[0x17],
            shape,
            recoil_direction,
            radius,
            height: values.get(0x48)?,
            growth: values.vector(0x50)?,
            offset: values.vector(0x78)?,
            survives_contact: flags & 8 != 0,
            clashes: flags & 0x2000 != 0,
        },
        shadow: (flags & 0x400 == 0).then_some(ProjectileShadow {
            color: row[0x88..0x8c].try_into()?,
            additive: flags & 0x800000 != 0,
            radius,
        }),
        bindings: resonance_content::battle_projectile::NativeBindings {
            spawn_offset: values.vector(0x60)?,
            birth_effect: effect(row, 0x5c),
            ground_effect: effect(row, 0xe),
            trail_effect: trail,
            trail_interval,
            unsupported_reason: None,
        },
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
