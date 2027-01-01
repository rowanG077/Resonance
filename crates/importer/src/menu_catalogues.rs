//! Native Grade Shop, crafting tables and merchant catalogues.
use crate::prelude::*;
use crate::{items::source_key as item_key, source::Language};
use resonance_content::{
    grade::{self, Benefit},
    menu_data::{
        crafting::{self, Recipe, Vendor, document::Document},
        document::unique_name,
    },
    resources::Key,
};

/// Assign stable resource paths before publication. Holes retain their
/// native indices and duplicate English names are numbered in row order.
fn catalogue<T: Resource, const N: usize>(
    library: &Path,
    rows: &[[u8; N]],
    mut build: impl FnMut(&[u8; N]) -> Result<Option<(String, T)>>,
) -> Result<NativeBindings<T>> {
    let mut entries = BTreeMap::new();
    let mut bindings = NativeBindings::default();
    for (id, row) in rows.iter().enumerate() {
        let Some((name, entry)) = build(row)? else {
            continue;
        };
        let owner = unique_name(&name, &entries);
        let key = Key::new(format!("{}/{owner}", T::ROOT))?;
        bindings.bind(id as u32, key.clone())?;
        entries.insert(owner, (key, entry));
    }
    library.family(entries.into_values())?;
    Ok(bindings)
}

/// English merchant names are ASCII except for the retained Shift-JIS names
/// of shop 0 and vendors 0 and 14–19. Use this directory for stable keys.
pub(crate) fn merchants<T: Resource>(
    menu: &Menu<'_>,
    library: &Path,
    rows: &[[u8; 48]],
    directory: u32,
    capacity: usize,
    fallback: Option<&str>,
    mut build: impl FnMut(String, Vec<u16>) -> Result<T>,
) -> Result<NativeBindings<T>> {
    catalogue(library, rows, |row| {
        let id = word(row, 0)?;
        let english = menu.word(directory + Language::English.slot() * 4)?;
        native!(owner = menu.bank.menu(menu.word(english + id * 4)?, encoding_rs::SHIFT_JIS)? =>
        !owner.is_empty(), "missing merchant name {id}");
        let mut caption = if menu.slot == Language::English.slot() {
            owner.clone()
        } else {
            menu.caption(menu.directory(directory)?, id)?
        };
        if caption.is_empty() {
            caption = fallback.unwrap_or(&owner).into();
        }
        native!(count = (half(row, 4)? as i16).max(0) as usize =>
        count <= capacity, "merchant {id} stock exceeds {capacity} slots");
        let stock = map_rows(row[6..6 + count * 2].as_chunks::<2>().0, |&pair| {
            u16::from_le_bytes(pair)
        });
        Ok(Some((owner, build(caption, stock)?)))
    })
}

pub(crate) fn cook(job: Import<'_>) -> Result<()> {
    let library = job.output;
    let menu = job.source.menu()?;
    let text = menu.directory(0x8c6048)?;
    let labels = crafting::Labels {
        heading: menu.caption(text, 7)?,
        confirmation: menu.caption(text, 0)?,
        yes: menu.caption(text, 1)?,
        no: menu.caption(text, 2)?,
        missing_materials: menu.caption(text, 3)?,
        inventory_full: menu.caption(text, 4)?,
    };
    let recipe_rows = menu.image.rows::<20>(0x8c4f28, 151)?;
    let vendor_rows = menu
        .image
        .rows::<48>(0x8c5c28, symphonia_constants::NATIVE_CRAFTING_VENDOR_COUNT)?;
    labels
        .texts()
        .all(|label| !label.is_empty())
        .require("missing crafting labels")?;
    let recipes = catalogue(library, recipe_rows, recipe)?;
    let vendors = merchants(
        &menu,
        library,
        vendor_rows,
        0x8c5af4,
        20,
        Some(&labels.heading),
        |name, stock| {
            let mut offered = BTreeMap::new();
            for (order, slot) in stock.into_iter().enumerate() {
                let recipe = recipes
                    .find(u32::from(slot))
                    .context("vendor requests an empty recipe")?;
                // Azure Waves lists Masamune twice. Keep one offer at its last slot.
                offered.insert(recipe.clone(), order as i32);
            }
            Ok(Vendor {
                name,
                recipes: offered,
            })
        },
    )?;
    library.save("bindings/crafting-vendors.jsonc", &vendors)?;
    library.save("game/menu/grade-shop.jsonc", &grade_shop(&menu)?)?;
    library.save("game/menu/crafting.jsonc", &Document { labels })
}

