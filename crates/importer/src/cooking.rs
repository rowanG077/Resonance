//! Native meals and ingredient lists directly into named, editable recipes.
use crate::{dol, output, text};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    cooking::{self, Cook, Group, Icon, Ingredient, Preferences, Recipe, Selection},
    menu_data::MealEffect,
};
use std::collections::{BTreeMap, BTreeSet};
use symphonia_constants::RecipeId;

const RECIPES: u32 = 0x80215b0c;
const RECIPE_COUNT: usize = 24;
const GROUP_LISTS: u32 = 0x8021597c;
const GROUP_NAMES: u32 = 0x802159fc;
const EFFECTS: u32 = 0x80215a7c;
const LIKES: u32 = 0x80215ac4;
const DISLIKES: u32 = 0x80215ae8;
const LABELS: u32 = 0x80199e3c;

pub fn cook(destination: &crate::Destination) -> Result<()> {
    cook_with_menu(
        destination,
        &crate::menu_sprites::read(destination.extraction()?)?,
    )
}

fn ingredients(bytes: &[u8]) -> Result<Vec<u16>> {
    let count = usize::from(dol::u16(bytes, 0)?);
    let end = 2usize
        .checked_add(count * 2)
        .context("ingredient count overflow")?;
    Ok(bytes
        .get(2..end)
        .context("recipe ingredient count exceeds fixed slots")?
        .as_chunks::<2>()
        .0
        .iter()
        .map(|row| u16::from_be_bytes([row[0], row[1]]))
        .collect())
}

fn item_name(id: u16) -> Result<resonance_content::items::Key> {
    crate::items::source_key(u32::from(id))
}

fn item_list(exe: &[u8], address: u32) -> Result<Vec<u16>> {
    ensure!(address != 0, "null cooking item list");
    let count = (dol::u16(dol::slice(exe, address, 2)?, 0)? as i16).max(0) as usize;
    Ok(dol::slice(exe, address + 2, count * 2)?
        .as_chunks::<2>()
        .0
        .iter()
        .map(|row| u16::from_be_bytes([row[0], row[1]]))
        .collect())
}

fn lists(exe: &[u8], address: u32, count: usize) -> Result<Vec<Vec<u16>>> {
    dol::slice(exe, address, count * 4)?
        .as_chunks::<4>()
        .0
        .iter()
        .map(|row| item_list(exe, dol::u32(row, 0)?))
        .collect()
}

fn named_ingredient(id: u16, from: u8, through: u8, groups: &[String]) -> Result<Ingredient> {
    let (item, any) = match id {
        1..30000 => (Some(item_name(id)?), None),
        30000..30032 => (
            None,
            Some(cooking::GroupKey::new(format!(
                "cooking/groups/{}",
                groups[usize::from(id - 30000)]
            ))?),
        ),
        _ => anyhow::bail!("unsupported cooking ingredient {id}"),
    };
    if from == 0 && through == 8 && any.is_none() {
        Ok(Ingredient::Item(item.unwrap()))
    } else {
        Ok(Ingredient::Selection(Selection {
            item,
            any,
            from_mastery: from,
            through_mastery: through,
        }))
    }
}

#[derive(Clone)]
struct Grade {
    effects: Vec<MealEffect>,
    recovery: u8,
    extras: Vec<u16>,
}

fn grade(bytes: &[u8; 24]) -> Result<Grade> {
    let mask = dol::u32(bytes, 0)?;
    ensure!(
        mask & !0xfff == 0,
        "unsupported cooking effect bits {mask:#x}"
    );
    Ok(Grade {
        effects: MealEffect::ALL
            .into_iter()
            .enumerate()
            .filter_map(|(bit, effect)| (mask & (1 << bit) != 0).then_some(effect))
            .collect(),
        recovery: (dol::u16(bytes, 4)? as i16).try_into()?,
        extras: ingredients(&bytes[6..])?,
    })
}

