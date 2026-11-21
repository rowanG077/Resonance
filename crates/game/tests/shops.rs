//! Every recovered inventory runs through the same native service and basket UI.
#[path = "common/action.rs"]
mod action;
mod common;
use action::Action::{self, *};
use resonance_events::{EventRuntime, party::Party};
use resonance_game::{
    field::shop::{Choice, Focus, Shop},
    menu::Resources,
};
use std::sync::Arc;

fn resources() -> Arc<Resources> {
    common::menu_resources(common::gameplay(&common::library(), true).unwrap()).unwrap()
}

fn request(resources: &Arc<Resources>, selector: u16, party: Party) -> EventRuntime {
    let events = common::merchant_request(resources, selector, party).unwrap();
    for address in [0x24, 0x28] {
        assert_eq!(
            events
                .memory()
                .read(address, symphonia_script::Width::S32)
                .unwrap(),
            31
        );
    }
    events
}

fn assert_resumed(events: &mut EventRuntime) {
    assert!(!events.world.event_flags.contains(&511));
    events.step().unwrap();
    assert!(events.world.event_flags.contains(&511));
    for address in [0x20, 0x24, 0x28] {
        assert_eq!(
            events
                .memory()
                .read(address, symphonia_script::Width::S32)
                .unwrap(),
            0
        );
    }
}

fn open(resources: &Arc<Resources>, id: u8, party: Party) -> (EventRuntime, Shop) {
    let mut events = request(resources, u16::from(id), party);
    let request = events.world.menu_request.take().unwrap();
    let key = common::original::<resonance_content::menu_data::world_map::Shop>(u32::from(id));
    assert_eq!(
        request.target,
        resonance_events::menu::Target::Shop(key.clone())
    );
    assert!(request.operation.is_pending());
    assert!(!events.world.event_flags.contains(&511));
    let mut shop = Shop::open(
        key,
        resources.clone(),
        events.world.party.as_mut().unwrap(),
        request.operation,
    )
    .unwrap();
    for _ in 0..10 {
        shop.step(Default::default(), events.world.party.as_mut().unwrap())
            .unwrap();
    }
    (events, shop)
}

fn press(shop: &mut Shop, party: &mut Party, action: Action) {
    shop.step(action.into(), party).unwrap();
    for _ in 0..3 {
        shop.step(Default::default(), party).unwrap();
    }
}

#[test]
#[ignore = "requires locally cooked shops and session definitions; no devices"]
fn all_shop_stock_can_be_bought_and_sold_without_losing_native_continuation() {
    let resources = resources();
    assert_eq!(resources.data.world_map.shops.len(), 52);
    let mut stock_count = 0;
    for (key, stock) in &resources.data.world_map.shops {
        let id = resources
            .files
            .library()
            .unwrap()
            .document::<resonance_content::resources::NativeBindings<
                resonance_content::menu_data::world_map::Shop,
            >>("bindings/shops.jsonc")
            .unwrap()
            .original(key)
            .unwrap();
        let stock_items = stock.items();
        let mut party = Party::new(&resources.session, Default::default()).unwrap();
        party.gald = 99_999_999;
        let (mut events, mut shop) = open(&resources, id as u8, party);
        let party = events.world.party.as_mut().unwrap();
        assert!(party.travel.visited_shops.contains(key));
        press(&mut shop, party, Accept);
        assert_eq!(
            shop.rows.iter().map(|r| r.id).collect::<Vec<_>>(),
            stock_items
                .iter()
                .map(|key| resources.data.item_ui_handle(key).unwrap())
                .collect::<Vec<_>>()
        );
        let sale_total: u32 = stock_items
            .iter()
            .map(|id| resources.data.items[id].price)
            .sum();
        for row in 0..stock_items.len() {
            assert_eq!(shop.row, row);
            press(&mut shop, party, Right);
            if row + 1 < stock_items.len() {
                press(&mut shop, party, Down);
            }
        }
        assert_eq!(shop.total(party), sale_total * 2);
        assert!(
            party.items.is_empty(),
            "basket must not transfer before confirmation"
        );
        press(&mut shop, party, Accept);
        assert_eq!(shop.focus, Focus::Confirm { yes: true });
        press(&mut shop, party, Cancel);
        assert_eq!(
            shop.total(party),
            sale_total * 2,
            "cancel confirmation retains basket"
        );
        press(&mut shop, party, Accept);
        press(&mut shop, party, Accept);
        assert_eq!(shop.focus, Focus::Root);
        assert_eq!(party.gald, 99_999_999 - sale_total * 2);
        assert_eq!(party.spent_gald, sale_total * 2);
        assert!(
            stock_items
                .iter()
                .all(|id| party.items.get(id) == Some(&1) && party.found_items.contains(id))
        );
        stock_count += stock_items.len();

        press(&mut shop, party, Right);
        assert_eq!(shop.choice, Choice::Sell);
        press(&mut shop, party, Accept);
        for category in 0..7 {
            assert_eq!(shop.category, category);
            assert_eq!(shop.focus, Focus::Categories);
            if !shop.rows.is_empty() {
                press(&mut shop, party, Accept);
                for row in 0..shop.rows.len() {
                    press(&mut shop, party, Alternate);
                    if row + 1 < shop.rows.len() {
                        press(&mut shop, party, Down);
                    }
                }
                press(&mut shop, party, Accept);
                press(&mut shop, party, Accept);
            }
            if category != 6 {
                press(&mut shop, party, Right);
            }
        }
        assert!(party.items.is_empty(), "shop {id} left unsold stock");
        assert_eq!(party.gald, 99_999_999 - sale_total);
        press(&mut shop, party, Cancel);
        press(&mut shop, party, Cancel);
        for _ in 0..10 {
            shop.step(Default::default(), party).unwrap();
        }
        assert!(shop.closed);
        assert_resumed(&mut events);
    }
    assert_eq!(stock_count, 608);
}

