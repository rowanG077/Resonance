use super::*;
use resonance_content::menu_data::Ingredient;

#[test]
#[ignore = "requires cooked fields and menus; CPU only"]
fn shop_paint_tracks_the_basket_member_preview_and_sell_tabs() -> Result<()> {
    use resonance_events::{
        input::Button::{self, *},
        menu::Target,
    };
    use symphonia_constants::InventoryTab;

    use test_support::walk;
    let mut fixture = test_support::Fixture::load()?;
    // Put the first member's weapon at the head of the merchant's stock so
    // real controller input exercises both the marker and stat comparison.
    let id = fixture.library().native_key(1)?;
    let weapon = fixture.party.members[0].equipment[0]
        .clone()
        .context("missing weapon")?;
    let data = fixture.rules_mut();
    let shop = data.world_map.shops.get_mut(&id).unwrap();
    shop.stock.insert(weapon, i32::MIN);
    // The second row exceeds the VM's signed range, even with a discount.
    data.items.get_mut(&shop.items()[1]).unwrap().price = u32::MAX;
    fixture.party.gald = 99_999_999;
    fixture.party.items.clear();
    let art = fixture.stage()?.art;
    let mut field = script_external::service(&fixture, Target::Shop(id))?;
    let paint = |field: &mut FieldSession, keys: &[Button], wait, anchor| -> Result<DrawBatches> {
        walk(field, keys, wait)?;
        let batches = art.field_draw(field, 0)?;
        let scripts = field.service.as_ref().unwrap().scripts().unwrap();
        let fade = scripts
            .frame()
            .unwrap()
            .value("menu::shop_state::view.fade")
            .unwrap();
        let opacity = 255 - u8::try_from(fade)?;
        fixture.expect_layers(&batches, 0, 4, |draw| draw.cursor_trail(anchor, opacity));
        Ok(batches)
    };

    // The merchant event has already advanced the slide once.
    paint(&mut field, &[], 0, [-294., 72.])?;
    walk(&mut field, &[], 9)?;
    // The suspended shop must not override Equip's selected wearer.
    let mut equip = resonance_events::Fork::fork(&field, &mut Default::default());
    walk(&mut equip, &[Right, Right, Accept], 24)?;
    equip.step(test_support::tap(NextPage))?;
    assert_eq!(equip.menu.as_ref().unwrap().character, 1);
    let from_shop = art.field_draw(&equip, 0)?;
    equip.service.take().unwrap();
    assert!(from_shop == art.field_draw(&equip, 0)?);
    // The merchant owns this return. Never mount or run a mod's Main.
    let child = equip.menu.as_mut().unwrap();
    test_support::press(child, &[Cancel, Cancel], 24)?;
    assert!(child.closed && child.page() == Page::Equip);

    let text = (1, DrawRole::Text, FONT);
    let detail = paint(&mut field, &[Accept, Right], 15, [32., 96.])?;
    let mut expected = fixture.drawing(0);
    expected.text("4,294,967,295", [0.; 2], 14., 9)?;
    let price = expected.batches[&text].uv();
    assert!(
        detail[&text]
            .uv()
            .windows(price.len())
            .any(|uv| uv == price.as_slice())
    );
    let stats = paint(&mut field, &[Start], 0, [32., 96.])?;
    assert!(detail[&text] != stats[&text]);
    let scrolling = paint(&mut field, &[Down; 7], 0, [32., 264.])?;
    assert!(scrolling[&text].iter().any(|q| q.source.is_some()));
    walk(&mut field, &[], 4)?;
    walk(&mut field, &[Up; 7], 4)?;
    for (keys, anchor) in [
        (&[Menu][..], [436., 110.]),
        (&[Accept], [500., 68.]),
        (&[Cancel, Cancel, Accept], [284., 380.]),
        (&[Down], [284., 408.]),
    ] {
        let batches = paint(&mut field, keys, 0, anchor)?;
        assert!(
            test_support::cursor(&batches, 1).is_some(),
            "missing shop cursor at {anchor:?}"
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
    let data = fixture.rules();
    let (recipe, food) = data
        .cooking
        .recipes
        .iter()
        .find_map(|(key, recipe)| {
            recipe.required.iter().find_map(|ingredient| {
                let Ingredient::Item(id) = ingredient else {
                    return None;
                };
                let item = &data.items[id];
                (item.price > 0 && item.category.inventory_tab() == Some(InventoryTab::Food))
                    .then_some((key, id))
            })
        })
        .context("missing food recipe")?;
    let party = field.events.world.party.as_mut().unwrap();
    party.items.insert(food.clone(), 1);
    walk(&mut field, &[Cancel, Left, Left, Left, Accept], 0)?;
    let party = field.events.world.party.as_mut().unwrap();
    party.cooking.known.clear();
    let unknown = paint(&mut field, &[], 0, [32., 96.])?;
    let party = field.events.world.party.as_mut().unwrap();
    party.cooking.known.insert(recipe.clone());
    let known = paint(&mut field, &[], 0, [32., 96.])?;
    assert!(known[&text].len() > unknown[&text].len());
    Ok(())
}
