//! Native Grade Shop and crafting tables.
use crate::{
    items::source_key as item_key,
    pe,
    source::{Language, Source},
    text::Menu,
};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    grade::{self, Benefit},
    menu_data::{
        crafting::{self, Recipe, Vendor, document::Document},
        document::unique_name,
    },
    resources::NativeBindings,
};
use resonance_importer::output;
use std::{collections::BTreeMap, path::Path};

/// Shops and crafting vendors use the same text ID, count and selector layout.
/// English merchant names are ASCII except for the retained Shift-JIS names
/// of shop 0 and vendors 0 and 14–19. Use this directory for stable keys.
pub(crate) fn merchant(
    menu: &Menu<'_>,
    directory: u32,
    row: &[u8],
    capacity: usize,
) -> Result<(String, String, Vec<u16>)> {
    let id = pe::word(row, 0)?;
    let english = menu.word(directory + Language::English.slot() * 4)?;
    let owner = menu
        .bank
        .menu(menu.word(english + id * 4)?, encoding_rs::SHIFT_JIS)?;
    ensure!(!owner.is_empty(), "missing merchant name {id}");
    let caption = if menu.slot == Language::English.slot() {
        owner.clone()
    } else {
        menu.caption(menu.directory(directory)?, id)?
    };
    let count = (pe::half(row, 4)? as i16).max(0) as usize;
    ensure!(
        count <= capacity,
        "merchant {id} stock exceeds {capacity} slots"
    );
    let stock = row[6..6 + count * 2]
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .map(u16::from_le_bytes)
        .collect();
    Ok((owner, caption, stock))
}

pub(crate) fn cook(source: &Source, library: &Path) -> Result<()> {
    let menu = source.menu()?;
    let text = menu.directory(0x8c6048)?;
    let labels = crafting::Labels {
        heading: menu.caption(text, 7)?,
        confirmation: menu.caption(text, 0)?,
        yes: menu.caption(text, 1)?,
        no: menu.caption(text, 2)?,
        missing_materials: menu.caption(text, 3)?,
        inventory_full: menu.caption(text, 4)?,
    };
    let recipe_rows = menu.image.slice(0x8c4f28, 151 * 20)?;
    let vendor_rows = menu.image.slice(
        0x8c5c28,
        symphonia_constants::NATIVE_CRAFTING_VENDOR_COUNT * 48,
    )?;
    ensure!(
        labels.texts().all(|label| !label.is_empty()),
        "missing crafting labels"
    );
    let mut recipes = BTreeMap::new();
    let mut names = BTreeMap::new();
    for (id, row) in recipe_rows.as_chunks::<20>().0.iter().enumerate() {
        if let Some(recipe) = recipe(row)? {
            let name = unique_name(
                recipe.result.as_str().strip_prefix("items/").unwrap(),
                &recipes,
            );
            let key = crafting::RecipeKey::new(format!("crafting/recipes/{name}"))?;
            recipes.insert(name, (key.clone(), recipe));
            names.insert(id, key);
        }
    }
    let mut vendors = BTreeMap::new();
    let mut mappings = BTreeMap::new();
    for (id, row) in vendor_rows.as_chunks::<48>().0.iter().enumerate() {
        let (owner, mut name, stock) = merchant(&menu, 0x8c5af4, row, 20)?;
        if name.is_empty() {
            name.clone_from(&labels.heading);
        }
        let mut offered = BTreeMap::new();
        for (order, slot) in stock.into_iter().enumerate() {
            let recipe = names
                .get(&usize::from(slot))
                .context("vendor requests an empty recipe")?;
            // Azure Waves lists Masamune twice. Keep one offer at its last slot.
            offered.insert(recipe.clone(), order as i32);
        }
        let owner = unique_name(&owner, &vendors);
        let key = crafting::VendorKey::new(format!("crafting/vendors/{owner}"))?;
        vendors.insert(
            owner,
            (
                key.clone(),
                Vendor {
                    name,
                    recipes: offered,
                },
            ),
        );
        mappings.insert(id as u32, key);
    }
    output::family(library, recipes.into_values())?;
    output::family(library, vendors.into_values())?;
    output::json(
        &library.join("bindings/crafting-vendors.jsonc"),
        &NativeBindings::new(mappings)?,
    )?;
    output::json(
        &library.join("game/menu/grade-shop.jsonc"),
        &grade_shop(&menu)?,
    )?;
    output::json(
        &library.join("game/menu/crafting.jsonc"),
        &Document { labels },
    )
}

