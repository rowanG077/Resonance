//! Scripted vendor screens submit orders to the field service that owns the trade.
use super::*;
use action::Action::{self, *};
use menu_fixture::item;
use resonance_content::{
    menu_data::world_map::{Shop as ShopDefinition, ShopKey},
    resources::NativeBindings,
};
use resonance_events::menu::{Request, Target};
use resonance_game::{
    field::{Service, shop::Shop},
    menu::script::UiState,
};
use symphonia_script::Width;

fn resources() -> Resources {
    static IMPORTED: std::sync::LazyLock<Resources> = std::sync::LazyLock::new(|| {
        Resources::prepare(common::gameplay(&common::library(), true).unwrap()).unwrap()
    });
    IMPORTED.clone()
}

fn buyer(resources: &Resources, gald: u32) -> Party {
    let mut party = Party::new(&resources.session, Default::default()).unwrap();
    party.gald = gald;
    party
}

/// All vendor tests begin with a real, still-pending event request.
fn request(resources: &Resources, selector: u16, party: Party) -> (EventRuntime, Request) {
    let mut events = common::merchant_request(resources, selector, party).unwrap();
    for address in [0x24, 0x28] {
        assert_eq!(events.memory().read(address, Width::S32).unwrap(), 31);
    }
    let request = events.world.menu_request.take().unwrap();
    assert!(request.operation.is_pending());
    (events, request)
}

fn assert_resumed(events: &mut EventRuntime) {
    assert!(!events.world.event_flags.contains(&511));
    events.step().unwrap();
    assert!(events.world.event_flags.contains(&511));
    for address in [0x20, 0x24, 0x28] {
        assert_eq!(events.memory().read(address, Width::S32).unwrap(), 0);
    }
}

const CRAFTING: u16 = 10004;

fn start(resources: &Resources, id: u16, party: Party) -> (EventRuntime, Result<Service>) {
    let (mut events, request) = request(resources, id, party);
    let library = resources.files.library().unwrap();
    let expected = match id {
        CRAFTING => Target::Crafting(library.native_key(5).unwrap()),
        _ => Target::Shop(library.native_key(id.into()).unwrap()),
    };
    assert_eq!(request.target, expected);
    let party = events.world.party.as_mut().unwrap();
    let vendor = Service::vendor(request, resources.clone(), party, Default::default(), false);
    (events, vendor)
}

fn open(resources: &Resources, id: u16, party: Party) -> (EventRuntime, Service) {
    let (mut events, vendor) = start(resources, id, party);
    let mut vendor = vendor.unwrap();
    let party = events.world.party.as_mut().unwrap();
    for _ in 0..if id == CRAFTING { 10 } else { 12 } {
        vendor.step(Idle.input(), party).unwrap();
    }
    (events, vendor)
}

fn basket(vendor: &Service) -> &Shop {
    vendor.activity.shop().unwrap()
}

fn total(vendor: &Service, party: &Party) -> u32 {
    basket(vendor).total(&vendor.activity.resources, party)
}

fn recipe(vendor: &Service) -> &resonance_content::menu_data::crafting::Recipe {
    let activity = &vendor.activity;
    activity
        .crafting()
        .unwrap()
        .recipe(&activity.resources, 0)
        .unwrap()
}

// Let a held direction release before the next button.
fn press<const N: usize>(shop: &mut Service, party: &mut Party, actions: [Action; N]) {
    for action in actions {
        for input in [action, Idle, Idle, Idle] {
            shop.step(input.into(), party).unwrap();
        }
    }
}

fn fill_rows(shop: &mut Service, party: &mut Party, action: Action) {
    for row in 0..basket(shop).rows.len() {
        if row > 0 {
            press(shop, party, [Down]);
        }
        press(shop, party, [action]);
        assert_eq!(basket(shop).rows[row].quantity, 1);
    }
}

#[test]
#[ignore = "requires locally cooked shops and session definitions; no devices"]
fn all_shop_stock_can_be_bought_and_sold_without_losing_native_continuation() {
    let resources = resources();
    observe!(resources.session.rules.world_map.shops.len() => 52, check_stock(&resources) => 608);
}

