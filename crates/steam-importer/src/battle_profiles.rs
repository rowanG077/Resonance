//! Resolve Steam battle voice roles before decoding actor profiles.
use crate::{battle_voices, pe};
use anyhow::{Context, Result, ensure};
use resonance_content::battle_profile::Profile;
use resonance_importer::{decode_enemy_profile, decode_party_profile};

pub(crate) fn party(image: &pe::Image) -> Result<Vec<Profile>> {
    use symphonia_constants::PartyCharacterId::{Kratos, Raine, Regal, Zelos};
    ensure!(
        image.slice(0x442ad3, 14)?
            == [
                0xc1, 0xe6, 9, 0x8d, 0xb6, 0x18, 0x1d, 0x8e, 0, 0xb9, 0x80, 0, 0, 0
            ],
        "party profile layout changed"
    );
    let selectors = battle_voices::selectors(image)?;
    let request = |at| battle_voices::requested_role(image, &selectors, at);
    let aid_received = request(0x466fc2)?;
    ensure!(
        aid_received == request(0x46709a)? && aid_received == request(0x413bc3)?,
        "party aid roles disagree"
    );
    let item_for_ally = request(0x466f57)?;
    let healing_target_lost = request(0x42674c)?;
    let mut profiles = image
        .slice(0x8e1f18, 9 * 512)?
        .as_chunks::<512>()
        .0
        .iter()
        .enumerate()
        .map(|(index, row)| {
            let mut voices = battle_voices::actor(&selectors, row)?;
            if let Some(voices) = &mut voices {
                voices.aid_received = Some(battle_voices::role(aid_received, row)?);
                voices.item_for_ally = Some(battle_voices::role(item_for_ally, row)?);
                voices.alternate_defeat = battle_voices::sound(pe::word(row, 0xf8)?)?;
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
            decode_party_profile(row, voices)
                .with_context(|| format!("party profile {}", index + 1))
        })
        .collect::<Result<Vec<_>>>()?;
    battle_voices::party_extras(image, &mut profiles)?;
    Ok(profiles)
}

pub(crate) fn enemy(bytes: &[u8], nodes: &[String], selectors: &[u32]) -> Result<Profile> {
    let mut voices = battle_voices::actor(selectors, bytes)?;
    // The enemy victory stream is a separate full-width profile field.
    if let Some(voices) = &mut voices {
        voices.enemy_victory = battle_voices::sound(pe::word(bytes, 0xac)?)?;
    }
    decode_enemy_profile(bytes, nodes, voices)
}

/// Steam adjusts MO radii after reading the bone name, before using that marker
/// for both spacing (0x44351C) and incoming attacks (0x463C38). Preserve bone
/// names because the same joints also anchor animations and effects.
pub(crate) fn bind_marker_radii(
    image: &pe::Image,
    enemy: u16,
    nodes: &[String],
    profile: &mut Profile,
) -> Result<()> {
    // The first branch (Volt) covers all MO markers. The second (Exbelua)
    // tests the encoded size as well, leaving its smaller head marker intact.
    let word = |at| pe::word(image.slice(at, 4)?, 0);
    let (from, to) = if u32::from(enemy) == word(0x44324e)? {
        (None, image.byte(0x44325a)?)
    } else if u32::from(enemy) == word(0x44325c)? {
        (Some(image.byte(0x443266)?), image.byte(0x44326a)?)
    } else {
        return Ok(());
    };
    let step = image.double_as_float(word(0x443521)?)?;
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

    #[test]
    fn only_enemy_profiles_ignore_the_unused_immunity_bit() -> Result<()> {
        let mut row = [0; 512];
        row[0x84..0x88].copy_from_slice(&1_f32.to_le_bytes());
        row[0x18..0x20].copy_from_slice(&0x60_u64.to_le_bytes());
        let nodes = vec!["body".to_owned()];
        let profile = enemy(&row, &nodes, &[])?;
        assert!(decode_party_profile(&row, None).is_err());
        assert!(profile.immunities.contains(Condition::Petrified));
        assert_eq!(profile.head_anchor.bone, "body");
        row[0x18..0x20].copy_from_slice(&0x20_u64.to_le_bytes());
        assert_eq!(enemy(&row, &nodes, &[])?.immunities, profile.immunities);
        row[0x18..0x20].copy_from_slice(&(1_u64 << 46).to_le_bytes());
        assert!(enemy(&row, &nodes, &[]).is_err());
        Ok(())
    }

    #[test]
    fn shifted_fields_and_whole_condition_masks_use_the_shared_decoder() -> Result<()> {
        let mut row = [0; 512];
        row[0x10..0x18].copy_from_slice(&(1_u64 << 32).to_le_bytes());
        row[0x18..0x20].copy_from_slice(&0x20_u64.to_le_bytes());
        row[0x20..0x24].copy_from_slice(&3.5_f32.to_le_bytes());
        row[0x84..0x88].copy_from_slice(&1_f32.to_le_bytes());
        row[0xa0..0xa4].copy_from_slice(&0.5_f32.to_le_bytes());
        row[0xb1] = 20;
        row[0xb2..0xb4].copy_from_slice(&200_i16.to_le_bytes());
        row[0xb4..0xb8].copy_from_slice(&1.5_f32.to_le_bytes());
        row[0x114..0x118].copy_from_slice(&[16, 32, 48, 176]);
        row[0x127] = 3;
        row[0x130] = 0x11;
        let profile = decode_party_profile(&row, None)?;
        assert!(profile.initial_conditions.contains(Condition::Quartz));
        assert!(profile.immunities.contains(Condition::Petrified));
        assert_eq!(profile.walk_speed, 3.5);
        assert_eq!(
            (
                profile.overlimit_gain,
                profile.initial_overlimit,
                profile.overlimit_scale
            ),
            (20, 200, 1.5)
        );
        assert_eq!(profile.shadow.unwrap().color, [16, 32, 48, 176]);
        assert_eq!(profile.armor, 3);
        assert!(profile.weapon_styles[0].before_body && profile.weapon_styles[0].additive);
        assert!(decode_party_profile(&row[..511], None).is_err());
        Ok(())
    }
}
