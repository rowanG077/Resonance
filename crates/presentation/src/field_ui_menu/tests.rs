use super::test_support::Fixture;
use super::*;

#[test]
#[ignore = "requires cooked menus; verifies catalogue model and control draw ordering"]
fn monster_preview_overlays_page_content_but_keeps_rank_cursor_and_loading_visible() -> Result<()> {
    let fixture = Fixture::load()?;
    let monster = fixture.native_key::<resonance_content::monster::Monster>(187)?;
    let mut menu = fixture.field_menu();
    menu.page = Page::Monsters;
    menu.checkpoint
        .as_mut()
        .unwrap()
        .progress_mut()
        .party
        .monsters = [(
        monster,
        resonance_events::party::MonsterKnowledge {
            seen: true,
            scanned: true,
            ..Default::default()
        },
    )]
    .into();
    menu.monsters.view.model_opacity = 255;
    let preview = model_preview_depth();
    for busy in [false, true] {
        menu.busy = busy;
        let mut drawing = fixture.drawing(0);
        let anchor = drawing.monsters(&menu)?;
        assert_eq!(drawing.plane, 1, "rank plane leaked into statistics");
        drawing.plane = 2;
        drawing.cursor(anchor, 255);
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
        assert!(page > 0 && controls > 0 && cursor > 0);
        assert_eq!(loading > 0, busy);
    }
    Ok(())
}

#[test]
#[ignore = "requires cooked menus; verifies equipped costume markers and story defaults"]
fn status_costume_selector_distinguishes_default_owned_and_unavailable_outfits() -> Result<()> {
    use resonance_game::menu::status::{Choice, Focus};
    let fixture = Fixture::load()?;
    for (original, angel_progress, recovered, default) in [
        (1, 0, false, 0),
        (2, 0, false, 0),
        (2, 1000, false, 3),
        (7, 0, false, 3),
        (7, 0, true, 0),
    ] {
        let owner = fixture.native_key::<resonance_content::characters::Entry>(original)?;
        let character = fixture
            .party
            .member_index(&owner)
            .map_err(anyhow::Error::msg)?;
        let costume = fixture.native_costume(&owner, 2)?;
        let default = fixture.native_costume(&owner, default)?;
        let costume_title = fixture
            .data
            .titles
            .iter()
            .find(|(_, title)| title.character == owner && title.costume.as_ref() == Some(&costume))
            .map(|(key, _)| key.clone())
            .context("fixture has no variant 2 title")?;
        let mut menu = fixture.field_menu();
        menu.page = Page::Status;
        menu.status.focus = Focus::Costume;
        let progress = menu.checkpoint.as_mut().unwrap().progress_mut();
        progress.party.formation = vec![owner.clone()];
        progress.party.field_leader = Some(owner.clone());
        progress.script_globals[usize::from(resonance_content::appearance::ANGEL_PROGRESS / 4)] =
            angel_progress;
        if recovered {
            progress.event_flags.insert(28);
        }
        let member = &mut progress.party.members[character];
        member.title = fixture.session.characters[&owner].title.clone();
        member.titles = [member.title.clone()].into();
        member.costume = costume.clone();
        progress.party.validate(&fixture.session)?;
        assert_eq!(
            menu.status_choices(),
            (vec![Choice::Default], None),
            "unowned outfit must not mark Default equipped"
        );

        let progress = menu.checkpoint.as_mut().unwrap().progress_mut();
        progress.party.members[character].costume = default;
        assert_eq!(
            menu.status_choices(),
            (vec![Choice::Default], Some(Choice::Default)),
            "story default must be marked equipped"
        );

        let progress = menu.checkpoint.as_mut().unwrap().progress_mut();
        let member = &mut progress.party.members[character];
        member.titles.insert(costume_title.clone());
        member.costume = costume;
        assert_eq!(
            menu.status_choices(),
            (
                vec![Choice::Default, Choice::Title(costume_title.clone())],
                Some(Choice::Title(costume_title))
            )
        );
        menu.status.focus = Focus::Title;
        assert_eq!(
            menu.status_choices().1,
            Some(Choice::Title(menu.member().title.clone()))
        );
    }
    Ok(())
}