#[test]
#[ignore = "requires current full cooked shops and session definitions; no devices"]
fn shop_visit_groups_follow_content_preserve_saved_ids_and_reject_invalid_data() {
    let original = resources();
    for group in [&[17, 50][..], &[18, 40], &[29, 45]] {
        for &id in group {
            let party = Party::new(&original.session, Default::default()).unwrap();
            let (events, _) = open(&original, id, party);
            assert_eq!(
                events.world.party.unwrap().travel.visited_shops,
                group
                    .iter()
                    .map(
                        |&id| common::original::<resonance_content::menu_data::world_map::Shop>(
                            u32::from(id)
                        )
                    )
                    .collect()
            );
        }
    }
    let mut changed = Resources {
        session: original.session.clone(),
        data: original.data.clone(),
        files: original.files.clone(),
    };
    let mut data = (*changed.data).clone();
    for shop in data.world_map.shops.values_mut() {
        shop.visits.clear();
    }
    let group: std::collections::BTreeSet<_> = [1, 2, 3]
        .map(common::original::<resonance_content::menu_data::world_map::Shop>)
        .into();
    for key in &group {
        data.world_map.shops.get_mut(key).unwrap().visits = group.clone();
    }
    changed.data = Arc::new(data);
    let changed = Arc::new(changed);
    for id in [1, 2, 3, 17] {
        let party = Party::new(&changed.session, Default::default()).unwrap();
        let (events, _) = open(&changed, id, party);
        let party = events.world.party.unwrap();
        let expected = if id == 17 {
            [common::original::<
                resonance_content::menu_data::world_map::Shop,
            >(17)]
            .into()
        } else {
            [1, 2, 3]
                .map(common::original::<resonance_content::menu_data::world_map::Shop>)
                .into()
        };
        assert_eq!(party.travel.visited_shops, expected);
        let saved = serde_json::to_vec(&party.travel).unwrap();
        let restored: resonance_events::party::Travel = serde_json::from_slice(&saved).unwrap();
        restored.validate().unwrap();
        assert_eq!(restored.visited_shops, expected);
    }
    let mut invalid = Resources {
        session: changed.session.clone(),
        data: changed.data.clone(),
        files: changed.files.clone(),
    };
    let mut data = (*invalid.data).clone();
    data.world_map
        .shops
        .get_mut(&common::original::<
            resonance_content::menu_data::world_map::Shop,
        >(1))
        .unwrap()
        .visits = [
        common::original::<resonance_content::menu_data::world_map::Shop>(1),
        resonance_content::menu_data::world_map::ShopKey::new("shops/missing").unwrap(),
    ]
    .into();
    invalid.data = Arc::new(data);
    let invalid = Arc::new(invalid);
    let party = Party::new(&invalid.session, Default::default()).unwrap();
    let mut events = request(&invalid, 1, party);
    let operation = events.world.menu_request.take().unwrap().operation;
    assert!(
        Shop::open(
            common::original::<resonance_content::menu_data::world_map::Shop>(1),
            invalid,
            events.world.party.as_mut().unwrap(),
            operation
        )
        .is_err()
    );
    assert!(events.world.party.unwrap().travel.visited_shops.is_empty());
}

