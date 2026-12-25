use super::test_support::{Fixture, press, tap};
use super::*;
use crate::test_support::prelude::*;
use resonance_content::menu_data::{PRESENTATION_PATH, document::Presentation};
use resonance_events::input::Button;
use resonance_game::field::FieldInput;
use resonance_game::menu::{Mode, script::UiState};

/// Optional art errors must be recorded once per page. Only strict mode propagates them.
fn admission<T: Copy, const N: usize>(
    pages: [(&str, T); N],
    failure: Option<&str>,
    paint: impl Fn(T) -> Result<()>,
) -> Result<()> {
    for strict in [false, true] {
        let log = Diagnostics::new(strict);
        for (scope, page) in pages {
            let result = paint(page);
            if let Some(error) = failure {
                assert!(result.is_err(), "{scope} rendered despite invalid art");
                assert_eq!(log.attempt(scope, result).is_err(), strict, "{scope}");
                let expected = error.replace("{scope}", scope);
                assert!(
                    log.entries()
                        .iter()
                        .any(|e| e.scope == scope && e.message.contains(&expected)),
                    "{scope}: expected {expected}"
                );
            } else {
                result?;
            }
        }
        assert_eq!(log.entries().len(), if failure.is_some() { N } else { 0 });
    }
    Ok(())
}

impl Fixture {
    fn inventory(&self, id: &ItemKey) -> Result<Menu> {
        let mut menu = self.menu(Page::Items);
        let category = self.rules().items[id]
            .inventory_category()
            .context("fixture item has no inventory category")?;
        menu.ui.set("menu::items_state::category", category as i32);
        menu.checkpoint.as_mut().unwrap().progress_mut().party.items = [(id.clone(), 1)].into();
        // An idle tick records the selected item's caption for the next crossfade.
        press(&mut menu, &[], 1)?;
        assert_eq!(
            menu.ui.get("menu::items_state::description_previous", -1),
            i32::from(self.rules().item_ui_handle(id)?)
        );
        Ok(menu)
    }
    fn apple_gel(&self) -> Result<ItemKey> {
        self.library()
            .native_key(symphonia_constants::ItemId::AppleGel.raw().into())
    }
}

#[test]
#[ignore = "requires cooked menus; verifies catalogue model and control draw ordering"]
fn monster_preview_overlays_page_content_but_keeps_rank_cursor_and_loading_visible() -> Result<()> {
    let fixture = Fixture::load()?;
    let mut menu = fixture.monster_book(true)?;
    menu.ui.set_instance("menu::book_state::view.opacity", 255);
    let preview = model_preview_depth();
    for busy in [false, true] {
        menu.busy = busy;
        let drawing = fixture.paint(&menu)?;
        let (mut page, mut controls, mut loading, mut cursor) = (0, 0, 0, 0);
        for ((plane, role, _), [x, y, ..]) in drawing.cells() {
            let depth = DepthBand::Field.at(plane, role.depth());
            if role == DrawRole::Cursor {
                assert!(depth > preview);
                cursor += 1;
            } else if x < 350. {
                assert!(depth < preview, "page obscures the oversized model");
                if role == DrawRole::Text {
                    assert_eq!(plane, 1, "rank plane leaked into statistics");
                }
                page += 1;
            } else if y < 84. {
                assert!(depth > preview, "model obscures rank/count controls");
                controls += 1;
            } else if busy && (215. ..=245.).contains(&y) {
                assert!(depth > preview, "model obscures loading feedback");
                loading += 1;
            }
        }
        assert!(page > 0 && controls > 0);
        assert_eq!(cursor > 0, !busy);
        assert_eq!(loading > 0, busy);
    }
    Ok(())
}

#[test]
#[ignore = "requires cooked menus; checks dense effects with two resistance rows"]
fn status_effects_keep_previous_capacity_and_complete_rows_inside_the_panel() -> Result<()> {
    use resonance_content::menu_data::Element;
    use resonance_events::party::{Poison, StatBuff::*};
    let mut fixture = Fixture::load()?;
    let member = &mut fixture.party.members[0];
    let weapon = member.equipment[0]
        .clone()
        .context("fixture weapon is missing")?;
    member.equipment[1..].fill(None);
    member.hp = 0;
    member.ailments.poison = Poison::Both;
    member.ailments.paralysis = true;
    member.ailments.petrified = true;
    member.ailments.curse = true;
    member.queued_buffs = [
        AttackUp,
        AttackDown,
        DefenseUp,
        DefenseDown,
        AccuracyUp,
        AccuracyDown,
        MagicAttackUp,
        MagicAttackDown,
        MagicDefenseUp,
    ]
    .into();
    fixture.party.validate(&fixture.resources.session)?;
    let properties = &mut fixture.rules_mut().items[&weapon].properties;
    properties.descriptions.clear();
    properties.resistance = Element::ALL
        .into_iter()
        .take(4)
        .map(|element| (element, 2))
        .collect();
    let mut menu = fixture.menu(Page::Status);
    menu.ui.set("menu::status_state::details", 1);
    let drawing = fixture.paint(&menu)?;
    let mut rows = std::collections::BTreeSet::new();
    for ((plane, role, _), [_, top, _, bottom]) in drawing.cells() {
        let top = top.round() as usize;
        if plane == 2 && role == DrawRole::Text && top >= 214 {
            rows.insert(top);
            assert!(bottom.round() <= 424.);
        }
    }
    assert!(rows.len() >= 10, "lost status effect rows");
    fixture.export_drawing(&drawing, "RESONANCE_STATUS_EFFECTS_PREVIEW")?;
    Ok(())
}