fn check_stock(resources: &Resources) -> usize {
    let mut stock_count = 0;
    let library = resources.files.library().unwrap();
    let bindings: &NativeBindings<ShopDefinition> =
        library.document("bindings/shops.jsonc").unwrap();
    for (key, stock) in resources.session.rules.world_map.shops.iter() {
        let id = bindings.original(key).unwrap();
        let stock_items = stock.items();
        let party = buyer(resources, 99_999_999);
        let (mut events, mut shop) = open(resources, id as u16, party);
        let party = events.world.party.as_mut().unwrap();
        assert!(party.travel.visited_shops.contains(key));
        press(&mut shop, party, [Accept]);
        let stock_rows = basket(&shop).rows.iter().map(|row| &row.id);
        assert!(stock_rows.eq(&stock_items), "shop {id}: wrong stock");
        let sale_total: u32 = stock_items
            .iter()
            .map(|id| resources.session.rules.items[id].price)
            .sum();
        fill_rows(&mut shop, party, Right);
        assert_eq!(total(&shop, party), sale_total * 2);
        run_steps!(|key| press(&mut shop, party, [key]);
            [Accept, Cancel] party.items.is_empty();
            [] total(&shop, party) => sale_total * 2;
            [Accept, Accept] party.gald => 99_999_999 - sale_total * 2;
            [] party.spent_gald => sale_total * 2;
        );
        for item in &stock_items {
            assert_eq!(party.items.get(item), Some(&1), "shop {id}: {item}");
            assert!(party.found_items.contains(item), "shop {id}: {item}");
        }
        stock_count += stock_items.len();

        press(&mut shop, party, [Right, Accept]);
        for category in 0..7 {
            if category != 0 {
                press(&mut shop, party, [Right]);
            }
            if !basket(&shop).rows.is_empty() {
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
    let mut changed = original.clone();
    let data = changed.rules_mut();
    for key in data.world_map.shops.keys().cloned().collect::<Vec<_>>() {
        let shop = data.world_map.shops.get_mut(&key).unwrap();
        shop.visits.clear();
    }
    let group: std::collections::BTreeSet<_> =
        [1, 2, 3].map(common::original::<ShopDefinition>).into();
    for key in &group {
        data.world_map.shops.get_mut(key).unwrap().visits = group.clone();
    }
    // Steam records variants in Luin, Hima and Flanoir separately.
    for (rules, ids) in [
        (&original, &[17, 50, 18, 40, 29, 45][..]),
        (&changed, &[1, 2, 3, 17]),
    ] {
        for &id in ids {
            let party = Party::new(&rules.session, Default::default()).unwrap();
            let (events, _) = open(rules, id, party);
            let travel = &events.world.story.party.unwrap().travel;
            let expected = if id <= 3 {
                group.clone()
            } else {
                [common::original::<ShopDefinition>(id.into())].into()
            };
            assert_eq!(*travel.visited_shops, expected);
            let saved = serde_json::to_vec(&travel).unwrap();
            let restored: resonance_events::party::Travel = serde_json::from_slice(&saved).unwrap();
            restored.validate().unwrap();
            assert_eq!(*restored.visited_shops, expected);
        }
    }
    let mut invalid = changed;
    let data = invalid.rules_mut();
    let key = common::original::<ShopDefinition>(1);
    data.world_map.shops.get_mut(&key).unwrap().visits =
        [key.clone(), ShopKey::new("shops/missing").unwrap()].into();
    let party = Party::new(&invalid.session, Default::default()).unwrap();
    let (events, result) = start(&invalid, 1, party);
    assert!(result.is_err());
    let travel = &events.world.story.party.unwrap().travel;
    assert!(travel.visited_shops.is_empty());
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

    let (mut events, request) = request(&resources, 9995, party);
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
    let item = basket(&shop).rows[0].id.clone();
    let base = resources.session.rules.items[&item].price;
    let price = base * 2;
    party.gald = price - 1;
    press(&mut shop, party, [Accept]);
    assert_eq!(basket(&shop).rows[0].quantity, 0);
    party.gald = price * 3;
    run_steps!(|key| press(&mut shop, party, [key]);
        [Alternate, Right] basket(&shop).rows[0].quantity => 3, "basket must respect total funds";
        [Cancel, Accept] party.items.is_empty();
        [] total(&shop, party) => 0, "discard cancelled basket";
    );
    party.gald = 99_999_999;
    let cap = resources.session.rules.items[&item].stack_limit();
    party.items.insert(item.clone(), cap - 1);
    run_steps!(|key| press(&mut shop, party, [key]);
        [Alternate] basket(&shop).rows[0].quantity => 1, "owned items consume capacity";
        [Accept, Down, Accept] party.items[&item] => cap - 1, "No cancels the sale";
    );
    let regal = common::original::<resonance_content::characters::Entry>(8);
    party.formation.push(regal.clone());
    let index = party.member_index(&regal).unwrap();
    party.members[index].training.ex_skills[0] =
        Some(common::original::<resonance_content::ex_skills::Skill>(50));
    let unit_price = |shop: &Service, party: &Party| {
        basket(shop).unit_price(&shop.activity.resources, &item, party)
    };
    assert_eq!(unit_price(&shop, party), base * 180 / 100);
    party.formation.pop();
    assert_eq!(unit_price(&shop, party), price, "Regal left formation");
    press(&mut shop, party, [Cancel, Right, Accept, Accept]);
    party.members.rotate_right(1);
    party.formation.push(regal);
    party.gald = 99_999_998;
    assert_eq!(unit_price(&shop, party), base * 110 / 100);
    let expensive = shop.activity.resources.rules_mut();
    expensive.items.get_mut(&item).unwrap().price = u32::MAX;
    run_steps!(|key| press(&mut shop, party, [key]);
        [Alternate] total(&shop, party) => u32::MAX;
        [Accept, Accept] party.gald => 99_999_999, "sale proceeds saturate";
        [] !party.items.contains_key(&item);
        [Cancel, Right, Accept, Idle, Idle, Idle] shop.take_equipment_request();
        [] !shop.closed;
    );
    let mut child = UiState::default();
    child.retain("menu::item_state::statistics", 1);
    shop.return_from_equipment(&child);
    press(&mut shop, party, [Idle; 3]);
    let ui = &shop.scripts.ui;
    assert_eq!(ui.get("menu::item_state::statistics", 0), 1);
    events.cancel();
    assert!(events.world.menu_request.is_none());
}

#[test]
#[ignore = "requires locally cooked crafting and session definitions; no devices"]
fn every_recipe_consumes_its_materials_without_charging_gald() {
    let resources = resources();
    let mut party = buyer(&resources, 123);
    for recipe in resources.session.rules.crafting.recipes.values() {
        *party.items = materials(recipe);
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

/// Exactly one recipe batch, respecting each material count and stack width.
fn materials(
    recipe: &resonance_content::menu_data::crafting::Recipe,
) -> std::collections::BTreeMap<resonance_content::items::Key, u8> {
    recipe
        .ingredients
        .iter()
        .map(|(item, &count)| (item.clone(), count.try_into().unwrap()))
        .collect()
}

fn check_crafting(resources: &Resources) {
    use ServiceCue::{Cancel as Declined, Confirm, Error};
    let party = Party::new(&resources.session, Default::default()).unwrap();
    let (mut events, mut vendor) = open(resources, CRAFTING, party);
    let recipe = recipe(&vendor).clone();
    let party = events.world.party.as_mut().unwrap();
    let material = recipe.ingredients.keys().next().unwrap();
    party.items.extend(materials(&recipe));
    let before = party.items.clone();
    let cap = resources.session.rules.items[&recipe.result].stack_limit();
    party.items.insert(recipe.result.clone(), cap);
    for dismiss in [Accept, Cancel] {
        assert_eq!(vendor.step(Accept.into(), party).unwrap(), Some(Error));
        vendor.step(dismiss.into(), party).unwrap();
        party.items.clear();
    }
    party.items = before.clone();
    run_steps!(|key: Action| vendor.step(key.input(), party).unwrap();
        [Accept, Down, Accept => Some(Declined)] party.items => before;
        [Accept => Some(Confirm)];
    );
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
    observe!(vendor.closed, party.items => [(recipe.result, 1)].into());
    assert_resumed(&mut events);
}

fn vendor_resources(script: Option<&str>) -> Result<Resources> {
    use serde_json::json;

    let (_root, library) = menu_fixture::library_with(|root| {
        let gel = |id| {
            json!({
                "category":"gel", "stack_limit":20, "price":50,
                "text":{"name":format!("Gel {id}"),"description":"","details":""}
            })
        };
        let vendor = "crafting/vendors/test";
        let recipe = "crafting/recipes/test";
        menu_fixture::publish(
            root,
            json!({
                (item(8).entry_path()):gel(8),
                (item(9).entry_path()):gel(9),
                "bindings/shops.jsonc":{"1":"shops/test"},
                "shops/test/shop.jsonc":{"name":"Shop","stock":{(item(8).as_str()):8,(item(9).as_str()):9}},
                "bindings/crafting-vendors.jsonc":{"5":vendor},
                (format!("{recipe}/recipe.jsonc")):{
                    "result":item(2), "ingredients":{(item(8).as_str()):1,(item(9).as_str()):1}
                },
                (format!("{vendor}/vendor.jsonc")):{"name":"Forge","recipes":{(recipe):0}}
            }),
        )?;
        if let Some(script) = script {
            for name in ["shop", "crafting"] {
                let path = format!("menus/{name}/screen.jsonc");
                menu_fixture::write(root, &path, &json!({"module":"vendor"}))?;
            }
            std::fs::create_dir_all(root.join("scripts"))?;
            std::fs::write(root.join("scripts/vendor.sym"), script)?;
        }
        Ok(())
    })?;
    if script.is_none() {
        return bundled_resources(&library);
    }
    Resources::prepare(scripted_files(library.snapshot())?)
}

resonance_content::scenarios! {
    setup { let resources = vendor_resources(None)?; }
    vendors_trade_and_resume_their_callers {
        assert_eq!(check_stock(&resources), 2);
        check_crafting(&resources);
    }

    stale_basket_never_transfers_partial_inventory {
        let party = buyer(&resources, 500);
        let (mut events, mut shop) = open(&resources, 1, party);
        let party = events.world.party.as_mut().unwrap();
        press(&mut shop, party, [Accept, Right, Down, Right, Accept]);
        assert_eq!(total(&shop, party), 200);
        party.items.insert(item(9), 20);
        let error = shop.step(Accept.input(), party).unwrap_err();
        assert!(error.to_string().contains("item capacity"));
        assert_eq!(party.items, [(item(9), 20)].into());
        assert_eq!((party.gald, party.spent_gald), (500, 0));
        shop.step(Idle.input(), party)?;
        assert!(shop.closed);
    }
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
    let party = buyer(&resources, 500);
    let (mut events, mut shop) = open(&resources, 1, party.clone());
    let customer = events.world.party.as_mut().unwrap();
    run_steps!(|key: Action| shop.step(key.input(), customer).unwrap();
        [] basket(&shop).basket_empty(), "opening frame";
        [Accept] basket(&shop).rows[0].quantity => 1, "parent pushes child";
        [Idle] basket(&shop).rows[0].quantity => 2, "child returns";
        [Idle] shop.closed && customer.items.is_empty();
    );
    assert_resumed(&mut events);

    // Cancel makes the child submit immediately, in the parent's tick.
    let (mut events, mut shop) = open(&resources, 1, party);
    let customer = events.world.party.as_mut().unwrap();
    rejects(shop.step(Cancel.input(), customer), "only one shop order");
    assert!(basket(&shop).basket_empty());
    Ok(())
}

#[track_caller]
fn rejects(result: Result<impl std::fmt::Debug>, expected: &str) {
    let error = result.unwrap_err();
    assert!(format!("{error:#}").contains(expected), "{error:#}");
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
    resources.rules_mut().presentation.items = None;
    for (id, action, expected) in [
        (CRAFTING, Accept, "multiple crafting requests"),
        (CRAFTING, Alternate, "unknown crafting recipe"),
        (1, Accept, "only one shop order"),
        (1, OpenMenu, "missing shop item"),
        (1, Start, "quantity exceeds shop limit"),
        (1, Cancel, "invalid shop category"),
    ] {
        let (mut events, mut vendor) = open(&resources, id, buyer(&resources, 500));
        let party = events.world.party.as_mut().unwrap();
        if id == CRAFTING {
            *party.items = materials(recipe(&vendor));
        } else {
            vendor.step(Alternate.input(), party)?;
            let rows = &basket(&vendor).rows;
            assert_eq!((rows[0].quantity, rows[1].quantity), (0, 1));
            assert!(party.items.is_empty());
        }
        let before = party.items.clone();
        rejects(vendor.step(action.input(), party), expected);
        assert_eq!(party.items, before);
        vendor.step(Idle.input(), party)?;
        observe!(vendor.closed, party.items => before, (party.gald, party.spent_gald) => (500, 0));
    }
    Ok(())
}
