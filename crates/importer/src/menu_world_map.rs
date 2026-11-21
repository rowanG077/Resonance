//! Native shop stock and field destinations in the map-menu resources.
use crate::menu_catalogues::merchant;
use crate::prelude::*;
use resonance_content::{
    field,
    menu_data::{
        document::unique_name,
        world_map::{Shop, ShopKey, document::Document},
    },
};

pub(crate) fn cook(source: &Source, library: &Path) -> Result<()> {
    let menu = source.menu()?;
    let inventory = menu.directory(0x8b943c)?;
    let rows = menu
        .image
        .rows::<48>(0x8b8950, symphonia_constants::NATIVE_SHOP_COUNT)?;
    let mut shops = BTreeMap::new();
    let mut names = BTreeMap::new();
    for (id, row) in rows.iter().enumerate() {
        let (owner, mut name, stock) = merchant(&menu, 0x8b9484, row, 21)?;
        if name.is_empty() {
            name.clone_from(&owner);
        }
        let stock = read_rows(stock, |id| crate::items::source_key(u32::from(id)))?;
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
        names: serde_json::json!({
            "sylvarant": menu.caption(inventory, 1)?,
            "tethe_alla": menu.caption(inventory, 2)?,
        }),
        field_locations,
    };
    output::family(library, shops.into_values())?;
    library.save("bindings/shops.jsonc", &NativeBindings::new(names)?)?;
    library.save("game/menu/world-map.jsonc", &document)
}