#[test]
#[ignore = "requires cooked menus; checks title and costume selectors"]
fn status_titles_and_costumes_fit_the_panels() -> Result<()> {
    use resonance_game::menu::status::Choice;
    let mut fixture = Fixture::load()?;
    let owner = fixture.party.members[0].character.clone();
    let costumes = owner
        .bindings::<resonance_content::costumes::Entry>(fixture.library())?
        .context("fixture has no costume owner")?;
    let costume = costumes.target(2)?.clone();
    let default = costumes.target(0)?.clone();
    let costume_title = fixture
        .rules()
        .titles
        .iter()
        .find(|(_, title)| title.character == owner && title.costume.as_ref() == Some(&costume))
        .map(|(key, _)| key.clone())
        .context("fixture has no variant 2 title")?;
    fixture.party.members[0].costume = costume;
    let status = fixture.menu(Page::Status);
    assert_eq!(status.status_choices(true), (vec![Choice::Default], None));
    let before = fixture.paint(&status)?.batches;
    fixture.party.members[0]
        .titles
        .insert(costume_title.clone());
    let unlocked = fixture.menu(Page::Status);
    assert_eq!(
        unlocked.status_choices(true).1,
        Some(Choice::Title(costume_title))
    );
    assert!(
        before == fixture.paint(&unlocked)?.batches,
        "learning a title changed the current outfit caption"
    );
    fixture.party.members[0].costume = default;
    let mut menu = fixture.menu(Page::Status);
    assert_eq!(menu.status_choices(true).1, Some(Choice::Default));
    fixture.preview(&menu, "RESONANCE_STATUS_PREVIEW")?;
    for (focus, preview) in [
        (1, "RESONANCE_TITLES_PREVIEW"),
        (2, "RESONANCE_COSTUMES_PREVIEW"),
    ] {
        menu.start_at(Page::Titles);
        menu.ui.set("menu::status_state::title_opacity", 255);
        menu.ui.set("menu::status_state::focus", focus);
        menu.ui.set("menu::status_state::row", 0);
        menu.prime_page()?;
        menu.step(tap(Button::Down));
        assert_eq!(menu.ui.get("menu::status_state::row", -1), 1);
        let drawing = fixture.paint(&menu)?;
        for ((plane, role, _), [x, y], alpha) in drawing.vertices() {
            if (1..=2).contains(&plane) && y >= 60. {
                assert_eq!(alpha, 0., "status content shows through the selector");
            }
            if plane == 4 && role == DrawRole::Text {
                assert!((16. ..=624.).contains(&x) && (60. ..=428.).contains(&y));
            }
        }
        fixture.export_drawing(&drawing, preview)?;
    }
    Ok(())
}

