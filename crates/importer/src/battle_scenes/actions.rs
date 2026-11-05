//! The small native participant tracks used by the thrust combination scenes.
use crate::battle_party_native::{MotionTrack, PoseClock, Streams, damage_kind};
use crate::{
    battle_martial::CommandSet,
    battle_projectiles,
    pe::{half, word},
};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    battle_action::{ContactAttachments, MeleeContact},
    battle_martial::{elapse_events, gameplay_tick},
    battle_normal::Event,
    battle_projectile::HitShape,
    battle_scene::{SceneAction, UnisonTrack},
};
use std::collections::BTreeMap;

fn number(bytes: &[u8], at: usize) -> Result<f32> {
    let value = f32::from_bits(word(bytes, at)?);
    ensure!(value.is_finite(), "non-finite combination value");
    Ok(value)
}

fn contact(row: &[u8], rules: &[[u8; 28]]) -> Result<MeleeContact> {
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
        .get(usize::from(row[18]))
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

fn variant(row: &[u8; 28], streams: &Streams<'_>) -> Result<UnisonTrack> {
    let MotionTrack {
        mut events,
        holds,
        finish_pose,
        ..
    } = MotionTrack::read(
        streams.poses,
        word(row, 20)? as usize * 12,
        PoseClock::Combination,
    )?;
    let pose_count = events.len();
    let mut cursor = word(row, 16)? as usize * 32;
    loop {
        let source = streams
            .contacts
            .get(cursor..cursor + 32)
            .context("unterminated combination contacts")?;
        let at = half(source, 0)? as i16;
        if at == -1 {
            break;
        }
        ensure!(at >= 0, "unsupported combination contact control");
        events.push((
            at as u16,
            Event::Contact(contact(source, streams.rules.rows)?),
        ));
        cursor += 32;
    }
    CommandSet::Participant.append(row, streams.commands, &mut events)?;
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
    let streams = Streams::read(bytes, false)?;
    let mut actions = BTreeMap::new();
    for (index, row) in streams.variants.iter().enumerate() {
        ensure!(
            word(row, 12)? == 0,
            "participant hit-rule base is not prepared"
        );
        if half(row, 0)? != 0 {
            let action = match variant(row, &streams) {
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
