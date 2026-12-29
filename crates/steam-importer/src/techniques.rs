//! Native technique rows and learning lists directly into named rules.
use crate::{
    battle_martial, battle_projectiles, battle_scenes, battle_unison,
    pe::{Image, half, word},
    source::Source,
    text::Menu,
};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    action,
    arte::{
        self, AdmissionFlash, AiTargetScope, ArteFamily, Casting, CastingEffects, Definition,
        LearningPrerequisite, LearningRoute, LearningRules, RegalArteFamily, TechniqueCapabilities,
        TechniqueTarget,
        document::{Entry, Key, Menu as ArteMenu},
    },
    battle_scene::document as scene,
    menu_data::{Element, NamedText, TechniqueUse},
    resources::NativeBindings,
};
use resonance_importer::{authoring, output};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
use symphonia_constants::{FIRST_SPELL_ACTION, PartyCharacterId, TechniqueId};

const TECHNIQUES: u32 = 0x8d84b0;
const NATIVE_COUNT: usize = 255;
const STRIDE: usize = 96;
const LEARNING: u32 = 0x8d82c0;
pub(crate) const MARTIAL_HANDLERS: u32 = 0x8e98d0;
const SPELL_HANDLERS: u32 = 0x8e9b08;

pub(crate) type Learning = BTreeMap<resonance_content::characters::Key, Vec<Key>>;

pub(crate) mod elemental;

// Keep the common elemental-variant IDs; Steam's extra native rows get ordinary
// logical IDs after them. All source references are resolved at this boundary.
pub(crate) fn source_key(native: u32) -> Result<Key> {
    ensure!(
        native < NATIVE_COUNT as u32,
        "unknown Steam technique {native}"
    );
    logical_key(logical_id(native))
}

pub(crate) fn logical_key(id: u32) -> Result<Key> {
    // Steam repurposes several native rows. Keep the two Holy Binds owners
    // and the hidden Indignation Judgment action distinct from their aliases.
    let name = match id {
        30 => "sword-rain-tempest",
        96 => "indignation-judgment",
        124 => "judgment-zelos",
        144 => "divine-judgment",
        152 => "guardian-field",
        153 => "holy-binds-zelos",
        196 => "force",
        200 => "fanged-finality",
        225 => "inspect-magic",
        248 => "indignation-judgment-hidden",
        249 => "holy-binds-kratos",
        260 => "infernal-ruin",
        261 => "crimson-devastation",
        _ => return authoring::source_key(TechniqueId::try_from(id)?),
    };
    Key::new(format!("battle/artes/{name}"))
}

pub(crate) fn native_bindings() -> Result<NativeBindings<Entry>> {
    let ids = (1..NATIVE_COUNT as u32)
        .map(logical_id)
        .chain(elemental::NAMES.iter().map(|(_, id)| u32::from(id.raw())));
    NativeBindings::new(
        ids.map(|id| Ok((id, logical_key(id)?)))
            .collect::<Result<Vec<_>>>()?,
    )
}

pub(crate) fn logical_id(native: u32) -> u32 {
    match native {
        253 => 260,
        254 => 261,
        id => id,
    }
}

