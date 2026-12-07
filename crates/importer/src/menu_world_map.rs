//! Native shop stock and field destinations in the map-menu resources.
use crate::menu_catalogues::merchants;
use crate::prelude::*;
use resonance_content::{
    field,
    menu_data::world_map::{Shop, document::Document},
};

pub(crate) fn cook(source: &Source, library: &Path) -> Result<()> {
    let menu = source.menu()?;
    let inventory = menu.directory(0x8b943c)?;
    let rows = menu
        .image
        .rows::<48>(0x8b8950, symphonia_constants::NATIVE_SHOP_COUNT)?;
    let shops = merchants(&menu, library, rows, 0x8b9484, 21, None, |name, stock| {
        let stock = read_rows(stock, |id| crate::items::source_key(u32::from(id)))?;
        Ok(Shop {
            name,
            stock: output::ordered(stock)?,
            // Steam records the selected shop directly.
            visits: Default::default(),
        })
    })?;
    let locations = crate::world_landmarks::bindings(&menu)?;
    let fields: NativeBindings<field::document::Definition> =
        library.load("bindings/fields.jsonc")?;
    let mut field_locations = BTreeMap::new();
    for (id, name) in fields.iter() {
        ensure!(id < 554, "field {id} has no native phase row");
        let location = menu.image.half(0x8cb908 + id * 24 + 6)?;
        if !matches!(location, 0 | 0x100 | 0x200) {
            field_locations.insert(name.clone(), locations.target(u32::from(location))?.clone());
        }
    }
    let document = Document {
        names: serde_json::json!([menu.caption(inventory, 1)?, menu.caption(inventory, 2)?]),
        field_locations,
    };
    library.save("bindings/shops.jsonc", &shops)?;
    library.save("game/menu/world-map.jsonc", &document)
}