fn recipe(row: &[u8; 20]) -> Result<Option<(String, Recipe)>> {
    let result = half(row, 2)?;
    let mut ingredients = BTreeMap::new();
    let first = half(row, 0)?;
    if first != 0 {
        ingredients.insert(item_key(u32::from(first))?, 1u16);
    }
    for slot in row[4..].as_chunks::<4>().0 {
        let id = half(slot, 0)?;
        if id == 0 {
            break;
        }
        native!(le slot; count: small @ 2 => count > 0, "zero crafting ingredient count");
        *ingredients.entry(item_key(u32::from(id))?).or_default() += count;
    }
    if result == 0 && ingredients.is_empty() {
        return Ok(None);
    }
    let result = item_key(u32::from(result))?;
    let name = result.as_str().strip_prefix("items/").unwrap().into();
    Ok(Some((
        name,
        Recipe {
            result,
            ingredients,
        },
    )))
}

fn grade_exclusions(image: &PeImage) -> Result<[Vec<Benefit>; Benefit::ALL.len()]> {
    // Before checking the price, the Grade Shop checks selected purchases
    // against the exclusion mask for the requested benefit.
    instruction!(image, 0x507dd0, "Steam Grade Shop switch changed";
        [0x8d, 0x41] => offset: u8,
        [0x83, 0xf8] => last: u8,
        [0x77, 0x73, 0xff, 0x24, 0x85] => cases: u32);
    let first = usize::from(offset.wrapping_neg());
    let count = usize::from(last) + 1;
    let cases = image.rows::<4>(cases, count)?;
    let mut exclusions = std::array::from_fn(|_| Vec::new());
    let entries =
        lookup!(mut exclusions[first..first + count] => "unknown Steam Grade Shop benefit")?;
    for (entry, case) in entries.iter_mut().zip(cases) {
        instruction!(image, word(case, 0)?, "Steam Grade Shop exclusion test changed";
            [0xf7, 0x05, 0x8c, 0x3a, 0xb1, 0] => mask: u32,
            [0x74] => _: u8; [0xb8, 1, 0, 0, 0, 0xc3]);
        (mask >> Benefit::ALL.len() == 0).require("unknown Grade Shop exclusion")?;
        for (bit, benefit) in Benefit::ALL.into_iter().enumerate() {
            if mask & (1 << bit) != 0 {
                entry.push(benefit);
            }
        }
    }
    Ok(exclusions)
}

fn grade_shop(source: &Menu<'_>) -> Result<grade::Shop> {
    native!(reader source; directory { text: 0x8bfdb4, labels: 0x8bfdcc });
    let shop = grade::Shop {
        options: read_rows(
            Benefit::ALL
                .into_iter()
                .zip(grade_exclusions(source.image)?)
                .zip(source.image.rows::<12>(0x77bc20, Benefit::ALL.len())?),
            |((benefit, excludes), row)| {
                Ok(grade::Purchase {
                    benefit,
                    price: word(row, 0)?,
                    name: source.caption(text, word(row, 4)?)?,
                    description: source.caption(text, word(row, 8)?)?,
                    excludes,
                })
            },
        )?,
        labels: captions! {
            |i| source.caption(labels, i);
            0 => [heading, buy_cancel, finish, grade, total_cost, confirmation, yes, no],
        }?,
    };
    shop.validate()?;
    Ok(shop)
}
