use super::test_support::{Fixture, tap};
use super::*;
use resonance_events::input::Button;
use resonance_game::field::FieldInput;
use resonance_game::menu::{Mode, script::UiState};
use std::sync::Arc;

impl Fixture {
    fn apple_gel(&self) -> Result<resonance_content::items::Key> {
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
        for ((plane, role, _), batch) in &drawing.batches {
            let depth = DepthBand::Field.at(*plane, role.depth());
            for quad in batch.positions.as_chunks::<4>().0 {
                let [x, y] = [quad[0][0] + 320., (240. - quad[0][1]) * 448. / 480.];
                if *role == DrawRole::Cursor {
                    assert!(depth > preview);
                    cursor += 1;
                } else if x < 350. {
                    assert!(depth < preview, "page obscures the oversized model");
                    if *role == DrawRole::Text {
                        assert_eq!(*plane, 1, "rank plane leaked into statistics");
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
    fixture.party.validate(&fixture.session)?;
    let properties = &mut Arc::make_mut(&mut fixture.data).items[&weapon].properties;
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
    for ((plane, role, _), batch) in &drawing.batches {
        if *plane == 2 && *role == DrawRole::Text {
            for quad in batch.positions.as_chunks::<4>().0 {
                let top = ((240. - quad[0][1]) * 448. / 480.).round() as usize;
                if top >= 214 {
                    rows.insert(top);
                    assert!(((240. - quad[2][1]) * 448. / 480.).round() <= 424.);
                }
            }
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
    let costume = fixture.native_costume(&owner, 2)?;
    let default = fixture.native_costume(&owner, 0)?;
    let costume_title = fixture
        .data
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
    fixture.export_drawing(&fixture.paint(&menu)?, "RESONANCE_STATUS_PREVIEW")?;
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
        for ((plane, role, _), batch) in &drawing.batches {
            for (p, color) in batch.positions.iter().zip(&batch.colors) {
                let [x, y] = [p[0] + 320., (240. - p[1]) * 448. / 480.];
                if (1..=2).contains(plane) && y >= 60. {
                    assert_eq!(color[3], 0., "status content shows through the selector");
                }
                if *plane == 4 && *role == DrawRole::Text {
                    assert!((16. ..=624.).contains(&x) && (60. ..=428.).contains(&y));
                }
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
    fixture.party.travel.visited_locations =
        fixture.data.world_map.locations.keys().cloned().collect();
    let iselia: resonance_content::overworld::landmarks::Key = fixture.library().native_key(2)?;
    let meltokio = fixture.library().native_key(257)?;
    let mut count = 0;
    for (world, location) in [iselia.clone(), meltokio].into_iter().enumerate() {
        fixture.party.travel.current_location = Some(location);
        let mut menu = fixture.menu(Page::WorldMap);
        menu.ui.set("menu::world_map_state::world", world as i32);
        count += menu.map_locations(world).len();
        fixture.drawing(15).paint_menu_test(&menu)?;
    }
    assert_eq!(count, 55);
    fixture.party.travel.current_location = Some(iselia.clone());
    let edit = |fixture: &mut Fixture, position, listed| {
        let map = &mut Arc::make_mut(&mut fixture.data).world_map;
        let entry = map.locations.get_mut(&iselia).unwrap();
        entry.name = "Renamed Iselia".into();
        entry.position = position;
        entry.map_listed = listed;
    };
    edit(&mut fixture, [5000., 6000.], true);
    let menu = fixture.menu(Page::WorldMap);
    assert_eq!(
        menu.map_locations(0)
            .iter()
            .find(|(id, _)| id == &iselia)
            .unwrap()
            .1
            .map_point(),
        [25, 30]
    );
    fixture.drawing(15).paint_menu_test(&menu)?;
    edit(&mut fixture, [5000., 6000.], false);
    let menu = fixture.menu(Page::WorldMap);
    assert!(menu.map_locations(0).iter().all(|(id, _)| id != &iselia));
    fixture.drawing(15).paint_menu_test(&menu)?; // The current-location cursor still uses its shared position.
    edit(&mut fixture, [-400., 6000.], false);
    let error = fixture
        .drawing(15)
        .paint_menu_test(&fixture.menu(Page::WorldMap))
        .unwrap_err();
    assert!(format!("{error:#}").contains("map position"));
    Ok(())
}

#[test]
#[ignore = "requires locally cooked menu artwork; CPU only"]
fn system_handoff_interpolates_with_retained_world_notices() -> Result<()> {
    use crate::field_view::prediction::{Endpoint, Key, Prediction};
    let fixture = Fixture::load()?;
    let mut world = World::new();
    let mut artwork = fixture.artwork(&mut world)?;
    // A previously displayed overworld label remains in the retained UI state.
    artwork
        .animation
        .world_notice
        .step(1, Some(("Iselia", false)));
    artwork
        .animation
        .ship_notice
        .step(1, Some(("Embark", false)));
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
    prediction.predict(
        Key::Menu(
            bevy::ecs::change_detection::Tick::new(1),
            Default::default(),
        ),
        || Ok(Endpoint::Menu(next)),
    );
    prediction.alpha = 0.5;
    let mut render = |artwork: &mut MenuArtwork, prediction: &mut Prediction| {
        fixture.render(artwork, &mut world, Some(&menu), 1, Some(prediction))
    };
    // A second draw must be able to reuse the same scratch slot.
    render(&mut artwork, &mut prediction)?;
    render(&mut artwork, &mut prediction)?;
    assert!(prediction.endpoint().is_some());
    let header = &artwork.layers[&(1, DrawRole::Text, MaterialKey::Font)];
    let alpha = header.uploaded.as_ref().unwrap().0.colors[0][3];
    assert!(
        (alpha - expected_alpha).abs() < 0.001,
        "handoff alpha {alpha}"
    );
    assert_eq!(
        artwork.animation.world_notice.value(),
        Some(("Iselia", false, 16))
    );
    assert_eq!(
        artwork.animation.ship_notice.value(),
        Some(("Embark", false, 16))
    );

    let mut broken = menu.clone();
    broken.start_at(Page::Customize);
    broken.customize.draft.window = u8::MAX;
    prediction.predict(
        Key::Menu(bevy::ecs::change_detection::Tick::new(2), default()),
        || Ok(Endpoint::Menu(broken)),
    );
    render(&mut artwork, &mut prediction)?;
    assert!(prediction.endpoint().is_none());
    let header = &artwork.layers[&(1, DrawRole::Text, MaterialKey::Font)];
    assert_eq!(header.uploaded.as_ref().unwrap().0.colors[0][3], 1.);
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
        assert_eq!(shown(&menu), shown(&predicted));
        assert_eq!(shown(&menu), i32::from(details));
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
    use resonance_content::diagnostics::Diagnostics;
    let mut fixture = Fixture::load()?;
    let member = fixture.party.member(&fixture.party.formation[0]).unwrap();
    let selected = member.active_unison_arte().context("missing Unison arte")?;
    let valid = fixture.data.clone();
    let data = Arc::make_mut(&mut fixture.data);
    // These descriptions are absent from the opening pages. They must not be
    // scanned while admitting the encounter or rendering a different selection.
    let choice = usize::from(member.strategy[0]);
    data.presentation.strategy.as_mut().unwrap().groups[0][choice]
        .as_mut()
        .unwrap()
        .description[0]
        .push('🙂');
    for (id, tech) in data.presentation.techniques.as_mut().unwrap().iter_mut() {
        if id != selected
            && let Some(tech) = tech
        {
            tech.description.push('🙂');
        }
    }
    for key in ["strategy_title", "unison_title"] {
        data.presentation.labels.remove(key);
    }
    data.validate_gameplay()?;
    let check = |fixture: &Fixture, ui: &UiState, tick, error: Option<&str>| -> Result<()> {
        for paranoid in [false, true] {
            let diagnostics = Diagnostics::new(paranoid);
            for (scope, page) in [
                ("strategy_title", Page::Strategy),
                ("unison_title", Page::Unison),
            ] {
                let menu = fixture.menu(page);
                let page = BattlePage::Editor(&menu, menu.tech_page());
                let result = fixture.drawing(tick).paint_battle_ui_test(page, ui);
                if let Some(error) = error {
                    assert_eq!(diagnostics.attempt(scope, result).is_err(), paranoid);
                    let expected = error.replace("{scope}", scope);
                    assert!(
                        diagnostics
                            .entries()
                            .iter()
                            .any(|e| e.scope == scope && e.message.contains(&expected))
                    );
                } else {
                    result?;
                }
            }
            assert_eq!(
                diagnostics.entries().len(),
                if error.is_some() { 2 } else { 0 }
            );
        }
        Ok(())
    };
    let mut ui = UiState::default();
    check(&fixture, &ui, 0, Some("missing menu label {scope}"))?;
    for key in ["strategy_title", "unison_title"] {
        Arc::make_mut(&mut fixture.data)
            .presentation
            .labels
            .insert(key.into(), "🙂".into());
    }
    check(&fixture, &ui, 0, Some("uncooked menu glyph"))?;
    Arc::make_mut(&mut fixture.data)
        .presentation
        .labels
        .clone_from(&valid.presentation.labels);
    check(&fixture, &ui, 1, None)?;
    let row = fixture
        .menu(Page::Main)
        .unison_page()
        .arte_ids(0)
        .position(|id| fixture.data.arte_ui_key(id) != Some(selected))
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
    let mut world = World::new();
    let mut artwork = fixture.artwork(&mut world)?;
    let canvases = artwork.canvas_bindings();
    artwork.prepare_windows(crate::Resolution::default());
    assert!(artwork.layers.is_empty());
    let mut menu = fixture.menu(Page::Strategy);
    let strategy = fixture.editor_frame(
        Page::Strategy,
        &[
            ("menu::strategy_state::view.focus", 7), // Rename
            ("menu::strategy_state::view.preset_opacity", 255),
            ("menu::strategy_state::view.rename_opacity", 255),
        ],
    )?;
    fixture.battle(
        &mut artwork,
        &mut world,
        BattlePage::Editor(&menu, menu.tech_page()),
        100,
        (None, Some(&strategy)),
        None,
    )?;
    assert!(
        artwork
            .layers
            .values()
            .all(|layer| world.get::<RenderLayers>(layer.entity)
                == Some(&RenderLayers::layer(crate::battle_view::LAYER)))
    );
    menu.start_at(Page::Tech);
    menu.character = 3;
    menu.at_save_point = true;
    menu.prime_page()?;
    fixture.render(&mut artwork, &mut world, Some(&menu), 101, None)?;
    let text = &artwork.layers[&(1, DrawRole::Text, FONT)];
    assert!(text.visible);
    assert_eq!(
        world
            .get::<GlobalTransform>(text.entity)
            .unwrap()
            .translation()
            .z,
        DepthBand::Battle.at(1, DrawRole::Text.depth()),
        "first text publication must have its menu depth before propagation",
    );
    // The warm inventory must cover actual page draws, including every window
    // recipe and the portrait/map planes, without allocating unused text atlases.
    for &window in fixture.art.windows.keys() {
        let progress = menu.checkpoint.as_mut().unwrap().progress_mut();
        progress.party.settings.preferences.window = window as u8;
        for page in [Page::Main, Page::Status, Page::WorldMap] {
            menu.start_at(page);
            menu.prime_page()?;
            fixture.render(&mut artwork, &mut world, Some(&menu), 101, None)?;
            assert!(
                artwork.layers.keys().all(|key| canvases.contains(key)),
                "unwarmed menu binding for {page:?}, window {window}"
            );
        }
    }
    let list = resonance_game::battle::command::ListFrame { rows: vec![] };
    let items = fixture.editor_frame(Page::Items, &[])?;
    let next = fixture.editor_frame(Page::Items, &[("menu::items_state::page_fade", 32)])?;
    fixture.battle(
        &mut artwork,
        &mut world,
        BattlePage::Items(&list, &fixture.data),
        101,
        (None, Some(&items)),
        Some((&next, 0.5)),
    )?;
    let shade = &artwork.layers[&(0, DrawRole::Background, FONT)];
    let top = u16::from(fixture.party.settings.preferences.colors.shade_top[3]);
    let expected = f32::from(top + top * 223 / 255) / 510.;
    assert!((shade.uploaded.as_ref().unwrap().0.colors[0][3] - expected).abs() < 1e-5);
    assert!(
        artwork
            .layers
            .range((2, DrawRole::Background, MaterialKey::Texture(0))..)
            .map(|(_, layer)| layer)
            .all(|layer| !layer.visible)
    );
    let mut images = world.remove_resource::<Assets<Image>>().unwrap();
    for image in artwork.drawn_images() {
        images.insert(image.id(), Image::default())?;
    }
    use std::sync::atomic::Ordering;
    let completion = |art: &MenuArtwork| art.draws.0.lock().unwrap().completed.clone();
    let previous_completion = completion(&artwork);
    previous_completion.store(true, Ordering::Release);
    assert!(artwork.ready(&images));
    fixture.render(&mut artwork, &mut world, None, 102, None)?;
    assert!(artwork.layers.values().all(|layer| !layer.visible
        && world.get::<Visibility>(layer.entity) == Some(&Visibility::Hidden)));
    fixture.battle(
        &mut artwork,
        &mut world,
        BattlePage::Items(&list, &fixture.data),
        103,
        (None, Some(&items)),
        None,
    )?;
    assert!(
        !artwork.ready(&images),
        "reopening must wait for its own drawing"
    );
    previous_completion.store(true, Ordering::Release);
    assert!(
        !artwork.ready(&images),
        "a late old callback must not admit the new visit"
    );
    completion(&artwork).store(true, Ordering::Release);
    assert!(artwork.ready(&images));
    Ok(())
}

#[test]
#[ignore = "requires cooked item/menu artwork; CPU drawing only"]
fn battle_inventory_matches_stock_when_field_items_has_no_paint_task() -> Result<()> {
    use resonance_game::{battle::command, menu::script::External};
    let layer = tempfile::tempdir()?;
    resonance_content::library::init_mod(layer.path())?;
    std::fs::create_dir_all(layer.path().join("menus/items"))?;
    std::fs::write(
        layer.path().join("menus/items/screen.jsonc"),
        r#"{"module":"field_items","access":"items"}"#,
    )?;
    std::fs::create_dir_all(layer.path().join("scripts"))?;
    std::fs::write(
        layer.path().join("scripts/field_items.sym"),
        "script menu; use game::paint; use menu::editor; pub task run(request: editor::Request) -> editor::Result {
            paint::frame(32.0, 32.0, 160.0, 64.0, false, false, paint::WindowStyle::Normal);
            await game::ui::next_tick();
            return editor::Result::Closed(0);
        }",
    )?;
    let fixture = Fixture::load_with_mods(&[layer.path().to_owned()])?;
    let items = resonance_content::menu_screen::Key::new(Page::Items.screen())?;
    assert!(!fixture.scripts.paints.contains_key(&items));

    let apple = fixture.apple_gel()?;
    let list = command::ListFrame {
        rows: vec![command::ItemRow {
            id: fixture.data.item_ui_handle(&apple)?,
            count: 3,
            recent: true,
            urgent: false,
            battle_supported: true,
        }],
    };
    let state = command::Frame {
        actor: resonance_battle::ActorId::from_index(0)?,
        enabled: command::Command::Items.mask(),
        controller: resonance_battle::ControllerPort::One,
        connected: [true, false, false, false],
        view: command::View::Inventory(list.clone()),
        escape_requested: false,
    };
    let mut command = External::open_battle(fixture.scripts.clone(), &state, Default::default())?;
    for _ in 0..30 {
        command.advance_battle(Default::default())?;
    }
    let frame = command.frame().context("missing battle inventory frame")?;
    assert_eq!(frame.value("menu::items_state::page_fade"), Some(0));
    let page = BattlePage::Items(&list, &fixture.data);
    // The reference uses the stock Items paint task. The live command frame
    // must produce the same geometry using only the battle paint task.
    let mut stock = fixture.drawing(30);
    stock.paint_battle_ui_test(page, &frame.ui)?;
    assert!(stock.batches.keys().any(|key| key.1 == DrawRole::Cursor));
    let mut actual = fixture.drawing(30);
    actual.plane = 0;
    Canvas::new(&mut actual, frame).battle(page).run()?;
    assert!(actual.batches == stock.batches);
    Ok(())
}

#[test]
#[ignore = "requires locally cooked menus; CPU drawing only"]
fn battle_menu_cursors_stay_visible_and_repeatable() -> Result<()> {
    let fixture = Fixture::load()?;
    let mut world = World::new();
    let mut artwork = fixture.artwork(&mut world)?;
    artwork.prepare_windows(crate::Resolution::default());
    artwork.animation.trail.slots(0, [0, 0], 128);
    let mut cursor = |page: BattlePage<'_>,
                      editor: &ScriptFrame,
                      fraction: Option<f32>,
                      tick|
     -> Result<Batch> {
        fixture.battle(
            &mut artwork,
            &mut world,
            page,
            tick,
            (None, Some(editor)),
            fraction.map(|a| (editor, a)),
        )?;
        artwork
            .layers
            .iter()
            .find_map(|((_, role, _), layer)| {
                (*role == DrawRole::Cursor
                    && layer.visible
                    && world
                        .get::<Visibility>(layer.entity)
                        .is_some_and(|v| *v != Visibility::Hidden))
                .then(|| layer.uploaded.as_ref().unwrap().0.clone())
            })
            .context("missing rendered cursor")
    };
    let menu = fixture.menu(Page::Equip);
    for (name, focus) in [
        ("Character", 0),
        ("Slots", 1),
        ("List", 2),
        ("Optimal (thrust)", 4),
    ] {
        let editor = fixture.editor_frame(Page::Equip, &[("menu::equip_state::focus", focus)])?;
        cursor(
            BattlePage::Editor(&menu, menu.tech_page()),
            &editor,
            None,
            100,
        )
        .with_context(|| format!("equipment {name}"))?;
    }
    let menu = fixture.menu(Page::Tech);
    let tech = BattlePage::Editor(&menu, menu.tech_page());
    let editor = fixture.editor_frame(Page::Tech, &[])?;
    for tick in 1..10 {
        assert!(
            cursor(tech, &editor, Some(0.5), tick)? == cursor(tech, &editor, Some(0.5), tick)?,
            "cursor changed on repeated draw of tick {tick}"
        );
    }
    Ok(())
}

#[test]
#[ignore = "requires locally cooked menus; serialized prompt admission, input and CPU drawing"]
fn serialized_item_prompts_fail_on_selection_and_recover_without_panicking() -> Result<()> {
    use resonance_content::{
        diagnostics::Diagnostics,
        menu_data::{ItemUse, MenuData},
    };
    const LIST: i32 = 1;
    const TARGET: i32 = 2;
    let mut fixture = Fixture::load()?;
    let healthy = fixture.data.clone();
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
        .files
        .document::<resonance_content::menu_data::document::Presentation>(
            resonance_content::menu_data::PRESENTATION_PATH,
        )?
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
        let layer = tempfile::tempdir()?;
        resonance_content::library::init_mod(layer.path())?;
        let path = layer
            .path()
            .join(resonance_content::menu_data::PRESENTATION_PATH);
        std::fs::create_dir_all(path.parent().unwrap())?;
        std::fs::write(path, serde_json::to_vec(&document)?)?;
        let library = resonance_content::library::Library::open_paths(
            &fixture.root,
            &[layer.path().to_owned()],
        )?;
        let diagnostics = Diagnostics::new(false);
        let mut snapshot = library.snapshot();
        resonance_content::preparation::gameplay(&mut snapshot, &diagnostics, &|| false)?;
        let files =
            resonance_content::prepared::Files::from_snapshot(snapshot, || false, diagnostics)?;
        let data = MenuData::load(&files)?;
        data.validate_gameplay()?;
        assert_eq!(data.item_text(&id)?.name, healthy.item_text(&id)?.name);
        fixture.data = Arc::new(data);
        fixture.files = files;
        let mut menu = inventory_menu(&fixture, &id)?;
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
        for paranoid in [false, true] {
            let diagnostics = Diagnostics::new(paranoid);
            let result = fixture.drawing(0).paint_menu_test(&menu);
            assert!(result.is_err());
            assert_eq!(
                diagnostics.attempt("item target prompt", result).is_err(),
                paranoid
            );
            assert_eq!(diagnostics.entries().len(), 1);
        }
        fixture.data = healthy.clone();
        Arc::get_mut(menu.resources.as_mut().unwrap()).unwrap().data = healthy.clone();
        menu.ui.set("menu::items_state::focus", LIST);
        menu.notice = None;
        menu.take_failure();
        assert_eq!(menu.step(tap(Button::Accept)), Some(2));
        assert_eq!(menu.ui.get("menu::items_state::focus", LIST), TARGET);
        fixture.drawing(1).paint_menu_test(&menu)?;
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
    for ingredient in &fixture.data.cooking.recipes[recipe].required {
        let id = match ingredient {
            Ingredient::None => continue,
            Ingredient::Item(id) => id.clone(),
            Ingredient::Any(group) => fixture.data.cooking.groups[group].items[0].clone(),
        };
        fixture
            .party
            .change_item(&fixture.session, &id, 3)
            .map_err(anyhow::Error::msg)?;
    }
    fixture.party.members[0].hp = 1;
    let healthy_art = fixture.art.clone();
    for failure in [Some("glyph"), Some("Items"), None] {
        fixture.art = healthy_art.clone();
        let mut menu = fixture.menu(Page::Cooking);
        let mut expected = menu.checkpoint.as_ref().unwrap().progress().clone();
        expected
            .cook(&fixture.data)
            .map_err(|error| anyhow::anyhow!("{error:?}"))?;
        if failure == Some("glyph") {
            Arc::make_mut(&mut Arc::get_mut(menu.resources.as_mut().unwrap()).unwrap().data)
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
        assert_eq!(
            serde_json::to_vec(&menu.checkpoint.as_ref().unwrap().progress())?,
            serde_json::to_vec(&expected)?
        );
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
            assert_eq!(
                serde_json::to_vec(&menu.checkpoint.as_ref().unwrap().progress())?,
                serde_json::to_vec(&expected)?
            );
        }
    }
    Ok(())
}

fn inventory_menu(fixture: &Fixture, id: &resonance_content::items::Key) -> Result<Menu> {
    let mut menu = fixture.menu(Page::Items);
    let category = fixture.data.items[id]
        .inventory_category()
        .context("fixture item has no inventory category")?;
    menu.ui.set("menu::items_state::category", category as i32);
    menu.checkpoint.as_mut().unwrap().progress_mut().party.items = [(id.clone(), 1)].into();
    // An idle tick records the selected item's caption for the next crossfade.
    menu.step(Default::default());
    if let Some(error) = menu.take_failure() {
        return Err(error);
    }
    assert_eq!(
        menu.ui.get("menu::items_state::description_previous", -1),
        i32::from(fixture.data.item_ui_handle(id)?)
    );
    Ok(menu)
}

#[test]
#[ignore = "requires locally cooked menus; selected artwork admission only"]
fn selected_menu_art_is_checked_without_admitting_unrelated_pages() -> Result<()> {
    let mut fixture = Fixture::load()?;
    let mut document: resonance_content::menu::document::Definition =
        fixture.files.json("ui/menu.jsonc")?;
    document
        .windows
        .get_mut("gold")
        .unwrap()
        .cursor
        .as_mut()
        .unwrap()
        .image = "missing-unselected-gold-cursor.ktx2".into();
    document.images.get_mut("lloyd_portrait").unwrap().image =
        "missing-status-portrait.ktx2".into();
    let mut world = World::new();
    let mut artwork = fixture.artwork_with(&mut world, Some(&document))?;
    let atlas = artwork.spec.textures[&MenuArt::ATLAS_TEXTURE].clone();
    artwork.spec.textures.insert(usize::MAX, atlas);
    // Catalogue preparation rebuilds these slots from the item and recipe owners.
    for group in [Sprite::Recipes, Sprite::ItemImages] {
        artwork.spec.sprites.rects.remove(&group);
    }
    artwork.spec.sprites.names.clear();
    artwork.spec.sprites.number_colors.clear();
    artwork.spec.sprites.bar_colors.clear();
    // Model completed uploads for healthy textures; unavailable optional images
    // must remain errors only for the page that actually selects them.
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()));
    world.insert_resource(app.world().resource::<AssetServer>().clone());
    world.init_resource::<Assets<Mesh>>();
    for material in artwork
        .materials
        .values()
        .filter(|material| !material.size.contains(&0))
    {
        world
            .resource_mut::<Assets<Image>>()
            .insert(material.image.id(), Image::default())?;
        world
            .resource_mut::<Assets<Image>>()
            .insert(material.sampling.id(), Image::default())?;
    }
    let resident = crate::field_ui::Resident::default();
    assert!(artwork.warm_canvases(&resident, &mut world)?);
    world.flush();
    assert!(
        resident
            .menu_canvas(
                DepthBand::Field as u8,
                (
                    1,
                    DrawRole::Content,
                    MaterialKey::Texture(MenuArt::PORTRAIT_TEXTURES.start)
                )
            )
            .is_none()
    );
    let mut slots = Menu::new(Page::Slots(Mode::Load), None, false);
    slots.prime_page()?;
    slots.take_command();
    slots.finish(None);
    fixture.render(&mut artwork, &mut world, Some(&slots), 0, None)?;
    assert!(!artwork.layers.is_empty());
    let status = fixture.menu(Page::Status);
    let draw = || artwork.begin_drawing(&fixture.font, &fixture.dialogue, None, 0);
    assert!(draw()?.paint_menu_test(&status).is_err());
    let id = fixture.apple_gel()?;
    let items = inventory_menu(&fixture, &id)?;
    let error = draw()?.paint_menu_test(&items).unwrap_err();
    assert!(format!("{error:#}").contains("ItemImages"), "{error:#}");
    fixture.art.sprites.rects.get_mut(&Sprite::Buttons).unwrap()[0] = [0; 4];
    assert!(fixture.drawing(0).button(0, [0., 0.]).is_ok());
    fixture.art.sprites.rects.remove(&Sprite::Buttons);
    assert!(fixture.drawing(0).button(0, [0., 0.]).is_ok());
    fixture.art.sprites.rects.remove(&Sprite::ConditionIcons);
    fixture
        .art
        .sprites
        .rects
        .remove(&Sprite::PetrifiedPortraits);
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
    let window = artwork.spec.windows.get_mut(&1).unwrap();
    window.heading = Some(usize::MAX - 1);
    window.slices.as_mut().unwrap()[9] = usize::MAX - 1;
    let mut frame = artwork.begin_drawing(&fixture.font, &fixture.dialogue, None, 0)?;
    frame.frame([16., 60., 200., 100.])?;
    assert!(frame.heading_mark([16., 16.], 32.).is_err());
    assert!(frame.framed([16., 60., 200., 100.], true).is_err());
    artwork.spec.windows.clear();
    fixture.render(&mut artwork, &mut world, None, 1, None)?;
    assert!(artwork.layers.values().all(|layer| !layer.visible));
    assert!(
        artwork
            .begin_drawing(&fixture.font, &fixture.dialogue, None, 1)
            .is_err()
    );
    Ok(())
}

#[test]
#[ignore = "requires cooked menu artwork; audits all inline controller glyphs"]
fn every_controller_glyph_uses_configured_input_art_without_native_button_sprites() -> Result<()> {
    let mut fixture = Fixture::load()?;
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
    Ok(())
}

#[test]
#[ignore = "requires cooked item/menu artwork"]
fn item_statistics_panel_switches_equipment_and_preserves_non_equipment_descriptions() -> Result<()>
{
    let mut fixture = Fixture::load()?;
    let weapon = fixture.party.members[0].equipment[0]
        .clone()
        .context("fixture weapon is missing")?;
    let panel = |fixture: &Fixture,
                 id: &resonance_content::items::Key,
                 statistics|
     -> Result<DrawBatches> {
        let mut menu = inventory_menu(fixture, id)?;
        menu.ui
            .retain("menu::item_state::statistics", i32::from(statistics));
        let mut drawing = fixture.drawing(20);
        drawing.paint_menu_test(&menu)?;
        Ok(drawing.batches)
    };
    let statistics = panel(&fixture, &weapon, true)?;
    assert!(panel(&fixture, &weapon, false)? != statistics);
    Arc::make_mut(&mut fixture.data)
        .items
        .get_mut(&weapon)
        .context("fixture weapon is missing")?
        .properties
        .resistance
        .insert(resonance_content::menu_data::Element::Wind, 0);
    assert!(
        panel(&fixture, &weapon, true)? == statistics,
        "omit zero resistance"
    );
    Arc::make_mut(&mut fixture.data)
        .items
        .get_mut(&weapon)
        .context("fixture weapon is missing")?
        .equipment_stats[4] += 1;
    assert!(
        panel(&fixture, &weapon, true)? != statistics,
        "draw the item's numeric value"
    );
    let consumable = fixture.apple_gel()?;
    assert!(panel(&fixture, &consumable, false)? == panel(&fixture, &consumable, true)?);
    Ok(())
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
    let pixels = resonance_asset_writer::ktx2::encode_rgba8(64, 256, &vec![255; 64 * 256 * 4])?;
    // Damage the first compressed KTX2 level without changing its header.
    let mut broken = pixels.clone();
    let offset = u64::from_le_bytes(broken[80..88].try_into()?);
    broken[offset as usize] ^= 0xff;
    Ok((pixels, broken))
}

#[test]
fn menu_redirects_share_pixels_but_validate_required_bindings() -> Result<()> {
    let doll = resonance_content::items::Key::new("items/test-doll")?;
    let item = serde_json::from_value(doll_definition(&[["ex-skills/test"; 4]; 4]))?;
    let (pixels, broken) = doll_pixels()?;
    let map = MenuArt::WORLD_MAP_TEXTURES.start;
    let portrait = MenuArt::PORTRAIT_TEXTURES.start;
    let sheet = MenuTexture {
        path: DOLL_FACE.into(),
        width: 64,
        height: 64,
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
                    width,
                    ..sheet.clone()
                },
            );
        }
        let images = MenuImages::prepare(
            &mut menu,
            std::iter::once((&doll, &item)),
            &default(),
            bevy::image::CompressedImageFormats::NONE,
            Some(retained),
            |path| Ok(if path == DOLL_FACE { bytes } else { &pixels }.to_vec()),
        )?;
        let (_, slot) = menu.sprites.doll_portraits[&doll];
        Ok((menu.texture(slot)?.path.clone(), images))
    };
    let mut assets = Assets::<Image>::default();
    let (selected, images) = prepare(Some(256), default(), &pixels)?;
    assert_eq!(selected, DOLL_FACE);
    let images = images.upload(|image| assets.add(image));
    assert_eq!(assets.len(), 2); // One shared sheet plus the separate inventory icon.
    let handle = &images[DOLL_FACE];
    let previous = |slot| [(slot, (sheet.clone(), handle.clone()))].into();
    let (_, moved) = prepare(Some(256), previous(portrait + 1), &pixels)?;
    assert_eq!(&moved.upload(|image| assets.add(image))[DOLL_FACE], handle);
    assert!(prepare(Some(5000), previous(map), &pixels).is_err());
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
    let levels = &stock.data.ex_skills.characters[&stock.party.members[0].character].levels;
    let layer = tempfile::tempdir()?;
    resonance_content::library::init_mod(layer.path())?;
    let doll = resonance_content::items::Key::new("items/test-doll")?;
    std::fs::create_dir_all(layer.path().join(doll.as_str()))?;
    std::fs::write(
        layer.path().join(doll.entry_path()),
        doll_definition(levels).to_string(),
    )?;
    let (pixels, broken) = doll_pixels()?;
    let (sheet, icon) = (DOLL_FACE, DOLL_ICON);
    std::fs::write(layer.path().join(sheet), &pixels)?;
    std::fs::write(layer.path().join(icon), &pixels)?;
    let mut fixture = Fixture::load_with_mods(&[layer.path().to_owned()])?;
    // The EX owner is in formation slot zero but at roster index one.
    fixture.party.formation.swap(0, 1);
    fixture.party.items.insert(doll.clone(), 1);
    assert!(
        fixture
            .party
            .equip_slot(&fixture.session, 1, NARIKIRI_SLOT, Some(&doll))?
    );
    let (rect, slot) = fixture.art.sprites.doll_portraits[&doll];
    assert_eq!(rect, [0, 0, 64, 64]);
    assert_eq!(fixture.art.texture(slot)?.path, sheet);
    let mut world = World::new();
    // The status page references the same file with different logical dimensions.
    let mut document: resonance_content::menu::document::Definition =
        fixture.files.json("ui/menu.jsonc")?;
    document.images.get_mut("lloyd_portrait").unwrap().image = sheet.into();
    let mut artwork = fixture.artwork_with(&mut world, Some(&document))?;
    let status = MaterialKey::Texture(MenuArt::PORTRAIT_TEXTURES.start);
    let face = MaterialKey::Texture(slot);
    assert_ne!(
        artwork.materials[&status].size,
        artwork.materials[&face].size
    );
    assert_eq!(
        artwork.materials[&status].image,
        artwork.materials[&face].image
    );
    let original = artwork.spec.clone();
    let mut menu = fixture.menu(Page::ExSkills);
    menu.prime_page()?;
    // Audio only, broken localized face, then a repaired face at the same path.
    for (changed, damaged, selected, uploads) in [
        (false, false, sheet, vec![]),
        (true, true, icon, vec![]),
        (true, false, sheet, vec![sheet]),
    ] {
        let media = changed.then(|| sheet.to_owned()).into_iter().collect();
        let mut art = original.clone();
        let images = prepare_menu_art(
            &mut art,
            fixture.library(),
            &resonance_content::diagnostics::Diagnostics::default(),
            bevy::image::CompressedImageFormats::NONE,
            Some(artwork.retained_images(&media)),
            |path| {
                if damaged && path == sheet {
                    Ok(Arc::from(broken.as_slice()))
                } else {
                    fixture.files.read(path)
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
        artwork.change_language(
            &mut world,
            fixture.library(),
            art,
            images,
            (
                &fixture.font,
                &fixture.dialogue.cursor,
                artwork.input_atlas.clone(),
            ),
            &BTreeMap::new(),
        );
        if damaged {
            assert!(!artwork.materials.contains_key(&status));
        } else {
            assert_eq!(
                artwork.materials[&status].image,
                artwork.materials[&face].image
            );
        }
        let active = artwork.spec.sprites.doll_portraits[&doll].1;
        assert_eq!(artwork.spec.texture(active)?.path, selected);
        let image = &artwork.materials[&MaterialKey::Texture(active)].image;
        assert!(world.resource::<Assets<Image>>().contains(image));
        fixture.art.clone_from(&artwork.spec);
        let key = (1, DrawRole::PortraitBadge, MaterialKey::Texture(active));
        let ex = fixture.paint(&menu)?;
        let full = &ex.batches[&key];
        assert_eq!(full.positions[2][0] - full.positions[0][0], 64.);
        assert_eq!(full.uv[0], [0., if damaged { 64. } else { 0. }]);
        let mut member = fixture.party.members[1].clone();
        member.ailments.poison = resonance_events::party::Poison::Mild;
        for paralysis in [false, true] {
            member.ailments.paralysis = paralysis;
            let mut drawing = fixture.drawing(0);
            drawing.portrait(&member, [0., 0.])?;
            let badge = &drawing.batches[&key].positions;
            assert_eq!(badge[2][0] - badge[0][0], 24.);
            assert_eq!(drawing.batches[&key].uv, full.uv);
            let content = &drawing.batches[&(1, DrawRole::Content, ATLAS)].positions;
            let ailment = content.as_chunks::<4>().0.last().unwrap();
            // The right corners are reserved for the badge and equipment marker.
            assert!(ailment[2][0] <= badge[0][0]);
            assert!(ailment[0][1] < badge[2][1]);
        }
    }
    Ok(())
}
