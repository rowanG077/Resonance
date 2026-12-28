//! The small native participant tracks used by the thrust combination scenes.
use crate::{
    audio_effects, battle_projectiles, battle_voices,
    pe::{half, word},
};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    battle_action::{ActionPose, ContactAttachments, MeleeContact},
    battle_martial::{Attack, animation_rate_tick, gameplay_tick, pose_tick},
    battle_normal::Event,
    battle_projectile::HitShape,
    battle_scene::SceneAction,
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
) -> Result<Attack> {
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
    let mut preceding = 0;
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
        events.push((
            gameplay_tick(at as u16, preceding, &holds)?,
            Event::Contact(contact(source, rules)?),
        ));
        preceding += 1;
        cursor += 32;
    }
    let mut cursor = word(row, 24)? as usize * 2;
    let mut command_at = 0;
    loop {
        let at = half(commands, cursor)? as i16;
        if at == -1 {
            break;
        }
        ensure!(at >= 0, "unsupported combination command control");
        command_at = command_at.max(at as u16);
        let opcode = half(commands, cursor + 2)?;
        let (event, width) = match opcode {
            0 => (
                Event::Forward(f32::from(half(commands, cursor + 4)? as i16) / 10.),
                6,
            ),
            1 => (
                Event::Vertical(f32::from(half(commands, cursor + 4)? as i16) / 10.),
                6,
            ),
            3 => (
                Event::Gravity(f32::from(half(commands, cursor + 4)? as i16) / 10.),
                6,
            ),
            5 => {
                ensure!(
                    half(commands, cursor + 4)? <= 1 && half(commands, cursor + 6)? == 0,
                    "unsupported combination pass-through mode"
                );
                (Event::PassThrough(half(commands, cursor + 4)? != 0), 8)
            }
            9 => {
                let braking = f32::from(half(commands, cursor + 4)? as i16) / 10.;
                ensure!(braking >= 0., "negative combination braking");
                (Event::Braking(braking), 6)
            }
            13 => (
                Event::Trail {
                    slot: half(commands, cursor + 4)?.try_into()?,
                    duration: half(commands, cursor + 6)?,
                },
                8,
            ),
            27 => {
                ensure!(
                    word(commands, cursor + 4)? == 2,
                    "unsupported participant voice priority"
                );
                (
                    Event::Voice(battle_voices::sound(word(commands, cursor + 8)?)?),
                    12,
                )
            }
            28 => {
                ensure!(
                    half(commands, cursor + 6)? == 0,
                    "unsupported combination sound mode"
                );
                (
                    Event::sound(audio_effects::id(half(commands, cursor + 4)?)?),
                    8,
                )
            }
            _ => anyhow::bail!("unsupported combination command {opcode}"),
        };
        let tick = if command_at == 0 {
            if matches!(
                event,
                Event::Forward(_) | Event::Vertical(_) | Event::Gravity(_)
            ) {
                holds.first().map_or(0, |(_, blend)| u16::from(*blend))
            } else {
                0
            }
        } else {
            gameplay_tick(command_at, 0, &holds)?
        };
        events.push((tick, event));
        cursor += width;
    }
    events.sort_by_key(|(at, _)| *at);
    let duration = gameplay_tick(half(row, 0)?, 0, &holds)?
        .checked_sub(1)
        .context("empty combination duration")?;
    let raw_chain = half(row, 6)?;
    let chain_at = if raw_chain == 0 {
        0
    } else {
        gameplay_tick(raw_chain, 0, &holds)?
    };
    Ok(Attack {
        duration,
        chain_at: (chain_at <= duration).then_some(chain_at),
        recovery: half(row, 2)?,
        skill_effects: false,
        presentation: None,
        effect: match half(row, 8)? {
            u16::MAX => None,
            value => Some(value),
        },
        events,
        launches: Vec::new(),
        callback_hits: BTreeMap::new(),
        pose_sequence: None,
        finish_pose,
        hammer: None,
        steal: None,
        shockwaves: Vec::new(),
        contact_burst: None,
        shots: None,
        chain_delay: None,
        manual_trails: false,
        landing: None,
        seal: None,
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
        let mut bytes = vec![0; 258];
        for (at, value) in [(0, 128u32), (4, 156), (8, 220), (12, 244)] {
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
        bytes[232..234].copy_from_slice(&(-2i16).to_le_bytes());
        bytes[246..248].copy_from_slice(&27u16.to_le_bytes());
        bytes[248..252].copy_from_slice(&2u32.to_le_bytes());
        bytes[252..256].copy_from_slice(&0x0a0001u32.to_le_bytes());
        bytes[256..258].copy_from_slice(&u16::MAX.to_le_bytes());
        // Stored combinations also change the current clip's speed without
        // rebinding a pose, using the same control as ordinary martial tracks.
        let mut rate = [0; 12];
        rate[..2].copy_from_slice(&14u16.to_le_bytes());
        rate[2] = 254;
        rate[8..12].copy_from_slice(&0.5f32.to_le_bytes());
        bytes.splice(232..232, rate);
        bytes[12..16].copy_from_slice(&256u32.to_le_bytes());
        let actions = read(&bytes)?;
        let SceneAction::Prepared(action) = &actions[&0] else {
            anyhow::bail!("participant action was not prepared")
        };
        ensure!(
            action.effect == Some(1),
            "participant startup effect lost its native low half"
        );
        ensure!(
            action
                .events
                .iter()
                .any(|(at, event)| *at == 14 + 8 + 1 && matches!(event, Event::AnimationRate(0.5))),
            "combination rate must apply after the blend and the authored sample"
        );
        ensure!(
            action
                .events
                .iter()
                .any(|(_, event)| matches!(event, Event::Voice(Some(Sound::Stream(0x8901))))),
            "expanded voice lost its native bank"
        );
        ensure!(
            action
                .events
                .iter()
                .any(|(_, event)| matches!(event,Event::Contact(contact) if contact.radius==10.)),
            "contact geometry was not compiled"
        );
        bytes[24..28].copy_from_slice(&u32::MAX.to_le_bytes());
        let without_effect = read(&bytes)?;
        ensure!(
            without_effect[&0].prepared()?.effect.is_none(),
            "participant no-effect sentinel changed"
        );
        Ok(())
    }
}
