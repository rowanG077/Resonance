//! Native technique rows and learning lists directly into named rules.
use crate::{dol, output, text};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    arte::{
        self, AdmissionFlash, AiTargetScope, ArteFamily, Casting, CastingEffects, Definition,
        LearningPrerequisite, LearningRoute, LearningRules, RegalArteFamily, TechniqueCapabilities,
        TechniqueTarget,
        document::{Entry, Menu},
        elemental,
    },
    menu_data::{Element, NamedText, TechniqueUse},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
};
use symphonia_constants::{
    FIRST_SPELL_ACTION, MartialActionId, PartyCharacterId, ResidentSpellId, SupportSpellId,
    TechniqueId,
};

const TECHNIQUES: u32 = 0x80202f90;
const NATIVE_COUNT: usize = 253;
const STRIDE: usize = 88;
const LEARNING: u32 = 0x80202dc8;

pub fn cook(destination: &crate::Destination) -> Result<()> {
    let extracted = destination.extraction()?;
    let exe = fs::read(extracted.join("disc1/sys/main.dol"))?;
    let document = convert(&exe)?;
    let bindings = crate::authoring::native_bindings::<Entry, TechniqueId>()?;
    let mut files = Vec::new();
    for (id, key) in bindings.iter() {
        let owner = key
            .as_str()
            .strip_prefix("battle/artes/")
            .context("native arte owner")?;
        ensure!(
            !owner.contains('/'),
            "native arte must occupy one owner directory"
        );
        let entry = &document.techniques[key];
        files.push(output::resource_file(key, entry)?);
        files.push(output::resource_file(
            &entry.action,
            &resonance_content::action::Definition {
                motions: BTreeMap::new(),
                execution: resonance_content::action::Execution::NativeRecipe {
                    original_arte: u16::try_from(id)?,
                },
            },
        )?);
    }
    output::Publication {
        scopes: vec![
            output::Scope::children::<Entry>(),
            output::Scope::children::<resonance_content::action::Definition>(),
        ],
        files,
    }
    .write(
        destination,
        [output::json_file(arte::document::BINDINGS, &bindings)?],
    )
}

fn signed(row: &[u8], at: usize) -> Result<i16> {
    Ok(dol::u16(row, at)? as i16)
}

fn optional_text(exe: &[u8], pointer: u32) -> Result<String> {
    if pointer == 0 {
        Ok(String::new())
    } else {
        text::string(exe, pointer)
    }
}

fn named_id(id: i16) -> Result<Option<arte::document::Key>> {
    if id == 0 {
        return Ok(None);
    }
    let id = u16::try_from(id).context("negative technique reference")?;
    Ok(Some(source_key(u32::from(id))?))
}

fn capabilities(flags: u32, ai_target_scope: AiTargetScope) -> TechniqueCapabilities {
    TechniqueCapabilities {
        ai_target_scope,
        summon: flags & 0x20000000 != 0,
        family: if flags & 0x20 != 0 {
            Some(ArteFamily::Finisher)
        } else if flags & 0x10 != 0 {
            Some(ArteFamily::Arcane)
        } else if flags & 8 != 0 {
            Some(ArteFamily::Advanced)
        } else if flags & 4 != 0 {
            Some(ArteFamily::Basic)
        } else {
            None
        },
        regal_family: if flags & 0x08000000 != 0 {
            Some(RegalArteFamily::Aerial)
        } else if flags & 0x04000000 != 0 {
            Some(RegalArteFamily::AntiAir)
        } else if flags & 0x02000000 != 0 {
            Some(RegalArteFamily::Ground)
        } else {
            None
        },
        spell: flags & 0x80 != 0,
        aerial: flags & 0x40 != 0,
        uses_weapon_reach: flags & 2 == 0,
        chains_without_contact: flags & 0x1000 != 0,
        target: match flags & 0x001c0000 {
            0x00040000 => TechniqueTarget::Enemy,
            0x00080000 => TechniqueTarget::Ally,
            0x00100000 => TechniqueTarget::SelfTarget,
            _ => TechniqueTarget::Unavailable,
        },
        offensive: flags & 0x100 != 0,
        revives: flags & 0x2000 != 0,
        healing: flags & 0x200 != 0,
        ..Default::default()
    }
}

