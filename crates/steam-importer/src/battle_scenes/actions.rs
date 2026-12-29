//! The small native participant tracks used by the thrust combination scenes.
use crate::{
    battle_martial::CommandSet,
    battle_projectiles,
    pe::{half, word},
};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    battle_action::{ActionPose, ContactAttachments, MeleeContact},
    battle_martial::{animation_rate_tick, elapse_events, gameplay_tick, pose_tick},
    battle_normal::Event,
    battle_projectile::HitShape,
    battle_scene::{SceneAction, UnisonTrack},
};
use resonance_importer::battle_party_native::{action_pose, damage_kind};
use std::collections::BTreeMap;

fn number(bytes: &[u8], at: usize) -> Result<f32> {
    let value = f32::from_bits(word(bytes, at)?);
    ensure!(value.is_finite(), "non-finite combination value");
    Ok(value)
}

fn pose(row: &[u8]) -> Result<ActionPose> {
    ensure!(
        row.len() == 12 && row[7] == 255 && row[6] & !0x40 == 8,
        "unsupported combination pose binding"
    );
    let pose = action_pose(row)?;
    ensure!(pose.rate.is_finite(), "non-finite combination value");
    Ok(pose)
}

fn contact(row: &[u8], rules: &[u8]) -> Result<MeleeContact> {
    let count = usize::from(row[3]);
    ensure!(
        row.len() == 32
            && row[2] > 0
            && (1..=4).contains(&count)
            && (row[4] < 254 || count == 1)
            && (row[4] >= 254 || row[4 + count..8].iter().all(|&value| value == 0))
            && row[16] == 0
            && row[17] <= 2
            && row[19] <= 1
            && half(row, 22)? == 0,
        "unsupported combination contact {row:02x?}"
    );
    let rule = rules
        .get(usize::from(row[18]) * 28..(usize::from(row[18]) + 1) * 28)
        .context("combination contact selects a missing rule")?;
    let mut hit = battle_projectiles::scene_hit(rule, row[20], false)?;
    hit.kind = damage_kind(row[17])?;
    hit.bypass_guard = row[19] == 0;
    let attachments = match row[4] {
        255 if count == 1 => ContactAttachments::BodyCenter {},
        254 if count == 1 => ContactAttachments::BodyBone(u16::from(row[5])),
        _ => ContactAttachments::Groups(row[4..4 + count].to_vec()),
    };
    Ok(MeleeContact {
        duration: u16::from(row[2]) + 1,
        attachments,
        shape: HitShape::Box,
        radius: number(row, 8)?,
        height: number(row, 12)?,
        hit,
    })
}

fn variant(
    row: &[u8],
    rules: &[u8],
    contacts: &[u8],
    poses: &[u8],
    commands: &[u8],
) -> Result<UnisonTrack> {
    let mut events = Vec::new();
    let mut holds = Vec::new();
    let mut finish_pose = None;
    let mut cursor = word(row, 20)? as usize * 12;
    loop {
        let source = poses
            .get(cursor..cursor + 12)
            .context("unterminated combination poses")?;
        let at = half(source, 0)? as i16;
        if at == -2 {
            break;
        }
        if source[2] == 254 {
            ensure!(
                source[3..8].iter().all(|&value| value == 0),
                "secondary combination animation rate is not prepared"
            );
            let at = at
                .try_into()
                .context("combination animation rate control is not prepared")?;
            events.push((
                animation_rate_tick(at, &holds)?,
                Event::AnimationRate(number(source, 8)?),
            ));
            cursor += 12;
            continue;
        }
        if at == -3 {
            ensure!(
                finish_pose.replace(pose(source)?).is_none(),
                "duplicate combination finish pose"
            );
            cursor += 12;
            continue;
        }
        ensure!(at >= 0, "unsupported combination pose control");
        let at = at as u16;
        events.push((pose_tick(at, &holds)?, Event::Pose(pose(source)?)));
        holds.push((at, source[3]));
        cursor += 12;
    }
    let pose_count = events.len();
    let mut cursor = word(row, 16)? as usize * 32;
    loop {
        let source = contacts
            .get(cursor..cursor + 32)
            .context("unterminated combination contacts")?;
        let at = half(source, 0)? as i16;
        if at == -1 {
            break;
        }
        ensure!(at >= 0, "unsupported combination contact control");
        events.push((at as u16, Event::Contact(contact(source, rules)?)));
        cursor += 32;
    }
    CommandSet::Participant.append(row, commands, &mut events)?;
    elapse_events(&mut events[pose_count..], &holds, 0)?;
    events.sort_by_key(|(at, _)| *at);
    let duration = gameplay_tick(half(row, 0)?, 0, &holds)?
        .checked_sub(1)
        .context("empty combination duration")?;
    Ok(UnisonTrack {
        duration,
        recovery: half(row, 2)?,
        effect: match half(row, 8)? {
            u16::MAX => None,
            value => Some(value),
        },
        events,
        finish_pose,
        ..Default::default()
    })
}

