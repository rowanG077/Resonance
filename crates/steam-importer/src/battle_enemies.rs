//! Steam enemy packages contain a halfword section directory and absolute member pointers.
use crate::{
    audio_effects,
    battle_martial::Catalogue,
    battle_profiles, battle_voices,
    pe::{self, half, word},
};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    arte,
    battle_action::{ActionPose, EnemyActions, EnemyEvent, EnemyExecution},
    battle_voice::Sound,
    resources::NativeBindings,
};
use resonance_importer::le::signed;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

mod carried;
mod commands;
mod owner;
mod poses;
mod presentation;
mod rules;
pub(crate) use carried::{bind_effects as bind_carried_effects, trail_material};
pub(crate) use owner::cook;

type ArteKeys = NativeBindings<arte::document::Entry>;

struct Artes {
    martial: Catalogue,
    keys: ArteKeys,
}

/// Enemy callbacks use the same first matching technique as Unison. Derive
/// this from the source even for category updates with no staged bindings.
fn primary_artes(image: &pe::Image) -> Result<ArteKeys> {
    NativeBindings::new(
        crate::techniques::primary_actions(image)?
            .into_iter()
            .map(|(selector, id)| {
                Ok((
                    u32::from(selector),
                    crate::techniques::logical_key(id.into())?,
                ))
            })
            .collect::<Result<Vec<_>>>()?,
    )
}

/// Enemy finishers borrow party callbacks, but use their own animation clock
/// and omit some party notices. Translate those callbacks without rebuilding
/// the models and effects. A category update contains only selected enemies.
pub(crate) fn localized(
    source: &crate::source::Source,
    english: &Path,
    stage: &Path,
    martial: &Catalogue,
) -> Result<()> {
    use resonance_content::{
        action,
        battle_enemy::{document::Entry, rules::Execution},
        battle_martial::Presentation,
    };
    use resonance_importer::{authoring, output};
    let image = source.executable.as_ref();
    let keys = primary_artes(image)?;
    for id in 0..u16::try_from(crate::monsters::count(image)?)? {
        let path = crate::monsters::enemy_key(id)?.entry_path();
        let Some(enemy) = authoring::optional_json::<Entry>(english, &path)? else {
            continue;
        };
        for execution in enemy
            .rules
            .actions
            .rows
            .into_iter()
            .filter(|row| row.physical_arte)
            .filter_map(|row| row.execution)
        {
            let Execution::Action(key) = execution else {
                anyhow::bail!("enemy {id} physical action references a spell");
            };
            let mut action: action::Definition = authoring::read_json(english, &key.entry_path())?;
            let action::Execution::Enemy { track } = &mut action.execution else {
                anyhow::bail!("missing physical enemy track for {key}");
            };
            let EnemyExecution::Physical { physical, attack } = track.as_mut() else {
                anyhow::bail!("missing physical enemy callbacks for {key}");
            };
            let technique = u16::try_from(keys.original(&physical.arte)?)?;
            let callbacks = crate::battle_callbacks::enemy_finisher(image, martial, technique, id)?;
            let mut titles = callbacks
                .into_iter()
                .filter_map(|(_, callback)| match callback {
                    EnemyEvent::SkillPresentation {
                        event: Presentation::Notice { text, .. },
                        ..
                    } => Some(text),
                    _ => None,
                });
            let mut changed = false;
            for (_, event) in &mut attack.events {
                if let EnemyEvent::SkillPresentation {
                    event: Presentation::Notice { text, .. },
                    ..
                } = event
                {
                    *text = titles
                        .next()
                        .context("missing translated enemy finisher notice")?;
                    changed = true;
                }
            }
            ensure!(
                titles.next().is_none(),
                "extra translated enemy finisher notice for {id}"
            );
            if changed {
                output::resource(stage, &key, &action)?;
            }
        }
    }
    Ok(())
}