fn recipe(row: &[u8]) -> Result<Option<Recipe>> {
    let result = pe::half(row, 2)?;
    let mut ingredients = BTreeMap::new();
    let first = pe::half(row, 0)?;
    if first != 0 {
        ingredients.insert(item_key(u32::from(first))?, 1u16);
    }
    for slot in row[4..].as_chunks::<4>().0 {
        let id = pe::half(slot, 0)?;
        if id == 0 {
            break;
        }
        let count = u16::from(slot[2]);
        ensure!(count > 0, "zero crafting ingredient count");
        *ingredients.entry(item_key(u32::from(id))?).or_default() += count;
    }
    if result == 0 && ingredients.is_empty() {
        return Ok(None);
    }
    Ok(Some(Recipe {
        result: item_key(u32::from(result))?,
        ingredients,
    }))
}

fn grade_exclusions(image: &pe::Image) -> Result<[Vec<Benefit>; Benefit::ALL.len()]> {
    // Before checking the price, Steam switches on the benefit index and
    // tests the selected purchases against each case's immediate mask.
    let switch = image.slice(0x507dd0, 15)?;
    ensure!(
        switch[..2] == [0x8d, 0x41]
            && switch[3..5] == [0x83, 0xf8]
            && switch[6..11] == [0x77, 0x73, 0xff, 0x24, 0x85],
        "Steam Grade Shop switch changed"
    );
    let first = usize::from(switch[2].wrapping_neg());
    let count = usize::from(switch[5]) + 1;
    let cases = image.slice(pe::word(switch, 11)?, count * 4)?;
    let mut exclusions = std::array::from_fn(|_| Vec::new());
    let entries = exclusions
        .get_mut(first..first + count)
        .context("unknown Steam Grade Shop benefit")?;
    for (entry, case) in entries.iter_mut().zip(cases.chunks_exact(4)) {
        let test = image.slice(pe::word(case, 0)?, 18)?;
        ensure!(
            test[..6] == [0xf7, 0x05, 0x8c, 0x3a, 0xb1, 0]
                && test[10] == 0x74
                && test[12..] == [0xb8, 1, 0, 0, 0, 0xc3],
            "Steam Grade Shop exclusion test changed"
        );
        let mask = pe::word(test, 6)?;
        ensure!(
            mask >> Benefit::ALL.len() == 0,
            "unknown Grade Shop exclusion"
        );
        for (bit, benefit) in Benefit::ALL.into_iter().enumerate() {
            if mask & (1 << bit) != 0 {
                entry.push(benefit);
            }
        }
    }
    Ok(exclusions)
}

fn grade_shop(source: &Menu<'_>) -> Result<grade::Shop> {
    let text = source.directory(0x8bfdb4)?;
    let labels = source.directory(0x8bfdcc)?;
    let shop = grade::Shop {
        options: Benefit::ALL
            .into_iter()
            .zip(grade_exclusions(source.image)?)
            .zip(
                source
                    .image
                    .slice(0x77bc20, Benefit::ALL.len() * 12)?
                    .as_chunks::<12>()
                    .0,
            )
            .map(|((benefit, excludes), row)| {
                Ok(grade::Purchase {
                    benefit,
                    price: pe::word(row, 0)?,
                    name: source.caption(text, pe::word(row, 4)?)?,
                    description: source.caption(text, pe::word(row, 8)?)?,
                    excludes,
                })
            })
            .collect::<Result<_>>()?,
        labels: [
            "heading",
            "buy_cancel",
            "finish",
            "grade",
            "total_cost",
            "confirmation",
            "yes",
            "no",
        ]
        .into_iter()
        .enumerate()
        .map(|(index, name)| Ok((name.into(), source.caption(labels, index as u32)?)))
        .collect::<Result<_>>()?,
    };
    shop.validate()?;
    Ok(shop)
}
