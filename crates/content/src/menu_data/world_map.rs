use super::*;
use crate::overworld::{Landmark, landmarks::Key as LocationKey};
pub mod document;

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct WorldMapData {
    /// Prepared from the shared landmark document; never written into menu data.
    #[serde(skip)]
    pub locations: BTreeMap<LocationKey, Landmark>,
    pub field_locations: BTreeMap<crate::field::document::Key, LocationKey>,
    pub shops: BTreeMap<ShopKey, Shop>,
}

pub type ShopKey = crate::resources::Key<Shop>;
impl crate::resources::Resource for Shop {
    const FAMILY: &'static str = "shop";
    const ROOT: &'static str = "shops";
    const ENTRY: &'static str = "shop.jsonc";

    fn validate(&self) -> Result<()> {
        let mut seen = std::collections::BTreeMap::new();
        for (row, entry) in &self.stock {
            if let Some(previous) = seen.insert(&entry.item, row) {
                anyhow::bail!("stock rows {previous} and {row} both offer {}", entry.item);
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Stock {
    pub item: crate::items::Key,
    pub order: i32,
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Shop {
    pub name: String,
    pub stock: BTreeMap<String, Stock>,
    #[serde(default)]
    pub visits: std::collections::BTreeSet<ShopKey>,
}
impl Shop {
    pub fn items(&self) -> Vec<crate::items::Key> {
        let mut stock: Vec<_> = self.stock.iter().collect();
        stock.sort_by_key(|(key, entry)| (entry.order, *key));
        stock
            .into_iter()
            .map(|(_, entry)| entry.item.clone())
            .collect()
    }
    pub fn validate(&self, items: &super::MenuItems) -> Result<()> {
        crate::resources::Resource::validate(self)?;
        ensure!(
            !self.stock.is_empty()
                && self
                    .stock
                    .values()
                    .all(|entry| items.contains_key(&entry.item)),
            "invalid shop stock"
        );
        Ok(())
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ShopTrade {
    Buy,
    Sell,
}

impl Item {
    /// Prices are rounded per unit before the basket quantity is applied.
    pub fn shop_price(&self, trade: ShopTrade, personal: bool) -> u32 {
        let percent = match (trade, personal) {
            (ShopTrade::Buy, false) => 200,
            (ShopTrade::Buy, true) => 180,
            (ShopTrade::Sell, false) => 100,
            (ShopTrade::Sell, true) => 110,
        };
        u32::try_from(u64::from(self.price) * percent / 100).unwrap_or(u32::MAX)
    }
}

impl WorldMapData {
    pub fn validate_shop_visits(&self) -> Result<()> {
        ensure!(
            self.shops
                .values()
                .all(|shop| shop.visits.iter().all(|key| self.shops.contains_key(key))),
            "unknown shop visit reference"
        );
        Ok(())
    }
    pub fn validate_field(&self, field: &crate::field::document::Key) -> Result<()> {
        if let Some(location) = self.field_locations.get(field) {
            ensure!(
                self.locations.contains_key(location),
                "field {field} references missing world location {location}"
            );
        }
        Ok(())
    }

    pub fn validate(&self, items: &super::MenuItems) -> Result<()> {
        self.validate_shop_visits()?;
        for shop in self.shops.values() {
            shop.validate(items)?;
        }
        for (id, location) in &self.locations {
            ensure!(
                location
                    .visit_alias
                    .as_ref()
                    .is_none_or(|v| self.locations.contains_key(v))
                    && location.shop_variants.iter().all(|v| v.global < 256)
                    && location
                        .shops
                        .iter()
                        .chain(location.shop_variants.iter().flat_map(|v| &v.shops))
                        .all(|key| self.shops.contains_key(key)),
                "invalid world location data {id}"
            );
            let point = location.map_point();
            ensure!(
                !location.name.is_empty()
                    && location.position.iter().all(|value| value.is_finite())
                    && (0..384).contains(&point[0])
                    && (0..288).contains(&point[1]),
                "invalid world map position or name {id}"
            );
        }
        ensure!(
            self.field_locations
                .values()
                .all(|id| self.locations.contains_key(id)),
            "invalid world map field or shop reference"
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shop_visit_references_are_checked_without_native_slot_bounds() -> Result<()> {
        let fixture = crate::library::tests::Fixture::new();
        fixture.publish(
            "base",
            "items/test/item.jsonc",
            serde_json::json!({"category":"gel"}),
        );
        let files = fixture.files(crate::diagnostics::Diagnostics::new(true))?;
        let items = crate::items::load(&files)?.menu;
        let keys: Vec<_> = (0..4)
            .map(|i| ShopKey::new(format!("shops/shop-{i}")).unwrap())
            .collect();
        let group = [keys[0].clone(), keys[2].clone(), keys[3].clone()]
            .into_iter()
            .collect::<std::collections::BTreeSet<_>>();
        let shops = keys
            .iter()
            .enumerate()
            .map(|(i, key)| {
                (
                    key.clone(),
                    Shop {
                        name: format!("Shop {i}"),
                        stock: [(
                            "stock".into(),
                            Stock {
                                item: crate::items::Key::new("items/test").unwrap(),
                                order: 0,
                            },
                        )]
                        .into(),
                        visits: if i == 1 {
                            Default::default()
                        } else {
                            group.clone()
                        },
                    },
                )
            })
            .collect();
        let mut data = WorldMapData {
            locations: Default::default(),
            field_locations: Default::default(),
            shops,
        };
        data.validate(&items)?;
        assert_eq!(data.shops[&keys[2]].visits, group);
        assert!(data.shops[&keys[1]].visits.is_empty());
        let missing = ShopKey::new("shops/a-new-unbound-owner")?;
        data.shops
            .get_mut(&keys[2])
            .unwrap()
            .visits
            .insert(missing.clone());
        assert!(data.validate(&items).is_err());
        data.shops.insert(missing, data.shops[&keys[1]].clone());
        data.validate(&items)?;
        let shop = data.shops.get_mut(&keys[1]).unwrap();
        shop.stock
            .insert("second-offer".into(), shop.stock["stock"].clone());
        let error = data.validate(&items).unwrap_err().to_string();
        assert!(error.contains("second-offer") && error.contains("items/test"));
        Ok(())
    }

    #[test]
    fn field_travel_validates_only_its_selected_location() {
        let field = crate::field::document::Key::new("fields/place").unwrap();
        let other = crate::field::document::Key::new("fields/other").unwrap();
        let location = LocationKey::new("world/locations/place").unwrap();
        let mut data = WorldMapData {
            locations: BTreeMap::new(),
            field_locations: [(field.clone(), location.clone())].into(),
            shops: BTreeMap::new(),
        };
        assert!(data.validate_field(&other).is_ok());
        assert!(data.validate_field(&field).is_err());
        data.locations.insert(
            location.clone(),
            serde_json::from_value(serde_json::json!({
                "world":"sylvarant", "name":"Place", "position":[200.,400.], "radius":50.
            }))
            .unwrap(),
        );
        assert!(data.validate_field(&field).is_ok());
        data.locations
            .get_mut(&location)
            .unwrap()
            .shops
            .push(ShopKey::new("shops/missing").unwrap());
        assert!(data.validate_field(&field).is_ok());
        assert!(
            data.validate(&MenuItems::new()).is_err(),
            "the shop page validates its own references"
        );
    }

    #[test]
    fn map_uses_shared_location_edits_and_retains_captured_versions() -> Result<()> {
        use crate::{
            diagnostics::Diagnostics,
            library::{Descriptor, GAME, Library, VERSION},
            prepared::Files,
        };
        use serde_json::json;
        let root = tempfile::tempdir()?;
        let base = root.path().join("base");
        let modified = root.path().join("mod");
        let write = |root: &std::path::Path, path: &str, value: &serde_json::Value| -> Result<()> {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap())?;
            Ok(std::fs::write(path, serde_json::to_vec_pretty(value)?)?)
        };
        write(
            &base,
            crate::library::DESCRIPTOR,
            &serde_json::to_value(Descriptor {
                version: VERSION,
                game: GAME.into(),
            })?,
        )?;
        std::fs::create_dir_all(&modified)?;
        let first = LocationKey::new("world/locations/first")?;
        let second = LocationKey::new("world/locations/second")?;
        let other = LocationKey::new("world/locations/other")?;
        write(
            &base,
            "fields/place/field.jsonc",
            &json!({
                "script":"fields/place/scenario.sym", "scene":"fields/place/scene.jsonc",
                "actors":"fields/place/actors.jsonc"
            }),
        )?;
        write(
            &base,
            crate::menu_data::WORLD_MAP_PATH,
            &json!({"names":{},"field_locations":{"fields/place":second}}),
        )?;
        let shops = [ShopKey::new("shops/first")?, ShopKey::new("shops/second")?];
        for (index, shop) in shops.iter().enumerate() {
            let item = format!("items/item-{index}");
            write(
                &base,
                &format!("{item}/item.jsonc"),
                &json!({"category":"gel"}),
            )?;
            write(
                &base,
                &shop.entry_path(),
                &json!({"name":format!("Shop {index}"),"stock":{"item":{"item":item,"order":0}}}),
            )?;
        }
        let original = json!({"world":"sylvarant","name":"First","position":[199.75,400.],"radius":40.,"map_listed":true,"shops":[shops[0]]});
        write(&base, &first.entry_path(), &original)?;
        write(
            &base,
            &second.entry_path(),
            &json!({"world":"sylvarant","name":"Second","position":[800.,1000.],"radius":50.}),
        )?;
        write(
            &base,
            &other.entry_path(),
            &json!({"world":"tethe_alla","name":"Other world","position":[1000.,1000.],"radius":50.}),
        )?;
        let capture = || -> Result<Files> {
            let library = Library::open_paths(&base, &[modified.clone()])?;
            let mut snapshot = library.snapshot();
            snapshot.capture_catalogue::<Landmark>(&|| false)?;
            Files::from_snapshot(snapshot, || false, Diagnostics::new(true))
        };
        let retained = capture()?;
        let prepare = |files: &Files| -> Result<WorldMapData> {
            let data = files
                .document::<document::Document>(crate::menu_data::WORLD_MAP_PATH)?
                .prepare(files)?;
            data.validate(&crate::items::load(files)?.menu)?;
            Ok(data)
        };
        let before = prepare(&retained)?;
        assert_eq!(before.locations[&first].map_point(), [0, 2]);
        let mut edit = original.clone();
        edit["name"] = "Renamed town".into();
        edit["position"] = json!([4200., 6200.]);
        edit["map_listed"] = false.into();
        edit["shops"] = json!([shops[1]]);
        edit["shop_variants"] = json!([{"global":16,"at_least":10,"shops":shops}]);
        write(&modified, &first.entry_path(), &edit)?;
        write(
            &modified,
            &second.entry_path(),
            &json!({"world":"sylvarant","name":"Second","position":[800.,1000.],"radius":50.,"visit_alias":first}),
        )?;
        let current = prepare(&capture()?)?;
        assert_eq!(current.locations[&first].name, "Renamed town");
        assert_eq!(current.locations[&first].map_point(), [21, 31]);
        assert!(!current.locations[&first].map_listed);
        assert_eq!(
            current.locations[&second].visit_alias.as_ref(),
            Some(&first)
        );
        assert_eq!(current.locations[&other], before.locations[&other]);
        let mut globals = [0; 256];
        globals[16] = 9;
        assert_eq!(
            current.locations[&first].shops(&globals),
            &[shops[1].clone()]
        );
        globals[16] = 10;
        assert_eq!(current.locations[&first].shops(&globals), &shops);
        assert_eq!(prepare(&retained)?.locations, before.locations);
        let document = retained.document::<document::Document>(crate::menu_data::WORLD_MAP_PATH)?;
        let source = json!({"names":{},"field_locations":{"fields/place":second}});
        assert_eq!(
            serde_json::to_value(&document)?,
            source,
            "prepared locations must not become another editable copy"
        );
        let mut old_format = source.clone();
        old_format["locations"] = json!({});
        assert!(serde_json::from_value::<document::Document>(old_format).is_err());
        assert!(prepare(&Files::default()).is_err());
        let mut missing = current.clone();
        missing.field_locations.insert(
            crate::field::document::Key::new("fields/unknown")?,
            LocationKey::new("world/locations/missing")?,
        );
        assert!(
            missing
                .validate(&crate::items::load(&retained)?.menu)
                .is_err()
        );
        Ok(())
    }
}
