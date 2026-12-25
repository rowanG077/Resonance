//! Decode native EX choices and compound recipes into named skills.
use crate::{
    pe::{half, word},
    text::Menu,
};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    characters::CharacterBound,
    ex_skills::{self, Character, Combination, Skill},
    menu_data::{ExActivation, ExCaption, ExStat, ExStatBonus, ExTendency},
    overworld::PartyCharacter,
    resources::NativeBindings,
};
use resonance_importer::{authoring, decode_menu_text, output};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use symphonia_constants::{ExSkillId, ItemId};

pub(crate) fn source_key(id: u32) -> Result<ex_skills::Key> {
    authoring::source_key(ExSkillId::try_from(u16::try_from(id)?)?)
}

fn stat(id: u8) -> Result<ExStat> {
    Ok(match id {
        1 => ExStat::Strength,
        2 => ExStat::Defense,
        3 => ExStat::Accuracy,
        4 => ExStat::Evasion,
        5 => ExStat::MaxHp,
        6 => ExStat::MaxTp,
        7 => ExStat::Luck,
        8 => ExStat::Intelligence,
        _ => anyhow::bail!("unsupported EX stat selector {id}"),
    })
}

fn caption(menu: &Menu<'_>, directory: u32, index: u32) -> Result<String> {
    let id = menu.word(menu.directory(directory)? + index * 4)?;
    if id == 0 {
        return Ok(String::new());
    }
    menu.bank
        .menu_with_buttons(id, encoding_rs::WINDOWS_1252, |id| {
            Ok(match id {
                8 => 6,
                23 => 23,
                _ => anyhow::bail!("unknown EX action button {id}"),
            })
        })
}

fn configuration(menu: &Menu<'_>) -> Result<ex_skills::Configuration> {
    let label = |id| caption(menu, 0x8cb88c, id);
    Ok(ex_skills::Configuration {
        gem_items: [
            authoring::source_key(ItemId::EXGemLv1)?,
            authoring::source_key(ItemId::EXGemLv2)?,
            authoring::source_key(ItemId::EXGemLv3)?,
            authoring::source_key(ItemId::EXGemLv4)?,
            authoring::source_key(ItemId::EXGemMax)?,
        ],
        labels: serde_json::json!({
            "accuracy": label(5)?,
            "attack": label(9)?,
            "defense": label(4)?,
            "evasion": label(6)?,
            "gem_empty": label(21)?,
            "gem_level": label(20)?,
            "gem_max": label(19)?,
            "hp": label(0)?,
            "intelligence": label(7)?,
            "luck": label(8)?,
            "no": label(25)?,
            "replace_gem": label(23)?,
            "set_gem": label(22)?,
            "slash": label(2)?,
            "thrust": label(3)?,
            "title": label(17)?,
            "tp": label(1)?,
            "yes": label(24)?,
        }),
        activation_labels: serde_json::json!({
            "constant": label(11)?, "chance": label(12)?,
            "battle_end": label(13)?, "other": label(14)?,
        }),
    })
}

fn definitions(
    menu: &Menu<'_>,
    bindings: &NativeBindings<Skill>,
    save_point: u16,
) -> Result<BTreeMap<ex_skills::Key, Skill>> {
    let definitions = menu.image.slice(0x8e1208, 166 * 20)?;
    let text = |id| caption(menu, 0x8cb8a4, id);

    ensure!(
        half(definitions, 16)? == 0,
        "empty EX slot contributes technique drift"
    );
    let mut skills = BTreeMap::new();
    for (id, key) in bindings.iter() {
        let row = definitions
            .get(id as usize * 20..id as usize * 20 + 20)
            .context("EX skill outside native definitions")?;
        ensure!(
            id > 0 && word(row, 0)? == id,
            "unsupported EX definition {id}"
        );
        let mut bonuses = Vec::new();
        for &[selector, percent] in row[12..16].as_chunks::<2>().0 {
            if [selector, percent] != [0, 0] {
                ensure!(percent > 0, "zero EX stat bonus for {id}");
                bonuses.push(ExStatBonus {
                    stat: stat(selector)?,
                    percent,
                });
            }
        }
        let tendency = match half(row, 16)? as i16 {
            -1 => Some(ExTendency::Technical),
            0 => None,
            1 => Some(ExTendency::Strike),
            other => anyhow::bail!("unsupported EX tendency {other} in skill {id}"),
        };
        let activation = match row[19] {
            0 => ExActivation::Constant,
            1 => ExActivation::Chance,
            2 => ExActivation::BattleEnd,
            3 => ExActivation::Other,
            other => anyhow::bail!("unsupported EX activation {other} in skill {id}"),
        };
        let skill = Skill {
            effects: resonance_content::menu_data::ExEffect::try_from(u8::try_from(id)?)
                .ok()
                .into_iter()
                .collect(),
            text: serde_json::to_value(ExCaption {
                name: text(word(row, 4)?)?,
                description: decode_menu_text(&text(word(row, 8)?)?, 9)?,
            })?,
            stat_bonuses: bonuses,
            save_point_tp_cost: (id == u32::from(save_point)).then_some(1),
            tendency,
            activation,
            combinations: Vec::new(),
        };
        ensure!(
            skills.insert(key.clone(), skill).is_none(),
            "duplicate EX key {key}"
        );
    }

    Ok(skills)
}

