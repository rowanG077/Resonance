use super::*;
#[cfg(test)]
use crate::observe;
use crate::overworld::{Landmark, landmarks::Key as LocationKey};
pub mod document;

#[symphonia_script::asset(strict)]
pub struct WorldMapData {
    /// Prepared from the shared landmark document; never written into menu data.
    #[serde(skip)]
    pub locations: BTreeMap<LocationKey, Landmark>,
    pub field_locations: BTreeMap<crate::field::document::Key, LocationKey>,
    pub shops: BTreeMap<ShopKey, Shop>,
}

resource_paths!(Shop as ShopKey; "shop", "shops");

#[symphonia_script::asset(strict)]
pub struct Shop {
    pub name: String,
    pub stock: BTreeMap<crate::items::Key, i32>,
    #[serde(default)]
    pub visits: std::collections::BTreeSet<ShopKey>,
}
impl Shop {
    pub fn items(&self) -> Vec<crate::items::Key> {
        crate::resources::ordered_keys(&self.stock)
    }
    pub fn validate(&self, items: &super::MenuItems) -> Result<()> {
        requirements!("invalid shop stock" =>
            !self.stock.is_empty(), self.stock.keys().all(|item| items.contains_key(item))
        );
        Ok(())
    }
}

#[symphonia_script::asset(snake_case, Copy, PartialEq, Eq)]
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
        requirements!("unknown shop visit reference" =>
            self.shops
                .values()
                .all(|shop| shop.visits.iter().all(|key| self.shops.contains_key(key)))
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
            requirements!("invalid world location data {id}" =>
                location
                    .visit_alias
                    .as_ref()
                    .is_none_or(|v| self.locations.contains_key(v)),
                location.shop_variants.iter().all(|v| v.global < 256),
                location
                    .shops
                    .iter()
                    .chain(location.shop_variants.iter().flat_map(|v| &v.shops))
                    .all(|key| self.shops.contains_key(key))
            );
            let point = location.map_point();
            requirements!("invalid world map position or name {id}" =>
                !location.name.is_empty(), location.position.iter().all(|value| value.is_finite()),
                (0..384).contains(&point[0]),
                (0..288).contains(&point[1])
            );
        }
        requirements!("invalid world map field or shop reference" =>
            self.field_locations
                .values()
                .all(|id| self.locations.contains_key(id))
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
        let item = crate::items::Key::new("items/test")?;
        fixture.base(&item.entry_path(), serde_json::json!({"category":"gel"}));
        let files = fixture.files(crate::diagnostics::Diagnostics::new(true))?;
        let items = crate::items::load(&files)?.menu;
        let keys = [0, 1, 2, 3].map(|i| ShopKey::new(format!("shops/shop-{i}")).unwrap());
        let group: std::collections::BTreeSet<_> = [0, 2, 3].map(|i| keys[i].clone()).into();
        let mut data = WorldMapData {
            locations: Default::default(),
            field_locations: Default::default(),
            shops: BTreeMap::new(),
        };
        for (i, key) in keys.iter().enumerate() {
            let visits = if i == 1 {
                Default::default()
            } else {
                group.clone()
            };
            data.shops.insert(
                key.clone(),
                Shop {
                    name: format!("Shop {i}"),
                    stock: [(item.clone(), 0)].into(),
                    visits,
                },
            );
        }
        data.validate(&items)?;
        observe!(data.shops[&keys[2]].visits => group, data.shops[&keys[1]].visits.is_empty());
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
        observe!(shop.stock.insert(item.clone(), 42) => Some(0), shop.items() => [item]);
        shop.stock
            .insert(crate::items::Key::new("items/missing")?, 0);
        assert!(data.validate(&items).is_err());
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
        crate::observe!("field and shop validation boundaries";
            data.validate_field(&field).is_ok();
            data.validate(&MenuItems::new()).is_err(), "the shop page validates its own references";
        );
    }

    #[test]
    fn map_uses_shared_location_edits_and_retains_captured_versions() -> Result<()> {
        use crate::{library::tests, prepared::Files};
        use serde_json::json;
        let fixture = tests::Fixture::new();
        let mods = fixture.packages(["mod"])?;
        let first = LocationKey::new("world/locations/first")?;
        let second = LocationKey::new("world/locations/second")?;
        let other = LocationKey::new("world/locations/other")?;
        fixture.field("base", "place");
        let source = json!({"names":{},"field_locations":{"fields/place":second}});
        fixture.base(crate::menu_data::WORLD_MAP_PATH, &source);
        let shops = [ShopKey::new("shops/first")?, ShopKey::new("shops/second")?];
        for (index, shop) in shops.iter().enumerate() {
            let item = format!("items/item-{index}");
            crate::check::install! { fixture, "base";
                format!("{item}/item.jsonc") => json {"category":"gel"};
                shop.entry_path() => json {"name":format!("Shop {index}"),"stock":{(item):0}};
            }
        }
        let original = json!({"world":"sylvarant","name":"First","position":[199.75,400.],"radius":40.,"map_listed":true,"shops":[shops[0]]});
        let mut alias =
            json!({"world":"sylvarant","name":"Second","position":[800.,1000.],"radius":50.});
        crate::check::install! { fixture, "base";
            first.entry_path() => value(&original);
            second.entry_path() => value(&alias);
            other.entry_path() => json {"world":"tethe_alla","name":"Other world","position":[1000.,1000.],"radius":50.};
        }
        let capture = || -> Result<Files> {
            let mut snapshot = fixture.open_packages(&mods)?.snapshot();
            snapshot.capture_catalogue::<Landmark>(&|| false)?;
            tests::prepare(snapshot, true)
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
        fixture.publish("mod", &first.entry_path(), edit);
        alias["visit_alias"] = json!(first);
        fixture.publish("mod", &second.entry_path(), alias);
        let current = prepare(&capture()?)?;
        observe!(
            current.locations[&first].name => "Renamed town",
            current.locations[&first].map_point() => [21, 31],
            !current.locations[&first].map_listed,
            current.locations[&second].visit_alias.as_ref() => Some(&first),
            current.locations[&other] => before.locations[&other],
        );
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
        assert_eq!(
            serde_json::to_value(document)?,
            source,
            "prepared locations must not become another editable copy"
        );
        crate::check::reject_changes::<document::Document>(&source, [("/locations", json!({}))]);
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
