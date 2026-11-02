//! Native shop and phase tables directly into the editable world-map menu.
use crate::{dol, output, text};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    menu_data::{
        document::unique_name,
        world_map::{Shop, ShopKey, Stock, document::Document},
    },
    resources::NativeBindings,
};
use serde::Deserialize;
use std::{collections::BTreeMap, fs};

const SHOPS: u32 = 0x80230980;
const PHASES: u32 = 0x801e4060;
const INVENTORY: u32 = 0x8019d650;

#[derive(Deserialize)]
struct ShopVisits {
    provenance: String,
    groups: Vec<Vec<u8>>,
}

struct NativeShops {
    document: Document,
    shops: BTreeMap<ShopKey, Shop>,
    bindings: NativeBindings<Shop>,
}
fn convert(
    exe: &[u8],
    fields: &NativeBindings<resonance_content::field::document::Definition>,
) -> Result<NativeShops> {
    let mut shops = BTreeMap::new();
    let mut names = BTreeMap::new();
    for (id, row) in dol::slice(exe, SHOPS, symphonia_constants::NATIVE_SHOP_COUNT * 48)?
        .chunks_exact(48)
        .enumerate()
    {
        let caption = text::string(exe, dol::u32(row, 0)?)?;
        let count = (dol::u16(row, 4)? as i16).max(0) as usize;
        ensure!(count <= 21, "shop stock exceeds its fixed slots");
        let stock = row[6..6 + count * 2]
            .chunks_exact(2)
            .map(|slot| {
                let item = dol::u16(slot, 0)?;
                crate::items::source_key(u32::from(item))
            })
            .collect::<Result<Vec<_>>>()?;
        let name = unique_name(&caption, &shops);
        let key = ShopKey::new(format!("shops/{name}"))?;
        shops.insert(
            name,
            (
                key.clone(),
                Shop {
                    name: caption,
                    stock: stock
                        .into_iter()
                        .enumerate()
                        .map(|(order, item)| {
                            (
                                format!("stock-{}", order + 1),
                                Stock {
                                    item,
                                    order: order as i32,
                                },
                            )
                        })
                        .collect(),
                    visits: Default::default(),
                },
            ),
        );
        names.insert(id as u32, key);
    }
    let mappings = NativeBindings::new(names)?;
    let locations = crate::world_landmarks::source_bindings(exe)?;
    let mut field_locations = BTreeMap::new();
    for (id, name) in fields.iter() {
        ensure!(id < 547, "field {id} has no native phase row");
        let location = dol::u16(dol::slice(exe, PHASES + id * 24 + 6, 2)?, 0)?;
        if !matches!(location, 0 | 0x100 | 0x200) {
            field_locations.insert(name.clone(), locations.target(u32::from(location))?.clone());
        }
    }
    let label = |index: u32| -> Result<String> {
        text::string(
            exe,
            dol::u32(dol::slice(exe, INVENTORY + (38 + index) * 4, 4)?, 0)?,
        )
    };
    let visits: ShopVisits = serde_json::from_str(include_str!("shop-visits.json"))?;
    ensure!(
        !visits.provenance.is_empty(),
        "missing shop visit provenance"
    );
    for group in visits.groups {
        let keys = group
            .into_iter()
            .map(|id| mappings.target(u32::from(id)).cloned())
            .collect::<Result<std::collections::BTreeSet<_>>>()?;
        for key in &keys {
            let name = key.as_str().strip_prefix("shops/").unwrap();
            shops
                .get_mut(name)
                .context("shop visit owner")?
                .1
                .visits
                .extend(keys.iter().cloned());
        }
    }
    Ok(NativeShops {
        document: Document {
            names: serde_json::json!({"sylvarant":label(0)?,"tethe_alla":label(1)?}),
            field_locations,
        },
        shops: shops.into_values().collect(),
        bindings: mappings,
    })
}

pub fn cook(destination: &crate::Destination) -> Result<()> {
    let extracted = destination.extraction()?;
    let fields = crate::authoring::read_json(destination.path(), "bindings/fields.jsonc")?;
    let document = convert(&fs::read(extracted.join("disc1/sys/main.dol"))?, &fields)?;
    output::Publication::default()
        .family(document.shops)?
        .write(
            destination,
            [
                output::json_file("bindings/shops.jsonc", &document.bindings)?,
                output::json_file("game/menu/world-map.jsonc", &document.document)?,
            ],
        )
}