fn field_use(id: TechniqueId) -> Option<TechniqueUse> {
    use TechniqueId::*;
    let (hp, party) = match id {
        FirstAidRaine | FirstAidZelosAndKratos => (30, false),
        Nurse | HealingStream => (45, true),
        Heal => (60, false),
        HealingWind => (30, true),
        Cure => (100, false),
        HealingCircle => (60, true),
        Revitalize => (70, true),
        Healer => (25, false),
        ChiHealer => (35, false),
        GrandHealer => (45, false),
        Recover | Purify => {
            return Some(TechniqueUse::Cure {
                party: id == Purify,
            });
        }
        Resurrection => return Some(TechniqueUse::Revive),
        _ => return None,
    };
    Some(TechniqueUse::Recover { hp, party })
}

fn decode(
    exe: &[u8],
    row: &[u8],
    table: &[u8],
    id: TechniqueId,
    unlocks: &BTreeSet<u16>,
) -> Result<Entry> {
    let flags = dol::u32(row, 0x34)?;
    let route = match row[0x17] {
        1 => Some(LearningRoute::Technical),
        2 => Some(LearningRoute::Strike),
        _ => None,
    };
    let successor_alternatives = signed(row, 0x26)? == -1;
    let mut prerequisites = Vec::new();
    for at in (0x26 + usize::from(successor_alternatives) * 2..0x2e).step_by(2) {
        let reference = signed(row, at)?;
        if reference == 0 {
            continue;
        }
        let reference = u16::try_from(reference).context("negative learning prerequisite")?;
        let any_of = if successor_alternatives {
            let parent = table
                .get(usize::from(reference) * STRIDE..usize::from(reference) * STRIDE + STRIDE)
                .context("learning prerequisite outside native technique table")?;
            [0x1a, 0x1c]
                .into_iter()
                .map(|at| named_id(signed(parent, at)?))
                .collect::<Result<Vec<_>>>()?
                .into_iter()
                .flatten()
                .collect()
        } else {
            vec![source_key(u32::from(reference))?]
        };
        let minimum_uses = if successor_alternatives {
            signed(row, 0x3c)? as u16
        } else if (id == TechniqueId::Revitalize && reference == TechniqueId::HealingCircle.raw())
            || (id == TechniqueId::Revive && reference == TechniqueId::Cure.raw())
        {
            50
        } else {
            0
        };
        prerequisites.push(LearningPrerequisite {
            any_of,
            minimum_uses,
        });
    }
    let learning = LearningRules {
        route,
        parent: named_id(signed(row, 0x18)?)?,
        technical_successor: named_id(signed(row, 0x1a)?)?,
        strike_successor: named_id(signed(row, 0x1c)?)?,
        parent_uses: signed(row, 0x3c)? as u16,
        prerequisites,
        excludes: [0x2e, 0x30]
            .into_iter()
            .map(|at| named_id(signed(row, at)?))
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .flatten()
            .collect(),
        requires_story_unlock: unlocks.contains(&id.raw()),
    };
    let element = match row[0x15] {
        0 => None,
        value => Some(
            *Element::ALL
                .get(usize::from(value - 1))
                .context("invalid technique element")?,
        ),
    };
    let range = dol::u32(row, 0x38)? as i32;
    let action_range = if flags & 2 != 0 && range >= 1000 {
        8000.
    } else {
        range as f32
    };
    let rules = Definition {
        tp_cost: row[8],
        element,
        learning,
        capabilities: capabilities(
            flags,
            match row[0x16] {
                0 | 1 => AiTargetScope::Single,
                2 => AiTargetScope::Either,
                3 => AiTargetScope::Group,
                _ => anyhow::bail!("unsupported technique AI target scope"),
            },
        ),
        admission_flash: if flags & 0x80 != 0 {
            None
        } else if flags & 0x08000010 != 0 {
            Some(AdmissionFlash::Arcane)
        } else if flags & 0x04000008 != 0 {
            Some(AdmissionFlash::Advanced)
        } else if flags & 0x02000004 != 0 {
            Some(AdmissionFlash::Basic)
        } else {
            None
        },
        learn_on_level_up: flags & 0x80000000 != 0,
        casting: Casting {
            fixed_timing: flags & 0x60000020 != 0,
            support_target: row[0x16] != 0,
            effects: if flags & 0x01000000 != 0 {
                CastingEffects::Angel
            } else if flags & 0x00400000 != 0 {
                CastingEffects::Offensive
            } else if flags & 0x00800000 != 0 {
                CastingEffects::Healing
            } else {
                CastingEffects::Standard
            },
        },
        action_range,
        cast_time_adjustment: signed(row, 0x38)?,
        recovery_ticks: signed(row, 0x3a)?,
        required_level: signed(row, 0x3e)? as u16,
    };
    let alternatives = [0x1e, 0x20, 0x22, 0x24]
        .into_iter()
        .map(|at| dol::u16(row, at))
        .collect::<Result<Vec<_>>>()?;
    ensure!(
        alternatives[0] != 0 || alternatives.iter().all(|&value| value == 0),
        "inactive forgetting alternatives for technique {id}"
    );
    let menu = Menu {
        tp_percent: dol::u16(row, 0)? == MartialActionId::Guardian.raw(),
        rank: row[0x14],
        event_only: row[0x17] == 3,
        forget_with: alternatives
            .into_iter()
            .filter(|&value| value != 0)
            .map(|value| source_key(u32::from(value)))
            .collect::<Result<Vec<_>>>()?,
        field_use: field_use(id),
        elemental: false,
        elemental_base: None,
    };
    Ok(Entry {
        action: resonance_content::action::Key::new(source_key(id.into())?.as_str())?,
        rules,
        menu,
        text: serde_json::to_value(NamedText {
            name: optional_text(exe, dol::u32(row, 16)?)?,
            description: optional_text(exe, dol::u32(row, 12)?)?,
        })?,
    })
}

