//! Steam enemy packages contain a halfword section directory and absolute member pointers.
use crate::{
    audio_effects,
    battle_martial::Catalogue,
    battle_profiles, battle_voices,
    pe::{self, half, word},
};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    action, arte,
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

struct ActionBindings<'a> {
    martial: Catalogue,
    keys: ArteKeys,
    spells: BTreeMap<u16, arte::document::Key>,
    audio: &'a crate::battle_audio::Audio<'a>,
    inputs: &'a Path,
    output: &'a Path,
}

fn action_key(owner: &str, index: usize) -> Result<action::Key> {
    action::Key::new(format!("battle/artes/enemies/{owner}/action-{}", index + 1))
}

fn notices(events: &mut [(u16, EnemyEvent)]) -> impl Iterator<Item = &mut String> {
    events.iter_mut().filter_map(|(_, event)| match event {
        EnemyEvent::SkillPresentation {
            event: resonance_content::battle_martial::Presentation::Notice { text, .. },
            ..
        } => Some(text),
        _ => None,
    })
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
    use resonance_content::battle_enemy::document::Entry;
    use resonance_importer::{authoring, output};
    let image = source.executable.as_ref();
    let keys = crate::techniques::primary_artes(image)?;
    for id in 0..u16::try_from(crate::monsters::count(image)?)? {
        let path = crate::monsters::enemy_key(id)?.entry_path();
        let Some(enemy) = authoring::optional_json::<Entry>(english, &path)? else {
            continue;
        };
        for row in enemy.rules.actions.rows {
            let (true, Some(execution)) = (row.physical_arte, row.execution) else {
                continue;
            };
            let key = execution
                .action()
                .with_context(|| format!("enemy {id} physical action references a spell"))?;
            let mut action: action::Definition = authoring::read_json(english, &key.entry_path())?;
            let action::Execution::Enemy { track } = &mut action.execution else {
                anyhow::bail!("missing physical enemy track for {key}");
            };
            let EnemyExecution::Physical { physical, attack } = track.as_mut() else {
                anyhow::bail!("missing physical enemy callbacks for {key}");
            };
            let technique = u16::try_from(keys.original(&physical.arte)?)?;
            let mut callbacks =
                crate::battle_callbacks::enemy_finisher(image, martial, technique, id)?;
            let mut titles = notices(&mut callbacks);
            let mut changed = false;
            for text in notices(&mut attack.events) {
                let title = titles
                    .next()
                    .context("missing translated enemy finisher notice")?;
                *text = std::mem::take(title);
                changed = true;
            }
            ensure!(
                titles.next().is_none(),
                "extra translated enemy finisher notice for {id}"
            );
            if changed {
                output::resource(stage, key, &action)?;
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
    fn focused_update_retires_only_changed_enemy_action_translations() -> Result<()> {
        use crate::{Language, translations};
        use resonance_content::{library::Library, localization};
        use resonance_importer::{authoring, cook_library, descriptor, output, update_library};

        let source = tempfile::tempdir()?;
        let library = tempfile::tempdir()?;
        let root = library.path();
        let changed = action_key("test", 0)?;
        let removed = action_key("test", 1)?;
        let other = action_key("other", 0)?;
        let track = |text: &str| -> Result<EnemyExecution> {
            let notice = serde_json::json!({"notice":{"text":text,"duration":5}});
            Ok(serde_json::from_value(serde_json::json!({"attack":{
                "duration":10,"recovery_ticks":2,"recovery_pose":{"clip":"idle"},
                "events":[[0,{"skill_presentation":{"event":notice}}]]
            }}))?)
        };
        let publish = |stage: &Path, keys: &[&action::Key], text: &str| -> Result<()> {
            for key in keys {
                let track = Box::new(track(text)?);
                output::action(stage, key, action::Execution::Enemy { track })?;
            }
            Ok(())
        };
        cook_library(source.path(), root, |stage| {
            descriptor::cook(stage)?;
            let keys = [&changed, &removed, &other];
            publish(stage, &keys, "Incoming")?;
            translations::stage(Language::French, stage, |localized| {
                publish(localized, &keys, "Attention")
            })
        })?;
        assert!(root.join("battle/enemies/test.collection.jsonc").is_file());
        let french = |key: &action::Key| localization::path(Language::French, &key.entry_path());
        update_library(source.path(), root, |inputs, stage| {
            assert!(authoring::optional_document(inputs, &french(&changed))?.is_some());
            publish(stage, &[&changed], "Stop")?;
            let mut retired = vec![removed.entry_path()];
            translations::retire(inputs, stage, &mut retired)?;
            Ok(retired)
        })?;
        assert!(authoring::optional_document(root, &removed.entry_path())?.is_none());
        for key in [&changed, &removed] {
            assert!(authoring::optional_document(root, &french(key))?.is_none());
        }
        let localized = Library::open_with_languages(root, &[], "french", "english")?;
        for (key, expected) in [(&changed, "Stop"), (&other, "Attention")] {
            let action = localized.snapshot().capture_resource(key)?;
            assert_eq!(
                action.enemy().context("missing attack")?.events(),
                track(expected)?.events()
            );
        }
        Ok(())
    }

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
