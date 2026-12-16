//! EX choices and compound recipes directly into the named asset document.
use crate::{dol, output, text};
use anyhow::{Context, Result, ensure};
use resonance_content::characters::CharacterBound;
use resonance_content::{
    ex_skills::{self, Character, Combination, Skill},
    menu_data::{ExActivation, ExCaption, ExStat, ExStatBonus, ExTendency},
    overworld::PartyCharacter,
    resources::NativeBindings,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
};
use symphonia_constants::{ExSkillId, KnownId};

pub fn cook(destination: &crate::Destination) -> Result<()> {
    let extracted = destination.extraction()?;
    let exe = fs::read(extracted.join("disc1/sys/main.dol"))?;
    let document = convert(&exe)?;
    let bindings = crate::authoring::native_bindings::<Skill, ExSkillId>()?;
    output::Publication::default()
        .family(document.skills)?
        .write(
            destination,
            [
                output::json_file("bindings/ex-skills.jsonc", &bindings)?,
                output::json_file(Skill::BINDINGS, &document.compounds)?,
                output::json_file(ex_skills::PATH, &document.configuration)?,
            ],
        )
}

pub(crate) fn source_key(id: u32) -> Result<ex_skills::Key> {
    crate::authoring::source_key(ExSkillId::try_from(u16::try_from(id)?)?)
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

pub(crate) struct NativeSkills {
    pub skills: BTreeMap<ex_skills::Key, Skill>,
    pub characters: BTreeMap<PartyCharacter, Character>,
    pub compounds: BTreeMap<resonance_content::characters::Key, NativeBindings<Skill>>,
    pub configuration: ex_skills::Configuration,
}
impl NativeSkills {
    pub fn compounds(&self, owner: PartyCharacter) -> Result<&NativeBindings<Skill>> {
        self.compounds
            .get(&crate::characters::source_key(owner as u32)?)
            .context("missing native compound bindings")
    }
}

pub(crate) fn convert(exe: &[u8]) -> Result<NativeSkills> {
    let definitions = dol::slice(exe, 0x80209544, 166 * 20)?;
    ensure!(
        dol::u16(definitions, 16)? == 0,
        "empty EX slot contributes technique drift"
    );
    // Raine's Personal skill reduces field healing at save points to one TP.
    let save_point = dol::u16(dol::slice(exe, 0x8018d1f0, 18)?, 6)?;
    let mut skills = BTreeMap::new();
    for native in ExSkillId::ALL {
        let id = native.value();
        let key = source_key(id)?;
        let row = definitions
            .get(id as usize * 20..id as usize * 20 + 20)
            .context("EX skill outside native definitions")?;
        ensure!(
            id > 0 && dol::u32(row, 0)? == id,
            "unsupported EX definition {id}"
        );
        let bonuses = row[12..16]
            .as_chunks::<2>()
            .0
            .iter()
            .filter(|&&b| b != [0, 0])
            .map(|b| {
                ensure!(b[1] > 0, "zero EX stat bonus for {id}");
                Ok(ExStatBonus {
                    stat: stat(b[0])?,
                    percent: b[1],
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let tendency = match dol::u16(row, 16)? as i16 {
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
                name: text::string(exe, dol::u32(row, 4)?)?,
                description: text::decode(&text::string(exe, dol::u32(row, 8)?)?, 9)?,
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

    let choices = dol::slice(exe, 0x80208dd0, 9 * 16)?;
    let recipes = dol::slice(exe, 0x80208e60, 9 * 196)?;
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
        ensure!(
            dol::u32(recipe, 0)? == 24,
            "invalid compound EX skill count"
        );
        let allowed: BTreeSet<_> = choice.iter().copied().collect();
        ensure!(allowed.len() == 16, "duplicate EX choice for {character:?}");
        ensure!(
            allowed.iter().any(|&id| u16::from(id) == save_point) == (index == 3),
            "save-point TP skill does not match its caster"
        );
        let mut levels = BTreeMap::new();
        for (level, row) in choice.as_chunks::<4>().0.iter().enumerate() {
            let names = row
                .iter()
                .map(|&id| {
                    referenced.insert(u32::from(id));
                    let key = source_key(u32::from(id))?;
                    ensure!(
                        skills[&key].tendency.is_some(),
                        "EX choice {id} has no tendency"
                    );
                    Ok(key)
                })
                .collect::<Result<Vec<_>>>()?;
            levels.insert(level as u8 + 1, names.try_into().unwrap());
        }
        let mut compounds = BTreeMap::new();
        let mut distinct = BTreeSet::new();
        for (local_id, row) in recipe[4..].as_chunks::<8>().0.iter().enumerate() {
            let id = u32::from(dol::u16(row, 0)?);
            ensure!(distinct.insert(id), "duplicate compound EX skill {id}");
            referenced.insert(id);
            let key = source_key(id)?;
            let count = usize::from(dol::u16(row, 2)?);
            ensure!((2..=4).contains(&count), "invalid compound EX requirements");
            let selected = &row[4..4 + count];
            ensure!(
                selected.iter().all(|id| allowed.contains(id))
                    && selected.iter().collect::<BTreeSet<_>>().len() == count,
                "invalid compound EX requirements for {character:?}"
            );
            let requires = selected
                .iter()
                .map(|&id| source_key(u32::from(id)))
                .collect::<Result<Vec<_>>>()?;
            let skill = skills
                .get_mut(&key)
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
                existing
                    .characters
                    .insert(crate::characters::source_key(character as u32)?);
            } else {
                skill.combinations.push(Combination {
                    characters: [crate::characters::source_key(character as u32)?].into(),
                    requires,
                });
            }
            compounds.insert(local_id as u32, key);
        }
        let selected = compounds.values().cloned().collect();
        native_compounds.insert(
            crate::characters::source_key(character as u32)?,
            NativeBindings::new(compounds)?,
        );
        characters.insert(
            character,
            Character {
                levels,
                compounds: selected,
            },
        );
    }
    ensure!(
        referenced == ExSkillId::ALL.iter().map(|id| id.value()).collect(),
        "EX names do not cover source skills"
    );

    let source_labels = text::table::<19>(exe, 0x801ab080)?;
    let mut labels = BTreeMap::new();
    for (index, name) in [
        "title",
        "hp",
        "tp",
        "slash",
        "thrust",
        "defense",
        "accuracy",
        "evasion",
        "intelligence",
        "luck",
        "attack",
        "",
        "",
        "",
        "",
        "set_gem",
        "replace_gem",
        "yes",
        "no",
    ]
    .into_iter()
    .enumerate()
    {
        if !name.is_empty() {
            labels.insert(name, source_labels[index].clone());
        }
    }
    for (name, address) in [
        ("gem_max", 0x8035d658),
        ("gem_level", 0x8035d65c),
        ("gem_empty", 0x8035d664),
    ] {
        labels.insert(name, text::string(exe, address)?);
    }
    Ok(NativeSkills {
        skills,
        characters,
        compounds: native_compounds,
        configuration: ex_skills::Configuration {
            gem_items: [40, 41, 42, 43, 496]
                .map(crate::items::source_key)
                .into_iter()
                .collect::<Result<Vec<_>>>()?
                .try_into()
                .unwrap(),
            labels: serde_json::to_value(labels)?,
            activation_labels: serde_json::json!({
                "constant": source_labels[11], "chance": source_labels[12],
                "battle_end": source_labels[13], "other": source_labels[14],
            }),
        },
    })
}