// Preserve the order of three mastery lists while merging repeated ingredients.
fn merge_extras(grades: &[Grade; 3]) -> Vec<(u16, u8)> {
    fn visit(
        lists: &[Vec<u16>; 3],
        at: [usize; 3],
        cache: &mut BTreeMap<[usize; 3], Vec<(u16, u8)>>,
    ) -> Vec<(u16, u8)> {
        if let Some(found) = cache.get(&at) {
            return found.clone();
        }
        let mut best: Option<Vec<(u16, u8)>> = None;
        for i in 0..3 {
            let Some(&value) = lists[i].get(at[i]) else {
                continue;
            };
            let mut next = at;
            let mut mask = 0;
            for j in 0..3 {
                if lists[j].get(at[j]) == Some(&value) {
                    next[j] += 1;
                    mask |= 1 << j;
                }
            }
            let mut result = vec![(value, mask)];
            result.extend(visit(lists, next, cache));
            if best
                .as_ref()
                .is_none_or(|current| result.len() < current.len())
            {
                best = Some(result);
            }
        }
        let result = best.unwrap_or_default();
        cache.insert(at, result.clone());
        result
    }
    let lists = std::array::from_fn(|i| {
        grades[i]
            .extras
            .iter()
            .copied()
            .filter(|&id| id != 0)
            .collect()
    });
    visit(&lists, [0; 3], &mut BTreeMap::new())
}