pub(crate) struct NativeArtes {
    pub techniques: BTreeMap<arte::document::Key, Entry>,
    pub learning: BTreeMap<resonance_content::characters::Key, Vec<arte::document::Key>>,
}
/// The first halfword of a technique row selects an action. Unison and
/// casting use the first row for a selector. Martial tracks also need the
/// individual rows, including those shared between characters.
pub(crate) struct NativeActions {
    pub primary: BTreeMap<u16, TechniqueId>,
    pub selectors: BTreeMap<TechniqueId, u16>,
}

pub(crate) fn technique_rows(exe: &[u8]) -> Result<impl Iterator<Item = (u16, &[u8])>> {
    Ok(dol::slice(exe, TECHNIQUES, NATIVE_COUNT * STRIDE)?
        .as_chunks::<STRIDE>()
        .0
        .iter()
        .enumerate()
        .skip(1)
        .map(|(index, row)| (index as u16, row.as_slice())))
}

pub(crate) fn native_actions(exe: &[u8]) -> Result<NativeActions> {
    let mut primary = BTreeMap::new();
    let mut selectors = BTreeMap::new();
    for (index, row) in technique_rows(exe)? {
        let id = TechniqueId::try_from(index)?;
        let selector = dol::u16(row, 0)?;
        let fixed_spell = ResidentSpellId::for_technique(id)
            .map(ResidentSpellId::raw)
            .or_else(|| SupportSpellId::for_technique(id).map(SupportSpellId::raw));
        if let Some(expected) = fixed_spell {
            ensure!(
                selector == expected,
                "technique {id} selects spell {selector}, expected {expected}"
            );
        }
        primary.entry(selector).or_insert(id);
        selectors.insert(id, selector);
    }
    for action in MartialActionId::ALL {
        ensure!(
            primary.get(&action.raw()) == Some(&action.primary_technique()),
            "unexpected primary technique for common action {action}"
        );
    }
    Ok(NativeActions { primary, selectors })
}

