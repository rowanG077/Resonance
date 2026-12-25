//! Native meals and ingredient lists directly into named, editable recipes.
use crate::{menu_art::Atlas, pe, source::Source};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    cooking::{self, Cook, Group, Icon, Ingredient, Preferences, Recipe, Selection},
    items,
    menu::Sprite,
    menu_data::MealEffect,
};
use resonance_importer::{authoring, output};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
use symphonia_constants::RecipeId;

const RECIPES: u32 = 0x8c76b0;
const RECIPE_COUNT: usize = 24;
const GROUP_LISTS: u32 = 0x8c6c30;
const GROUP_NAMES: u32 = 0x8c7060;
const EFFECTS: u32 = 0x8c7200;
const LIKES: u32 = 0x8c6d0c;
const DISLIKES: u32 = 0x8c6d30;
const LABELS: u32 = 0x8cb850;

fn item_list(image: &pe::Image, address: u32) -> Result<Vec<items::Key>> {
    // These three authored empty preferences live in the PE's zero-filled tail.
    if [0x1c30d5c, 0x1c30dd0, 0x1c30dd4].contains(&address) {
        ensure!(
            image.is_zero_initialized(address, 2)?,
            "empty preference is not zero-initialized"
        );
        return Ok(Vec::new());
    }
    ensure!(address != 0, "null cooking item list");
    let count = (pe::half(image.slice(address, 2)?, 0)? as i16).max(0) as usize;
    image
        .slice(address + 2, count * 2)?
        .as_chunks::<2>()
        .0
        .iter()
        .map(|row| crate::items::source_key(u32::from(u16::from_le_bytes(*row))))
        .collect()
}

fn ingredients(bytes: &[u8]) -> Result<Vec<u16>> {
    let count = usize::from(pe::half(bytes, 0)?);
    Ok(bytes
        .get(2..2 + count * 2)
        .context("recipe ingredient count exceeds fixed slots")?
        .as_chunks::<2>()
        .0
        .iter()
        .map(|row| u16::from_le_bytes(*row))
        .collect())
}

// Find the shortest ordered list covering all three mastery grades. A repeated
// ingredient can occur more than once in a single grade, so merge only matching
// heads. Each recursive call holds suffixes of the same three original lists.
fn merge_extras(
    lists: [&[u16]; 3],
    cache: &mut BTreeMap<[usize; 3], Vec<(u16, u8)>>,
) -> Vec<(u16, u8)> {
    let lengths = lists.map(<[u16]>::len);
    if let Some(found) = cache.get(&lengths) {
        return found.clone();
    }
    let result = lists
        .iter()
        .filter_map(|list| list.first())
        .map(|&value| {
            let mut next = lists;
            let mut mask = 0;
            for (index, list) in next.iter_mut().enumerate() {
                if list.first() == Some(&value) {
                    *list = &list[1..];
                    mask |= 1 << index;
                }
            }
            let mut result = vec![(value, mask)];
            result.extend(merge_extras(next, cache));
            result
        })
        .min_by_key(Vec::len)
        .unwrap_or_default();
    cache.insert(lengths, result.clone());
    result
}

pub(crate) fn source_key(id: u32) -> Result<cooking::Key> {
    authoring::source_key(RecipeId::try_from(u16::try_from(id)?)?)
}

