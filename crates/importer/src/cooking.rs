//! Native meals and ingredient lists directly into named, editable recipes.
use crate::menu_art::Atlas;
use crate::prelude::*;
use resonance_content::{
    cooking::{self, Cook, Grade, Group, Icon, Ingredient, Preferences, Recipe},
    items,
    menu::{Caption, Sprite},
    menu_data::{MealEffect, NamedText},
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

// Steam uses the same index for a mask bit and its caption. The authored
// effect enum can grow independently of both native tables.
const STEAM_EFFECTS: [MealEffect; 12] = [
    MealEffect::HpRecovery,
    MealEffect::TpRecovery,
    MealEffect::CurePoison,
    MealEffect::CureParalysis,
    MealEffect::CurePetrify,
    MealEffect::CureCurse,
    MealEffect::Revive,
    MealEffect::AttackBoost,
    MealEffect::DefenseBoost,
    MealEffect::AccuracyBoost,
    MealEffect::MagicAttackBoost,
    MealEffect::MagicDefenseBoost,
];

fn item_list(image: &PeImage, address: u32) -> Result<Vec<items::Key>> {
    // These three authored empty preferences live in the PE's zero-filled tail.
    if [0x1c30d5c, 0x1c30dd0, 0x1c30dd4].contains(&address) {
        image
            .is_zero_initialized(address, 2)?
            .require("empty preference is not zero-initialized")?;
        return Ok(Vec::new());
    }
    (address != 0).require("null cooking item list")?;
    let count = (image.half(address)? as i16).max(0) as usize;
    read_rows(image.rows::<2>(address + 2, count)?, |row| {
        crate::items::source_key(u32::from(u16::from_le_bytes(*row)))
    })
}

fn ingredients(bytes: &[u8]) -> Result<Vec<u16>> {
    let count = usize::from(half(bytes, 0)?);
    Ok(map_rows(
        lookup!(bytes[2..2 + count * 2] => "recipe ingredient count exceeds fixed slots")?
            .as_chunks::<2>()
            .0,
        |row| u16::from_le_bytes(*row),
    ))
}

pub(crate) fn source_key(id: u32) -> Result<cooking::Key> {
    authoring::source_key(RecipeId::try_from(u16::try_from(id)?)?)
}

pub(crate) fn cook(job: Import<'_>, atlas: &Atlas) -> Result<()> {
    let library = job.output;
    let menu = job.source.menu()?;
    let image = menu.image;
    let recipe_text = menu.directory(0x8c7698)?;
    let source_group_names = menu.directory(GROUP_NAMES)?;
    let labels = menu.directory(LABELS)?;
    let effects = menu.directory(EFFECTS)?;
    let mut source_icons = Vec::new();
    for i in 0..7 {
        instruction!(image, 0x4f60ab + i * 8, "unknown cooking icons";
            [0xc7, 0x44, 0x24, 0x64 + i as u8 * 4] => icons: u32);
        source_icons.extend(icons.to_le_bytes());
    }
    source_icons.extend_from_slice(image.slice(0x4f60ea, 4)?);
    let group_names: [&str; 32] =
        serde_json::from_str(include_str!("ingredient-group-names.json"))?;
    let group_key =
        |id: usize| cooking::GroupKey::new(format!("cooking/groups/{}", group_names[id]));
    let mut used_groups = BTreeSet::new();
    let mut ingredient = |id: u16| -> Result<_> {
        Ok(match id {
            1..30000 => Ingredient::Item(crate::items::source_key(u32::from(id))?),
            30000..30032 => {
                let group = usize::from(id - 30000);
                used_groups.insert(group);
                Ingredient::Any(group_key(group)?)
            }
            _ => bail!("unsupported cooking ingredient {id}"),
        })
    };
    let rows = image.rows::<700>(RECIPES, RECIPE_COUNT)?;
    let mut recipes = BTreeMap::new();
    for (id, row) in rows.iter().enumerate() {
        let required = read_table(ingredients(&row[8..16])?, &mut ingredient)?;
        // Effects are fixed per recipe, recovery and ingredients depend on the cook and mastery.
        native!(le row; mask: u32 @ 20 =>
            mask >> STEAM_EFFECTS.len() == 0, "unsupported cooking effect bits {mask:#x}");
        let mut cooks = BTreeMap::new();
        for (member, cook) in row[16..].as_chunks::<76>().0.iter().enumerate() {
            let mut grades: [Grade; 3] = Default::default();
            for (grade, bytes) in grades.iter_mut().zip(cook[4..].as_chunks::<24>().0) {
                (word(bytes, 0)? == mask)
                    .require("recipe has differing effects between cooks or mastery grades")?;
                grade.recovery = (half(bytes, 4)? as i16).try_into()?;
                grade.extras = read_rows(
                    ingredients(&bytes[6..])?.into_iter().filter(|&id| id != 0),
                    &mut ingredient,
                )?;
            }
            cooks.insert(
                crate::characters::source_key(member as u32 + 1)?,
                Cook {
                    stars: half(cook, 0)?.try_into()?,
                    grades,
                },
            );
        }
        let recipe = Recipe {
            icon: Some(atlas.icon(Sprite::Recipes, id)?),
            order: id as i32,
            text: Caption::Ready(NamedText {
                name: menu.caption(recipe_text, word(row, 0)?)?,
                description: menu.caption(recipe_text, word(row, 4)?)?,
            }),
            effects: STEAM_EFFECTS
                .into_iter()
                .enumerate()
                .filter_map(|(bit, effect)| (mask & (1 << bit) != 0).then_some(effect))
                .collect(),
            required,
            cooks,
        };
        declare!(recipes, source_key(id as u32)? => recipe, "duplicate recipe name");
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
        bonus_skill: Some(crate::ex_skills::source_key(u32::from(half(
            image.slice(0x48e1ae, 2)?,
            0,
        )?))?),
        affinity_owner: Some(crate::characters::source_key(1)?),
        labels: serde_json::to_value(captions! {
            |i| menu.caption(labels, i);
            1 => [cook, required, additional],
            5 => [success, failure, no_effect],
            9 => [missing, full, unknown, result_join],
            4 => [locked],
        }?)?,
        effect_names: read_table(STEAM_EFFECTS.into_iter().enumerate(), |(id, effect)| {
            Ok((effect, menu.caption(effects, id as u32)?.into()))
        })?,
    };
    let bindings = authoring::native_bindings::<Recipe, RecipeId>()?;
    library.family(recipes)?;
    library.family(groups)?;
    library.save("bindings/recipes.jsonc", &bindings)?;
    library.save(cooking::PATH, &configuration)
}