pub(crate) fn learning_lists(
    exe: &[u8],
) -> Result<impl Iterator<Item = Result<(PartyCharacterId, &[u8])>>> {
    const LIST_BYTES: usize = 41;
    let lists = dol::slice(exe, LEARNING, PartyCharacterId::ALL.len() * LIST_BYTES)?;
    Ok(PartyCharacterId::ALL
        .into_iter()
        .zip(lists.as_chunks::<LIST_BYTES>().0)
        .map(|(owner, row)| {
            let entries = row
                .get(1..1 + usize::from(row[0]))
                .context("technique learning count exceeds source row")?;
            Ok((owner, entries))
        }))
}

/// Enemy spell dispatch uses only rows with the spell capability.
pub(crate) fn spell_actions(exe: &[u8]) -> Result<BTreeMap<u16, resonance_content::action::Key>> {
    let mut actions = BTreeMap::new();
    for (original, row) in technique_rows(exe)? {
        if dol::u32(row, 0x34)? & 0x80 == 0 {
            continue;
        }
        let selector = dol::u16(row, 0)?;
        if selector >= FIRST_SPELL_ACTION {
            actions
                .entry(selector)
                .or_insert(resonance_content::action::Key::new(
                    source_key(original.into())?.as_str(),
                )?);
        }
    }
    Ok(actions)
}