pub(super) fn read(bytes: &[u8]) -> Result<BTreeMap<u8, SceneAction>> {
    let rules = word(bytes, 0)? as usize;
    let contacts = word(bytes, 4)? as usize;
    let poses = word(bytes, 8)? as usize;
    let commands = word(bytes, 12)? as usize;
    ensure!(
        rules == 16 + 4 * 28
            && rules <= contacts
            && contacts <= poses
            && poses <= commands
            && commands <= bytes.len(),
        "invalid Steam participant table"
    );
    let rows = &bytes[16..rules];
    let rules = &bytes[rules..contacts];
    let contacts = &bytes[contacts..poses];
    let poses = &bytes[poses..commands];
    let commands = &bytes[commands..];
    ensure!(
        rules.len().is_multiple_of(28)
            && contacts.len().is_multiple_of(32)
            && poses.len().is_multiple_of(12),
        "misaligned participant sections"
    );

    let mut actions = BTreeMap::new();
    for (index, row) in rows.as_chunks::<28>().0.iter().enumerate() {
        ensure!(
            word(row, 12)? == 0,
            "participant hit-rule base is not prepared"
        );
        if half(row, 0)? != 0 {
            let action = match variant(row, rules, contacts, poses, commands) {
                Ok(attack) => SceneAction::Prepared(Box::new(attack)),
                Err(error) => SceneAction::Unsupported {
                    reason: format!("{error:#}"),
                },
            };
            actions.insert(index as u8, action);
        }
    }
    ensure!(!actions.is_empty(), "combination has no actions");
    Ok(actions)
}

#[cfg(test)]
mod tests {
    use super::*;
    use resonance_content::battle_voice::Sound;
    #[test]
    fn expanded_voice_command_keeps_bank_identity_after_shared_track_compile() -> Result<()> {
        let mut bytes = [0; 270];
        for (at, value) in [(0, 128u32), (4, 156), (8, 220), (12, 256)] {
            bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
        }
        bytes[16..18].copy_from_slice(&30u16.to_le_bytes());
        bytes[24..28].copy_from_slice(&1u32.to_le_bytes());
        let hit = &mut bytes[128..156];
        hit[0..2].copy_from_slice(&0x20u16.to_le_bytes());
        hit[2] = 10;
        hit[13] = 1;
        hit[14..16].copy_from_slice(&100u16.to_le_bytes());
        let contact = &mut bytes[156..188];
        contact[2] = 2;
        contact[3] = 1;
        contact[4] = 255;
        contact[20] = 1;
        for at in [8, 12] {
            contact[at..at + 4].copy_from_slice(&10f32.to_le_bytes());
        }
        bytes[188..190].copy_from_slice(&u16::MAX.to_le_bytes());
        bytes[223] = 8; // Opening pose blend
        bytes[226] = 8;
        bytes[227] = 255;
        bytes[228..232].copy_from_slice(&1f32.to_le_bytes());
        // Rate changes apply on the next sample after the opening blend.
        bytes[232..234].copy_from_slice(&14u16.to_le_bytes());
        bytes[234] = 254;
        bytes[240..244].copy_from_slice(&0.5f32.to_le_bytes());
        bytes[244..246].copy_from_slice(&(-2i16).to_le_bytes());
        bytes[258..260].copy_from_slice(&27u16.to_le_bytes());
        bytes[260..264].copy_from_slice(&2u32.to_le_bytes());
        bytes[264..268].copy_from_slice(&0x0a0001u32.to_le_bytes());
        bytes[268..270].copy_from_slice(&u16::MAX.to_le_bytes());
        let actions = read(&bytes)?;
        let action = actions[&0].prepared()?;
        assert_eq!(action.effect, Some(1));
        assert!(
            matches!(action.events.as_slice(), [
            (0, Event::Pose(_)),
            (0, Event::Voice(Some(Sound::Stream(0x8901)))),
            (8, Event::Contact(contact)),
            (23, Event::AnimationRate(0.5)),
        ] if contact.radius == 10.),
            "{:?}",
            action.events
        );
        bytes[24..28].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(read(&bytes)?[&0].prepared()?.effect, None);
        Ok(())
    }
}