fn captions(
    menu: &Menu<'_>,
    indices: &[u8],
    rows: &[[u8; STRIDE]],
    id: usize,
) -> Result<NamedText> {
    let caption = |index: u32| {
        menu.bank.menu(
            word(indices, index as usize * 4)?,
            encoding_rs::WINDOWS_1252,
        )
    };
    let row = &rows[id];
    let mut name = caption(word(row, 16)?)?;
    if name.is_empty() {
        match id {
            51 => {
                // Grand Fall launches a projectile with no caption of its own.
                let descriptor = menu.word(MARTIAL_HANDLERS + 51 * 4)?;
                ensure!(
                    half(row, 0)? == 51
                        && menu.word(descriptor)? == 0x4092a0
                        && menu.image.slice(0x4092b0, 5)? == [0xe8, 0x2b, 0xeb, 1, 0]
                        && menu.word(0x4092bb)? == 0x4092d0,
                    "Grand Fall ordinary caption producer changed"
                );
            }
            144 => {
                // Divine Judgment's scene supplies a localized notice title.
                ensure!(
                    menu.slot < 6
                        && half(row, 0)? == 281
                        && menu.word(SPELL_HANDLERS + 281 * 4)? == 0x8eb8e8
                        && menu.word(0x8eb8e8)? == 0x40f7c0,
                    "Divine Judgment notice producer changed"
                );
                let table = menu.directory(0x8eb8d0)?;
                ensure!(
                    table == 0x86ac0c + menu.slot * 4,
                    "Divine Judgment title language table changed"
                );
                name = menu.caption(table, 0)?;
                ensure!(!name.is_empty(), "Divine Judgment source title is empty");
            }
            248 => {
                // The hidden Indignation Judgment shares the acquired variant's scene.
                let alias = &rows[96];
                ensure!(
                    half(row, 0)? == 280
                        && half(alias, 0)? == 297
                        && menu.word(SPELL_HANDLERS + 280 * 4)? == 0x8eaa48
                        && menu.word(SPELL_HANDLERS + 297 * 4)? == 0x8eaa48,
                    "Indignation Judgment scene/caption identity changed"
                );
                name = caption(word(alias, 16)?)?;
                ensure!(
                    !name.is_empty(),
                    "Indignation Judgment source caption is empty"
                );
            }
            _ => {}
        }
    }
    Ok(NamedText {
        name,
        description: caption(word(row, 12)?)?,
    })
}

pub(crate) fn technique_rows(image: &Image) -> Result<impl Iterator<Item = (u16, &[u8])>> {
    Ok(image
        .slice(TECHNIQUES, NATIVE_COUNT * STRIDE)?
        .chunks_exact(STRIDE)
        .enumerate()
        .skip(1)
        .map(|(index, row)| (index as u16, row)))
}

pub(crate) fn learning_lists(
    image: &Image,
) -> Result<impl Iterator<Item = Result<(PartyCharacterId, &[u8])>>> {
    const LENGTH: usize = 41;
    let rows = image.slice(LEARNING, PartyCharacterId::ALL.len() * LENGTH)?;
    Ok(PartyCharacterId::ALL
        .into_iter()
        .zip(rows.chunks_exact(LENGTH))
        .map(|(owner, row)| {
            let entries = row
                .get(1..1 + usize::from(row[0]))
                .context("technique learning count exceeds source row")?;
            Ok((owner, entries))
        }))
}

pub(crate) fn primary_actions(image: &Image) -> Result<BTreeMap<u16, u16>> {
    let mut actions = BTreeMap::new();
    for (id, row) in technique_rows(image)? {
        let selector = half(row, 0)?;
        actions
            .entry(selector)
            .or_insert(u16::try_from(logical_id(id.into()))?);
    }
    Ok(actions)
}

/// Enemy callbacks and Unison recipes both select the first arte for each action.
pub(crate) fn primary_artes(image: &Image) -> Result<NativeBindings<Entry>> {
    let mut keys = Vec::new();
    for (selector, id) in primary_actions(image)? {
        keys.push((u32::from(selector), logical_key(id.into())?));
    }
    NativeBindings::new(keys)
}

pub(crate) fn spell_handler(image: &Image, selector: u16) -> Result<u32> {
    word(image.slice(SPELL_HANDLERS + u32::from(selector) * 4, 4)?, 0)
}

// A prototype can carry the spell flag without having a release callback.
fn spell_action(image: &Image, row: &[u8]) -> Result<Option<u16>> {
    let selector = half(row, 0)?;
    Ok((selector >= FIRST_SPELL_ACTION
        && word(row, 0x38)? & 0x80 != 0
        && spell_handler(image, selector)? != 0)
        .then_some(selector))
}

pub(crate) fn spell_actions(image: &Image) -> Result<BTreeMap<u16, Key>> {
    let mut actions = BTreeMap::new();
    for (id, row) in technique_rows(image)? {
        if let Some(selector) = spell_action(image, row)? {
            actions.entry(selector).or_insert(source_key(id.into())?);
        }
    }
    Ok(actions)
}

