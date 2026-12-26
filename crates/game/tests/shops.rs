//! Scripted vendor screens submit orders to the field service that owns the trade.
#[path = "common/action.rs"]
mod action;
mod common;
#[path = "common/menu_fixture.rs"]
mod fixture;
use action::Action::{self, *};
use anyhow::Result;
use fixture::item;
use resonance_content::{
    menu_data::world_map::{Shop as ShopDefinition, ShopKey},
    resources::NativeBindings,
};
use resonance_events::{
    EventRuntime,
    menu::{Request, Target},
    party::Party,
};
use resonance_game::{
    field::{crafting::Crafting, shop::Shop},
    menu::{
        Resources,
        script::{Catalog, UiState},
    },
};
use std::sync::Arc;
use symphonia_constants::ServiceCue;
use symphonia_script::Width;

fn resources() -> Arc<Resources> {
    common::menu_resources(common::gameplay(&common::library(), true).unwrap()).unwrap()
}

fn request(resources: &Arc<Resources>, selector: u16, party: Party) -> EventRuntime {
    let events = common::merchant_request(resources, selector, party).unwrap();
    for address in [0x24, 0x28] {
        assert_eq!(events.memory().read(address, Width::S32).unwrap(), 31);
    }
    events
}

fn assert_resumed(events: &mut EventRuntime) {
    assert!(!events.world.event_flags.contains(&511));
    events.step().unwrap();
    assert!(events.world.event_flags.contains(&511));
    for address in [0x20, 0x24, 0x28] {
        assert_eq!(events.memory().read(address, Width::S32).unwrap(), 0);
    }
}

fn open(resources: &Arc<Resources>, id: u8, party: Party) -> (EventRuntime, Shop) {
    let mut events = request(resources, u16::from(id), party);
    let Request { target, operation } = events.world.menu_request.take().unwrap();
    let library = resources.files.library().unwrap();
    let key = library.native_key(u32::from(id)).unwrap();
    assert_eq!(target, Target::Shop(key.clone()));
    assert!(operation.is_pending());
    let party = events.world.party.as_mut().unwrap();
    let mut shop = Shop::open(
        key,
        resources.clone(),
        party,
        operation,
        UiState::default(),
        false,
    )
    .unwrap();
    press(&mut shop, party, [Idle; 3]);
    (events, shop)
}

// Let a held direction release before the next button.
fn press<const N: usize>(shop: &mut Shop, party: &mut Party, actions: [Action; N]) {
    for action in actions {
        for input in [action, Idle, Idle, Idle] {
            shop.step(input.into(), party).unwrap();
        }
    }
}

fn fill_rows(shop: &mut Shop, party: &mut Party, action: Action) {
    for row in 0..shop.rows.len() {
        if row > 0 {
            press(shop, party, [Down]);
        }
        press(shop, party, [action]);
        assert_eq!(shop.rows[row].quantity, 1);
    }
}

#[test]
#[ignore = "requires locally cooked shops and session definitions; no devices"]
fn all_shop_stock_can_be_bought_and_sold_without_losing_native_continuation() {
    let resources = resources();
    assert_eq!(resources.data.world_map.shops.len(), 52);
    assert_eq!(check_stock(&resources), 608);
}

fn check_stock(resources: &Arc<Resources>) -> usize {
    let mut stock_count = 0;
    let library = resources.files.library().unwrap();
    let bindings: &NativeBindings<ShopDefinition> =
        library.document("bindings/shops.jsonc").unwrap();
    for (key, stock) in &resources.data.world_map.shops {
        let id = bindings.original(key).unwrap();
        let stock_items = stock.items();
        let mut party = Party::new(&resources.session, Default::default()).unwrap();
        party.gald = 99_999_999;
        let (mut events, mut shop) = open(resources, id as u8, party);
        let party = events.world.party.as_mut().unwrap();
        assert!(party.travel.visited_shops.contains(key));
        press(&mut shop, party, [Accept]);
        assert!(shop.rows.iter().map(|row| &row.id).eq(&stock_items));
        let sale_total: u32 = stock_items
            .iter()
            .map(|id| resources.data.items[id].price)
            .sum();
        fill_rows(&mut shop, party, Right);
        assert_eq!(shop.total(party), sale_total * 2);
        press(&mut shop, party, [Accept, Cancel]);
        assert!(party.items.is_empty());
        assert_eq!(shop.total(party), sale_total * 2);
        press(&mut shop, party, [Accept, Accept]);
        assert_eq!(party.gald, 99_999_999 - sale_total * 2);
        assert_eq!(party.spent_gald, sale_total * 2);
        assert!(
            stock_items
                .iter()
                .all(|id| party.items.get(id) == Some(&1) && party.found_items.contains(id))
        );
        stock_count += stock_items.len();

        press(&mut shop, party, [Right, Accept]);
        for category in 0..7 {
            if category != 0 {
                press(&mut shop, party, [Right]);
            }
            if !shop.rows.is_empty() {
                press(&mut shop, party, [Accept]);
                fill_rows(&mut shop, party, Alternate);
                press(&mut shop, party, [Accept, Accept]);
            }
        }
        assert!(party.items.is_empty(), "shop {id} left unsold stock");
        assert_eq!(party.gald, 99_999_999 - sale_total);
        press(&mut shop, party, [Cancel, Cancel, Idle, Idle, Idle]);
        assert!(shop.closed);
        assert_resumed(&mut events);
    }
    stock_count
}

