//! Resolve a landmark's shop variant and report only discovered stock.
use super::*;
use resonance_content::{
    items::Key as ItemKey,
    menu_data::{MenuData, world_map::ShopKey},
    overworld::{Landmark, WORLD_DEPTH, WORLD_WIDTH, landmarks},
};
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Cache {
    locations: [Option<Vec<landmarks::Key>>; 2],
    stock: BTreeMap<ShopKey, Vec<ItemKey>>,
}

const SOURCE: Type = variants!("game::world_map::Source", Current = 0, Map(I32) = 1);
const DIRECTORY: Type = record! {
    "game::world_map::Directory", world, locations, shops, items, item,
};
const OVERVIEW: Type = record!("game::world_map::Overview", title: TEXT, x, y);
const TARGET: Type = variants! {
    "game::world_map::Target", Location(I32) = 0, Shop(I32, I32) = 1,
};
const POINT: Type = record!("game::world_map::Point", name: TEXT, x, y, visited: Bool);

struct Selection<'a> {
    data: &'a MenuData,
    locations: usize,
    landmark: Option<&'a Landmark>,
    shops: &'a [ShopKey],
}

fn selection<'a>(
    menu: &'a Menu,
    cache: &mut Cache,
    world: i32,
    row: i32,
) -> Result<Selection<'a>, String> {
    let checkpoint = menu.checkpoint.as_ref().ok_or("missing map checkpoint")?;
    let data = &menu.resources.as_ref().ok_or("missing map data")?.data;
    let locations = cache
        .locations
        .get_mut(world as usize)
        .ok_or("invalid map world")?
        .get_or_insert_with(|| {
            menu.map_locations(world as usize)
                .into_iter()
                .map(|(key, _)| key)
                .collect()
        });
    let landmark = locations
        .get(row as usize)
        .map(|id| &data.world_map.locations[id]);
    let globals = &checkpoint.progress().script_globals;
    let shops = landmark.map_or(&[][..], |location| location.shops(globals));
    Ok(Selection {
        data,
        locations: locations.len(),
        landmark,
        shops,
    })
}

// Landmark points and the party position use 200 travel units per map pixel.
fn coordinates([x, y]: [i16; 2]) -> Result<[i32; 2], String> {
    if !(0..(WORLD_WIDTH / 200.) as i16).contains(&x)
        || !(0..(WORLD_DEPTH / 200.) as i16).contains(&y)
    {
        return Err("invalid selected map position".into());
    }
    Ok([x.into(), y.into()])
}

menu_reads! {
    world_map::directory(source: SOURCE, location, shop, item) -> DIRECTORY => |h, a| {
        let (menu, cache) = h.cached(Page::WorldMap)?;
        if a[2..].iter().any(|&i| i < 0) {
            return Err("invalid world map query".into());
        }
        // Direct entry follows the overworld checkpoint. Items supplies a specific map.
        let world = match (a[0], &menu.checkpoint) {
            (0, Some(crate::Checkpoint::World(map))) => map.state().map_err(|e| e.to_string())?.world.index() as i32,
            (0, _) => 0,
            _ => a[1],
        };
        let selected = selection(menu, &mut cache.world_map, world, a[2])?;
        // A shorter child list can momentarily have no selection until the user enters it.
        let stock = selected.shops.get(a[3] as usize).map_or(&[][..], |id| {
            cache.world_map.stock.entry(id.clone()).or_insert_with(|| menu.map_stock(id)).as_slice()
        });
        let item = items::optional_id(selected.data, stock.get(a[4] as usize))?;
        Ok(NativeResult::Values(vec![
            world, selected.locations as i32, selected.shops.len() as i32, stock.len() as i32, item,
        ]))
    };
    world_map::point(world, target: TARGET) -> POINT => |h, a, t| {
        let (menu, cache) = h.cached(Page::WorldMap)?;
        let selected = selection(menu, &mut cache.world_map, a[0], a[2])?;
        let location = selected.landmark.ok_or("invalid location row")?;
        let [x, y] = coordinates(location.map_point())?;
        // Shops share the landmark's coordinates but have independent visit flags.
        let (name, visited) = if a[1] == 0 {
            (location.name.as_str(), true)
        } else {
            let id = selected.shops.get(a[3] as usize).ok_or("invalid map shop row")?;
            let name = selected.data.shop_text(id).map_err(|e| e.to_string())?;
            (name, menu.party().travel.visited_shops.contains(id))
        };
        Ok(NativeResult::Values(vec![t.insert(name)?, x, y, visited.into()]))
    };
    world_map::overview(world) -> OVERVIEW => |h, a, t| {
        let menu = h.page(Page::WorldMap)?;
        let checkpoint = menu.checkpoint.as_ref().ok_or("missing map checkpoint")?;
        let data = h.data()?;
        let world = a[0] as usize;
        let names = &data.world_map_text().map_err(|e| e.to_string())?.names;
        let title = names.get(world).ok_or("invalid map world")?;
        let travel = &menu.party().travel;
        let current = match checkpoint {
            crate::Checkpoint::World(_) => travel.overworld.as_ref()
                .filter(|state| state.world.index() == world)
                .map(|state| {
                    let [x, z, _] = state.position.map();
                    [(x / 200.).trunc() as i16, (z / 200.).trunc() as i16]
                }),
            crate::Checkpoint::Field(_) => travel.current_location.as_ref()
                .and_then(|id| data.world_map.locations.get(id))
                .filter(|location| location.world.index() == world)
                .map(Landmark::map_point),
        };
        let [x, y] = current.map(coordinates).transpose()?.unwrap_or([-1; 2]);
        Ok(NativeResult::Values(vec![t.insert(title)?, x, y]))
    };
}
