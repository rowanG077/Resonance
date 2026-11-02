//! Native Grade Shop and crafting tables directly into separate menu documents.
use crate::{dol, output, text};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    grade::{Benefit, Purchase, Shop},
    menu_data::{
        crafting::{
            self, Labels, Offer, Recipe as NamedRecipe, Vendor as NamedVendor,
            document::Document as Crafting,
        },
        document::unique_name,
    },
};
use std::{collections::BTreeMap, fs};

const GRADE_OPTIONS: u32 = 0x8019d130;
const GRADE_LABELS: u32 = 0x8019bdc4;
const RECIPES: u32 = 0x80220cd0;
const VENDORS: u32 = 0x8022189c;

fn exclusions(benefit: Benefit) -> Vec<Benefit> {
    use Benefit::*;
    let group: &[Benefit] = match benefit {
        IncreasedHp | MinimumHp => &[IncreasedHp, MinimumHp],
        ComboExperience | HalfExperience | DoubleExperience | TenfoldExperience => &[
            ComboExperience,
            HalfExperience,
            DoubleExperience,
            TenfoldExperience,
        ],
        _ => &[],
    };
    group
        .iter()
        .copied()
        .filter(|&other| other != benefit)
        .collect()
}

fn grade_shop(exe: &[u8]) -> Result<Shop> {
    let mut labels: BTreeMap<_, _> = [
        "buy_cancel",
        "total_cost",
        "finish",
        "confirmation",
        "yes",
        "no",
    ]
    .into_iter()
    .zip(dol::slice(exe, GRADE_LABELS, 24)?.chunks_exact(4))
    .map(|(key, row)| Ok((key.to_owned(), text::string(exe, dol::u32(row, 0)?)?)))
    .collect::<Result<_>>()?;
    for (key, address) in [
        ("heading", 0x8019d2c8),
        ("grade", 0x8035ce18),
        ("balance_format", 0x8035ce2c),
        ("price_format", 0x8035ce30),
    ] {
        labels.insert(key.into(), text::string(exe, address)?);
    }
    let options = Benefit::ALL
        .into_iter()
        .zip(dol::slice(exe, GRADE_OPTIONS, Benefit::ALL.len() * 12)?.chunks_exact(12))
        .map(|(benefit, row)| {
            Ok(Purchase {
                benefit,
                price: dol::u32(row, 0)?,
                name: text::string(exe, dol::u32(row, 4)?)?,
                description: text::string(exe, dol::u32(row, 8)?)?,
                excludes: exclusions(benefit),
            })
        })
        .collect::<Result<_>>()?;
    let shop = Shop { options, labels };
    shop.validate()?;
    Ok(shop)
}

fn recipe(row: &[u8]) -> Result<Option<NamedRecipe>> {
    let result = u16::try_from(dol::u16(row, 2)? as i16)?;
    let mut ingredients = BTreeMap::<u16, u16>::new();
    let first = dol::u16(row, 0)? as i16;
    if first != 0 {
        ingredients.insert(u16::try_from(first)?, 1);
    }
    for slot in row[4..].chunks_exact(4) {
        let id = dol::u16(slot, 0)? as i16;
        if id == 0 {
            break;
        }
        let count = slot[2] as u16;
        ensure!(count > 0, "zero crafting ingredient count");
        let value = ingredients.entry(u16::try_from(id)?).or_default();
        *value = value
            .checked_add(count)
            .context("crafting ingredient count overflow")?;
    }
    if result == 0 && ingredients.is_empty() {
        return Ok(None);
    }
    Ok(Some(NamedRecipe {
        result: crate::items::source_key(u32::from(result))?,
        ingredients: ingredients
            .into_iter()
            .map(|(id, count)| Ok((crate::items::source_key(u32::from(id))?, count)))
            .collect::<Result<_>>()?,
    }))
}

struct NativeCrafting {
    document: Crafting,
    recipes: BTreeMap<crafting::RecipeKey, NamedRecipe>,
    vendors: BTreeMap<crafting::VendorKey, NamedVendor>,
    bindings: resonance_content::resources::NativeBindings<NamedVendor>,
}
fn crafting(exe: &[u8]) -> Result<NativeCrafting> {
    let [
        heading,
        confirmation,
        yes,
        no,
        missing_materials,
        inventory_full,
    ] = text::table(exe, 0x8019bb08)?;
    let labels = Labels {
        heading,
        confirmation,
        yes,
        no,
        missing_materials,
        inventory_full,
    };
    let mut recipes = BTreeMap::new();
    let mut names = BTreeMap::new();
    for (id, row) in dol::slice(exe, RECIPES, 151 * 20)?
        .chunks_exact(20)
        .enumerate()
    {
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
    for (id, row) in dol::slice(
        exe,
        VENDORS,
        symphonia_constants::NATIVE_CRAFTING_VENDOR_COUNT * 48,
    )?
    .chunks_exact(48)
    .enumerate()
    {
        let pointer = dol::u32(row, 0)?;
        let name = if pointer == 0 {
            String::new()
        } else {
            text::string(exe, pointer)?
        };
        let name = if name.is_empty() {
            labels.heading.clone()
        } else {
            name
        };
        let count = (dol::u16(row, 4)? as i16).max(0) as usize;
        ensure!(
            count <= 20,
            "crafting vendor recipe count exceeds its slots"
        );
        let offered = row[6..6 + count * 2]
            .chunks_exact(2)
            .map(|slot| {
                let recipe = u16::try_from(dol::u16(slot, 0)? as i16)? as usize;
                names
                    .get(&recipe)
                    .cloned()
                    .context("vendor requests an empty recipe")
            })
            .collect::<Result<Vec<_>>>()?;
        let owner = unique_name(&name, &vendors);
        let key = crafting::VendorKey::new(format!("crafting/vendors/{owner}"))?;
        vendors.insert(
            owner,
            (
                key.clone(),
                NamedVendor {
                    name,
                    recipes: offered
                        .into_iter()
                        .enumerate()
                        .map(|(order, recipe)| {
                            (
                                recipe
                                    .as_str()
                                    .strip_prefix("crafting/recipes/")
                                    .unwrap()
                                    .to_owned(),
                                Offer {
                                    recipe,
                                    order: order as i32,
                                },
                            )
                        })
                        .collect(),
                },
            ),
        );
        mappings.insert(id as u32, key);
    }
    Ok(NativeCrafting {
        document: Crafting { labels },
        recipes: recipes.into_values().collect(),
        vendors: vendors.into_values().collect(),
        bindings: resonance_content::resources::NativeBindings::new(mappings)?,
    })
}

pub fn cook(destination: &crate::Destination) -> Result<()> {
    let extracted = destination.extraction()?;
    let exe = fs::read(extracted.join("disc1/sys/main.dol"))?;
    let grade = grade_shop(&exe)?;
    let crafting = crafting(&exe)?;
    output::Publication::default()
        .family(crafting.recipes)?
        .family(crafting.vendors)?
        .write(
            destination,
            [
                output::json_file("bindings/crafting-vendors.jsonc", &crafting.bindings)?,
                output::json_file("game/menu/grade-shop.jsonc", &grade)?,
                output::json_file("game/menu/crafting.jsonc", &crafting.document)?,
            ],
        )
}