#[test]
#[ignore = "requires cooked menus; checks dense effects with all resistance row counts"]
fn status_effects_keep_previous_capacity_and_complete_rows_inside_the_panel() -> Result<()> {
    use resonance_content::menu_data::Element;
    use resonance_events::party::{Poison, StatBuff::*};
    let mut fixture = Fixture::load()?;
    let member = &mut fixture.party.members[0];
    let weapon = member.equipment[0]
        .clone()
        .context("fixture weapon is missing")?;
    assert!(fixture.session.items.contains_key(&weapon));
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
    for resistance_count in 0usize..=8 {
        let properties = &mut std::sync::Arc::make_mut(&mut fixture.data)
            .items
            .get_mut(&weapon)
            .context("fixture weapon is missing")?
            .properties;
        properties.descriptions.clear();
        properties.resistance = Element::ALL
            .into_iter()
            .take(resistance_count)
            .map(|element| (element, 2))
            .collect();
        let mut menu = fixture.field_menu();
        menu.page = Page::Status;
        menu.status.details = true;
        let mut drawing = fixture.drawing(0);
        drawing.status(&menu)?;
        let mut rows = std::collections::BTreeSet::new();
        let start = 162 + resistance_count.max(1).div_ceil(2) * 26;
        for ((plane, role, _), batch) in &drawing.batches {
            if *plane == 2 && *role == DrawRole::Text {
                for quad in batch.positions.as_chunks::<4>().0 {
                    let top = ((240. - quad[0][1]) * 448. / 480.).round() as usize;
                    if top >= start {
                        rows.insert(top);
                        let bottom = ((240. - quad[2][1]) * 448. / 480.).round();
                        assert!(bottom <= 424., "effect text clips the frame at {bottom}");
                    }
                }
            }
        }
        let previous_start = 142 + resistance_count.max(1).div_ceil(2) * 26;
        let previous_capacity = (398usize - previous_start).div_ceil(22);
        assert!(
            rows.len() >= previous_capacity,
            "{resistance_count} resistances: {} effect rows, previously {previous_capacity}",
            rows.len()
        );
        if resistance_count == 4 {
            fixture.export_drawing(&drawing, "RESONANCE_STATUS_EFFECTS_PREVIEW")?;
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires cooked menus; checks every title and independent costume selector"]
fn status_titles_and_costumes_draw_with_numeric_growth_and_fit_the_panels() -> Result<()> {
    use resonance_game::menu::status::{Focus, VISIBLE_TITLES};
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
    let status_drawing = |fixture: &Fixture| -> Result<_> {
        let mut menu = fixture.field_menu();
        menu.page = Page::Status;
        let mut drawing = fixture.drawing(0);
        drawing.status(&menu)?;
        Ok(drawing.batches)
    };
    let before = status_drawing(&fixture)?;
    fixture.party.members[0].titles.insert(costume_title);
    assert!(
        before == status_drawing(&fixture)?,
        "learning an outfit's title must not change the current outfit caption"
    );
    fixture.party.members[0].costume = default;
    for member in &mut fixture.party.members {
        member.titles = fixture
            .data
            .titles
            .iter()
            .filter(|(_, title)| title.character == member.character)
            .map(|(key, _)| key.clone())
            .collect();
    }
    let mut count = 0;
    for index in 0..9 {
        let mut menu = fixture.field_menu();
        let party = &mut menu.checkpoint.as_mut().unwrap().progress_mut().party;
        let character = party.members[index].character.clone();
        party.formation = vec![character.clone()];
        party.field_leader = Some(character);
        menu.page = Page::Status;
        for details in [false, true] {
            menu.status.details = details;
            for focus in [Focus::Name, Focus::Title, Focus::Costume] {
                menu.status.focus = focus;
                fixture.drawing(0).status(&menu)?;
            }
        }
        if index == 0 {
            menu.status.details = false;
            let mut drawing = fixture.drawing(0);
            let anchor = drawing.status(&menu)?;
            drawing.cursor(anchor, 255);
            fixture.export_drawing(&drawing, "RESONANCE_STATUS_PREVIEW")?;
        }
        menu.page = Page::Titles;
        menu.status.title_opacity = 255;
        for focus in [Focus::Title, Focus::Costume] {
            menu.status.focus = focus;
            let (choices, _) = menu.status_choices();
            for row in 0..choices.len() {
                menu.status.row = row;
                menu.status.title_first = row.saturating_sub(VISIBLE_TITLES - 1);
                let mut drawing = fixture.drawing(0);
                let anchor = drawing.status(&menu)?;
                drawing.cursor(anchor, 255);
                for ((plane, role, _), batch) in &drawing.batches {
                    if *plane <= 2 {
                        for (position, color) in batch.positions.iter().zip(&batch.colors) {
                            if (240. - position[1]) * 448. / 480. >= 60. {
                                assert_eq!(
                                    color[3], 0.,
                                    "status content shows through the selector"
                                );
                            }
                        }
                    }
                    if *plane == 4 && *role == DrawRole::Text {
                        for p in &batch.positions {
                            let [x, y] = [p[0] + 320., (240. - p[1]) * 448. / 480.];
                            assert!(
                                (16. ..=624.).contains(&x) && (60. ..=428.).contains(&y),
                                "text outside selector: character {}, row {row}, {focus:?}, ({x}, {y})",
                                index + 1
                            );
                        }
                    }
                }
                if index == 0 && row == 1 {
                    fixture.export_drawing(
                        &drawing,
                        if focus == Focus::Costume {
                            "RESONANCE_COSTUMES_PREVIEW"
                        } else {
                            "RESONANCE_TITLES_PREVIEW"
                        },
                    )?;
                }
                if focus == Focus::Title {
                    count += 1;
                }
            }
        }
    }
    assert_eq!(count, fixture.data.titles.len());
    Ok(())
}

#[test]
#[ignore = "requires current menu assets; CPU world-map drawing only"]
fn world_map_draws_shared_location_names_positions_and_visibility() -> Result<()> {
    let mut fixture = Fixture::load()?;
    fixture.party.travel.visited_locations =
        fixture.data.world_map.locations.keys().cloned().collect();
    let iselia = fixture.native_key::<resonance_content::overworld::landmarks::Landmark>(2)?;
    let meltokio = fixture.native_key::<resonance_content::overworld::landmarks::Landmark>(257)?;
    let mut count = 0;
    for world in 0..2 {
        fixture.party.travel.current_location = Some(if world == 0 {
            iselia.clone()
        } else {
            meltokio.clone()
        });
        let mut menu = fixture.field_menu();
        menu.page = Page::WorldMap;
        menu.world_map.world = world;
        count += menu.map_locations().len();
        fixture.drawing(15).world_map(&menu)?;
    }
    assert_eq!(count, 55);
    fixture.party.travel.current_location = Some(iselia.clone());
    let entry = std::sync::Arc::make_mut(&mut fixture.data)
        .world_map
        .locations
        .get_mut(&iselia)
        .unwrap();
    entry.name = "Renamed Iselia".into();
    entry.position = [5000., 6000.];
    let menu = fixture.field_menu();
    assert_eq!(
        menu.map_locations()
            .iter()
            .find(|(id, _)| id == &iselia)
            .unwrap()
            .1
            .map_point(),
        [25, 30]
    );
    fixture.drawing(15).world_map(&menu)?;
    std::sync::Arc::make_mut(&mut fixture.data)
        .world_map
        .locations
        .get_mut(&iselia)
        .unwrap()
        .map_listed = false;
    let menu = fixture.field_menu();
    assert!(menu.map_locations().iter().all(|(id, _)| id != &iselia));
    fixture.drawing(15).world_map(&menu)?; // The current-location cursor still uses its shared position.
    std::sync::Arc::make_mut(&mut fixture.data)
        .world_map
        .locations
        .get_mut(&iselia)
        .unwrap()
        .position = [-400., 6000.];
    assert!(
        fixture
            .drawing(15)
            .world_map(&fixture.field_menu())
            .unwrap_err()
            .to_string()
            .contains("map position")
    );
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
    let mut menu = fixture.field_menu();
    menu.page = Page::System;
    menu.system_opacity = 255;
    menu.selected = 1; // Load starts sliding the main header on the last System tick.
    menu.step(resonance_game::field::FieldInput {
        pressed_buttons: [resonance_events::input::Button::Accept].into(),
        ..default()
    });
    assert!(menu.system_closing);
    let mut next = menu.clone();
    for _ in 0..255 {
        next.step(Default::default());
        if next.page != Page::System {
            break;
        }
        menu.clone_from(&next);
    }
    assert_eq!(next.page, Page::Main);
    assert!(next.main_fade > 0);
    let expected_alpha = 1. - f32::from(next.main_fade) * 0.5 / 255.;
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
    let mut queue = bevy::ecs::world::CommandQueue::default();
    let mut render = |artwork: &mut MenuArtwork, prediction: &mut Prediction| -> Result<()> {
        artwork.render(
            Source::Title(Some(&menu)),
            &fixture.font,
            &fixture.dialogue,
            1,
            crate::Resolution::default(),
            Some(prediction),
            &mut Commands::new(&mut queue, &world),
        )?;
        queue.apply(&mut world);
        Ok(())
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
    broken.page = Page::Customize;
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
    let mut menu = fixture.field_menu();
    menu.page = Page::Status;
    for (direction, pressed, details) in [(-1, [false, true], true), (1, [true, false], false)] {
        let tapped = resonance_game::field::FieldInput {
            scroll_pressed: pressed,
            ..Default::default()
        };
        let mut predicted = menu.clone();
        predicted.step(resonance_game::field::FieldInput {
            scroll_direction: direction,
            ..tapped
        });
        menu.step(tapped);
        assert_eq!(menu.status.details, details);
        assert_eq!(menu.status.details, predicted.status.details);
        for _ in 0..30 {
            menu.step(Default::default());
            assert_eq!(menu.status.details, details);
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires locally cooked menus; CPU page admission and drawing only"]
fn optional_battle_menu_text_is_admitted_when_drawn() -> Result<()> {
    use resonance_content::diagnostics::Diagnostics;
    use resonance_game::menu::{strategy::Strategy, unison::Unison};
    let mut fixture = Fixture::load()?;
    let strategy = Strategy::default();
    let unison = Unison::opening(0, &fixture.party)?;
    let selected = unison
        .page(&fixture.party, &fixture.session, &fixture.data)
        .selection()
        .unwrap()
        .technique;
    let valid = fixture.data.clone();
    let data = std::sync::Arc::make_mut(&mut fixture.data);
    // These descriptions are absent from the opening pages. They must not be
    // scanned while admitting the encounter or rendering a different selection.
    let choice = usize::from(fixture.party.members[0].strategy[0]);
    data.presentation.strategy.as_mut().unwrap().groups[0][choice]
        .as_mut()
        .unwrap()
        .description[0]
        .push('🙂');
    for (id, tech) in data.presentation.techniques.as_mut().unwrap().iter_mut() {
        if id != &selected
            && let Some(tech) = tech
        {
            tech.description.push('🙂');
        }
    }
    for key in ["strategy_title", "unison_title"] {
        data.presentation.labels.remove(key);
    }
    data.validate_gameplay()?;
    for malformed in [None, Some("🙂")] {
        for key in ["strategy_title", "unison_title"] {
            if let Some(text) = malformed {
                std::sync::Arc::make_mut(&mut fixture.data)
                    .presentation
                    .labels
                    .insert(key.into(), text.into());
            }
        }
        for paranoid in [false, true] {
            let diagnostics = Diagnostics::new(paranoid);
            for (scope, result) in [
                (
                    "battle Strategy page",
                    fixture
                        .drawing(0)
                        .strategy(strategy.page(&fixture.party, &fixture.data)),
                ),
                (
                    "battle U. Attack page",
                    fixture.drawing(0).unison(
                        unison.page(&fixture.party, &fixture.session, &fixture.data),
                        false,
                    ),
                ),
            ] {
                assert_eq!(diagnostics.attempt(scope, result).is_err(), paranoid);
            }
            assert_eq!(diagnostics.entries().len(), 2);
            assert!(
                diagnostics
                    .entries()
                    .iter()
                    .all(|entry| entry.message.contains(if malformed.is_some() {
                        "uncooked menu glyph"
                    } else {
                        "title was not prepared"
                    }))
            );
        }
    }
    for key in ["strategy_title", "unison_title"] {
        std::sync::Arc::make_mut(&mut fixture.data)
            .presentation
            .labels
            .insert(key.into(), valid.presentation.labels[key].clone());
    }
    fixture
        .drawing(1)
        .strategy(strategy.page(&fixture.party, &fixture.data))?;
    fixture.drawing(1).unison(
        unison.page(&fixture.party, &fixture.session, &fixture.data),
        false,
    )?;
    let setting = Strategy {
        focus: StrategyFocus::Setting,
        ..strategy
    };
    let other = Unison {
        focus: resonance_game::menu::unison::Focus::List,
        row: unison
            .page(&fixture.party, &fixture.session, &fixture.data)
            .techniques()
            .iter()
            .position(|&id| fixture.data.arte_ui_key(id) != Some(&selected))
            .unwrap(),
        ..unison
    };
    for paranoid in [false, true] {
        let diagnostics = Diagnostics::new(paranoid);
        for (scope, result) in [
            (
                "battle Strategy page",
                fixture
                    .drawing(2)
                    .strategy(setting.page(&fixture.party, &fixture.data)),
            ),
            (
                "battle U. Attack page",
                fixture.drawing(2).unison(
                    other.page(&fixture.party, &fixture.session, &fixture.data),
                    false,
                ),
            ),
        ] {
            assert_eq!(diagnostics.attempt(scope, result).is_err(), paranoid);
        }
        assert_eq!(diagnostics.entries().len(), 2);
        assert!(
            diagnostics
                .entries()
                .iter()
                .all(|entry| entry.message.contains("uncooked menu glyph"))
        );
    }
    Ok(())
}

#[test]
#[ignore = "requires locally cooked menus; CPU geometry/visibility preparation only"]
fn menu_submission_retires_layers_and_requires_a_new_draw() -> Result<()> {
    let fixture = Fixture::load()?;
    let mut world = World::new();
    let mut artwork = fixture.artwork(&mut world)?;
    let canvases = artwork.canvas_bindings();
    let mut queue = bevy::ecs::world::CommandQueue::default();
    artwork.prepare_windows(crate::Resolution::default());
    queue.apply(&mut world);
    assert!(artwork.layers.is_empty());
    let state = resonance_game::menu::strategy::Strategy {
        focus: StrategyFocus::Rename,
        preset_opacity: 255,
        rename_opacity: 255,
        ..Default::default()
    };
    artwork.render_battle_page(
        BattlePage::Strategy(state.page(&fixture.party, &fixture.data)),
        None,
        &fixture.font,
        &fixture.dialogue,
        &fixture.party.settings.preferences,
        100,
        &mut Commands::new(&mut queue, &world),
    )?;
    queue.apply(&mut world);
    assert!(
        artwork
            .layers
            .values()
            .all(|layer| world.get::<RenderLayers>(layer.entity)
                == Some(&RenderLayers::layer(crate::battle_view::LAYER)))
    );
    let mut menu = fixture.field_menu();
    menu.page = Page::Tech;
    menu.tech.character = 3;
    menu.at_save_point = true;
    menu.tech.return_to = TechFocus::List;
    for focus in [
        TechFocus::Target,
        TechFocus::CannotForget,
        TechFocus::Forget { yes: true },
        TechFocus::List,
    ] {
        menu.tech.focus = focus;
        artwork.render(
            Source::Title(Some(&menu)),
            &fixture.font,
            &fixture.dialogue,
            101,
            crate::Resolution::default(),
            None,
            &mut Commands::new(&mut queue, &world),
        )?;
        queue.apply(&mut world);
        let submitted: Vec<_> = artwork
            .layers
            .values()
            .filter(|layer| layer.visible)
            .collect();
        assert!(!submitted.is_empty());
        let text = &artwork.layers[&(1, DrawRole::Text, FONT)];
        assert_eq!(
            world
                .get::<GlobalTransform>(text.entity)
                .unwrap()
                .translation()
                .z,
            DepthBand::Battle.at(1, DrawRole::Text.depth()),
            "first text publication must have its menu depth before propagation",
        );
        for layer in submitted {
            let mut stream = crate::materials::GeometryFrame::default();
            assert!(!layer.geometry.append_to(&mut stream).is_empty());
            assert!(matches!(
                world.get::<Visibility>(layer.entity),
                Some(Visibility::Visible | Visibility::Inherited)
            ));
        }
    }
    // The warm inventory must cover actual page draws, including every window
    // recipe and the portrait/map planes, without allocating unused text atlases.
    for &window in fixture.art.windows.keys() {
        menu.checkpoint
            .as_mut()
            .unwrap()
            .progress_mut()
            .party
            .settings
            .preferences
            .window = window as u8;
        for page in [Page::Main, Page::Status, Page::WorldMap] {
            menu.page = page;
            artwork.render(
                Source::Title(Some(&menu)),
                &fixture.font,
                &fixture.dialogue,
                101,
                crate::Resolution::default(),
                None,
                &mut Commands::new(&mut queue, &world),
            )?;
            queue.apply(&mut world);
            assert!(
                artwork.layers.keys().all(|key| canvases.contains(key)),
                "unwarmed menu binding for {page:?}, window {window}"
            );
        }
    }
    eprintln!(
        "Menu residency: {} canvases across both depth bands",
        canvases.len() * 2
    );
    let list = resonance_game::battle::command::ListFrame {
        rows: vec![],
        selected: 0,
        first: 0,
        scroll: 0,
        fade: 0,
        description_previous: 0,
        description_blend: 255,
    };
    let next = resonance_game::battle::command::ListFrame {
        fade: 32,
        ..list.clone()
    };
    artwork.render_battle_page(
        BattlePage::Items(&list, &fixture.data),
        Some((BattlePage::Items(&next, &fixture.data), 0.5)),
        &fixture.font,
        &fixture.dialogue,
        &fixture.party.settings.preferences,
        101,
        &mut Commands::new(&mut queue, &world),
    )?;
    queue.apply(&mut world);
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
    let previous_completion = artwork.draws.0.lock().unwrap().completed.clone();
    previous_completion.store(true, std::sync::atomic::Ordering::Release);
    assert!(artwork.ready(&images));
    artwork.render(
        Source::Title(None),
        &fixture.font,
        &fixture.dialogue,
        102,
        crate::Resolution::default(),
        None,
        &mut Commands::new(&mut queue, &world),
    )?;
    queue.apply(&mut world);
    assert!(artwork.layers.values().all(|layer| !layer.visible
        && world.get::<Visibility>(layer.entity) == Some(&Visibility::Hidden)));
    artwork.render_battle_page(
        BattlePage::Items(&list, &fixture.data),
        None,
        &fixture.font,
        &fixture.dialogue,
        &fixture.party.settings.preferences,
        103,
        &mut Commands::new(&mut queue, &world),
    )?;
    queue.apply(&mut world);
    assert!(
        !artwork.ready(&images),
        "reopening must wait for its own drawing"
    );
    previous_completion.store(true, std::sync::atomic::Ordering::Release);
    assert!(
        !artwork.ready(&images),
        "a late old callback must not admit the new visit"
    );
    artwork
        .draws
        .0
        .lock()
        .unwrap()
        .completed
        .store(true, std::sync::atomic::Ordering::Release);
    assert!(artwork.ready(&images));
    Ok(())
}

#[test]
#[ignore = "requires locally cooked menus; CPU drawing only"]
fn battle_menu_cursors_stay_visible_and_repeatable() -> Result<()> {
    let fixture = Fixture::load()?;
    let mut world = World::new();
    let mut artwork = fixture.artwork(&mut world)?;
    let mut queue = bevy::ecs::world::CommandQueue::default();
    artwork.prepare_windows(crate::Resolution::default());
    queue.apply(&mut world);
    artwork.animation.trail.slots(0, [0, 0], 128);
    let mut cursor = |page: BattlePage<'_>, fraction: Option<f32>, tick| -> Result<Batch> {
        artwork.render_battle_page(
            page.clone(),
            fraction.map(|a| (page, a)),
            &fixture.font,
            &fixture.dialogue,
            &fixture.party.settings.preferences,
            tick,
            &mut Commands::new(&mut queue, &world),
        )?;
        queue.apply(&mut world);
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
    for focus in [
        EquipmentFocus::Character,
        EquipmentFocus::Slots,
        EquipmentFocus::List,
        EquipmentFocus::Optimal { thrust: true },
    ] {
        let state = resonance_game::menu::equipment::Equipment {
            focus,
            ..Default::default()
        };
        let page = resonance_game::menu::equipment::Page {
            state: &state,
            party: &fixture.party,
            session: &fixture.session,
            data: &fixture.data,
            character: 0,
            stats: Default::default(),
            battle: None,
        };
        cursor(BattlePage::Equipment(page), None, 100)
            .with_context(|| format!("equipment {focus:?}"))?;
    }
    let menu = fixture.field_menu();
    let tech = BattlePage::Tech(menu.tech_page());
    for tick in 1..10 {
        assert!(
            cursor(tech.clone(), Some(0.5), tick)? == cursor(tech.clone(), Some(0.5), tick)?,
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
    use resonance_game::{field::FieldInput, menu::items::Focus};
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
        fixture.data = std::sync::Arc::new(data);
        fixture.files = files;
        let mut menu = fixture.field_menu();
        menu.page = Page::Items;
        menu.inventory.category = healthy.items[&id].inventory_category().unwrap();
        let party = &mut menu.checkpoint.as_mut().unwrap().progress_mut().party;
        party.items = [(id.clone(), 1)].into();
        party.members[0].hp = 1;
        let before = serde_json::to_vec(party)?;
        fixture
            .drawing(0)
            .items(&menu, items::Visual::from_menu(&menu))?;
        assert_eq!(
            menu.step(FieldInput {
                pressed_buttons: [resonance_events::input::Button::Accept].into(),
                ..Default::default()
            }),
            Some(4)
        );
        assert_eq!(menu.inventory.focus, Focus::List);
        assert!(menu.notice.is_some());
        assert_eq!(
            serde_json::to_vec(&menu.checkpoint.as_ref().unwrap().progress().party)?,
            before
        );
        // Direct rendering is checked too, including callers that already held a target page.
        menu.inventory.focus = Focus::Target;
        menu.inventory.target_all = true;
        for paranoid in [false, true] {
            let diagnostics = Diagnostics::new(paranoid);
            let result = fixture
                .drawing(0)
                .items(&menu, items::Visual::from_menu(&menu));
            assert!(result.is_err());
            assert_eq!(
                diagnostics.attempt("item target prompt", result).is_err(),
                paranoid
            );
            assert_eq!(diagnostics.entries().len(), 1);
        }
        fixture.data = healthy.clone();
        std::sync::Arc::get_mut(menu.resources.as_mut().unwrap())
            .unwrap()
            .data = healthy.clone();
        menu.inventory.focus = Focus::List;
        menu.notice = None;
        menu.take_failure();
        assert_eq!(
            menu.step(FieldInput {
                pressed_buttons: [resonance_events::input::Button::Accept].into(),
                ..Default::default()
            }),
            Some(2)
        );
        assert_eq!(menu.inventory.focus, Focus::Target);
        fixture
            .drawing(1)
            .items(&menu, items::Visual::from_menu(&menu))?;
        assert_eq!(
            serde_json::to_vec(&menu.checkpoint.as_ref().unwrap().progress().party)?,
            before
        );
    }
    Ok(())
}

#[test]
#[ignore = "requires locally cooked menus; cooking and popup drawing only"]
fn cooking_commits_before_optional_popup_drawing() -> Result<()> {
    use resonance_content::menu_data::Ingredient;
    use resonance_game::field::FieldInput;
    use std::sync::Arc;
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
        let mut menu = fixture.field_menu();
        menu.page = Page::Cooking;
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
        assert_eq!(
            menu.step(FieldInput {
                pressed_buttons: [resonance_events::input::Button::Ring].into(),
                ..Default::default()
            }),
            Some(2)
        );
        assert_eq!(
            serde_json::to_vec(&menu.checkpoint.as_ref().unwrap().progress())?,
            serde_json::to_vec(&expected)?
        );
        for tick in 0..3 {
            let result = fixture.drawing(tick).cooking_popup(&menu);
            if let Some(failure) = failure {
                assert!(result.unwrap_err().to_string().contains(failure));
            } else {
                result?;
            }
            // Holding the cook command while the result is open cannot pay again.
            menu.step(FieldInput {
                pressed_buttons: [resonance_events::input::Button::Ring].into(),
                ..Default::default()
            });
            assert_eq!(
                serde_json::to_vec(&menu.checkpoint.as_ref().unwrap().progress())?,
                serde_json::to_vec(&expected)?
            );
        }
    }
    Ok(())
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
    slots.take_command();
    slots.finish(None);
    let mut queue = bevy::ecs::world::CommandQueue::default();
    artwork.render(
        Source::Title(Some(&slots)),
        &fixture.font,
        &fixture.dialogue,
        0,
        crate::Resolution::default(),
        None,
        &mut Commands::new(&mut queue, &world),
    )?;
    assert!(!artwork.layers.is_empty());
    let mut draw = artwork.begin_drawing(&fixture.font, &fixture.dialogue, None, 0)?;
    let mut status = fixture.field_menu();
    status.page = Page::Status;
    assert!(draw.status(&status).is_err());
    assert!(
        draw.item_description_data(&fixture.data, 1)
            .unwrap_err()
            .to_string()
            .contains("ItemImages")
    );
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
    assert!(
        fixture
            .drawing(0)
            .portrait(&member, [0., 0.])
            .unwrap_err()
            .to_string()
            .contains("PetrifiedPortraits")
    );
    member.ailments.petrified = false;
    assert!(
        fixture
            .drawing(0)
            .portrait(&member, [0., 0.])
            .unwrap_err()
            .to_string()
            .contains("ConditionIcons")
    );
    let window = artwork.spec.windows.get_mut(&1).unwrap();
    window.heading = Some(usize::MAX - 1);
    window.slices.as_mut().unwrap()[9] = usize::MAX - 1;
    let mut frame = artwork.begin_drawing(&fixture.font, &fixture.dialogue, None, 0)?;
    frame.frame([16., 60., 200., 100.])?;
    assert!(frame.heading("Heading").is_err());
    assert!(frame.framed([16., 60., 200., 100.], true).is_err());
    artwork.spec.windows.clear();
    artwork.render(
        Source::Title(None),
        &fixture.font,
        &fixture.dialogue,
        1,
        crate::Resolution::default(),
        None,
        &mut Commands::new(&mut queue, &world),
    )?;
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
        let mut drawing = fixture.drawing(20);
        drawing.item_information_data(
            &fixture.data,
            &fixture.session,
            fixture.data.item_ui_handle(id)?,
            statistics,
        )?;
        Ok(drawing.batches)
    };
    let statistics = panel(&fixture, &weapon, true)?;
    assert!(panel(&fixture, &weapon, false)? != statistics);
    std::sync::Arc::make_mut(&mut fixture.data)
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
    std::sync::Arc::make_mut(&mut fixture.data)
        .items
        .get_mut(&weapon)
        .context("fixture weapon is missing")?
        .equipment_stats[4] += 1;
    assert!(
        panel(&fixture, &weapon, true)? != statistics,
        "draw the item's numeric value"
    );
    let consumable = fixture.native_key::<resonance_content::items::Entry>(u32::from(
        symphonia_constants::ItemId::AppleGel.raw(),
    ))?;
    assert!(panel(&fixture, &consumable, false)? == panel(&fixture, &consumable, true)?);
    Ok(())
}
