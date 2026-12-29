//! Decode native Unison opening tracks and recipe rows.
use crate::{
    battle_party_native::{action_pose, hit_rule},
    le::{half, signed, word},
};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    battle_action::{ActionHit, ContactAttachments, MeleeContact},
    battle_normal::Event,
    battle_projectile::{DamageKind, HitShape},
    battle_unison::Opener,
};
use symphonia_constants::PartyCharacterId;

pub struct NativeCombination {
    /// Distinct recipe rows can select the same scene.
    pub id: u8,
    pub name: String,
    pub native_id: u16,
    pub recipes: Vec<[u16; 2]>,
    pub duration: u16,
    pub camera_pitch: f32,
}

fn float(bytes: &[u8], at: usize) -> Result<f32> {
    let value = f32::from_bits(word(bytes, at)?);
    ensure!(value.is_finite(), "non-finite Unison value");
    Ok(value)
}

fn opening_contact(rules: &[u8], row: &[u8]) -> Result<MeleeContact> {
    let row = row.get(..34).context("truncated Unison opening contact")?;
    ensure!(
        half(row, 32)? == u16::MAX && half(row, 22)? == 0,
        "unsupported Unison opening contact list"
    );
    let count = usize::from(row[3]);
    ensure!(
        (1..=4).contains(&count) && row[16] == 0 && row[19] <= 1,
        "unsupported Unison opening contact"
    );
    ensure!(
        row[18] == 0 && row[17] == 0 && word(rules, 8)? == 0,
        "unsupported Unison opening hit"
    );
    ensure!(
        half(rules, 0)? & !0x83ff == 0,
        "unsupported Unison opening hit flags"
    );
    ensure!(
        rules[13] <= 2,
        "unsupported opening power mode {}",
        rules[13]
    );
    ensure!(
        matches!(rules[2], 0 | 10),
        "unsupported Unison opening element {}",
        rules[2]
    );
    ensure!(
        rules[12] == 0 && rules[22..28] == [0; 6],
        "unsupported opening condition/effect"
    );
    Ok(MeleeContact {
        duration: u16::from(row[2]) + 1,
        attachments: ContactAttachments::Groups(row[4..4 + count].to_vec()),
        shape: HitShape::Box,
        radius: float(row, 8)?,
        height: float(row, 12)?,
        hit: ActionHit {
            bypass_guard: row[19] == 0,
            // Openers always allow the guard sound, even with flag 0x8000.
            suppress_guard_sound: false,
            ..hit_rule(rules, 0, DamageKind::Slash, row[20])?
        },
    })
}

/// Steam's shared opening pose and commands, with a separate contact for Genis.
pub struct OpenerSource<'a> {
    pub config: &'a [u8],
    pub rules: &'a [u8],
    pub pose: &'a [u8],
    pub contacts: [&'a [u8]; 2],
    pub commands: &'a [u8],
}

pub fn decode_openers(source: OpenerSource<'_>) -> Result<[Opener; 9]> {
    let pose = source
        .pose
        .get(..12)
        .context("truncated Unison opening pose")?;
    ensure!(source.rules.len() >= 28, "truncated Unison opening hit");
    ensure!(
        half(pose, 0)? == 0 && pose[6] == 8 && pose[7] == 255,
        "unsupported Unison opening pose"
    );
    let pose = action_pose(pose)?;
    ensure!(pose.rate.is_finite(), "non-finite Unison value");
    let elapsed = |tick: u16| -> Result<u16> {
        tick.checked_add(if tick == 0 {
            0
        } else {
            u16::from(pose.blend.saturating_sub(1))
        })
        .context("Unison opening timeline overflow")
    };
    let mut events = vec![(0, Event::Pose(pose))];
    let commands = source.commands;
    let mut at = 0;
    loop {
        let tick = signed(commands, at)?;
        if tick == -1 {
            break;
        }
        ensure!(tick >= 0, "invalid Unison command time");
        let (event, size) = match half(commands, at + 2)? {
            0 => (
                Event::Forward(f32::from(signed(commands, at + 4)?) / 10.),
                6,
            ),
            13 => (
                Event::Trail {
                    slot: half(commands, at + 4)?.try_into()?,
                    duration: half(commands, at + 6)?,
                },
                8,
            ),
            code => anyhow::bail!("unsupported Unison opening command {code}"),
        };
        events.push((elapsed(tick as u16)?, event));
        at += size;
    }
    let duration = half(source.config, 0)?;
    ensure!(duration > 0, "empty Unison opener");
    let recovery = half(source.config, 2)?;
    let contact_events = |row: &[u8]| -> Result<Vec<_>> {
        let mut result = events.clone();
        result.push((
            elapsed(half(row, 0)?)?,
            Event::Contact(opening_contact(source.rules, row)?),
        ));
        result.sort_by_key(|(tick, _)| *tick);
        Ok(result)
    };
    let common = Opener {
        duration,
        recovery,
        events: contact_events(source.contacts[0])?,
    };
    let mut openers = std::array::from_fn(|_| common.clone());
    openers[PartyCharacterId::Genis.index()].events = contact_events(source.contacts[1])?;
    Ok(openers)
}

/// Read the ordered Steam recipes and resolve their localized captions.
pub fn decode_combinations(
    table: &[u8],
    mut caption: impl FnMut(u32) -> Result<String>,
) -> Result<Vec<NativeCombination>> {
    ensure!(
        !table.is_empty() && table.len().is_multiple_of(64) && table.len() / 64 <= u8::MAX as usize,
        "invalid Unison combination table length"
    );
    table
        .as_chunks::<64>()
        .0
        .iter()
        .enumerate()
        .map(|(index, row)| {
            let native_id = half(row, 4)?;
            ensure!(
                native_id != 0 && half(row, 6)? == 2 && row[0x3a..0x3c] == [0; 2],
                "invalid Unison combination row"
            );
            let mut recipes = Vec::new();
            for source in row[8..56].as_chunks::<8>().0 {
                if source.iter().all(|&byte| byte == 0) {
                    continue;
                }
                ensure!(
                    source[4..].iter().all(|&byte| byte == 0),
                    "Unison recipe exceeds participant count"
                );
                let pair = [half(source, 0)?, half(source, 2)?];
                ensure!(!pair.contains(&0), "invalid Unison ingredient");
                recipes.push(pair);
            }
            Ok(NativeCombination {
                id: u8::try_from(index + 1)?,
                name: caption(word(row, 0)?)?,
                native_id,
                recipes,
                duration: half(row, 0x38)?,
                camera_pitch: float(row, 0x3c)?,
            })
        })
        .collect()
}
