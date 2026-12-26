use super::*;

impl Canvas<'_, '_> {
    pub(super) fn world_map_resource(&mut self, world: i32, [x, y, w, h]: [f32; 4]) -> Result<()> {
        let mut maps = MenuArt::WORLD_MAP_TEXTURES;
        let index = maps.nth(world.try_into()?).context("invalid world map")?;
        let texture = self.draw.spec.texture(index)?;
        self.draw.quad_role(
            DrawRole::Content,
            MaterialKey::Texture(index),
            [x, y, x + w, y + h],
            [0., 0., texture.width as f32, texture.height as f32],
            [1.; 4],
        );
        Ok(())
    }
}

#[test]
#[ignore = "requires cooked game assets, CPU only"]
fn map_stock_scroll_and_cursor_survive_fading_back_to_shops() -> Result<()> {
    let mut fixture = test_support::Fixture::load()?;
    let data = &fixture.data.world_map;
    fixture.party.travel.visited_locations = data.locations.keys().cloned().collect();
    fixture.party.travel.visited_shops = data.shops.keys().cloned().collect();
    let mut menu = fixture.menu(Page::WorldMap);
    let globals = &menu.checkpoint.as_ref().unwrap().progress().script_globals;
    let (location, shop) = menu
        .map_locations(0)
        .iter()
        .enumerate()
        .find_map(|(row, (_, landmark))| {
            landmark
                .shops(globals)
                .iter()
                .position(|id| data.shops[id].stock.len() >= 10)
                .map(|shop| (row, shop))
        })
        .context("missing map shop with scrollable stock")?;
    menu.prime_page()?;
    // At the last tick of the fade the active shop cursor still draws above stock.
    for (focus, opacity) in [(2, 255), (1, 31), (1, 0)] {
        for (key, value) in [
            ("locations.row", location as i32),
            ("locations.first", location as i32),
            ("shops.row", shop as i32),
            ("shops.first", shop as i32),
            ("shops_opacity", 255),
            ("items.row", 8),
            ("items.first", 1),
            ("description_opacity", 255),
            ("focus", focus),
            ("items_opacity", opacity),
            ("items.scroll", i32::from(focus == 2)),
        ] {
            menu.ui
                .set_instance(&format!("menu::world_map_state::view.{key}"), value);
        }
        let mut draw = fixture.drawing(15);
        draw.paint_menu_test(&menu)?;
        for arrow in [SCROLL_UP, SCROLL_DOWN] {
            assert_eq!(
                draw.batches
                    .contains_key(&(3, DrawRole::Scroll, MaterialKey::Texture(arrow))),
                opacity != 0
            );
        }
        let cursor = |plane| {
            draw.batches
                .keys()
                .any(|&(p, role, _)| p == plane && role == DrawRole::Cursor)
        };
        assert!(cursor(1));
        assert_eq!(cursor(2), focus == 2 || opacity == 0);
        assert_eq!(cursor(3), opacity != 0);
    }
    Ok(())
}