pub(crate) fn source_key(id: u32) -> Result<arte::document::Key> {
    crate::authoring::source_key(TechniqueId::try_from(id)?)
}
pub(crate) fn convert(exe: &[u8]) -> Result<NativeArtes> {
    ensure!(
        TechniqueId::ALL.len() == NATIVE_COUNT - 1 + elemental::VARIANTS.len()
            && PartyCharacterId::ALL.len() == 9,
        "technique names do not cover source rows"
    );
    let table = dol::slice(exe, TECHNIQUES, NATIVE_COUNT * STRIDE)?;
    let lists = learning_lists(exe)?.collect::<Result<BTreeMap<_, _>>>()?;
    let mut unlocks = BTreeSet::from([TechniqueId::RingWhirlwind.raw()]);
    for &id in lists[&PartyCharacterId::Colette] {
        let row = table
            .get(usize::from(id) * STRIDE..usize::from(id) * STRIDE + STRIDE)
            .context("Colette technique outside source table")?;
        for at in [0x1a, 0x1c] {
            let successor = signed(row, at)?;
            if successor > 0 {
                unlocks.insert(successor as u16);
            }
        }
    }
    let mut techniques = BTreeMap::new();
    for (id, row) in table.as_chunks::<STRIDE>().0.iter().enumerate().skip(1) {
        let key = source_key(id as u32)?;
        ensure!(
            techniques
                .insert(
                    key.clone(),
                    decode(
                        exe,
                        row,
                        table,
                        TechniqueId::try_from(u16::try_from(id)?)?,
                        &unlocks
                    )
                    .with_context(|| format!("technique {id}"))?
                )
                .is_none(),
            "duplicate technique key {key}"
        );
    }
    for variant in elemental::VARIANTS {
        let base = source_key(u32::from(variant.base))?;
        let key = source_key(u32::from(variant.id))?;
        let mut entry = techniques
            .get(&base)
            .context("missing elemental base technique")?
            .clone();
        entry.rules.element = Some(variant.element);
        entry.rules.required_level = 0;
        entry.rules.learn_on_level_up = false;
        entry.rules.learning = LearningRules::default();
        entry.menu.event_only = true;
        entry.menu.forget_with = vec![source_key(u32::from(variant.id))?];
        entry.menu.elemental = true;
        entry.menu.elemental_base = Some(source_key(u32::from(variant.base))?);
        entry.action =
            resonance_content::action::Key::new(source_key(u32::from(variant.id))?.as_str())?;
        let description = entry.text["description"]
            .as_str()
            .unwrap_or("An elemental martial arte.")
            .to_owned();
        entry.text = serde_json::to_value(NamedText {
            name: variant.name.into(),
            description,
        })?;
        ensure!(
            techniques.insert(key.clone(), entry).is_none(),
            "duplicate elemental technique key {key}"
        );
    }
    let mut learning = BTreeMap::new();
    for (owner, allowed) in lists {
        let mut ids: Vec<u16> = allowed.iter().copied().map(u16::from).collect();
        for variant in elemental::VARIANTS {
            if ids.contains(&variant.base) && !ids.contains(&variant.id) {
                ids.push(variant.id);
            }
        }
        learning.insert(
            crate::characters::source_key(owner.into())?,
            ids.into_iter()
                .map(|id| source_key(u32::from(id)))
                .collect::<Result<Vec<_>>>()?,
        );
    }
    Ok(NativeArtes {
        techniques,
        learning,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires extracted game executable"]
    fn imported_ai_target_scopes_survive_named_rules_and_mod_edits() -> Result<()> {
        let root = std::env::var_os("RESONANCE_TEST_EXTRACTED")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../local/extracted-discs")
            });
        let doc = convert(&fs::read(root.join("disc1/sys/main.dol"))?)?;
        let rule = |id: u32| -> Result<&Entry> { Ok(&doc.techniques[&source_key(id)?]) };
        for (id, scope) in [
            (98, AiTargetScope::Single),
            (99, AiTargetScope::Group),
            (102, AiTargetScope::Either),
            (107, AiTargetScope::Single),
            (108, AiTargetScope::Group),
            (109, AiTargetScope::Single),
            (120, AiTargetScope::Either),
        ] {
            assert_eq!(rule(id)?.rules.capabilities.ai_target_scope, scope, "{id}");
        }
        assert!((235..=245).all(|id| rule(id).unwrap().rules.capabilities.summon));
        assert!(!rule(126)?.rules.capabilities.summon);
        let mut json = serde_json::to_value(rule(108)?)?;
        json["rules"]["capabilities"]["ai_target_scope"] = "single".into();
        let modified: Entry = serde_json::from_value(json)?;
        assert_eq!(
            modified.rules.capabilities.ai_target_scope,
            AiTargetScope::Single
        );
        assert_eq!(
            rule(99)?.rules.capabilities.ai_target_scope,
            AiTargetScope::Group
        );
        // Exercise a source-document edit through the real named preparation path.
        let fixture = tempfile::tempdir()?;
        let base = fixture.path().join("base");
        let layer = fixture.path().join("summon-edit");
        output::json(
            &base.join(resonance_content::library::DESCRIPTOR),
            &serde_json::json!({
                "version":resonance_content::library::VERSION,
                "game":resonance_content::library::GAME,
            }),
        )?;
        for owner in PartyCharacterId::ALL {
            let key = crate::characters::source_key(u32::from(owner.raw()))?;
            let character: resonance_content::characters::Entry = serde_json::from_value(
                serde_json::json!({"name":owner.resource_name().context("native owner name")?}),
            )?;
            output::resource(&base, &key, &character)?;
        }
        for (id, key) in crate::authoring::native_bindings::<Entry, TechniqueId>()?.iter() {
            let entry = &doc.techniques[key];
            output::resource(&base, key, entry)?;
            let action: resonance_content::action::Definition =
                serde_json::from_value(serde_json::json!({
                    "execution":{"kind":"native_recipe","original_arte":id}
                }))?;
            output::resource(&base, &entry.action, &action)?;
        }
        let key = source_key(126)?;
        let mut edited = rule(126)?.clone();
        edited.rules.capabilities.summon = true;
        output::resource(&layer, &key, &edited)?;
        let original = resonance_content::library::Library::open(&base, &[])?;
        let modified = resonance_content::library::Library::open_paths(&base, &[layer])?;
        assert!(
            !arte::document::load_namespace(&original)?
                .catalogue
                .definition(&key)?
                .capabilities
                .summon
        );
        assert!(
            arte::document::load_namespace(&modified)?
                .catalogue
                .definition(&key)?
                .capabilities
                .summon
        );
        Ok(())
    }
}