pub(crate) fn source_key(id: u32) -> Result<cooking::Key> {
    crate::authoring::source_key(RecipeId::try_from(u16::try_from(id)?)?)
}
pub(crate) fn cook_with_menu(
    destination: &crate::Destination,
    menu: &crate::menu_sprites::MenuSource,
) -> Result<()> {
    let exe = &menu.exe;
    let group_names: Vec<String> =
        serde_json::from_str(include_str!("ingredient-group-names.json"))?;
    ensure!(
        RecipeId::ALL.len() == RECIPE_COUNT && group_names.len() == 32,
        "cooking names do not cover source tables"
    );
    let mut recipes = BTreeMap::new();
    let mut used_groups = BTreeSet::new();
    for (id, row) in dol::slice(exe, RECIPES, RECIPE_COUNT * 700)?
        .as_chunks::<700>()
        .0
        .iter()
        .enumerate()
    {
        let required = ingredients(&row[8..16])?
            .into_iter()
            .map(|value| {
                if (30000..30032).contains(&value) {
                    used_groups.insert(usize::from(value - 30000));
                }
                named_ingredient(value, 0, 8, &group_names)
            })
            .collect::<Result<Vec<_>>>()?;
        let mut cooks = BTreeMap::new();
        let mut recipe_effects = None;
        for (member, source) in row[16..].as_chunks::<76>().0.iter().enumerate() {
            let grades: [Grade; 3] = source[4..]
                .as_chunks::<24>()
                .0
                .iter()
                .map(grade)
                .collect::<Result<Vec<_>>>()?
                .try_into()
                .map_err(|_| anyhow::anyhow!("recipe has wrong mastery grade count"))?;
            let effects = &grades[0].effects;
            ensure!(
                grades.iter().all(|grade| &grade.effects == effects),
                "recipe has differing effects between mastery grades"
            );
            if let Some(previous) = &recipe_effects {
                ensure!(
                    previous == effects,
                    "recipe has differing effects between cooks"
                );
            } else {
                recipe_effects = Some(effects.clone());
            }
            let mut extras = Vec::new();
            for (value, mask) in merge_extras(&grades) {
                if (30000..30032).contains(&value) {
                    used_groups.insert(usize::from(value - 30000));
                }
                let mut grade = 0;
                while grade < 3 {
                    if mask & (1 << grade) == 0 {
                        grade += 1;
                        continue;
                    }
                    let start = grade;
                    while grade < 3 && mask & (1 << grade) != 0 {
                        grade += 1;
                    }
                    extras.push(named_ingredient(
                        value,
                        start * 3,
                        grade * 3 - 1,
                        &group_names,
                    )?);
                }
            }
            cooks.insert(
                crate::characters::source_key(member as u32 + 1)?,
                Cook {
                    stars: dol::u16(source, 0)?.try_into()?,
                    recovery: grades.map(|grade| grade.recovery),
                    extras,
                },
            );
        }
        let recipe = Recipe {
            icon: Some(menu.icon(resonance_content::menu::Sprite::Recipes, id)?),
            order: id as i32,
            text: serde_json::json!({
                "name": text::string(exe, dol::u32(row, 0)?)?,
                "description": text::string(exe, dol::u32(row, 4)?)?,
            }),
            effects: recipe_effects.context("recipe has no cooks")?,
            required,
            cooks,
        };
        ensure!(
            recipes.insert(source_key(id as u32)?, recipe).is_none(),
            "duplicate recipe name"
        );
    }

    let source_group_lists = lists(exe, GROUP_LISTS, 32)?;
    let source_group_names = dol::slice(exe, GROUP_NAMES, 32 * 4)?;
    let source_icons = dol::slice(exe, 0x80199e68, 32)?;
    let mut groups = BTreeMap::new();
    for id in used_groups {
        let name = text::string(exe, dol::u32(source_group_names, id * 4)?)?;
        groups.insert(
            cooking::GroupKey::new(format!("cooking/groups/{}", group_names[id]))?,
            Group {
                name: serde_json::to_value(name)?,
                icon: Icon::from_index(source_icons[id])?,
                items: source_group_lists[id]
                    .iter()
                    .map(|&item| item_name(item))
                    .collect::<Result<Vec<_>>>()?,
            },
        );
    }
    let likes = lists(exe, LIKES, 9)?;
    let dislikes = lists(exe, DISLIKES, 9)?;
    let mut preferences = BTreeMap::new();
    for (id, (likes, dislikes)) in likes.into_iter().zip(dislikes).enumerate() {
        if likes.is_empty() && dislikes.is_empty() {
            continue;
        }
        preferences.insert(
            crate::characters::source_key(id as u32 + 1)?,
            Preferences {
                likes: likes
                    .into_iter()
                    .map(item_name)
                    .collect::<Result<Vec<_>>>()?,
                dislikes: dislikes
                    .into_iter()
                    .map(item_name)
                    .collect::<Result<Vec<_>>>()?,
            },
        );
    }
    let mut labels = BTreeMap::new();
    for (id, name) in [
        "cook",
        "required",
        "additional",
        "success",
        "failure",
        "no_effect",
        "missing",
        "full",
        "unknown",
        "result_join",
    ]
    .into_iter()
    .enumerate()
    {
        labels.insert(name, text::pointer(exe, LABELS + (id as u32 + 1) * 4)?);
    }
    labels.insert("locked", text::string(exe, 0x80199e88)?);
    let effect_names = MealEffect::ALL
        .into_iter()
        .enumerate()
        .map(|(id, effect)| {
            Ok((
                effect,
                serde_json::to_value(text::pointer(exe, EFFECTS + id as u32 * 4)?)?,
            ))
        })
        .collect::<Result<BTreeMap<_, _>>>()?;
    let bonus_id = dol::u16(dol::slice(exe, 0x8018d1f4, 2)?, 0)?;
    let configuration = cooking::Configuration {
        preferences,
        bonus_skill: Some(crate::ex_skills::source_key(u32::from(bonus_id))?),
        affinity_owner: Some(crate::characters::source_key(1)?),
        labels: serde_json::to_value(labels)?,
        effect_names,
    };
    let bindings = crate::authoring::native_bindings::<Recipe, RecipeId>()?;
    output::Publication::default()
        .family(recipes)?
        .family(groups)?
        .write(
            destination,
            [
                output::json_file("bindings/recipes.jsonc", &bindings)?,
                output::json_file(cooking::PATH, &configuration)?,
            ],
        )
}
