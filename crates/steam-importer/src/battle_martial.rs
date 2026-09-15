//! Read Steam martial action members and bind the party techniques that select them.
use crate::{audio_effects, output, package::Package, pe, source::Source, techniques};
use anyhow::{Context, Result};
use resonance_content::{
    battle_action::ActionHit,
    battle_martial::{Attack, Binding, Catalogue, HammerPattern, Member},
    battle_normal::Event,
    battle_scene::SceneAction,
};
use std::{borrow::Cow, collections::BTreeMap, path::Path};
use symphonia_constants::{FIRST_SPELL_ACTION, MartialActionId, PartyCharacterId, TechniqueId};
mod actions;
mod landing;

// Each added Steam member has a single track. Some replace existing technique
// rows, so their row numbers cannot identify behavior.
const STEAM_ACTIONS: std::ops::RangeInclusive<u16> = 146..=152;

pub(crate) fn cook(source: &Source, library: &Path) -> Result<()> {
    let catalogue = read(source)?;
    let mut prepared = 0;
    for (&id, member) in &catalogue.members {
        if let Some(reason) = &member.unsupported_reason {
            eprintln!("  Action {id}: {reason}");
        }
        for (&variant, action) in &member.variants {
            match action {
                SceneAction::Prepared(_) => prepared += 1,
                SceneAction::Unsupported { reason } => {
                    eprintln!("  Action {id}:{variant}: {reason}");
                }
            }
        }
    }
    eprintln!(
        "  Martial actions: {} members, {prepared} prepared tracks",
        catalogue.members.len()
    );
    publish(library, &catalogue)
}

pub(crate) fn publish(library: &Path, catalogue: &Catalogue) -> Result<()> {
    output::json(
        &library.join(resonance_content::battle_rules::MARTIAL_ATTACKS),
        catalogue,
    )
}

pub(crate) fn read(source: &Source) -> Result<Catalogue> {
    let image = source.executable.as_ref();
    let text = source.text()?;
    let usual = source.require("btlusual.pac")?;
    let package = Package::parse(&usual)?;
    let directory = Package::parse(package.member(8)?.context("missing martial directory")?)?;
    let primary = techniques::primary_actions(image)?;
    let variants = techniques::elemental::read(image)?;
    let input = actions::Recipes {
        elemental: &variants,
        projectiles: package.member(7)?.context("missing projectiles")?,
        image,
        reset_scale: image.double_as_float(0x882b38)?,
    };
    let mut members = BTreeMap::new();
    for index in 0..directory.len() {
        let id = u16::try_from(index)?;
        let result = (|| -> Result<_> {
            let bytes = directory
                .member(index)?
                .context("native common action directory slot is empty")?;
            // These unregistered members retain the original big-endian
            // directory. The PC action table has no dispatch entry for them.
            if (141..=145).contains(&id)
                && pe::word(image.slice(0x8e98d0 + u32::from(id) * 4, 4)?, 0)? == 0
                && bytes.starts_with(&128u32.to_be_bytes())
            {
                return Ok(BTreeMap::new());
            }
            let tracks = actions::Tracks::read(id, bytes)?;
            let technique = if STEAM_ACTIONS.contains(&id) {
                None
            } else {
                primary
                    .get(&id)
                    .copied()
                    .map(TechniqueId::try_from)
                    .transpose()?
            };
            let mut variants = BTreeMap::new();
            for (variant, row) in tracks.variants.iter().enumerate() {
                if pe::half(row, 0)? == 0 {
                    continue;
                }
                let prepared = (|| -> Result<Attack> {
                    let mut attack = actions::prepare(technique, variant, &tracks, &input)?;
                    crate::battle_callbacks::attach(
                        source,
                        text,
                        id,
                        bytes,
                        input.projectiles,
                        &mut attack,
                    )?;
                    // These tracks suppress automatic contact ribbons. Some
                    // supply their own trails, while others use no trails at all.
                    attack.manual_trails = matches!(id, 132 | 134 | 135 | 140 | 148 | 149 | 151);
                    sounds(&mut attack)?;
                    Ok(attack)
                })();
                variants.insert(
                    u8::try_from(variant)?,
                    match prepared {
                        Ok(attack) => SceneAction::Prepared(Box::new(attack)),
                        Err(error) => SceneAction::Unsupported {
                            reason: format!("{error:#}"),
                        },
                    },
                );
            }
            Ok(variants)
        })();
        let (variants, unsupported_reason) = match result {
            Ok(variants) => (variants, None),
            Err(error) => (BTreeMap::new(), Some(format!("{error:#}"))),
        };
        members.insert(
            id,
            Member {
                variants,
                unsupported_reason,
            },
        );
    }
    let selectors = techniques::technique_rows(image)?
        .map(|(native, row)| Ok((native, pe::half(row, 0)?)))
        .collect::<Result<BTreeMap<_, _>>>()?;
    let mut bindings = BTreeMap::<u16, BTreeMap<u8, Binding>>::new();
    for list in techniques::learning_lists(image)? {
        let (owner, rows) = list?;
        for &native in rows {
            let member = *selectors
                .get(&u16::from(native))
                .context("missing martial selector")?;
            if member >= FIRST_SPELL_ACTION {
                continue;
            }
            let id = u16::try_from(techniques::logical_id(u32::from(native)))?;
            let variant =
                if STEAM_ACTIONS.contains(&member) || member == MartialActionId::Guardian.raw() {
                    0
                } else {
                    owner_variant(owner, primary[&member] != id)
                };
            bindings
                .entry(id)
                .or_default()
                .insert(owner.raw(), Binding { member, variant });
            for alternate in variants.iter().filter(|v| v.base == id && v.allows(owner)) {
                // Grave Blade, Ice Hammer and Rising Phoenix select their
                // alternatives inside the base track's callback.
                let variant = alternate.track.unwrap_or(variant);
                bindings
                    .entry(alternate.id)
                    .or_default()
                    .insert(owner.raw(), Binding { member, variant });
            }
        }
    }
    let catalogue = Catalogue { members, bindings };
    catalogue.validate_bindings()?;
    Ok(catalogue)
}