fn section(bytes: &[u8], field: usize) -> Result<&[u8]> {
    let start = usize::from(pe::half(bytes, field)?);
    ensure!(start >= 0x1f8, "enemy section overlaps header");
    let mut end = bytes.len();
    for at in (4..20).step_by(2) {
        let other = usize::from(pe::half(bytes, at)?);
        if other > start {
            end = end.min(other);
        }
    }
    for at in (0x18..0x1f8).step_by(4) {
        let other = pe::word(bytes, at)? as usize;
        if other > start {
            end = end.min(other);
        }
    }
    bytes
        .get(start..end)
        .context("enemy section exceeds package")
}

fn byte(data: &[u8], at: usize) -> Result<u8> {
    data.get(at).copied().context("truncated enemy byte")
}
fn float(data: &[u8], at: usize) -> Result<f32> {
    let value = f32::from_bits(word(data, at)?);
    ensure!(
        value.is_finite(),
        "non-finite native enemy number at {at:#x}"
    );
    Ok(value)
}

fn recovery_pose(clip: u8, rate: f32, blend: u8, repeat: bool) -> ActionPose {
    ActionPose {
        clip: clip.into(),
        start: 0.,
        end: None,
        rate,
        blend,
        repeat,
    }
}

fn attachment_slot(name: &str) -> Option<u8> {
    let (prefix, suffix) = name.split_at_checked(2)?;
    if prefix.eq_ignore_ascii_case("kk") {
        suffix.get(..2)?.parse().ok()
    } else {
        None
    }
}

fn elapsed(at: u16, holds: &[(u16, u8)]) -> u16 {
    at + holds
        .iter()
        .filter(|(start, _)| *start < at)
        .map(|(_, ticks)| u16::from(*ticks))
        .sum::<u16>()
}

fn physical_effect(bytes: &[u8], effect: u16) -> Result<u16> {
    let start = pe::word(bytes, 0x1cc)? as usize;
    ensure!(start >= 0x1f8, "physical contact has no enemy effect bank");
    // Aliases may address the original bounded package tail beyond the bank's
    // declared roots. Do not bound this read by the next member.
    let bank = bytes
        .get(start..)
        .context("enemy effect bank exceeds package")?;
    ensure!(
        bank.starts_with(b"ef1\0") && bank.len() >= 40,
        "invalid enemy effect bank"
    );
    if effect < u16::from(bank[4]) {
        return Ok(effect);
    }
    let table = pe::word(bank, 24)? as usize;
    let offset = pe::half(bank, table + usize::from(effect) * 2)? as i16;
    ensure!(
        offset == pe::half(bank, table)? as i16,
        "physical contact effect {effect} is not an empty alias"
    );
    let program = (pe::word(bank, 12)? as usize)
        .checked_add_signed(isize::from(offset))
        .context("physical contact alias exceeds bank")?;
    ensure!(
        bank.get(program..program + 8) == Some(&[0, 0, 254, 0, 0, 0, 0, 0]),
        "physical contact effect {effect} aliases a nonempty program"
    );
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn physical_effect_aliases_require_the_original_empty_program() -> Result<()> {
        let mut bytes = vec![0; 0x1f8 + 64];
        bytes[0x1cc..0x1d0].copy_from_slice(&0x1f8u32.to_le_bytes());
        let bank = &mut bytes[0x1f8..];
        bank[..4].copy_from_slice(b"ef1\0");
        bank[4] = 2;
        bank[12..16].copy_from_slice(&40u32.to_le_bytes());
        bank[24..28].copy_from_slice(&48u32.to_le_bytes());
        bank[40..48].copy_from_slice(&[0, 0, 254, 0, 0, 0, 0, 0]);
        bank[54..56].copy_from_slice(&8u16.to_le_bytes());
        assert_eq!(physical_effect(&bytes, 1)?, 1);
        assert_eq!(physical_effect(&bytes, 2)?, 0);
        assert!(physical_effect(&bytes, 3).is_err());
        bytes[0x1f8 + 42] = 0;
        assert!(physical_effect(&bytes, 2).is_err());
        Ok(())
    }
}
