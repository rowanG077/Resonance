use super::*;
use crate::{
    menu::script::Catalog,
    overworld::{Prepared, package, scripts::Programs},
};
use resonance_content::{overworld::landmarks::LocationEvent, preparation, prepared::Files};
use resonance_events::Outcome;
use std::fs;

const CONTRACT: &str = r#"
    script library;
    pub struct Request { row: i32 }
    pub struct Answer { flag: i32, accepted: bool }
"#;

const CAMP: &str = r#"
    script field;
    use game::world;
    use game::story;
    use game::ui;
    use contract::Request;
    use contract::Answer;
    asset Details: ui::Screen<Request, Answer> = "menus/details";
    pub task enter(location: world::Location, direction: i32) {
        let answer = await ui::open(Details, Request { row: direction });
        story::set_flag(answer.flag, answer.accepted);
    }
"#;

const DETAILS: &str = r#"
    script menu;
    use game::ui;
    use contract::Request;
    use contract::Answer;
    pub task run(request: Request) -> Answer {
        if request.row == 0 { ui::select_character(-1); }
        return Answer { flag: request.row + 39, accepted: true };
    }
"#;

fn landmark_session(details: &str, direction: u8) -> Result<Session> {
    let mut landmarks = definitions();
    let camp = &mut landmarks.worlds[0][0];
    camp.event = Some(LocationEvent::Task {
        function: "camp::enter".into(),
    });
    let (_root, library) = library_with(|root| {
        menu_fixture::write(root, &camp.key.entry_path(), &camp.definition)?;
        let screen = serde_json::json!({"module":"details"});
        menu_fixture::write(root, "menus/details/screen.jsonc", &screen)?;
        fs::create_dir_all(root.join("scripts"))?;
        fs::write(root.join("scripts/details.sym"), details)?;
        fs::write(root.join("scripts/contract.sym"), CONTRACT)?;
        fs::write(root.join("scripts/camp.sym"), CAMP)?;
        Ok(())
    })?;
    let initial = start_in(landmarks, vec![], &library)?;
    let package = package::test_prepared(&initial.assets)?;
    let mut snapshot = library.metadata_snapshot()?;
    let mut sources = resonance_script_content::modules();
    sources.extend(preparation::scripts(&mut snapshot, &|| false)?);
    let files = Arc::new(Files::from_snapshot(
        snapshot,
        || false,
        Default::default(),
    )?);
    let catalog = Arc::new(Catalog::prepare(&files)?);
    let definition = package.definition;
    let programs = Programs::prepare((*package.program).clone(), &definition.landmarks, &sources)?;
    let prepared = Prepared::with_scripts(definition, files, package.resources, programs, catalog)?;
    let persistent = initial.events.persistent_state()?;
    let assets = prepared.assets(initial.assets.world, &persistent)?;
    let mut scene = Session::enter(assets, state(Mount::Foot), persistent, Default::default())?;
    scene.start_event(Contact {
        key: location(1),
        direction,
        blocked: false,
    })?;
    scene.step(Input::default())?;
    Ok(scene)
}

#[test]
fn landmark_receives_its_typed_reply_only_on_the_next_event_tick() -> Result<()> {
    let mut scene = landmark_session(DETAILS, 3)?;
    scene.step(Input::default())?;
    let operation = scene.menu_caller.as_ref().unwrap().operation.clone();
    assert!(!scene.menu.as_ref().unwrap().at_save_point);
    assert!(scene.checkpoint().is_err());
    let prepared = package::test_prepared(&scene.assets)?;
    assert!(scene.change_language(&prepared).is_err());

    let mut cancelled = scene.fork_for_prediction(&mut Default::default());
    cancelled.menu_caller.as_ref().unwrap().operation.cancel();
    cancelled.step(Input::default())?;
    assert!(cancelled.menu.is_none() && cancelled.player_has_control());
    cancelled.step(Input::default())?;
    assert!(!cancelled.events.world.event_flags.contains(&42));

    let tick = scene.events.tick();
    let mut predicted = scene.fork_for_prediction(&mut Default::default());
    for world in [&mut predicted, &mut scene] {
        assert!(operation.is_pending());
        world.step(Input::default())?;
        assert!(world.menu.is_none() && world.menu_caller.is_none());
        assert_eq!(world.events.tick(), tick);
        assert!(!world.player_has_control());
        assert!(!world.events.world.event_flags.contains(&42));
        world.step(Input::default())?;
        assert!(world.events.world.event_flags.contains(&42));
        assert!(world.player_has_control());
    }
    assert_eq!(operation.progress().outcome, Some(Outcome::Completed(None)));
    Ok(())
}

#[test]
fn landmark_menu_faults_retire_the_task_without_choosing_zero() -> Result<()> {
    let mut scene = landmark_session(DETAILS, 0)?;
    let mut missing = scene.fork_for_prediction(&mut Default::default());
    Arc::make_mut(&mut missing.assets).menu_scripts = Some(Default::default());
    assert!(missing.step(Input::default()).is_err());
    assert!(missing.player_has_control());

    scene.step(Input::default())?;
    let operation = scene.menu_caller.as_ref().unwrap().operation.clone();
    let mut broken = scene.fork_for_prediction(&mut Default::default());
    broken.menu.as_mut().unwrap().recover_render_failure();
    broken.step(Input::default())?;
    assert!(broken.menu.is_none() && broken.player_has_control());
    assert!(operation.is_pending());
    let mut prediction = scene.fork_for_prediction(&mut Default::default());
    assert!(
        resonance_content::diagnostics::speculative(|| prediction.step(Input::default())).is_err()
    );
    assert!(prediction.menu.is_none() && prediction.player_has_control());
    assert!(operation.is_pending());
    assert!(!scene.assets.files.diagnostics().has_errors());
    scene.step(Input::default())?;
    assert!(scene.menu.is_none() && scene.player_has_control());
    assert!(scene.assets.files.diagnostics().has_errors());
    assert_eq!(operation.progress().outcome, Some(Outcome::Cancelled));
    scene.step(Input::default())?;
    assert!(!scene.events.world.event_flags.contains(&0));
    assert!(scene.events.world.menu_request.is_none());
    Ok(())
}

#[test]
fn landmark_preparation_rejects_an_incompatible_installed_controller() {
    let error = landmark_session("script menu; pub task run() {}", 3)
        .err()
        .unwrap();
    let message = format!("{error:#}");
    assert!(
        message.contains("camp") && message.contains("menus/details"),
        "{message}"
    );
}
