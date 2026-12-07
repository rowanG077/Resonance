//! Resolve Steam battle voice roles before decoding actor profiles.
use crate::{battle_enemy_profile::read_profile, battle_voices, prelude::*};
use resonance_content::battle_profile::Profile;

pub(crate) fn party(image: &PeImage) -> Result<Vec<Profile>> {
    use symphonia_constants::PartyCharacterId::{Kratos, Raine, Regal, Zelos};
    ensure!(
        image.matches(
            0x442ad3,
            &[
                0xc1, 0xe6, 9, 0x8d, 0xb6, 0x18, 0x1d, 0x8e, 0, 0xb9, 0x80, 0, 0, 0
            ]
        )?,
        "party profile layout changed"
    );
    let selectors = battle_voices::selectors(image)?;
    let request = |at| battle_voices::requested_role(image, &selectors, at);
    let aid_received = request(0x466fc2)?;
    requirements!("party aid roles disagree" =>
        aid_received == request(0x46709a)?, aid_received == request(0x413bc3)?
    );
    let item_for_ally = request(0x466f57)?;
    let healing_target_lost = request(0x42674c)?;
    let mut profiles = read_rows(
        image.rows::<512>(0x8e1f18, 9)?.iter().enumerate(),
        |(index, row)| {
            let mut voices = battle_voices::actor(&selectors, row)?;
            if let Some(voices) = &mut voices {
                voices.aid_received = Some(battle_voices::role(aid_received, row)?);
                voices.item_for_ally = Some(battle_voices::role(item_for_ally, row)?);
                voices.alternate_defeat = battle_voices::sound(word(row, 0xf8)?)?;
                // Only these actors learn healing spells. The same stream offsets
                // in other characters' banks can contain unrelated dialogue.
                if matches!(
                    symphonia_constants::PartyCharacterId::ALL[index],
                    Raine | Zelos | Regal | Kratos
                ) {
                    voices.healing_target_lost =
                        Some(battle_voices::role(healing_target_lost, row)?);
                }
            }
            read_profile(row, None, voices).with_context(|| format!("party profile {}", index + 1))
        },
    )?;
    battle_voices::party_extras(image, &mut profiles)?;
    Ok(profiles)
}

pub(crate) fn enemy(bytes: &[u8], nodes: &[String], selectors: &[u32]) -> Result<Profile> {
    let mut voices = battle_voices::actor(selectors, bytes)?;
    // The enemy victory stream is a separate full-width profile field.
    if let Some(voices) = &mut voices {
        voices.enemy_victory = battle_voices::sound(word(bytes, 0xac)?)?;
    }
    read_profile(bytes, Some(nodes), voices)
}

/// Steam adjusts MO radii after reading the bone name. Both spacing and
/// incoming attacks use the adjusted radius. Preserve bone names because
/// the same joints also anchor animations and effects.
pub(crate) fn bind_marker_radii(
    image: &PeImage,
    enemy: u16,
    nodes: &[String],
    profile: &mut Profile,
) -> Result<()> {
    // The first branch (Volt) covers all MO markers. The second (Exbelua)
    // tests the encoded size as well, leaving its smaller head marker intact.
    let (from, to) = if u32::from(enemy) == image.word(0x44324e)? {
        (None, image.byte(0x44325a)?)
    } else if u32::from(enemy) == image.word(0x44325c)? {
        (Some(image.byte(0x443266)?), image.byte(0x44326a)?)
    } else {
        return Ok(());
    };
    let step = image.load_double(0x443521)?;
    for node in nodes {
        if let Some(size) = resonance_content::battle_profile::marker_units(node, &[b"mo"])?
            && from.is_none_or(|required| size == required)
        {
            profile
                .marker_radii
                .insert(node.clone(), f32::from(to) * step);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use resonance_content::battle_conditions::Condition;

    scenarios! {
        setup {
            let mut row = native_row!(512; 0x84 => 1f32, 0x18 => 0x20u64);
        }
        only_enemy_profiles_ignore_the_unused_immunity_bit {
            let nodes = ["body".to_owned()];
            let read = |row: &[u8]| enemy(row, &nodes, &[]);
            let baseline = read(&row)?.immunities;
            native_row!(mut row; 0x18 => 0x60u64);
            let profile = read(&row)?;
            observe!(
                read_profile(&row, None, None).is_err(),
                profile.immunities.contains(Condition::Petrified),
                profile.head_anchor.bone => "body", profile.immunities => baseline,
            );
            native_row!(mut row; 0x18 => 1u64 << 46);
        } => [read(&row).is_err()];
        shifted_fields_and_whole_condition_masks_use_the_shared_decoder {
            native_row!(mut row;
                0x10 => 1u64 << 32, 0x20 => 3.5f32, 0xa0 => 0.5f32,
                0xb1 => 20u8, 0xb2 => 200i16, 0xb4 => 1.5f32,
                0x114 => u32::from_le_bytes([16, 32, 48, 176]), 0x127 => 3u8, 0x130 => 0x11u8,
            );
            let p = read_profile(&row, None, None)?;
        } => [
            p.initial_conditions.contains(Condition::Quartz), p.immunities.contains(Condition::Petrified),
            p.walk_speed => 3.5, p.overlimit_gain => 20, p.initial_overlimit => 200, p.overlimit_scale => 1.5,
            p.shadow.unwrap().color => [16, 32, 48, 176], p.armor => 3,
            p.weapon_styles[0].before_body && p.weapon_styles[0].additive,
            read_profile(&row[..511], None, None).is_err(),
        ];
    }
}
