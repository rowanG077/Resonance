use super::*;
use resonance_content::menu_data::Ingredient;

#[test]
#[ignore = "requires cooked fields and menus; CPU only"]
fn shop_paint_tracks_the_basket_member_preview_and_sell_tabs() -> Result<()> {
    use resonance_events::{
        input::Button::{self, *},
        menu::Target,
    };
    use std::sync::Arc;
    use symphonia_constants::InventoryTab;

    let mut fixture = test_support::Fixture::load()?;
    // Put the first member's weapon at the head of the merchant's stock so
    // real controller input exercises both the marker and stat comparison.
    let id = fixture.library().native_key(1)?;
    let weapon = fixture.party.members[0].equipment[0]
        .clone()
        .context("missing weapon")?;
    let data = Arc::make_mut(&mut fixture.data);
    let shop = data.world_map.shops.get_mut(&id).unwrap();
    shop.stock.insert(weapon, i32::MIN);
    // The second row exceeds the VM's signed range, even with a discount.
    data.items.get_mut(&shop.items()[1]).unwrap().price = u32::MAX;
    fixture.party.gald = 99_999_999;
    fixture.party.items.clear();
    let art = fixture.artwork(&mut World::new())?;
    let mut field = script_external::service(&fixture, Target::Shop(id))?;
    let paint = |field: &mut FieldSession, keys: &[Button], wait, anchor| -> Result<DrawBatches> {
        for input in test_support::inputs(keys, wait) {
            field.step(input)?;
        }
        let batches = fixture.field_draw(&art, field, 0)?;
        let scripts = field.shop.as_ref().unwrap().scripts.as_ref().unwrap();
        let fade = scripts
            .frame()
            .unwrap()
            .value("menu::shop_state::view.fade")
            .unwrap();
        let mut expected = fixture.drawing(0);
        expected.plane = 4;
        expected.cursor_trail(anchor, 255 - u8::try_from(fade)?);
        for (key, batch) in expected.batches {
            assert!(batches.get(&key) == Some(&batch), "cursor at {anchor:?}");
        }
        Ok(batches)
    };

    // The merchant event has already advanced the slide once.
    paint(&mut field, &[], 0, [-294., 72.])?;
    for input in test_support::inputs(&[], 9) {
        field.step(input)?;
    }
    // The suspended shop must not override Equip's selected wearer.
    let mut equip = field.fork_for_prediction(&mut Default::default());
    for input in test_support::inputs(&[Right, Right, Accept], 24) {
        equip.step(input)?;
    }
    equip.step(test_support::tap(NextPage))?;
    assert_eq!(equip.menu.as_ref().unwrap().character, 1);
    let from_shop = fixture.field_draw(&art, &equip, 0)?;
    equip.shop.take().unwrap();
    assert!(from_shop == fixture.field_draw(&art, &equip, 0)?);
    // The merchant owns this return. Never mount or run a mod's Main.
    let child = equip.menu.as_mut().unwrap();
    for input in test_support::inputs(&[Cancel, Cancel], 24) {
        child.step(input);
    }
    assert!(child.take_failure().is_none());
    assert!(child.closed && child.page() == Page::Equip);

    let text = (1, DrawRole::Text, FONT);
    let detail = paint(&mut field, &[Accept, Right], 15, [32., 96.])?;
    let mut expected = fixture.drawing(0);
    expected.text("4,294,967,295", [0.; 2], 14., 9)?;
    let price = &expected.batches[&text].uv;
    assert!(
        detail[&text]
            .uv
            .windows(price.len())
            .any(|uv| uv == price.as_slice())
    );
    let stats = paint(&mut field, &[Start], 0, [32., 96.])?;
    assert!(detail[&text] != stats[&text]);
    let scrolling = paint(&mut field, &[Down; 7], 0, [32., 264.])?;
    assert!(!scrolling[&text].clipped_bounds.is_empty());
    for input in test_support::inputs(&[], 4).chain(test_support::inputs(&[Up; 7], 4)) {
        field.step(input)?;
    }
    for (keys, anchor) in [
        (&[Menu][..], [436., 110.]),
        (&[Accept], [500., 68.]),
        (&[Cancel, Cancel, Accept], [284., 380.]),
        (&[Down], [284., 408.]),
    ] {
        let batches = paint(&mut field, keys, 0, anchor)?;
        assert!(
            batches
                .keys()
                .any(|&(plane, role, _)| plane == 1 && role == DrawRole::Cursor)
        );
    }
    let categories = paint(
        &mut field,
        &[Cancel, Cancel, Right, Accept, Right, Right],
        0,
        [254., 68.],
    )?;
    let empty = paint(&mut field, &[Accept], 0, [254., 68.])?;
    assert!(categories[&text] != empty[&text]);

    // A known recipe replaces the portraits when the selected item is food.
    let (recipe, food) = fixture
        .data
        .cooking
        .recipes
        .iter()
        .find_map(|(key, recipe)| {
            recipe
                .required
                .iter()
                .find_map(|ingredient| match ingredient {
                    Ingredient::Item(id)
                        if fixture.data.items[id].price > 0
                            && fixture.data.items[id].category.inventory_tab()
                                == Some(InventoryTab::Food) =>
                    {
                        Some((key, id))
                    }
                    _ => None,
                })
        })
        .context("missing food recipe")?;
    let party = field.events.world.party.as_mut().unwrap();
    party.items.insert(food.clone(), 1);
    for key in [Cancel, Left, Left, Left, Accept] {
        field.step(test_support::tap(key))?;
    }
    let party = field.events.world.party.as_mut().unwrap();
    party.cooking.known.clear();
    let unknown = paint(&mut field, &[], 0, [32., 96.])?;
    let party = field.events.world.party.as_mut().unwrap();
    party.cooking.known.insert(recipe.clone());
    let known = paint(&mut field, &[], 0, [32., 96.])?;
    assert!(known[&text].positions.len() > unknown[&text].positions.len());
    Ok(())
}
