//! Decode native EX choices and compound recipes into named skills.
use crate::prelude::*;
use crate::text::decode;
use resonance_content::{
    characters::CharacterBound,
    ex_skills::{self, Character, Combination, Skill},
    menu::Caption,
    menu_data::{ExActivation, ExCaption, ExStat, ExStatBonus, ExTendency},
    overworld::PartyCharacter,
};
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
        _ => bail!("unsupported EX stat selector {id}"),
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
                _ => bail!("unknown EX action button {id}"),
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
        labels: serde_json::to_value(captions! {
            label;
            5 => [accuracy], 9 => [attack], 4 => [defense], 6 => [evasion],
            21 => [gem_empty], 20 => [gem_level], 19 => [gem_max], 0 => [hp],
            7 => [intelligence, luck], 25 => [no], 23 => [replace_gem], 22 => [set_gem],
            2 => [slash, thrust], 17 => [title], 1 => [tp], 24 => [yes],
        }?)?,
        activation_labels: serde_json::to_value(captions! {
            label;
            11 => [constant, chance, battle_end, other],
        }?)?,
    })
}

fn definitions(
    menu: &Menu<'_>,
    bindings: &NativeBindings<Skill>,
    save_point: u16,
) -> Result<BTreeMap<ex_skills::Key, Skill>> {
    let definitions = menu.image.rows::<20>(0x8e1208, 166)?;
    let text = |id| caption(menu, 0x8cb8a4, id);

    (half(&definitions[0], 16)? == 0).require("empty EX slot contributes technique drift")?;
    let mut skills = BTreeMap::new();
    for (id, key) in bindings.iter() {
        let row = lookup!(definitions[id as usize] => "EX skill outside native definitions")?;
        (id > 0 && word(row, 0)? == id)
            .require_with(|| format!("unsupported EX definition {id}"))?;
        let mut bonuses = Vec::new();
        for &[selector, percent] in row[12..16].as_chunks::<2>().0 {
            if [selector, percent] != [0, 0] {
                (percent > 0).require_with(|| format!("zero EX stat bonus for {id}"))?;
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
            other => bail!("unsupported EX tendency {other} in skill {id}"),
        };
        let activation = match row[19] {
            0 => ExActivation::Constant,
            1 => ExActivation::Chance,
            2 => ExActivation::BattleEnd,
            3 => ExActivation::Other,
            other => bail!("unsupported EX activation {other} in skill {id}"),
        };
        let skill = Skill {
            effects: resonance_content::menu_data::ExEffect::try_from(u8::try_from(id)?)
                .ok()
                .into_iter()
                .collect(),
            text: Caption::Ready(ExCaption {
                name: text(word(row, 4)?)?,
                description: decode(&text(word(row, 8)?)?, 9)?,
            }),
            stat_bonuses: bonuses,
            save_point_tp_cost: (id == u32::from(save_point)).then_some(1),
            tendency,
            activation,
            combinations: Vec::new(),
        };
        declare!(skills, key.clone() => skill, "duplicate EX key {key}");
    }

    Ok(skills)
}

pub(crate) type NativeSkills = BTreeMap<PartyCharacter, Character>;

pub(crate) fn cook(library: &Path, menu: &Menu<'_>) -> Result<NativeSkills> {
    let image = menu.image;
    instruction!(image, 0x48e1ab, "Steam personal EX initializer changed";
        [0xc7, 0x45, 0xec] => _: u16, [] => save_point: u16);
    let choices = image.rows::<16>(0x8e0a70, 9)?;
    let recipes = image.rows::<196>(0x8e0b00, 9)?;
    let bindings = authoring::native_bindings::<Skill, ExSkillId>()?;
    let mut skills = definitions(menu, &bindings, save_point)?;
    let mut characters = BTreeMap::new();
    let mut native_compounds = BTreeMap::new();
    let mut referenced = BTreeSet::new();
    for (index, (choice, recipe)) in choices.iter().zip(recipes).enumerate() {
        let character = PartyCharacter::try_from(index as u8 + 1)?;
        let owner = crate::characters::source_key(character as u32)?;
        (word(recipe, 0)? == 24).require("invalid compound EX skill count")?;
        let allowed: BTreeSet<_> = choice.iter().copied().collect();
        (allowed.len() == 16).require_with(|| format!("duplicate EX choice for {character:?}"))?;
        (allowed.iter().any(|&id| u16::from(id) == save_point)
            == (character == PartyCharacter::Raine))
            .require("save-point TP skill does not match its caster")?;
        let mut levels = BTreeMap::new();
        for (level, row) in choice.as_chunks::<4>().0.iter().enumerate() {
            let names = read_rows(row, |&id| {
                referenced.insert(u32::from(id));
                let key = bindings.target(u32::from(id))?;
                skills[key]
                    .tendency
                    .is_some()
                    .require_with(|| format!("EX choice {id} has no tendency"))?;
                Ok(key.clone())
            })?;
            levels.insert(level as u8 + 1, names.try_into().unwrap());
        }
        let mut compounds = Vec::new();
        let mut distinct = BTreeSet::new();
        for row in recipe[4..].as_chunks::<8>().0 {
            let id = u32::from(half(row, 0)?);
            distinct
                .insert(id)
                .require_with(|| format!("duplicate compound EX skill {id}"))?;
            referenced.insert(id);
            let key = bindings.target(id)?;
            let count = usize::from(half(row, 2)?);
            (2..=4)
                .contains(&count)
                .require("invalid compound EX requirements")?;
            native!(selected = &row[4..4 + count] =>
                selected.iter().all(|id| allowed.contains(id))
                    && selected.iter().collect::<BTreeSet<_>>().len() == count,
                "invalid compound EX requirements for {character:?}");
            let requires = read_rows(selected.iter(), |&id| {
                bindings.target(u32::from(id)).cloned()
            })?;
            let skill = lookup!(mut skills[key] => "missing named compound EX skill")?;
            skill
                .tendency
                .is_none()
                .require_with(|| format!("compound EX skill {id} has a tendency"))?;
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
    (referenced == bindings.iter().map(|(id, _)| id).collect())
        .require("EX names do not cover source skills")?;

    library.family(skills)?;
    library.save("bindings/ex-skills.jsonc", &bindings)?;
    library.save(Skill::BINDINGS, &native_compounds)?;
    library.save(ex_skills::PATH, &configuration(menu)?)?;
    Ok(characters)
}
