//! Native shop stock and field destinations in the map-menu resources.
use crate::{menu_catalogues::merchant, pe, source::Source};
use anyhow::{Result, ensure};
use resonance_content::{
    field,
    menu_data::{
        document::unique_name,
        world_map::{Shop, ShopKey, document::Document},
    },
    resources::NativeBindings,
};
use resonance_importer::{authoring, output};
use std::{collections::BTreeMap, path::Path};

pub(crate) fn cook(source: &Source, library: &Path) -> Result<()> {
    let menu = source.menu()?;
    let inventory = menu.directory(0x8b943c)?;
    let rows = menu
        .image
        .slice(0x8b8950, symphonia_constants::NATIVE_SHOP_COUNT * 48)?;
    let mut shops = BTreeMap::new();
    let mut names = BTreeMap::new();
    for (id, row) in rows.chunks_exact(48).enumerate() {
        let (owner, mut name, stock) = merchant(&menu, 0x8b9484, row, 21)?;
        if name.is_empty() {
            name.clone_from(&owner);
        }
        let stock = stock
            .into_iter()
            .map(|id| crate::items::source_key(u32::from(id)))
            .collect::<Result<Vec<_>>>()?;
        let owner = unique_name(&owner, &shops);
        let key = ShopKey::new(format!("shops/{owner}"))?;
        let shop = Shop {
            name,
            stock: output::ordered(stock)?,
            // Steam records the selected shop directly.
            visits: Default::default(),
        };
        shops.insert(owner, (key.clone(), shop));
        names.insert(id as u32, key);
    }
    let locations = crate::world_landmarks::bindings(menu.image, menu.bank)?;
    let fields: NativeBindings<field::document::Definition> =
        authoring::read_json(library, "bindings/fields.jsonc")?;
    let mut field_locations = BTreeMap::new();
    for (id, name) in fields.iter() {
        ensure!(id < 554, "field {id} has no native phase row");
        let location = pe::half(menu.image.slice(0x8cb908 + id * 24 + 6, 2)?, 0)?;
        if !matches!(location, 0 | 0x100 | 0x200) {
            field_locations.insert(name.clone(), locations.target(u32::from(location))?.clone());
        }
    }
    let document = Document {
        names: serde_json::json!({
            "sylvarant": menu.caption(inventory, 1)?,
            "tethe_alla": menu.caption(inventory, 2)?,
        }),
        field_locations,
    };
    output::family(library, shops.into_values())?;
    output::json(
        &library.join("bindings/shops.jsonc"),
        &NativeBindings::new(names)?,
    )?;
    output::json(&library.join("game/menu/world-map.jsonc"), &document)
}