/// Enemy physical artes use the same member's hit table and recovery.
pub(crate) fn enemy_rules<'a>(member: u16, directory: &Package<'a>) -> Result<(Cow<'a, [u8]>, u8)> {
    let bytes = directory
        .member(usize::from(member))?
        .context("missing physical enemy arte")?;
    let tracks = actions::Tracks::read(member, bytes)?;
    let variant = usize::from(Binding::enemy(member).variant);
    let row = tracks
        .variants
        .get(variant)
        .context("missing physical enemy variant")?;
    let recovery = u8::try_from(pe::half(row, 2)?)?;
    Ok((tracks.rules, recovery))
}

/// Tracks shared with Lloyd put his variant before both knights.
fn owner_variant(owner: PartyCharacterId, shared: bool) -> u8 {
    match owner {
        PartyCharacterId::Zelos | PartyCharacterId::Kratos => {
            u8::from(shared) + u8::from(owner == PartyCharacterId::Kratos)
        }
        _ => 0,
    }
}

fn hit_sound(hit: &mut ActionHit) -> Result<()> {
    hit.sound = hit.sound.map(audio_effects::id).transpose()?;
    Ok(())
}

pub(crate) fn track_sounds(events: &mut [(u16, Event)]) -> Result<()> {
    for (_, event) in events {
        match event {
            Event::Sound { cue: sound, .. } => {
                *sound = audio_effects::id(*sound)?;
            }
            Event::Contact(contact) => hit_sound(&mut contact.hit)?,
            Event::Throw { hit, .. } => hit_sound(hit)?,
            Event::EmitProjectile { hit, feedback, .. } => {
                hit_sound(hit)?;
                audio_effects::map_projectile_feedback(feedback)?;
            }
            Event::Projectile { hit, feedback, .. } => {
                if let Some(hit) = hit {
                    hit_sound(hit)?;
                }
                audio_effects::map_projectile_feedback(feedback)?;
            }
            _ => (),
        }
    }
    Ok(())
}

fn sounds(attack: &mut Attack) -> Result<()> {
    track_sounds(&mut attack.events)?;
    for hit in attack.callback_hits.values_mut() {
        hit_sound(hit)?;
    }
    if let Some(fang) = &mut attack.fierce_fang {
        for hit in &mut fang.hits {
            hit_sound(hit)?;
        }
    }
    if let Some(burst) = &mut attack.contact_burst {
        hit_sound(&mut burst.hit)?;
    }
    if let Some(hammer) = &mut attack.hammer {
        hammer.impact_sound = audio_effects::id(hammer.impact_sound)?;
        for hit in &mut hammer.hits {
            hit_sound(hit)?;
        }
        if let HammerPattern::Ring { opening_hit, .. } = &mut hammer.pattern {
            hit_sound(opening_hit)?;
        }
    }
    if let Some(steal) = &mut attack.steal {
        track_sounds(&mut steal.success_events)?;
        hit_sound(&mut steal.bonus_hit)?;
    }
    Ok(())
}