#[test]
#[ignore = "requires locally cooked shops and session definitions; no devices"]
fn cancelling_shop_or_main_menu_returns_zero_and_clears_script_status() {
    let resources = resources();
    let party = Party::new(&resources.session, Default::default()).unwrap();
    let (mut events, mut shop) = open(&resources, 1, party.clone());
    press(&mut shop, events.world.party.as_mut().unwrap(), Cancel);
    for _ in 0..10 {
        shop.step(Default::default(), events.world.party.as_mut().unwrap())
            .unwrap();
    }
    assert!(shop.closed);
    assert_resumed(&mut events);

    let mut events = request(&resources, 9995, party);
    let request = events.world.menu_request.take().unwrap();
    assert_eq!(request.target, resonance_events::menu::Target::Main);
    events.step().unwrap();
    assert!(!events.world.event_flags.contains(&511));
    request.operation.complete(Some(0)).unwrap();
    assert_resumed(&mut events);
}

#[test]
#[ignore = "requires locally cooked shops and session definitions; no devices"]
fn basket_limits_personal_discount_equipment_return_and_cancel_are_transactional() {
    let resources = resources();
    let mut party = Party::new(&resources.session, Default::default()).unwrap();
    party.gald = 199;
    let (mut events, mut shop) = open(&resources, 1, party);
    let party = events.world.party.as_mut().unwrap();
    press(&mut shop, party, Accept);
    press(&mut shop, party, PageDown);
    assert_eq!((shop.row, shop.first), (7, 7));
    press(&mut shop, party, PageDown);
    assert_eq!((shop.row, shop.first), (13, 7));
    press(&mut shop, party, PageUp);
    assert_eq!((shop.row, shop.first), (6, 0));
    press(&mut shop, party, PageUp);
    assert_eq!((shop.row, shop.first), (0, 0));
    let id = shop.rows[0].id;
    let item = resources.data.item_ui_key(id).unwrap().clone();
    let base = resources.data.items[&item].price;
    let price = base * 2;
    party.gald = price - 1;
    press(&mut shop, party, Accept);
    assert_eq!(shop.focus, Focus::Items);
    assert_eq!(shop.rows[0].quantity, 0);
    party.gald = price * 3;
    press(&mut shop, party, Alternate);
    assert_eq!(shop.rows[0].quantity, 3);
    press(&mut shop, party, Right);
    assert_eq!(shop.rows[0].quantity, 3, "basket must respect total funds");
    press(&mut shop, party, Cancel);
    assert!(party.items.is_empty());
    press(&mut shop, party, Accept);
    assert_eq!(
        shop.total(party),
        0,
        "re-entering Buy discards the cancelled basket"
    );
    party.gald = 99_999_999;
    let cap = resources.session.items[&item].stack_limit;
    party
        .change_item(&resources.session, &item, cap as i8 - 1)
        .unwrap();
    press(&mut shop, party, Alternate);
    assert_eq!(
        shop.rows[0].quantity, 1,
        "owned items consume basket capacity"
    );
    press(&mut shop, party, Accept);
    press(&mut shop, party, Down);
    press(&mut shop, party, Accept);
    assert_eq!(
        party.items[&item],
        cap - 1,
        "No leaves the inventory unchanged"
    );
    assert_eq!(shop.focus, Focus::Items);
    let regal = common::original::<resonance_content::characters::Entry>(8);
    party.formation.push(regal.clone());
    let index = party.member_index(&regal).unwrap();
    party.members[index].ex_skills[0] =
        Some(common::original::<resonance_content::ex_skills::Skill>(50));
    assert_eq!(shop.unit_price(id, party), base * 180 / 100);
    party.formation.pop();
    assert_eq!(
        shop.unit_price(id, party),
        price,
        "Personal requires Regal in formation"
    );
    press(&mut shop, party, Cancel);
    press(&mut shop, party, Right);
    press(&mut shop, party, Accept);
    press(&mut shop, party, Accept);
    party.members.rotate_right(1);
    party.formation.push(regal);
    party.gald = 99_999_998;
    assert_eq!(shop.unit_price(id, party), base * 110 / 100);
    let mut expensive = (*resources.data).clone();
    expensive.items.get_mut(&item).unwrap().price = u32::MAX;
    shop.resources = Arc::new(Resources {
        session: resources.session.clone(),
        data: Arc::new(expensive),
        files: resources.files.clone(),
    });
    press(&mut shop, party, Alternate);
    assert_eq!(shop.total(party), u32::MAX);
    press(&mut shop, party, Accept);
    press(&mut shop, party, Accept);
    assert_eq!(
        party.gald, 99_999_999,
        "sale proceeds saturate at the currency limit"
    );
    assert!(!party.items.contains_key(&item));
    press(&mut shop, party, Cancel);
    press(&mut shop, party, Right);
    assert_eq!(shop.choice, Choice::Equip);
    press(&mut shop, party, Accept);
    for _ in 0..10 {
        shop.step(Default::default(), party).unwrap();
    }
    assert!(shop.take_equipment_request());
    assert!(!shop.closed);
    shop.return_from_equipment();
    for _ in 0..10 {
        shop.step(Default::default(), party).unwrap();
    }
    assert_eq!(shop.focus, Focus::Root);
    events.cancel();
    assert!(events.world.menu_request.is_none());
}

