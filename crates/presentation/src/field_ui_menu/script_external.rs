//! Service controllers keep their own state while using the shared draw list.
use super::test_support::Fixture;
use super::*;
use resonance_events::menu::Target;
use resonance_game::{
    field::FieldEntry,
    menu::script::{Catalog, Draw, External, Frame},
};
use std::sync::Arc;

fn scripts(field: &mut FieldSession) -> &mut Option<External> {
    if let Some(shop) = &mut field.shop {
        &mut shop.scripts
    } else if let Some(crafting) = &mut field.crafting {
        &mut crafting.scripts
    } else {
        &mut field.casino.as_mut().expect("missing service").scripts
    }
}

pub(super) fn service(fixture: &Fixture, target: Target) -> Result<FieldSession> {
    service_with_scripts(fixture, target, fixture.scripts.clone())
}

fn service_with_scripts(
    fixture: &Fixture,
    target: Target,
    catalog: Arc<Catalog>,
) -> Result<FieldSession> {
    let library = fixture.library();
    let (_, manifest) = resonance_content::field::document::capture_scene(
        &mut library.snapshot(),
        &library.native_key(330)?,
        || false,
    )?;
    // Obtain a real pending menu operation from a merchant event. Substitute
    // just the requested target so all three services use the same scene.
    let event: Vec<_> = [4u16, 0, 0, 0, 0x0200, 1, 0, 0x3000, 0x4000, 0x2067, 0x20ff]
        .into_iter()
        .flat_map(u16::to_be_bytes)
        .collect();
    let mut persistent = resonance_events::PersistentState {
        party: Some(fixture.party.clone()),
        ..Default::default()
    };
    persistent.memory.write(
        symphonia_script::scenario::known_global_address(
            symphonia_constants::GlobalId::CasinoMachine,
        ),
        symphonia_script::Width::S32,
        1,
    )?;
    let mut field = FieldSession::enter(
        &event,
        &manifest,
        FieldEntry {
            data: Some(fixture.session.clone()),
            menu_data: Some(fixture.data.clone()),
            menu_files: Arc::new(fixture.files.clone()),
            menu_scripts: Some(catalog),
            persistent,
            ..Default::default()
        },
    )?;
    field
        .events
        .world
        .menu_request
        .as_mut()
        .context("missing request")?
        .target = target;
    field.step(Default::default())?;
    Ok(field)
}

#[test]
#[ignore = "requires cooked fields and menus; CPU only"]
fn stock_services_keep_their_draws_and_can_be_overlaid_or_replaced() -> Result<()> {
    let root = crate::test_support::asset_root();
    let layer = test_support::Mod::new()?;
    // Keep each service's order and paint pass, adding the same overlay to each tick.
    for name in ["shop", "crafting", "casino"] {
        let path = format!("scripts/menu/{name}.sym");
        let source = std::fs::read_to_string(root.join(&path))?;
        let tick = "await ui::next_tick();";
        assert_eq!(source.matches(tick).count(), 1);
        layer.write(path, source.replace(
                tick,
                "game::paint::quad(game::paint::Area::Rect(0.0, 0.0, 64.0, 64.0), game::paint::Brush::Solid(1.0, 0.0, 0.0, 128.0 / 255.0), 0.0);
                 await ui::next_tick();",
            ),
        )?;
    }
    layer.write("scripts/menu/title.sym", r#"script menu;
        use game::ui;
        use game::paint;
        use game::page;
        pub task run() {
            page::paint();
            paint::quad(paint::Area::Rect(0.0, 0.0, 64.0, 64.0), paint::Brush::Solid(1.0, 0.0, 0.0, 128.0 / 255.0), 0.0);
            await ui::next_tick();
            paint::quad(paint::Area::Rect(0.0, 0.0, 64.0, 64.0), paint::Brush::Solid(1.0, 0.0, 0.0, 128.0 / 255.0), 0.0);
            await ui::next_tick();
        }"#,
    )?;
    let fixture = layer.fixture()?;
    let art = fixture.stage()?.art;
    let mut overlay = External::open(fixture.scripts.clone(), "menus/title")?;
    assert!(overlay.frame().unwrap().themed());
    let mut stage = fixture.stage()?;
    for (frame, expected) in [(overlay.frame(), 1), (None, 0)] {
        stage
            .art
            .render_script(frame, 20, Default::default(), &mut stage.world.commands())?;
        stage.world.flush();
        assert_eq!(
            stage.art.layers.values().filter(|l| l.visible).count(),
            expected
        );
    }
    overlay.advance(Default::default())?;
    assert!(!overlay.frame().unwrap().themed());
    let library = fixture.library();
    let draw = |field: &FieldSession| art.field_draw(field, 20);
    for target in [
        Target::Shop(library.native_key(1)?),
        Target::Crafting(library.native_key(5)?),
        Target::Blackjack,
        Target::Slots,
    ] {
        let mut field = service(&fixture, target.clone())?;
        let mut combined = draw(&field)?;
        let frame = scripts(&mut field).as_ref().unwrap().frame().unwrap();
        assert!(frame.themed());
        let stock = draw(&service_with_scripts(&fixture, target, Catalog::stock()?)?)?;
        assert!(!stock.is_empty());
        *scripts(&mut field) = Some(overlay.clone());
        let replacement = draw(&field)?;
        assert_eq!(replacement.len(), 1);
        let (key, batch) = replacement.first_key_value().unwrap();
        assert!(matches!(key.1, DrawRole::Script(_)));
        assert!(combined.remove(key).as_ref() == Some(batch));
        assert!(combined == stock);
    }
    Ok(())
}