#[test]
#[ignore = "requires current full cooked shops and session definitions; no devices"]
fn shop_visit_groups_follow_content_preserve_saved_ids_and_reject_invalid_data() {
    let original = resources();
    // Steam records each stock variant in Luin, Hima and Flanoir separately.
    for id in [17, 50, 18, 40, 29, 45] {
        let party = Party::new(&original.session, Default::default()).unwrap();
        let (events, _) = open(&original, id, party);
        let key = common::original::<ShopDefinition>(u32::from(id));
        let travel = events.world.party.unwrap().travel;
        assert_eq!(travel.visited_shops, [key].into());
    }
    let mut changed = original.clone();
    let data = Arc::make_mut(&mut Arc::make_mut(&mut changed).data);
    for shop in data.world_map.shops.values_mut() {
        shop.visits.clear();
    }
    let group: std::collections::BTreeSet<_> =
        [1, 2, 3].map(common::original::<ShopDefinition>).into();
    for key in &group {
        data.world_map.shops.get_mut(key).unwrap().visits = group.clone();
    }
    for id in [1, 2, 3, 17] {
        let party = Party::new(&changed.session, Default::default()).unwrap();
        let (events, _) = open(&changed, id, party);
        let party = events.world.party.unwrap();
        let expected = if id == 17 {
            [common::original::<ShopDefinition>(17)].into()
        } else {
            group.clone()
        };
        assert_eq!(party.travel.visited_shops, expected);
        let saved = serde_json::to_vec(&party.travel).unwrap();
        let restored: resonance_events::party::Travel = serde_json::from_slice(&saved).unwrap();
        restored.validate().unwrap();
        assert_eq!(restored.visited_shops, expected);
    }
    let mut invalid = changed;
    let data = Arc::make_mut(&mut Arc::make_mut(&mut invalid).data);
    let key = common::original::<ShopDefinition>(1);
    data.world_map.shops.get_mut(&key).unwrap().visits =
        [key.clone(), ShopKey::new("shops/missing").unwrap()].into();
    let party = Party::new(&invalid.session, Default::default()).unwrap();
    let mut events = request(&invalid, 1, party);
    let operation = events.world.menu_request.take().unwrap().operation;
    let party = events.world.party.as_mut().unwrap();
    assert!(Shop::open(key, invalid, party, operation, UiState::default(), false).is_err());
    assert!(party.travel.visited_shops.is_empty());
}

#[test]
#[ignore = "requires locally cooked shops and session definitions; no devices"]
fn cancelling_shop_or_main_menu_returns_zero_and_clears_script_status() {
    let resources = resources();
    let party = Party::new(&resources.session, Default::default()).unwrap();
    let (mut events, mut shop) = open(&resources, 1, party.clone());
    let customer = events.world.party.as_mut().unwrap();
    press(&mut shop, customer, [Cancel, Idle, Idle, Idle]);
    assert!(shop.closed);
    assert_resumed(&mut events);

    let mut events = request(&resources, 9995, party);
    let request = events.world.menu_request.take().unwrap();
    assert_eq!(request.target, Target::Main);
    events.step().unwrap();
    assert!(!events.world.event_flags.contains(&511));
    request.operation.complete(Some(0)).unwrap();
    assert_resumed(&mut events);
}

