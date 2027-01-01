//! Service controllers keep their own state while using the shared draw list.
use super::test_support::Fixture;
use super::*;
use resonance_events::menu::Target;
use resonance_game::{
    field::FieldEntry,
    menu::script::{Draw, Frame},
};

fn scripts(field: &mut FieldSession) -> &mut Box<Menu> {
    &mut field.service.as_mut().expect("missing service").scripts
}
pub(super) fn service(fixture: &Fixture, target: Target) -> Result<FieldSession> {
    service_with_scripts(fixture, target, fixture.resources.clone())
}

fn service_with_scripts(
    fixture: &Fixture,
    target: Target,
    resources: resonance_game::menu::Resources,
) -> Result<FieldSession> {
    // The event needs its field's models as well as the menu's resident inputs.
    let mut snapshot = fixture
        .library()
        .prepare(resources.files.diagnostics().clone(), &|| false)
        .with_common(&resources.files)?;
    let (_, manifest) =
        resonance_content::field::document::capture_scene(&mut snapshot, &fixture.field)?;
    resonance_content::preparation::scripts(&mut snapshot)?;
    let resources =
        resources.recapture(resonance_content::prepared::Files::from_snapshot(snapshot)?.into())?;
    // Obtain a real pending menu operation from a merchant event. Substitute
    // just the requested target so all three services use the same scene.
    let event = fixture::call(symphonia_script::NativeCall::OpenMenu, &[1]);
    let mut persistent = resonance_events::PersistentState::new(fixture.party.clone());
    persistent.memory.write(
        symphonia_script::scenario::known_global_address(
            symphonia_constants::GlobalId::CasinoMachine,
        ),
        symphonia_script::Width::S32,
        1,
    )?;
    let scene = resonance_game::field::Prepared::new(
        manifest,
        resources,
        resonance_game::field::PreparedProgram::decode(&event)?,
    )?;
    let mut field = scene.enter(FieldEntry {
        persistent,
        ..Default::default()
    })?;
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
    let mut overlay = Menu::open(fixture.scripts(), "menus/title")?;
    assert!(overlay.script_frame().unwrap().themed());
    let mut stage = fixture.stage()?;
    for (frame, expected) in [(overlay.script_frame(), 1), (None, 0)] {
        stage
            .art
            .render_script(frame, 20, Default::default(), &mut stage.world.commands())?;
        stage.world.flush();
        assert_eq!(stage.visible().count(), expected);
    }
    overlay.advance(Default::default())?;
    assert!(!overlay.script_frame().unwrap().themed());
    let library = fixture.library();
    let draw = |field: &FieldSession| stage.art.field_draw(field, 20);
    let stock = fixture.resources.clone().with_stock_scripts()?;
    for target in [
        Target::Shop(library.native_key(1)?),
        Target::Crafting(library.native_key(5)?),
        Target::Blackjack,
        Target::Slots,
    ] {
        let mut field = service(&fixture, target.clone())?;
        let mut combined = draw(&field)?;
        let frame = scripts(&mut field).script_frame().unwrap();
        assert!(frame.themed());
        let stock = draw(&service_with_scripts(&fixture, target, stock.clone())?)?;
        assert!(!stock.is_empty());
        *scripts(&mut field) = overlay.clone();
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
        stage.battle(battle_editor(&menu), 10, (command, editor), None)?;
        Ok(stage.visible().collect())
    };
    let strategy_frame = fixture.editor_frame(Page::Strategy, &[])?;
    let stock = render(None, Some(&strategy_frame))?;
    let command = Menu::open(fixture.scripts(), "menus/battle")?;
    let mut frame = command.script_frame().unwrap().clone();
    assert!(frame.themed());
    assert!(!stock.is_empty() && render(Some(&frame), Some(&strategy_frame))? == stock);
    let panel = |color| Draw::Quad {
        bounds: Some(super::shapes::bounds([32., 48., 100., 40.])),
        brush: paint_art::Brush::Solid(color),
        skew: 0.,
    };
    frame.commands.push(panel([1.; 4]));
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
    frame.commands[0] = panel(rgba([255, 0, 0, 128]));
    let stacked = render(Some(&frame), Some(&editor))?;
    assert_eq!(stacked.len(), 2);
    assert!(stacked.get(key) == Some(batch));
    let (top, overlay) = stacked.last_key_value().unwrap();
    assert_eq!(*top, command_key);
    assert_eq!(overlay[0].colors[0], rgba([255, 0, 0, 128]));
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
            stage.editor(
                battle_editor(&menu),
                &current,
                10,
                Some((&predicted, alpha)),
            )?;
            let heading = stage.art.layer((1, DrawRole::Text, FONT)).unwrap();
            Ok(heading[0].positions[0][0])
        };
        assert_eq!(heading_x(0.5)? - heading_x(0.)?, 40.);
    }
    Ok(())
}