#[test]
#[ignore = "requires cooked menus; CPU only"]
fn battle_page_overlay_preserves_every_painted_layer_and_replacement_hides_them() -> Result<()> {
    let fixture = Fixture::load()?;
    let mut stage = fixture.battle_stage()?;
    let menu = fixture.menu(Page::Strategy);
    let mut render = |command: Option<&Frame>, editor: Option<&Frame>| -> Result<DrawBatches> {
        stage.battle(
            BattlePage::Editor(&menu, menu.tech_page()),
            10,
            (command, editor),
            None,
        )?;
        Ok(stage
            .visible()
            .map(|(key, batch)| (key, batch.clone()))
            .collect())
    };
    let strategy_frame = fixture.editor_frame(Page::Strategy, &[])?;
    let stock = render(None, Some(&strategy_frame))?;
    let command = External::open(fixture.scripts.clone(), "menus/battle")?;
    let mut frame = command.frame().unwrap().clone();
    assert!(frame.themed());
    assert!(!stock.is_empty() && render(Some(&frame), Some(&strategy_frame))? == stock);
    frame.commands.push(Draw::Quad {
        bounds: Some(super::shapes::bounds([32., 48., 100., 40.])),
        brush: paint_art::Brush::Solid([1.; 4]),
        skew: 0.,
    });
    let mut with_command = render(Some(&frame), Some(&strategy_frame))?;
    let mut editor = strategy_frame.clone();
    editor.commands.clone_from(&frame.commands);
    let mut with_editor = render(None, Some(&editor))?;
    let command_paint = frame.paint.take();
    let replacement = render(Some(&frame), Some(&editor))?;
    assert_eq!(replacement.len(), 1);
    let (key, batch) = replacement.first_key_value().unwrap();
    // Both overlays preserve the editor's paint. A command over an editor
    // occupies a higher plane than the same draw issued by the editor itself.
    let (command_key, command_batch) = with_command.pop_last().unwrap();
    assert!(command_key.0 > key.0);
    assert_eq!((command_key.1, command_key.2), (key.1, key.2));
    assert!(&command_batch == batch);
    assert!(with_editor.remove(key).as_ref() == Some(batch));
    assert!(with_command == stock && with_editor == stock);
    editor.paint = None;
    assert!(render(None, Some(&editor))? == replacement);
    frame.paint = command_paint;
    frame.commands[0] = Draw::Quad {
        bounds: Some(super::shapes::bounds([32., 48., 100., 40.])),
        brush: paint_art::Brush::Solid(rgba([255, 0, 0, 128])),
        skew: 0.,
    };
    let stacked = render(Some(&frame), Some(&editor))?;
    assert_eq!(stacked.len(), 2);
    assert!(stacked.get(key) == Some(batch));
    let (top, overlay) = stacked.last_key_value().unwrap();
    assert_eq!(*top, command_key);
    assert_eq!(overlay.colors[0], rgba([255, 0, 0, 128]));
    assert!(render(None, Some(&strategy_frame))? == stock);
    assert!(render(None, None)?.is_empty());
    Ok(())
}

#[test]
#[ignore = "requires cooked menus; CPU only"]
fn battle_editors_interpolate_current_and_predicted_paint_programs() -> Result<()> {
    let layer = test_support::Mod::new()?;
    // Two distinct linked programs let us move just the heading between samples,
    // keeping the underlying battle state and the presentation clock unchanged.
    for (name, x) in [("tech", 16), ("strategy", 96)] {
        layer.write(
            format!("scripts/menu/paint/{name}.sym"),
            format!(
                r#"script menu;
            use game::paint;
            use menu::paint::typography;
            pub task run() {{
                paint::plane(1);
                typography::heading(std::text::literal("Heading"), {x}, 16, 32);
            }}"#
            ),
        )?;
    }
    let fixture = layer.fixture()?;
    let mut stage = fixture.battle_stage()?;
    let current = fixture.editor_frame(Page::Tech, &[])?;
    let predicted = fixture.editor_frame(Page::Strategy, &[])?;
    for page in [Page::Tech, Page::Strategy, Page::Equip, Page::Unison] {
        let menu = fixture.menu(page);
        let mut heading_x = |alpha| -> Result<f32> {
            stage.battle(
                BattlePage::Editor(&menu, menu.tech_page()),
                10,
                (None, Some(&current)),
                Some((&predicted, alpha)),
            )?;
            let heading = &stage.art.layers[&(1, DrawRole::Text, FONT)];
            assert!(heading.visible);
            Ok(heading.uploaded.as_ref().unwrap().0.positions[0][0])
        };
        assert_eq!(heading_x(0.5)? - heading_x(0.)?, 40.);
    }
    Ok(())
}