#[test]
#[ignore = "requires locally cooked shops and session definitions; no devices"]
fn basket_limits_personal_discount_equipment_return_and_cancel_are_transactional() {
    let resources = resources();
    let party = Party::new(&resources.session, Default::default()).unwrap();
    let (mut events, mut shop) = open(&resources, 1, party);
    let party = events.world.party.as_mut().unwrap();
    press(&mut shop, party, [Accept]);
    let item = shop.rows[0].id.clone();
    let base = resources.data.items[&item].price;
    let price = base * 2;
    party.gald = price - 1;
    press(&mut shop, party, [Accept]);
    assert_eq!(shop.rows[0].quantity, 0);
    party.gald = price * 3;
    press(&mut shop, party, [Alternate, Right]);
    assert_eq!(shop.rows[0].quantity, 3, "basket must respect total funds");
    press(&mut shop, party, [Cancel, Accept]);
    assert!(party.items.is_empty());
    assert_eq!(shop.total(party), 0, "discard cancelled basket");

    party.gald = 99_999_999;
    let cap = resources.session.items[&item].stack_limit;
    party.items.insert(item.clone(), cap - 1);
    press(&mut shop, party, [Alternate]);
    assert_eq!(shop.rows[0].quantity, 1, "owned items consume capacity");
    press(&mut shop, party, [Accept, Down, Accept]);
    assert_eq!(party.items[&item], cap - 1, "No cancels the sale");

    let regal = common::original::<resonance_content::characters::Entry>(8);
    party.formation.push(regal.clone());
    let index = party.member_index(&regal).unwrap();
    party.members[index].ex_skills[0] =
        Some(common::original::<resonance_content::ex_skills::Skill>(50));
    assert_eq!(shop.unit_price(&item, party), base * 180 / 100);
    party.formation.pop();
    assert_eq!(shop.unit_price(&item, party), price, "Regal left formation");
    press(&mut shop, party, [Cancel, Right, Accept, Accept]);
    party.members.rotate_right(1);
    party.formation.push(regal);
    party.gald = 99_999_998;
    assert_eq!(shop.unit_price(&item, party), base * 110 / 100);
    let expensive = Arc::make_mut(&mut Arc::make_mut(&mut shop.resources).data);
    expensive.items.get_mut(&item).unwrap().price = u32::MAX;
    press(&mut shop, party, [Alternate]);
    assert_eq!(shop.total(party), u32::MAX);
    press(&mut shop, party, [Accept, Accept]);
    assert_eq!(party.gald, 99_999_999, "sale proceeds saturate");
    assert!(!party.items.contains_key(&item));
    press(&mut shop, party, [Cancel, Right, Accept, Idle, Idle, Idle]);
    assert!(shop.take_equipment_request());
    assert!(!shop.closed);
    let mut child = UiState::default();
    child.retain("menu::item_state::statistics", 1);
    shop.return_from_equipment(&child);
    press(&mut shop, party, [Idle; 3]);
    let ui = shop.scripts.as_ref().unwrap().ui();
    assert_eq!(ui.get("menu::item_state::statistics", 0), 1);
    events.cancel();
    assert!(events.world.menu_request.is_none());
}