fn open_crafting(
    resources: &Arc<Resources>,
    vendor: u8,
) -> (EventRuntime, resonance_game::field::crafting::Crafting) {
    use resonance_game::field::crafting::Crafting;
    let party = Party::new(&resources.session, Default::default()).unwrap();
    let mut events = request(resources, 9999 + u16::from(vendor), party);
    let request = events.world.menu_request.take().unwrap();
    assert_eq!(
        request.target,
        resonance_events::menu::Target::Crafting(common::original::<
            resonance_content::menu_data::crafting::Vendor,
        >(u32::from(vendor)))
    );
    let mut crafting = Crafting::open(
        common::original::<resonance_content::menu_data::crafting::Vendor>(u32::from(vendor)),
        resources.clone(),
        request.operation,
    )
    .unwrap();
    for _ in 0..10 {
        crafting
            .step(Default::default(), events.world.party.as_mut().unwrap())
            .unwrap();
    }
    (events, crafting)
}

#[test]
#[ignore = "requires locally cooked crafting and session definitions; no devices"]
fn every_recipe_consumes_its_materials_without_charging_gald() {
    let resources = resources();
    let mut party = Party::new(&resources.session, Default::default()).unwrap();
    party.gald = 123;
    for recipe in resources.data.crafting.recipes.values() {
        party.items.clear();
        for (item, &count) in &recipe.ingredients {
            party.items.insert(item.clone(), count.try_into().unwrap());
        }
        party.craft(&resources.session, recipe).unwrap();
        assert_eq!(party.items, [(recipe.result.clone(), 1)].into());
        assert!(party.found_items.contains(&recipe.result));
        assert_eq!((party.gald, party.spent_gald), (123, 0));
    }
}

#[test]
#[ignore = "requires locally cooked crafting and session definitions; no devices"]
fn luin_crafting_checks_capacity_materials_and_confirmation() {
    use resonance_game::field::crafting::Focus;
    let resources = resources();
    let (mut events, mut crafting) = open_crafting(&resources, 5);
    let party = events.world.party.as_mut().unwrap();
    let recipe = crafting.selected().unwrap().clone();
    let material = recipe.ingredients.keys().next().unwrap().clone();
    let cap = resources.session.items[&recipe.result].stack_limit;
    for (item, &count) in &recipe.ingredients {
        party.items.insert(item.clone(), count.try_into().unwrap());
    }
    party.items.insert(recipe.result.clone(), cap);
    crafting.step(Accept.into(), party).unwrap();
    assert_eq!(crafting.focus, Focus::InventoryFull);
    crafting.step(Accept.into(), party).unwrap();
    party.items.clear();
    crafting.step(Accept.into(), party).unwrap();
    assert_eq!(crafting.focus, Focus::MissingMaterials);
    crafting.step(Cancel.into(), party).unwrap();
    party.items = recipe
        .ingredients
        .iter()
        .map(|(item, &count)| (item.clone(), count.try_into().unwrap()))
        .collect();
    let before = party.items.clone();
    crafting.step(Accept.into(), party).unwrap();
    crafting.step(Down.into(), party).unwrap();
    crafting.step(Accept.into(), party).unwrap();
    assert_eq!(party.items, before, "No cancels the exchange");
    crafting.step(Accept.into(), party).unwrap();
    party.items.remove(&material);
    crafting.step(Accept.into(), party).unwrap();
    assert_eq!(
        crafting.focus,
        Focus::MissingMaterials,
        "recheck before consuming anything"
    );
    let mut missing = before;
    missing.remove(&material);
    assert_eq!(party.items, missing);
    crafting.step(Cancel.into(), party).unwrap();
    crafting.step(Start.into(), party).unwrap();
    assert!(crafting.statistics);
    for (input, expected_row) in [(PageDown, 9), (PageDown, 18), (PageUp, 9)] {
        crafting.step(input.into(), party).unwrap();
        assert_eq!(crafting.row, expected_row);
        assert!(
            (crafting.first..crafting.first + resonance_game::field::crafting::VISIBLE_ROWS)
                .contains(&crafting.row)
        );
        assert!(
            crafting.first + resonance_game::field::crafting::VISIBLE_ROWS
                <= crafting.recipes().len()
        );
        crafting.step(Idle.into(), party).unwrap();
    }
}