pub(crate) type NativeSkills = BTreeMap<PartyCharacter, Character>;

pub(crate) fn cook(library: &Path, menu: &Menu<'_>) -> Result<NativeSkills> {
    let image = menu.image;
    let personal = image.slice(0x48e1ab, 7)?;
    ensure!(
        personal[..3] == [0xc7, 0x45, 0xec],
        "Steam personal EX initializer changed"
    );
    let save_point = half(personal, 5)?;
    let choices = image.slice(0x8e0a70, 9 * 16)?;
    let recipes = image.slice(0x8e0b00, 9 * 196)?;
    let bindings = authoring::native_bindings::<Skill, ExSkillId>()?;
    let mut skills = definitions(menu, &bindings, save_point)?;
    let mut characters = BTreeMap::new();
    let mut native_compounds = BTreeMap::new();
    let mut referenced = BTreeSet::new();
    for (index, (choice, recipe)) in choices
        .as_chunks::<16>()
        .0
        .iter()
        .zip(recipes.as_chunks::<196>().0)
        .enumerate()
    {
        let character = PartyCharacter::try_from(index as u8 + 1)?;
        let owner = crate::characters::source_key(character as u32)?;
        ensure!(word(recipe, 0)? == 24, "invalid compound EX skill count");
        let allowed: BTreeSet<_> = choice.iter().copied().collect();
        ensure!(allowed.len() == 16, "duplicate EX choice for {character:?}");
        ensure!(
            allowed.iter().any(|&id| u16::from(id) == save_point)
                == (character == PartyCharacter::Raine),
            "save-point TP skill does not match its caster"
        );
        let mut levels = BTreeMap::new();
        for (level, row) in choice.as_chunks::<4>().0.iter().enumerate() {
            let names = row
                .iter()
                .map(|&id| {
                    referenced.insert(u32::from(id));
                    let key = bindings.target(u32::from(id))?;
                    ensure!(
                        skills[key].tendency.is_some(),
                        "EX choice {id} has no tendency"
                    );
                    Ok(key.clone())
                })
                .collect::<Result<Vec<_>>>()?;
            levels.insert(level as u8 + 1, names.try_into().unwrap());
        }
        let mut compounds = Vec::new();
        let mut distinct = BTreeSet::new();
        for row in recipe[4..].as_chunks::<8>().0 {
            let id = u32::from(half(row, 0)?);
            ensure!(distinct.insert(id), "duplicate compound EX skill {id}");
            referenced.insert(id);
            let key = bindings.target(id)?;
            let count = usize::from(half(row, 2)?);
            ensure!((2..=4).contains(&count), "invalid compound EX requirements");
            let selected = &row[4..4 + count];
            ensure!(
                selected.iter().all(|id| allowed.contains(id))
                    && selected.iter().collect::<BTreeSet<_>>().len() == count,
                "invalid compound EX requirements for {character:?}"
            );
            let requires = selected
                .iter()
                .map(|&id| bindings.target(u32::from(id)).cloned())
                .collect::<Result<Vec<_>>>()?;
            let skill = skills
                .get_mut(key)
                .context("missing named compound EX skill")?;
            ensure!(
                skill.tendency.is_none(),
                "compound EX skill {id} has a tendency"
            );
            if let Some(existing) = skill
                .combinations
                .iter_mut()
                .find(|c| c.requires == requires)
            {
                existing.characters.insert(owner.clone());
            } else {
                skill.combinations.push(Combination {
                    characters: [owner.clone()].into(),
                    requires,
                });
            }
            compounds.push(key.clone());
        }
        let entries = compounds
            .iter()
            .enumerate()
            .map(|(i, key)| (i as u32, key.clone()));
        native_compounds.insert(owner, NativeBindings::new(entries)?);
        characters.insert(character, Character { levels, compounds });
    }
    ensure!(
        referenced == bindings.iter().map(|(id, _)| id).collect(),
        "EX names do not cover source skills"
    );

    output::family(library, skills)?;
    output::json(&library.join("bindings/ex-skills.jsonc"), &bindings)?;
    output::json(&library.join(Skill::BINDINGS), &native_compounds)?;
    output::json(&library.join(ex_skills::PATH), &configuration(menu)?)?;
    Ok(characters)
}