pub(crate) fn cook(source: &Source, library: &Path, atlas: &Atlas) -> Result<()> {
    let menu = source.menu()?;
    let image = menu.image;
    let recipe_text = menu.directory(0x8c7698)?;
    let source_group_names = menu.directory(GROUP_NAMES)?;
    let labels = menu.directory(LABELS)?;
    let effects = menu.directory(EFFECTS)?;
    let mut source_icons = Vec::new();
    for i in 0..7 {
        let instruction = image.slice(0x4f60ab + i * 8, 8)?;
        ensure!(
            instruction[..4] == [0xc7, 0x44, 0x24, 0x64 + i as u8 * 4],
            "unknown cooking icons"
        );
        source_icons.extend_from_slice(&instruction[4..]);
    }
    source_icons.extend_from_slice(image.slice(0x4f60ea, 4)?);
    let group_names: [&str; 32] =
        serde_json::from_str(include_str!("ingredient-group-names.json"))?;
    let group_key =
        |id: usize| cooking::GroupKey::new(format!("cooking/groups/{}", group_names[id]));
    let mut used_groups = BTreeSet::new();
    let mut ingredient = |id: u16, from_mastery, through_mastery| -> Result<_> {
        let (item, any) = match id {
            1..30000 => {
                let key = crate::items::source_key(u32::from(id))?;
                if from_mastery == 0 && through_mastery == 8 {
                    return Ok(Ingredient::Item(key));
                }
                (Some(key), None)
            }
            30000..30032 => {
                let group = usize::from(id - 30000);
                used_groups.insert(group);
                (None, Some(group_key(group)?))
            }
            _ => anyhow::bail!("unsupported cooking ingredient {id}"),
        };
        Ok(Ingredient::Selection(Selection {
            item,
            any,
            from_mastery,
            through_mastery,
        }))
    };

    let rows = image.slice(RECIPES, RECIPE_COUNT * 700)?;
    let mut recipes = BTreeMap::new();
    for (id, row) in rows.as_chunks::<700>().0.iter().enumerate() {
        let required = ingredients(&row[8..16])?
            .into_iter()
            .map(|value| ingredient(value, 0, 8))
            .collect::<Result<_>>()?;
        // Effects are fixed per recipe, recovery and ingredients depend on the cook and mastery.
        let mask = pe::word(row, 20)?;
        ensure!(
            mask & !0xfff == 0,
            "unsupported cooking effect bits {mask:#x}"
        );
        let mut cooks = BTreeMap::new();
        for (member, cook) in row[16..].as_chunks::<76>().0.iter().enumerate() {
            let mut recovery = [0; 3];
            let mut lists = [Vec::new(), Vec::new(), Vec::new()];
            for (index, grade) in cook[4..].as_chunks::<24>().0.iter().enumerate() {
                ensure!(
                    pe::word(grade, 0)? == mask,
                    "recipe has differing effects between cooks or mastery grades"
                );
                recovery[index] = (pe::half(grade, 4)? as i16).try_into()?;
                lists[index] = ingredients(&grade[6..])?;
                lists[index].retain(|&id| id != 0);
            }
            let mut extras = Vec::new();
            for (value, grades) in
                merge_extras(lists.each_ref().map(Vec::as_slice), &mut BTreeMap::new())
            {
                // Three mastery points per grade. Only 101 needs two disjoint ranges.
                let ranges: &[(u8, u8)] = match grades {
                    0b001 => &[(0, 2)],
                    0b010 => &[(3, 5)],
                    0b011 => &[(0, 5)],
                    0b100 => &[(6, 8)],
                    0b101 => &[(0, 2), (6, 8)],
                    0b110 => &[(3, 8)],
                    0b111 => &[(0, 8)],
                    _ => unreachable!(),
                };
                for &(from, through) in ranges {
                    extras.push(ingredient(value, from, through)?);
                }
            }
            cooks.insert(
                crate::characters::source_key(member as u32 + 1)?,
                Cook {
                    stars: pe::half(cook, 0)?.try_into()?,
                    recovery,
                    extras,
                },
            );
        }
        let recipe = Recipe {
            icon: Some(atlas.icon(Sprite::Recipes, id)?),
            order: id as i32,
            text: serde_json::json!({
                "name": menu.caption(recipe_text, pe::word(row, 0)?)?,
                "description": menu.caption(recipe_text, pe::word(row, 4)?)?,
            }),
            effects: MealEffect::ALL
                .into_iter()
                .enumerate()
                .filter_map(|(bit, effect)| (mask & (1 << bit) != 0).then_some(effect))
                .collect(),
            required,
            cooks,
        };
        ensure!(
            recipes.insert(source_key(id as u32)?, recipe).is_none(),
            "duplicate recipe name"
        );
    }

    let mut groups = BTreeMap::new();
    for id in used_groups {
        groups.insert(
            group_key(id)?,
            Group {
                name: menu.caption(source_group_names, id as u32)?.into(),
                icon: Icon::from_index(source_icons[id])?,
                items: item_list(image, menu.word(GROUP_LISTS + id as u32 * 4)?)?,
            },
        );
    }
    let mut preferences = BTreeMap::new();
    for id in 0..9 {
        let likes = item_list(image, menu.word(LIKES + id * 4)?)?;
        let dislikes = item_list(image, menu.word(DISLIKES + id * 4)?)?;
        if !likes.is_empty() || !dislikes.is_empty() {
            preferences.insert(
                crate::characters::source_key(id + 1)?,
                Preferences { likes, dislikes },
            );
        }
    }
    let configuration = cooking::Configuration {
        preferences,
        bonus_skill: Some(crate::ex_skills::source_key(u32::from(pe::half(
            image.slice(0x48e1ae, 2)?,
            0,
        )?))?),
        affinity_owner: Some(crate::characters::source_key(1)?),
        labels: serde_json::json!({
            "cook": menu.caption(labels, 1)?,
            "required": menu.caption(labels, 2)?,
            "additional": menu.caption(labels, 3)?,
            "success": menu.caption(labels, 5)?,
            "failure": menu.caption(labels, 6)?,
            "no_effect": menu.caption(labels, 7)?,
            "missing": menu.caption(labels, 9)?,
            "full": menu.caption(labels, 10)?,
            "unknown": menu.caption(labels, 11)?,
            "result_join": menu.caption(labels, 12)?,
            "locked": menu.caption(labels, 4)?,
        }),
        effect_names: MealEffect::ALL
            .into_iter()
            .enumerate()
            .map(|(id, effect)| Ok((effect, menu.caption(effects, id as u32)?.into())))
            .collect::<Result<_>>()?,
    };
    let bindings = authoring::native_bindings::<Recipe, RecipeId>()?;
    output::family(library, recipes)?;
    output::family(library, groups)?;
    output::json(&library.join("bindings/recipes.jsonc"), &bindings)?;
    output::json(&library.join(cooking::PATH), &configuration)
}