/// A focused resident-effects cook only replaces spells using the resident
/// bank. A full table cook also links casts to their named stored scenes.
pub(crate) fn casts(
    source: &Source,
    library: &Path,
    scenes: Option<&NativeBindings<scene::Definition>>,
) -> Result<BTreeSet<u32>> {
    let image = source.executable.as_ref();
    let spells = battle_projectiles::spells(source)?;
    let mut casts = BTreeSet::new();
    for (native, row) in technique_rows(image)? {
        let Some(selector) = spell_action(image, row)? else {
            continue;
        };
        let release = if let Some(release) = spells.get(&selector) {
            release.clone()
        } else if let Some(scenes) = scenes {
            action::Release::Scene {
                scene: scenes.target(selector.into())?.clone(),
            }
        } else {
            continue;
        };
        let id = logical_id(native.into());
        let key = action::Key::new(logical_key(id)?.as_str())?;
        let execution = action::Execution::Cast {
            release: Box::new(release),
        };
        output::action(library, &key, execution)?;
        casts.insert(id);
    }
    Ok(casts)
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

fn field_use(image: &Image, id: u16) -> Result<Option<TechniqueUse>> {
    // The field menu's eligibility and application switches both index IDs 98..=221.
    if !(98..=221).contains(&id) {
        return Ok(None);
    }
    let index = u32::from(id - 98);
    let target = image.byte(0x5206bc + index)?;
    if target == 5 {
        return Ok(None);
    }
    let case = image.byte(0x5209e0 + index)?;
    let handler = word(image.slice(0x5209a4, 14 * 4)?, usize::from(case) * 4)?;
    // Read the HP recovery percentage. Revivals clear the knockout
    // and ailment flags before applying the percentage.
    let push = match target {
        0 => image.slice(handler, 2)?,
        1 => image
            .slice(handler, 0x25)?
            .windows(5)
            .find(|op| op[2..] == [0x66, 0x48, 0xe8])
            .context("missing party healing loop")?,
        2 | 3 => return Ok(Some(TechniqueUse::Cure { party: target == 3 })),
        4 => image.slice(handler + 0x1e, 2)?,
        _ => anyhow::bail!("unknown field technique target"),
    };
    ensure!(push[0] == 0x6a, "missing field healing percentage");
    let hp = push[1];
    Ok(Some(if target == 4 {
        TechniqueUse::Revive { hp }
    } else {
        TechniqueUse::Recover {
            hp,
            party: target == 1,
        }
    }))
}

fn prerequisite_uses(image: &Image, id: u16, reference: u16) -> Result<u16> {
    // Raine has two additional requirements. Each pairs a new technique
    // ID with a minimum use count for its prerequisite.
    for address in [0x432ebd, 0x432ede] {
        let check = image.slice(address, 22)?;
        if id == u16::from(check[3]) && u32::from(reference) == word(check, 7)? {
            return Ok(u16::from(check[21]));
        }
    }
    Ok(0)
}

fn named_id(row: &[u8], at: usize) -> Result<Option<Key>> {
    let value = half(row, at)? as i16;
    let id = u16::try_from(value).context("negative technique reference")?;
    (id != 0).then(|| source_key(id.into())).transpose()
}

fn references(row: &[u8], at: usize) -> Result<Vec<Key>> {
    Ok([named_id(row, at)?, named_id(row, at + 2)?]
        .into_iter()
        .flatten()
        .collect())
}

fn rules(
    image: &Image,
    rows: &[[u8; STRIDE]],
    id: u16,
    minimum_angel_progress: u32,
) -> Result<(Definition, ArteMenu)> {
    let row = &rows[usize::from(id)];
    let flags = word(row, 0x38)?;
    let parent_uses = half(row, 0x40)?;
    let route = match row[0x17] {
        1 => Some(LearningRoute::Technical),
        2 => Some(LearningRoute::Strike),
        _ => None,
    };
    let successor_alternatives = half(row, 0x2a)? == u16::MAX;
    let first = if successor_alternatives { 0x2c } else { 0x2a };
    let mut prerequisites = Vec::new();
    for at in (first..0x32).step_by(2) {
        let reference = half(row, at)? as i16;
        if reference == 0 {
            continue;
        }
        let reference = u16::try_from(reference).context("negative learning prerequisite")?;
        let any_of = if successor_alternatives {
            let parent = rows
                .get(usize::from(reference))
                .context("learning prerequisite outside native technique table")?;
            references(parent, 0x1a)?
        } else {
            vec![source_key(u32::from(reference))?]
        };
        let minimum_uses = if successor_alternatives {
            parent_uses
        } else {
            prerequisite_uses(image, id, reference)?
        };
        prerequisites.push(LearningPrerequisite {
            any_of,
            minimum_uses,
        });
    }
    let learning = LearningRules {
        route,
        parent: named_id(row, 0x18)?,
        technical_successor: named_id(row, 0x1a)?,
        strike_successor: named_id(row, 0x1c)?,
        parent_uses,
        prerequisites,
        excludes: references(row, 0x32)?,
        minimum_angel_progress,
    };
    let element = match row[0x15] {
        0 => None,
        value => Some(
            *Element::ALL
                .get(usize::from(value - 1))
                .context("invalid technique element")?,
        ),
    };
    // The AI allows extra reach for long-range attacks.
    let range = word(row, 0x3c)? as i32 as f32;
    let action_range = if flags & 2 != 0 && range >= image.double_as_float(0x882eb0)? {
        image.float(0x883ff8)?
    } else {
        range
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
            // Finishers cannot use the shorter incantation.
            fallback_when_idle: flags & 0xa0 == 0x80,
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
        cast_time_adjustment: half(row, 0x3c)? as i16,
        recovery_ticks: half(row, 0x3e)? as i16,
        required_level: half(row, 0x42)?,
    };
    let mut forget_with = Vec::new();
    for at in (0x1e..0x2a).step_by(2) {
        let alternative = half(row, at)?;
        if alternative != 0 {
            ensure!(
                at == 0x1e || !forget_with.is_empty(),
                "inactive forgetting alternatives for technique {id}"
            );
            forget_with.push(source_key(alternative.into())?);
        }
    }
    let menu = ArteMenu {
        rank: row[0x14],
        event_only: row[0x17] == 3,
        forget_with,
        field_use: field_use(image, id)?,
        ..Default::default()
    };
    Ok((rules, menu))
}

fn progression(
    image: &Image,
    rows: &[[u8; STRIDE]],
    variants: &[elemental::Variant],
) -> Result<(Learning, BTreeMap<u16, u32>)> {
    let mut learning = BTreeMap::new();
    // Angel progress gates Ring Whirlwind and Grand Cross. Colette's
    // T/S successors share Ring Whirlwind's nonzero requirement.
    let mut angel_requirements = BTreeMap::from([
        (u16::from(image.byte(0x432e9d)?), 1),
        (
            u16::from(image.byte(0x432ead)?),
            word(image.slice(0x432eb3, 4)?, 0)?,
        ),
    ]);
    for list in learning_lists(image)? {
        let (owner, list) = list?;
        if owner == PartyCharacterId::Colette {
            for &id in list {
                let row = rows
                    .get(usize::from(id))
                    .context("Colette technique outside source table")?;
                for at in [0x1a, 0x1c] {
                    let successor = half(row, at)? as i16;
                    if successor > 0 {
                        angel_requirements.insert(successor as u16, 1);
                    }
                }
            }
        }
        let mut ids: Vec<_> = list.iter().map(|&id| logical_id(id.into())).collect();
        for variant in variants.iter().filter(|v| v.allows(owner)) {
            let id = u32::from(variant.id);
            if ids.contains(&u32::from(variant.base)) && !ids.contains(&id) {
                ids.push(id);
            }
        }
        learning.insert(
            crate::characters::source_key(owner.into())?,
            ids.into_iter().map(logical_key).collect::<Result<_>>()?,
        );
    }
    Ok((learning, angel_requirements))
}

pub(crate) fn cook(
    source: &Source,
    library: &Path,
    audio: &crate::battle_audio::Audio<'_>,
) -> Result<(Learning, battle_martial::Catalogue)> {
    let menu = source.menu()?;
    let martial = battle_martial::read(source)?;
    let scenes = battle_unison::scene_mappings(source, &primary_artes(menu.image)?, &[])?;
    let casts = casts(source, library, Some(&scenes))?;
    let learning = entries(&menu, library, &martial.elemental, |id, key| {
        if !casts.contains(&id) {
            battle_martial::publish(source, library, key, &martial, id.try_into()?, audio)
                .with_context(|| format!("technique action {key}"))?;
        }
        Ok(())
    })?;
    Ok((learning, martial))
}

// The character tables also need the learning lists in each language.
// Action notices are published alongside the English tracks.
pub(crate) fn localized(source: &Source, stage: &Path) -> Result<Learning> {
    let menu = source.menu()?;
    entries(&menu, stage, &elemental::read(menu.image)?, |_, _| Ok(()))
}

fn entries(
    menu: &Menu<'_>,
    library: &Path,
    variants: &[elemental::Variant],
    mut publish: impl FnMut(u32, &action::Key) -> Result<()>,
) -> Result<Learning> {
    let rows = menu
        .image
        .slice(TECHNIQUES, NATIVE_COUNT * STRIDE)?
        .as_chunks::<STRIDE>()
        .0;
    let indices = menu
        .image
        .slice(menu.directory(0x8b88b4)?, NATIVE_COUNT * 3 * 4)?;
    let (learning, angel_requirements) = progression(menu.image, rows, variants)?;
    let bindings = native_bindings()?;
    let mut techniques = BTreeMap::new();
    for id in 1..NATIVE_COUNT as u16 {
        let key = bindings.target(logical_id(id.into()))?;
        let minimum_angel_progress = angel_requirements.get(&id).copied().unwrap_or_default();
        let (rules, options) = rules(menu.image, rows, id, minimum_angel_progress)
            .with_context(|| format!("technique {id}"))?;
        let text = captions(menu, indices, rows, usize::from(id))
            .with_context(|| format!("technique {id}"))?;
        let entry = Entry {
            action: action::Key::new(key.as_str())?,
            skill: None,
            rules,
            menu: options,
            text: serde_json::to_value(text)?,
        };
        ensure!(
            techniques.insert(key.clone(), entry).is_none(),
            "duplicate technique key {key}"
        );
    }
    for variant in variants {
        let base = bindings.target(variant.base.into())?;
        let key = bindings.target(variant.id.into())?;
        let mut entry = techniques
            .get(base)
            .context("missing elemental base technique")?
            .clone();
        entry.rules.element = Some(variant.element);
        entry.rules.required_level = 0;
        entry.rules.learn_on_level_up = false;
        entry.rules.learning = LearningRules::default();
        entry.menu.event_only = true;
        entry.menu.forget_with = vec![key.clone()];
        entry.menu.elemental_uses = variant.uses;
        entry.menu.elemental_base = Some(base.clone());
        entry.action = action::Key::new(key.as_str())?;
        let member = half(&rows[usize::from(variant.base)], 0)?;
        let descriptor = menu.word(MARTIAL_HANDLERS + u32::from(member) * 4)?;
        entry.text["name"] = menu
            .handler_caption(descriptor, variant.title.into())?
            .into();
        ensure!(
            techniques.insert(key.clone(), entry).is_none(),
            "duplicate elemental technique key {key}"
        );
    }
    let skills = battle_scenes::skills(menu.image)?;
    for (id, key) in bindings.iter() {
        let owner = key
            .as_str()
            .strip_prefix("battle/artes/")
            .context("native arte owner")?;
        ensure!(
            !owner.contains('/'),
            "native arte must occupy one owner directory"
        );
        let entry = techniques
            .get_mut(key)
            .with_context(|| format!("missing native arte {key}"))?;
        entry.skill = skills.by_arte.get(&id).cloned();
        output::resource(library, key, entry)?;
        publish(id, &entry.action)?;
    }
    output::json(&library.join(arte::document::BINDINGS), &bindings)?;
    Ok(learning)
}