#[test]
#[ignore = "requires current menu assets; CPU world-map drawing only"]
fn world_map_draws_shared_location_names_positions_and_visibility() -> Result<()> {
    let mut fixture = Fixture::load()?;
    fixture.visit_locations();
    let iselia: resonance_content::overworld::landmarks::Key = fixture.library().native_key(2)?;
    let meltokio = fixture.library().native_key(257)?;
    let mut count = 0;
    for (world, location) in [iselia.clone(), meltokio].into_iter().enumerate() {
        fixture.party.travel.current_location = Some(location);
        let mut menu = fixture.menu(Page::WorldMap);
        menu.ui.set("menu::world_map_state::world", world as i32);
        count += menu.map_locations(world).len();
        fixture.paint_at(&menu, 15)?;
    }
    assert_eq!(count, 55);
    fixture.party.travel.current_location = Some(iselia.clone());
    // A hidden current location still supplies the cursor position.
    for (x, listed, expected) in [
        (5000., true, Some([25, 30])),
        (5000., false, None),
        (-400., false, None),
    ] {
        let map = &mut fixture.rules_mut().world_map;
        let entry = map.locations.get_mut(&iselia).unwrap();
        entry.name = "Renamed Iselia".into();
        entry.position = [x, 6000.];
        entry.map_listed = listed;
        let menu = fixture.menu(Page::WorldMap);
        let drawing = fixture.paint_at(&menu, 15);
        if x < 0. {
            let error = drawing.err().expect("invalid map position accepted");
            assert!(format!("{error:#}").contains("map position"));
        } else {
            drawing?;
            let locations = menu.map_locations(0);
            let visible = locations.iter().find(|(id, _)| id == &iselia);
            assert_eq!(visible.map(|(_, location)| location.map_point()), expected);
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires locally cooked menu artwork; CPU only"]
fn system_handoff_interpolates_with_retained_world_notices() -> Result<()> {
    use crate::field_view::prediction::{Endpoint, Key, Prediction};
    let fixture = Fixture::load()?;
    let mut stage = fixture.stage()?;
    // A previously displayed overworld label remains in the retained UI state.
    let animation = &mut stage.art.animation;
    animation.world_notice.step(1, Some(("Iselia", false)));
    animation.ship_notice.step(1, Some(("Embark", false)));
    let mut menu = fixture.menu(Page::System);
    menu.ui.set("menu::system_state::opacity", 255);
    menu.ui.set("menu::main_state::selected", 1); // Load starts sliding the main header on the last System tick.
    menu.step(tap(Button::Accept));
    assert_eq!(menu.ui.get("menu::system_state::closing", 0), 1);
    let mut next = menu.clone();
    for _ in 0..255 {
        next.step(Default::default());
        if next.page() != Page::System {
            break;
        }
        menu.clone_from(&next);
    }
    assert_eq!(next.page(), Page::Main);
    let fade = next.ui.get("menu::main_state::fade", 0);
    assert!(fade > 0);
    let expected_alpha = 1. - fade as f32 * 0.5 / 255.;
    let mut prediction = Prediction::default();
    prediction.reserve()?;
    let key = |n| Key::Menu(bevy::ecs::change_detection::Tick::new(n), default());
    prediction.predict(key(1), |_| Ok(Endpoint::Menu(next)));
    prediction.alpha = 0.5;
    // A second draw must be able to reuse the same scratch slot.
    for _ in 0..2 {
        stage.render(Some(&menu), 1, Some(&mut prediction))?;
    }
    assert!(prediction.endpoint().is_some());
    let alpha = stage.alpha(1, DrawRole::Text);
    assert!(
        (alpha - expected_alpha).abs() < 0.001,
        "handoff alpha {alpha}"
    );
    let animation = &stage.art.animation;
    for (notice, text) in [
        (&animation.world_notice, "Iselia"),
        (&animation.ship_notice, "Embark"),
    ] {
        assert_eq!(notice.value(), Some((text, false, 16)));
    }
    let mut broken = menu.clone();
    broken.start_at(Page::Customize);
    broken.customize.draft.window = u8::MAX;
    prediction.predict(key(2), |_| Ok(Endpoint::Menu(broken)));
    stage.render(Some(&menu), 1, Some(&mut prediction))?;
    observe!(prediction.endpoint().is_none(), stage.alpha(1, DrawRole::Text) => 1.);
    Ok(())
}

#[test]
#[ignore = "requires locally cooked menu data; CPU only"]
fn released_page_taps_navigate_once_and_match_prediction() -> Result<()> {
    let fixture = Fixture::load()?;
    let mut menu = fixture.menu(Page::Status);
    let shown = |menu: &Menu| menu.ui.get("menu::status_state::details", -1);
    for (direction, pressed, details) in [(-1, [false, true], true), (1, [true, false], false)] {
        let tapped = FieldInput {
            scroll_pressed: pressed,
            ..Default::default()
        };
        let mut predicted = menu.clone();
        predicted.step(FieldInput {
            scroll_direction: direction,
            ..tapped
        });
        menu.step(tapped);
        observe!(shown(&menu) => shown(&predicted), shown(&menu) => i32::from(details));
        for _ in 0..30 {
            menu.step(Default::default());
            assert_eq!(shown(&menu), i32::from(details));
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires locally cooked menus; CPU page admission and drawing only"]
fn optional_battle_menu_text_is_admitted_when_drawn() -> Result<()> {
    let mut fixture = Fixture::load()?;
    let member = fixture.party.member(&fixture.party.formation[0]).unwrap();
    let selected = member
        .active_unison_arte()
        .context("missing Unison arte")?
        .clone();
    let choice = usize::from(member.strategy[0]);
    let valid = fixture.rules().clone();
    let data = fixture.rules_mut();
    // These descriptions are absent from the opening pages. They must not be
    // scanned while admitting the encounter or rendering a different selection.
    data.presentation.strategy.as_mut().unwrap().groups[0][choice]
        .as_mut()
        .unwrap()
        .description[0]
        .push('🙂');
    let originals = data.techniques.clone();
    for id in originals.keys() {
        if id != &selected
            && let Some(tech) = data.techniques.get_mut(id)?.text.as_mut()
        {
            tech.description.push('🙂');
        }
    }
    for key in ["strategy_title", "unison_title"] {
        data.presentation.labels.remove(key);
    }
    data.validate_gameplay()?;
    let check = |fixture: &Fixture, ui: &UiState, tick, error: Option<&str>| -> Result<()> {
        admission(
            [
                ("strategy_title", Page::Strategy),
                ("unison_title", Page::Unison),
            ],
            error,
            |page| {
                let menu = fixture.menu(page);
                fixture
                    .stock(Owner::Battle(battle_editor(&menu)), ui, tick)
                    .map(drop)
            },
        )
    };
    let mut ui = UiState::default();
    check(&fixture, &ui, 0, Some("missing menu label {scope}"))?;
    for key in ["strategy_title", "unison_title"] {
        fixture
            .rules_mut()
            .presentation
            .labels
            .insert(key.into(), "🙂".into());
    }
    check(&fixture, &ui, 0, Some("uncooked menu glyph"))?;
    fixture
        .rules_mut()
        .presentation
        .labels
        .clone_from(&valid.presentation.labels);
    check(&fixture, &ui, 1, None)?;
    let row = fixture
        .menu(Page::Main)
        .roster()
        .unison_artes(0)
        .position(|id| fixture.rules().arte_ui_key(id) != Some(&selected))
        .context("missing alternative Unison arte")?;
    ui.set_instance("menu::strategy_state::view.focus", 1); // Setting
    ui.set_instance("menu::strategy_state::view.description", choice as i32);
    ui.set_instance("menu::unison_state::listing", 1);
    ui.set_instance("menu::unison_state::row", row as i32);
    check(&fixture, &ui, 2, Some("uncooked menu glyph"))
}

#[test]
#[ignore = "requires locally cooked menus; CPU geometry/visibility preparation only"]
fn menu_submission_retires_layers_and_requires_a_new_draw() -> Result<()> {
    let fixture = Fixture::load()?;
    let mut stage = fixture.battle_stage()?;
    stage.warm()?;
    let resident = stage.art.sheets.canvases().nth(1).unwrap().entity;
    assert!(stage.art.layers.is_empty());
    let mut menu = fixture.menu(Page::Strategy);
    let strategy = fixture.editor_frame(
        Page::Strategy,
        &[
            ("menu::strategy_state::view.focus", 7), // Rename
            ("menu::strategy_state::view.preset_opacity", 255),
            ("menu::strategy_state::view.rename_opacity", 255),
        ],
    )?;
    stage.editor(battle_editor(&menu), &strategy, 100, None)?;
    let battle_layer = RenderLayers::layer(crate::battle_view::LAYER);
    for entity in stage.art.entities() {
        assert_eq!(stage.world.get::<RenderLayers>(entity), Some(&battle_layer));
    }
    menu.start_at(Page::Tech);
    menu.character = 3;
    menu.at_save_point = true;
    menu.prime_page()?;
    stage.render(Some(&menu), 101, None)?;
    {
        let published = stage.world.get::<UiCanvas>(resident).unwrap().draws();
        let text = stage
            .art
            .layers
            .iter()
            .zip(published.iter())
            .find(|(key, _)| **key == (1, DrawRole::Text, FONT))
            .unwrap()
            .1;
        observe!("first text publication before transform propagation";
            stage.world.get::<Visibility>(resident) => Some(&Visibility::Inherited);
            text.pose.translation.z => DepthBand::Battle.at(1, DrawRole::Text.depth());
        );
    }
    // The warm inventory must cover actual page draws, including every window
    // recipe and the portrait/map planes, without allocating unused text atlases.
    for &window in fixture.art.windows.keys() {
        let progress = menu.checkpoint.as_mut().unwrap().progress_mut();
        progress.party.settings.preferences.window = window as u8;
        for page in [Page::Main, Page::Status, Page::WorldMap] {
            menu.start_at(page);
            menu.prime_page()?;
            stage.render(Some(&menu), 101, None)?;
            assert!(
                stage.art.entities().eq([resident])
                    && stage
                        .art
                        .layers
                        .iter()
                        .all(|key| stage.art.sheets.available(key.2)),
                "unwarmed menu binding for {page:?}, window {window}"
            );
        }
    }
    let inventory = BattlePage::Items(&[], fixture.rules());
    let items = fixture.editor_frame(Page::Items, &[])?;
    let next = fixture.editor_frame(Page::Items, &[("menu::items_state::page_fade", 32)])?;
    stage.editor(inventory, &items, 101, Some((&next, 0.5)))?;
    let top = u16::from(fixture.party.settings.preferences.colors.shade_top[3]);
    let expected = f32::from(top + top * 223 / 255) / 510.;
    assert!((stage.alpha(0, DrawRole::Background) - expected).abs() < 1e-5);
    assert!(stage.visible().all(|((plane, _, _), _)| plane < 2));
    let mut images = stage.world.remove_resource::<Assets<Image>>().unwrap();
    stage.art.upload(&mut images)?;
    use std::sync::atomic::Ordering;
    let previous_completion = stage.art.draws.0.lock().unwrap().completed.clone();
    stage.art.draws.complete();
    assert!(stage.art.ready(&images));
    stage.render(None, 102, None)?;
    stage.art.assert_hidden(&stage.world);
    stage.editor(inventory, &items, 103, None)?;
    assert!(
        !stage.art.ready(&images),
        "reopening must wait for its own drawing"
    );
    previous_completion.store(true, Ordering::Release);
    assert!(
        !stage.art.ready(&images),
        "a late old callback must not admit the new visit"
    );
    stage.art.draws.complete();
    assert!(stage.art.ready(&images));
    Ok(())
}

#[test]
#[ignore = "requires cooked item/menu artwork; CPU drawing only"]
fn battle_inventory_matches_stock_when_field_items_has_no_paint_task() -> Result<()> {
    use resonance_game::battle::command;
    let layer = test_support::Mod::new()?;
    layer.write(
        "menus/items/screen.jsonc",
        r#"{"module":"field_items","access":"items"}"#,
    )?;
    layer.write("scripts/field_items.sym", "script menu; use game::paint; use menu::editor; pub task run(request: editor::Request) -> editor::Result {
            paint::frame(32.0, 32.0, 160.0, 64.0, false, false, paint::WindowStyle::Normal);
            await game::ui::next_tick();
            return editor::Result::Closed(0);
        }",
    )?;
    let fixture = layer.fixture()?;
    let items = resonance_content::menu_screen::Key::new(Page::Items.screen())?;
    assert!(fixture.scripts().screens[&items].paint.is_none());

    let apple = fixture.apple_gel()?;
    let list = [command::ItemRow {
        id: fixture.rules().item_ui_handle(&apple)?,
        count: 3,
        recent: true,
        urgent: false,
        battle_supported: true,
    }];
    let state = command::Frame {
        actor: resonance_battle::ActorId::from_index(0)?,
        enabled: command::Command::Items.mask(),
        controller: resonance_battle::ControllerPort::One,
        connected: [true, false, false, false],
        view: command::View::Inventory(list.into(), None),
        escape_requested: false,
    };
    let mut command = Menu::open_battle(fixture.scripts(), &state, Default::default())?;
    for _ in 0..30 {
        command.advance_battle(Default::default())?;
    }
    let frame = command
        .script_frame()
        .context("missing battle inventory frame")?;
    assert_eq!(frame.value("menu::items_state::page_fade"), Some(0));
    let page = BattlePage::Items(&list, fixture.rules());
    // The reference uses the stock Items paint task. The live command frame
    // must produce the same geometry using only the battle paint task.
    let stock = fixture.stock(Owner::Battle(page), &frame.ui, 30)?;
    assert!(test_support::cursor(&stock.batches, None).is_some());
    let mut actual = fixture.drawing(30);
    actual.plane = 0;
    Canvas::new(&mut actual, frame, Owner::Battle(page)).run()?;
    assert!(actual.batches == stock.batches);
    Ok(())
}

#[test]
#[ignore = "requires locally cooked menus; CPU drawing only"]
fn battle_menu_cursors_stay_visible_and_repeatable() -> Result<()> {
    let fixture = Fixture::load()?;
    let mut stage = fixture.battle_stage()?;
    stage.art.animation.trail.slots(0, [0, 0], 128);
    let menu = fixture.menu(Page::Equip);
    for (name, focus) in [
        ("Character", 0),
        ("Slots", 1),
        ("List", 2),
        ("Optimal (thrust)", 4),
    ] {
        let editor = fixture.editor_frame(Page::Equip, &[("menu::equip_state::focus", focus)])?;
        stage.editor(battle_editor(&menu), &editor, 100, None)?;
        stage
            .cursor()
            .with_context(|| format!("equipment {name}"))?;
    }
    let menu = fixture.menu(Page::Tech);
    let tech = battle_editor(&menu);
    let editor = fixture.editor_frame(Page::Tech, &[])?;
    let mut cursor = |tick| {
        stage.editor(tech, &editor, tick, Some((&editor, 0.5)))?;
        stage.cursor()
    };
    for tick in 1..10 {
        assert!(
            cursor(tick)? == cursor(tick)?,
            "cursor changed on repeated draw of tick {tick}"
        );
    }
    Ok(())
}

#[test]
#[ignore = "requires locally cooked menus; serialized prompt admission, input and CPU drawing"]
fn serialized_item_prompts_fail_on_selection_and_recover_without_panicking() -> Result<()> {
    use resonance_content::menu_data::ItemUse;
    const LIST: i32 = 1;
    const TARGET: i32 = 2;
    let mut fixture = Fixture::load()?;
    let healthy = fixture.rules().clone();
    let id = healthy
        .items
        .iter()
        .find(|(_, item)| {
            matches!(
                item.field_use,
                Some(ItemUse::Recover {
                    hp: 1..,
                    party: true,
                    ..
                })
            )
        })
        .map(|(key, _)| key.clone())
        .context("fixture has no party healing item")?;
    let original_document = fixture
        .resources
        .files
        .document::<Presentation>(PRESENTATION_PATH)?
        .clone();
    for prompt in [
        serde_json::Value::Null,
        serde_json::Value::Bool(false),
        serde_json::json!({"lines":[]}),
        serde_json::json!([{"button":"unknown"}]),
        serde_json::json!([{"color":"unknown"},"Use"]),
    ] {
        let mut document = original_document.clone();
        if prompt.is_null() {
            document
                .items
                .as_object_mut()
                .unwrap()
                .remove("item_group_prompt");
        } else {
            document.items["item_group_prompt"] = prompt;
        }
        for key in ["confirm_discard", "discarded", "transformed"] {
            document.labels.as_object_mut().unwrap().remove(key);
        }
        let layer = test_support::Mod::new()?;
        layer.save(PRESENTATION_PATH, &document)?;
        let library = layer.open(&crate::test_support::asset_root())?;
        let diagnostics = Diagnostics::new(false);
        let mut snapshot = library.prepare(diagnostics, &|| false);
        resonance_content::preparation::gameplay(&mut snapshot)?;
        resonance_content::preparation::scripts(&mut snapshot)?;
        let files = resonance_content::prepared::Files::from_snapshot(snapshot)?;
        fixture.resources = resonance_game::menu::Resources::prepare(files)?;
        let data = fixture.rules();
        data.validate_gameplay()?;
        assert_eq!(data.item_text(&id)?.name, healthy.item_text(&id)?.name);
        let reason = data
            .item_group_prompt()
            .err()
            .context("accepted malformed group prompt")?
            .to_string();
        let mut menu = fixture.inventory(&id)?;
        let party = &mut menu.checkpoint.as_mut().unwrap().progress_mut().party;
        party.members[0].hp = 1;
        let before = serde_json::to_vec(party)?;
        fixture.paint(&menu)?;
        assert_eq!(menu.step(tap(Button::Accept)), Some(4));
        assert_eq!(menu.ui.get("menu::items_state::focus", LIST), LIST);
        assert!(menu.notice.is_some());
        assert_eq!(serde_json::to_vec(menu.party())?, before);
        // Direct rendering is checked too, including callers that already held a target page.
        menu.ui.set("menu::items_state::focus", TARGET);
        menu.ui.set_instance("menu::items_state::target_all", 1);
        admission([("item target prompt", ())], Some(&reason), |()| {
            fixture.drawing(0).paint_menu_test(&menu)
        })?;
        *fixture.rules_mut() = (*healthy).clone();
        menu.resources = Some(fixture.resources.clone());
        menu.ui.set("menu::items_state::focus", LIST);
        menu.notice = None;
        menu.take_failure();
        assert_eq!(menu.step(tap(Button::Accept)), Some(2));
        assert_eq!(menu.ui.get("menu::items_state::focus", LIST), TARGET);
        fixture.paint_at(&menu, 1)?;
        assert_eq!(serde_json::to_vec(menu.party())?, before);
    }
    Ok(())
}

#[test]
#[ignore = "requires locally cooked menus; cooking and popup drawing only"]
fn cooking_commits_before_optional_popup_drawing() -> Result<()> {
    use resonance_content::menu_data::Ingredient;
    let mut fixture = Fixture::load()?;
    let recipe = fixture
        .party
        .cooking
        .recipe
        .as_ref()
        .context("fixture has no recipe")?;
    let cooking = &fixture.resources.session.rules.cooking;
    for ingredient in &cooking.recipes[recipe].required {
        let id = match ingredient {
            Ingredient::Item(id) => id.clone(),
            Ingredient::Any(group) => cooking.groups[group].items[0].clone(),
        };
        fixture
            .party
            .change_item(&fixture.resources.session, &id, 3)
            .map_err(anyhow::Error::msg)?;
    }
    fixture.party.members[0].hp = 1;
    let healthy_art = fixture.art.clone();
    for failure in [Some("glyph"), Some("Items"), None] {
        fixture.art = healthy_art.clone();
        let mut menu = fixture.menu(Page::Cooking);
        let mut expected = menu.checkpoint.as_ref().unwrap().progress().clone();
        expected
            .cook(fixture.rules())
            .map_err(|error| anyhow::anyhow!("{error:?}"))?;
        if failure == Some("glyph") {
            crate::menu_fixture::menu_rules_mut(&mut menu)
                .presentation
                .cooking
                .as_mut()
                .unwrap()
                .labels
                .insert("result_join".into(), "\u{10ffff}".into());
        } else if failure == Some("Items") {
            fixture.art.sprites.rects.remove(&Sprite::Items);
        }
        assert_eq!(menu.step(tap(Button::Ring)), Some(2));
        let expected = serde_json::to_vec(&expected)?;
        let check = |menu: &Menu| -> Result<()> {
            let progress = menu.checkpoint.as_ref().unwrap().progress();
            assert_eq!(serde_json::to_vec(progress)?, expected);
            Ok(())
        };
        check(&menu)?;
        for tick in 0..3 {
            let result = fixture.drawing(tick).paint_menu_test(&menu);
            if let Some(failure) = failure {
                let error = result.unwrap_err();
                assert!(format!("{error:#}").contains(failure), "{error:#}");
            } else {
                result?;
            }
            // Holding the cook command while the result is open cannot pay again.
            menu.step(tap(Button::Ring));
            check(&menu)?;
        }
    }
    Ok(())
}

resonance_content::scenarios! {
    setup { let mut fixture = Fixture::load()?; }
    #[ignore = "requires locally cooked menus; selected artwork admission only"]
    selected_menu_art_is_checked_without_admitting_unrelated_pages {
        let mut document: resonance_content::menu::document::Definition =
            fixture.resources.files.json("ui/menu.jsonc")?;
        let gold = document.windows.get_mut("gold").unwrap();
        gold.cursor.as_mut().unwrap().path = "missing-unselected-gold-cursor.ktx2".into();
        document.images.get_mut("lloyd_portrait").unwrap().path =
            "missing-status-portrait.ktx2".into();
        let mut stage = fixture.stage_with(Some(&document))?;
        let spec = stage.spec();
        let atlas = spec.textures[&MenuArt::ATLAS_TEXTURE].clone();
        spec.textures.insert(usize::MAX, atlas);
        // Catalogue preparation rebuilds these slots from the item and recipe owners.
        for group in [Sprite::Recipes, Sprite::ItemImages] {
            spec.sprites.rects.remove(&group);
        }
        spec.sprites.names.clear();
        spec.sprites.number_colors.clear();
        spec.sprites.bar_colors.clear();
        // Model completed uploads for healthy textures; unavailable optional images
        // must remain errors only for the page that actually selects them.
        stage.warm()?;
        let status = (1, Content, Texture(PORTRAITS));
        assert!(!stage.art.sheets.available(status.2));
        let mut slots = Menu::new(Page::Slots(Mode::Load), None, false);
        slots.prime_page()?;
        slots.take_command();
        slots.finish(None);
        stage.render(Some(&slots), 0, None)?;
        assert!(!stage.art.layers.is_empty());
        let status = fixture.menu(Page::Status);
        let draw = || stage.art.begin_drawing(None, default());
        assert!(draw()?.paint_menu_test(&status).is_err());
        let id = fixture.apple_gel()?;
        let items = fixture.inventory(&id)?;
        let error = draw()?.paint_menu_test(&items).unwrap_err();
        assert!(format!("{error:#}").contains("ItemImages"), "{error:#}");
        fixture.art.sprites.rects.get_mut(&Sprite::Buttons).unwrap()[0] = [0; 4];
        assert!(fixture.drawing(0).button(0, [0., 0.]).is_ok());
        fixture.art.sprites.rects.remove(&Sprite::Buttons);
        assert!(fixture.drawing(0).button(0, [0., 0.]).is_ok());
        for sprite in [Sprite::ConditionIcons, Sprite::PetrifiedPortraits] {
            fixture.art.sprites.rects.remove(&sprite);
        }
        let mut member = fixture.party.members[0].clone();
        member.hp = 0;
        member.ailments.petrified = true;
        member.ailments.poison = resonance_events::party::Poison::Both;
        // Knockout uses the normal portrait without any ailment art.
        fixture.drawing(0).portrait(&member, [0., 0.])?;
        member.hp = 1;
        for (petrified, missing) in [(true, "PetrifiedPortraits"), (false, "ConditionIcons")] {
            member.ailments.petrified = petrified;
            let error = fixture.drawing(0).portrait(&member, [0., 0.]).unwrap_err();
            assert!(error.to_string().contains(missing));
        }
        let windows = &mut stage.spec().windows;
        let window = windows.get_mut(&1).unwrap();
        window.heading = Some(usize::MAX - 1);
        window.frame.as_mut().unwrap()[8] = usize::MAX - 1;
        let mut frame = stage.art.begin_drawing(None, default())?;
        frame.frame([16., 60., 200., 100.], WindowStyle::Normal, false, false)?;
        assert!(frame.heading_mark([16., 16.], 32.).is_err());
        assert!(
            frame
                .frame([16., 60., 200., 100.], WindowStyle::Normal, true, false)
                .is_err()
        );
        stage.spec().windows.clear();
        stage.render(None, 1, None)?;
        stage.art.assert_hidden(&stage.world);
        let frame = MenuFrame {
            tick: 1,
            ..default()
        };
        assert!(stage.art.begin_drawing(None, frame).is_err());
    }

    #[ignore = "requires cooked menu artwork; audits all inline controller glyphs"]
    every_controller_glyph_uses_configured_input_art_without_native_button_sprites {
        fixture.art.sprites.rects.remove(&Sprite::Buttons);
        let mut drawing = fixture.drawing(0);
        for id in 0..39 {
            if resonance_content::input_prompts::PANEL_GLYPHS.contains(&id) {
                continue;
            }
            drawing.button(
                id,
                [24. + (id % 8) as f32 * 74., 64. + (id / 8) as f32 * 64.],
            )?;
        }
        assert!(
            drawing
                .batches
                .keys()
                .all(|(_, _, key)| *key == MaterialKey::InputIcons)
        );
        fixture.export_drawing(&drawing, "RESONANCE_ALL_BUTTONS_PREVIEW")?;
    }

    #[ignore = "requires cooked item/menu artwork"]
    item_statistics_panel_switches_equipment_and_preserves_non_equipment_descriptions {
        let weapon = fixture.party.members[0].equipment[0]
            .clone()
            .context("fixture weapon is missing")?;
        let panel = |fixture: &Fixture, id: &ItemKey, statistics| -> Result<_> {
            let mut menu = fixture.inventory(id)?;
            menu.ui
                .retain("menu::item_state::statistics", i32::from(statistics));
            Ok(fixture.paint_at(&menu, 20)?.batches)
        };
        let statistics = panel(&fixture, &weapon, true)?;
        assert!(panel(&fixture, &weapon, false)? != statistics);
        let resistance = &mut fixture.rules_mut().items[&weapon].properties.resistance;
        resistance.insert(resonance_content::menu_data::Element::Wind, 0);
        assert!(
            panel(&fixture, &weapon, true)? == statistics,
            "omit zero resistance"
        );
        fixture.rules_mut().items[&weapon].stats.accuracy += 1;
        assert!(
            panel(&fixture, &weapon, true)? != statistics,
            "draw the item's numeric value"
        );
        let consumable = fixture.apple_gel()?;
        assert!(panel(&fixture, &consumable, false)? == panel(&fixture, &consumable, true)?);
    }
}

const DOLL_FACE: &str = "items/test-doll/face.ktx2";
const DOLL_ICON: &str = "items/test-doll/icon.ktx2";

fn doll_definition(levels: &[[impl serde::Serialize; 4]; 4]) -> serde_json::Value {
    use serde_json::json;
    json!({
        "category":"doll", "characters":"all", "stack_limit":1,
        "icon":{"image":DOLL_ICON,"size":[64,256],"rect":[0,64,64,64]},
        "text":{"name":"Duelist", "description":"", "details":""},
        "properties":{"battle_form":{
            "profile":"battle/profiles/lloyd", "model":"battle/party/lloyd/default",
            "portrait":{"image":DOLL_FACE,"size":[64,256]},
            "artes":["battle/artes/guardian"], "guard":"battle/artes/guardian",
            "shortcuts":[null,null,null,null], "normal_combo_limit":3,
            "ex_skills":{"name":"Duelist", "board":{"levels":levels,"compounds":{}},
                "initial":levels.each_ref().map(|row| &row[0])}
        }}
    })
}

fn doll_pixels() -> Result<(Vec<u8>, Vec<u8>)> {
    let pixels = resonance_formats::ktx2::encode_rgba8(64, 256, &vec![255; 64 * 256 * 4])?;
    // Damage the first compressed KTX2 level without changing its header.
    let mut broken = pixels.clone();
    let offset = u64::from_le_bytes(broken[80..88].try_into()?);
    broken[offset as usize] ^= 0xff;
    Ok((pixels, broken))
}

#[test]
fn menu_redirects_share_pixels_but_validate_required_bindings() -> Result<()> {
    let doll = ItemKey::new("items/test-doll")?;
    let item = serde_json::from_value(doll_definition(&[["ex-skills/test"; 4]; 4]))?;
    let items = Catalogue::new([(doll.clone(), item)])?;
    let (pixels, broken) = doll_pixels()?;
    let map = MenuArt::WORLD_MAP_TEXTURES.start;
    let portrait = MenuArt::PORTRAIT_TEXTURES.start;
    let sheet = MenuTexture {
        path: DOLL_FACE.into(),
        size: [64, 64],
        repeat: false,
        opaque: false,
    };
    let prepare = |width: Option<u32>, retained, bytes: &[u8]| -> Result<_> {
        let mut menu = MenuArt {
            textures: [(portrait, sheet.clone())].into(),
            palette: vec![[0; 4]; 11],
            fill: [0; 4],
            popup_fill: [0; 4],
            shade: [[0; 4]; 2],
            font: None,
            windows: default(),
            labels: default(),
            sprites: default(),
        };
        if let Some(width) = width {
            menu.textures.insert(
                map,
                MenuTexture {
                    size: [width, sheet.size[1]],
                    ..sheet.clone()
                },
            );
        }
        let images = PreparedMenu::prepare(
            menu,
            &items,
            &default(),
            bevy::image::CompressedImageFormats::NONE,
            Some(retained),
            |path| Ok(if path == DOLL_FACE { bytes } else { &pixels }.to_vec()),
        )?;
        let (_, slot) = images.spec.sprites.doll_portraits[&doll];
        Ok((images.spec.texture(slot)?.path.clone(), images))
    };
    let mut assets = Assets::<Image>::default();
    let (selected, images) = prepare(Some(256), default(), &pixels)?;
    assert_eq!(selected, DOLL_FACE);
    let (_, images) = images.upload(|image| assets.add(image));
    assert_eq!(assets.len(), 2); // One shared sheet plus the separate inventory icon.
    let handle = &images[DOLL_FACE];
    let previous = |slot| [(slot, (&sheet, handle))].into();
    let (_, moved) = prepare(Some(256), previous(portrait + 1), &pixels)?;
    observe!(
        &moved.upload(|image| assets.add(image)).1[DOLL_FACE] => handle,
        prepare(Some(5000), previous(map), &pixels).is_err(),
    );
    // A bad face can yield to the icon unless the map requires that file too.
    assert!(prepare(Some(256), default(), &broken).is_err());
    assert_eq!(prepare(None, default(), &broken)?.0, DOLL_ICON);
    assert_eq!(prepare(None, default(), &pixels)?.0, DOLL_FACE);
    Ok(())
}

#[test]
#[ignore = "requires locally cooked menus; checks portrait overlay geometry"]
fn doll_badge_leaves_ailments_visible() -> Result<()> {
    use resonance_content::session::NARIKIRI_SLOT;
    let stock = Fixture::load()?;
    let levels = &stock.rules().ex_skills.characters[&stock.party.members[0].character].levels;
    let layer = test_support::Mod::new()?;
    let doll = ItemKey::new("items/test-doll")?;
    layer.write(doll.entry_path(), doll_definition(levels).to_string())?;
    let (pixels, broken) = doll_pixels()?;
    let (sheet, icon) = (DOLL_FACE, DOLL_ICON);
    layer.write(sheet, &pixels)?;
    layer.write(icon, &pixels)?;
    let mut fixture = layer.fixture()?;
    // The EX owner is in formation slot zero but at roster index one.
    fixture.party.formation.swap(0, 1);
    fixture.party.items.insert(doll.clone(), 1);
    assert!(
        fixture
            .party
            .equip_slot(&fixture.resources.session, 1, NARIKIRI_SLOT, Some(&doll))?
    );
    let (rect, slot) = fixture.art.sprites.doll_portraits[&doll];
    observe!(rect => [0, 0, 64, 64], fixture.art.texture(slot)?.path => sheet);
    // The status page references the same file with different logical dimensions.
    let mut document: resonance_content::menu::document::Definition =
        fixture.resources.files.json("ui/menu.jsonc")?;
    document.images.get_mut("lloyd_portrait").unwrap().path = sheet.into();
    let mut stage = fixture.stage_with(Some(&document))?;
    let status = Texture(PORTRAITS);
    let face = Texture(slot);
    let bindings = &stage.art.sheets.materials;
    assert_ne!(bindings[&status].size, bindings[&face].size);
    assert_eq!(bindings[&status].source, bindings[&face].source);
    let original = stage.art.sheets.spec.as_ref().clone();
    let mut menu = fixture.menu(Page::ExSkills);
    menu.prime_page()?;
    // Audio only, broken localized face, then a repaired face at the same path.
    for (changed, damaged, selected, uploads) in [
        (false, false, sheet, vec![]),
        (true, true, icon, vec![]),
        (true, false, sheet, vec![sheet]),
    ] {
        let media = changed.then(|| sheet.to_owned()).into_iter().collect();
        let images = PreparedMenu::read(
            original.clone(),
            fixture.library(),
            &resonance_content::diagnostics::Diagnostics::default(),
            bevy::image::CompressedImageFormats::NONE,
            Some(stage.art.sheets.retained_images(&media)),
            |path| {
                if damaged && path == sheet {
                    Ok(Arc::from(broken.as_slice()))
                } else {
                    fixture.resources.files.read(path)
                }
            },
        )?;
        assert_eq!(
            images
                .decoded
                .keys()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            uploads
        );
        stage.art.sheets = stage.art.sheets.change_language(
            &mut stage.world,
            fixture.library(),
            images,
            (
                &fixture.skin.font,
                &fixture.skin.dialogue,
                stage.art.skin().inputs.atlas.clone(),
            ),
            &BTreeMap::new(),
        );
        let sheets = &stage.art.sheets;
        let bindings = &sheets.materials;
        if damaged {
            assert!(!bindings.contains_key(&status));
        } else {
            assert_eq!(bindings[&status].source, bindings[&face].source);
        }
        let active = sheets.spec.sprites.doll_portraits[&doll].1;
        assert_eq!(sheets.spec.texture(active)?.path, selected);
        let image = &bindings[&Texture(active)].source;
        assert!(stage.world.resource::<Assets<Image>>().contains(image));
        fixture.art.clone_from(&sheets.spec);
        let key = (1, DrawRole::PortraitBadge, Texture(active));
        let ex = fixture.paint(&menu)?;
        let full = ex.batches[&key].only();
        assert_eq!(full.positions[2][0] - full.positions[0][0], 64.);
        assert_eq!(full.uv[0], [0., if damaged { 64. } else { 0. }]);
        let mut member = fixture.party.members[1].clone();
        member.ailments.poison = resonance_events::party::Poison::Mild;
        for paralysis in [false, true] {
            member.ailments.paralysis = paralysis;
            let mut drawing = fixture.drawing(0);
            drawing.portrait(&member, [0., 0.])?;
            let badge = &drawing.batches[&key].only().positions;
            observe!(badge[2][0] - badge[0][0] => 24., drawing.batches[&key].only().uv => full.uv);
            let content = &drawing.batches[&(1, DrawRole::Content, ATLAS)];
            let ailment = &content.last().unwrap().positions;
            // The right corners are reserved for the badge and equipment marker.
            assert!(ailment[2][0] <= badge[0][0]);
            assert!(ailment[0][1] < badge[2][1]);
        }
    }
    Ok(())
}