fn open_crafting(resources: &Arc<Resources>) -> (EventRuntime, Crafting) {
    let party = Party::new(&resources.session, Default::default()).unwrap();
    let mut events = request(resources, 10004, party);
    let Request { target, operation } = events.world.menu_request.take().unwrap();
    let library = resources.files.library().unwrap();
    let key = library.native_key(5).unwrap();
    assert_eq!(target, Target::Crafting(key.clone()));
    let party = events.world.party.as_mut().unwrap();
    let mut crafting = Crafting::open(
        key,
        resources.clone(),
        operation,
        party,
        Default::default(),
        false,
    )
    .unwrap();
    for _ in 0..10 {
        crafting.step(Idle.input(), party).unwrap();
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
    check_crafting(&resources());
}

fn check_crafting(resources: &Arc<Resources>) {
    use ServiceCue::{Cancel as Declined, Confirm, Error};
    let (mut events, mut vendor) = open_crafting(resources);
    let party = events.world.party.as_mut().unwrap();
    let recipe = vendor.recipe(0).unwrap().clone();
    let material = recipe.ingredients.keys().next().unwrap();
    for (item, &count) in &recipe.ingredients {
        party.items.insert(item.clone(), count.try_into().unwrap());
    }
    let before = party.items.clone();
    let cap = resources.session.items[&recipe.result].stack_limit;
    party.items.insert(recipe.result.clone(), cap);
    assert_eq!(vendor.step(Accept.into(), party).unwrap(), Some(Error));
    vendor.step(Accept.into(), party).unwrap();
    party.items.clear();
    assert_eq!(vendor.step(Accept.into(), party).unwrap(), Some(Error));
    vendor.step(Cancel.into(), party).unwrap();
    party.items = before.clone();
    for input in [Accept, Down] {
        vendor.step(input.into(), party).unwrap();
    }
    assert_eq!(vendor.step(Accept.into(), party).unwrap(), Some(Declined));
    assert_eq!(party.items, before);
    assert_eq!(vendor.step(Accept.into(), party).unwrap(), Some(Confirm));
    party.items.remove(material);
    let missing = party.items.clone();
    assert_eq!(vendor.step(Accept.into(), party).unwrap(), Some(Error));
    assert_eq!(party.items, missing, "recheck before consuming anything");

    party.items = before;
    for input in [Cancel, Accept, Accept, Cancel]
        .into_iter()
        .chain([Idle; 11])
    {
        vendor.step(input.into(), party).unwrap();
    }
    assert!(vendor.closed);
    assert_eq!(party.items, [(recipe.result, 1)].into());
    assert_resumed(&mut events);
}

fn vendor_resources(script: Option<&str>) -> Result<Arc<Resources>> {
    use fixture::write;
    use resonance_content::{preparation, prepared::Files};
    use serde_json::json;

    let (_root, library) = fixture::library_with(|root| {
        let add = |path: &str, data: serde_json::Value| write(root, path, &data);
        for id in [8, 9] {
            add(
                &item(id).entry_path(),
                json!({
                    "category":"gel", "stack_limit":20, "price":50,
                    "text":{"name":format!("Gel {id}"),"description":"","details":""}
                }),
            )?;
        }
        let stock = json!({(item(8).as_str()):8,(item(9).as_str()):9});
        add("bindings/shops.jsonc", json!({"1":"shops/test"}))?;
        add(
            "shops/test/shop.jsonc",
            json!({"name":"Shop","stock":stock}),
        )?;
        let vendor = "crafting/vendors/test";
        let recipe = "crafting/recipes/test";
        add("bindings/crafting-vendors.jsonc", json!({"5":vendor}))?;
        add(
            &format!("{recipe}/recipe.jsonc"),
            json!({
                "result":item(2), "ingredients":{(item(8).as_str()):1,(item(9).as_str()):1}
            }),
        )?;
        add(
            &format!("{vendor}/vendor.jsonc"),
            json!({
                "name":"Forge","recipes":{(recipe):0}
            }),
        )?;
        if let Some(script) = script {
            for name in ["shop", "crafting"] {
                let path = format!("menus/{name}/screen.jsonc");
                add(&path, json!({"module":"vendor"}))?;
            }
            std::fs::create_dir_all(root.join("scripts"))?;
            std::fs::write(root.join("scripts/vendor.sym"), script)?;
        }
        Ok(())
    })?;
    if script.is_none() {
        return common::menu_resources_with_catalog(
            (*fixture::files(&library)?).clone(),
            Catalog::stock()?,
        );
    }
    let mut snapshot = library.metadata_snapshot()?;
    preparation::scripts(&mut snapshot, &|| false)?;
    let files = Files::from_snapshot(snapshot, || false, Default::default())?;
    common::menu_resources(files)
}

#[test]
fn vendors_trade_and_resume_their_callers() -> Result<()> {
    let resources = vendor_resources(None)?;
    assert_eq!(check_stock(&resources), 2);
    check_crafting(&resources);
    Ok(())
}

#[test]
fn stale_basket_never_transfers_partial_inventory() -> Result<()> {
    let resources = vendor_resources(None)?;
    let mut party = Party::new(&resources.session, Default::default())?;
    party.gald = 500;
    let (mut events, mut shop) = open(&resources, 1, party);
    let party = events.world.party.as_mut().unwrap();
    press(&mut shop, party, [Accept, Right, Down, Right, Accept]);
    assert_eq!(shop.total(party), 200);
    party.items.insert(item(9), 20);
    let error = shop.step(Accept.input(), party).unwrap_err();
    assert!(error.to_string().contains("item capacity"));
    assert_eq!(party.items, [(item(9), 20)].into());
    assert_eq!((party.gald, party.spent_gald), (500, 0));
    shop.step(Idle.input(), party)?;
    assert!(shop.closed);
    Ok(())
}

#[test]
fn shop_orders_span_child_push_and_return_but_never_cross_ticks() -> Result<()> {
    let script = r#"
        script menu;
        use game::ui;
        use game::ui::Action;
        use game::shop;
        asset Child: ui::Screen = "menus/shop";
        visit choice: Action = Action::Idle;
        pub task run() {
            if choice != Action::Idle {
                if choice == Action::Confirm { await ui::next_tick(); }
                shop::set_quantity(0, 2);
                return;
            }
            shop::set_quantity(0, 3);
            while ui::action() == Action::Idle { await ui::next_tick(); }
            choice = ui::action();
            shop::set_quantity(0, 1);
            let answer = await ui::push(Child);
            shop::checkout(0);
        }
    "#;
    let resources = vendor_resources(Some(script))?;
    let mut party = Party::new(&resources.session, Default::default())?;
    party.gald = 500;
    let (mut events, mut shop) = open(&resources, 1, party.clone());
    let customer = events.world.party.as_mut().unwrap();
    assert!(shop.basket_empty(), "opening frame");
    shop.step(Accept.input(), customer)?;
    assert_eq!(shop.rows[0].quantity, 1, "parent pushes child");
    shop.step(Idle.input(), customer)?;
    assert_eq!(shop.rows[0].quantity, 2, "child returns");
    shop.step(Idle.input(), customer)?;
    assert!(shop.closed && customer.items.is_empty());
    assert_resumed(&mut events);

    // Cancel makes the child submit immediately, in the parent's tick.
    let (mut events, mut shop) = open(&resources, 1, party);
    let customer = events.world.party.as_mut().unwrap();
    let error = shop.step(Cancel.input(), customer).unwrap_err();
    assert!(
        format!("{error:#}").contains("only one shop order"),
        "{error:#}"
    );
    assert!(shop.basket_empty());
    Ok(())
}

#[test]
fn vendor_scripts_validate_explicit_rows_and_commit_only_after_yield() -> Result<()> {
    let script = r#"
        script menu;
        use game::ui;
        use game::ui::Action;
        use game::service;
        use game::service::Kind;
        use game::shop;
        use game::crafting;
        use game::items;
        use game::equip;
        asset Weapon: items::Item = "items/test-002";
        asset Gel: items::Item = "items/test-008";
        pub task run() {
            let current = equip::stats(0, equip::Projection::Current);
            let change = equip::Projection::Preview(0, equip::Operation::Wear(items::id(Weapon)));
            if current.max_hp != 100 || equip::stats(0, change).max_hp != current.max_hp { return; }
            while true {
                if service::summary().kind == Kind::Crafting {
                    if items::key(crafting::recipe(0).result) != Weapon { return; }
                    if ui::button(Action::Confirm).pressed {
                        crafting::craft(0);
                        crafting::craft(0);
                    } else if ui::button(Action::Alternate).pressed {
                        crafting::craft(0);
                        crafting::craft(service::summary().count);
                    }
                } else if ui::button(Action::Alternate).pressed {
                    if items::key(shop::line(0).item) != Gel { return; }
                    shop::set_quantity(1, 1);
                } else if ui::button(Action::Confirm).pressed {
                    shop::checkout(0);
                    shop::checkout(0);
                } else if ui::button(Action::Menu).pressed {
                    shop::set_quantity(service::summary().count, 1);
                } else if ui::button(Action::Details).pressed {
                    shop::set_quantity(1, 6);
                } else if ui::button(Action::Cancel).pressed {
                    shop::browse(true, -1);
                }
                await ui::next_tick();
            }
        }
    "#;
    let mut resources = vendor_resources(Some(script))?;
    let data = &mut Arc::make_mut(&mut resources).data;
    Arc::make_mut(data).presentation.items = None;
    for (action, expected) in [
        (Accept, "multiple crafting requests"),
        (Alternate, "unknown crafting recipe"),
    ] {
        let (mut events, mut vendor) = open_crafting(&resources);
        let party = events.world.party.as_mut().unwrap();
        let recipe = vendor.recipe(0).unwrap();
        party.items = recipe.ingredients.keys().map(|k| (k.clone(), 1)).collect();
        let before = party.items.clone();
        let error = vendor.step(action.input(), party).unwrap_err();
        assert!(format!("{error:#}").contains(expected), "{error:#}");
        assert_eq!(party.items, before);
        vendor.step(Idle.input(), party)?;
        assert!(vendor.closed);
    }
    for (action, expected) in [
        (Accept, "only one shop order"),
        (OpenMenu, "missing shop item"),
        (Start, "quantity exceeds shop limit"),
        (Cancel, "invalid shop category"),
    ] {
        let mut party = Party::new(&resources.session, Default::default())?;
        party.gald = 500;
        let (mut events, mut shop) = open(&resources, 1, party);
        let party = events.world.party.as_mut().unwrap();
        shop.step(Alternate.input(), party)?;
        assert_eq!((shop.rows[0].quantity, shop.rows[1].quantity), (0, 1));
        let error = shop.step(action.input(), party).unwrap_err();
        assert!(format!("{error:#}").contains(expected), "{error:#}");
        shop.step(Idle.input(), party)?;
        assert!(shop.closed && party.items.is_empty());
        assert_eq!((party.gald, party.spent_gald), (500, 0));
    }
    Ok(())
}
