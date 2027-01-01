use super::*;
use resonance_content::{preparation, prepared::Files};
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

fn landmark_world(details: &str) -> Result<(tempfile::TempDir, Session)> {
    let mut landmarks = definitions();
    let camp = &mut landmarks.worlds[0][0];
    camp.event = Some(LocationEvent::Task {
        function: "camp::enter".into(),
    });
    let (root, library) = library_with(|root| {
        menu_fixture::write(root, &camp.key.entry_path(), &camp.definition)?;
        let screen = serde_json::json!({"module":"details"});
        menu_fixture::write(root, "menus/details/screen.jsonc", &screen)?;
        fs::create_dir_all(root.join("scripts"))?;
        fs::write(root.join("scripts/details.sym"), details)?;
        fs::write(root.join("scripts/contract.sym"), CONTRACT)?;
        fs::write(root.join("scripts/camp.sym"), CAMP)?;
        let mesh = resonance_formats::gltf::pack_glb(
            &json!({"asset":{"version":"2.0"},"nodes":[{"name":"root","extras":{"resonance_bone":0}}]}),
            &[],
        )?;
        fs::write(root.join("world/models/test.glb"), mesh)?;
        Ok(())
    })?;
    let initial = start_in(landmarks, &library)?;
    let prepared = recompile(&initial.assets)?;
    Ok((root, initial.entered(&prepared)?))
}

fn recompile(package: &Prepared) -> Result<Prepared> {
    let mut snapshot = package.namespace().snapshot();
    let sources = preparation::scripts(&mut snapshot)?;
    let stock = resonance_script_content::modules();
    let files = Arc::new(Files::from_snapshot(snapshot)?);
    let programs = Programs::prepare(
        (*package.program).clone(),
        &package.definition.landmarks,
        &(&sources, &stock),
    )?;
    package.with_scripts(files, programs)
}

fn landmark_session(details: &str, direction: u8) -> Result<Session> {
    let (_root, mut scene) = landmark_world(details)?;
    scene.start_event(Contact {
        key: location(1),
        direction,
        blocked: false,
    })?;
    scene.idle()?;
    Ok(scene)
}

#[test]
fn world_artwork_keeps_the_linked_landmark_and_menu_until_reentry() -> Result<()> {
    let (root, mut live) = landmark_world(DETAILS)?;
    let scripts = root.path().join("scripts");
    let original = live.assets.clone();
    let add_marker = |scene: &mut Session, id| -> Result<()> {
        let key = crate::overworld::landmarks::tests::marker(0, id);
        let mut snapshot = scene.assets.namespace().snapshot();
        snapshot.reuse(scene.assets.menu.files.clone())?;
        let updated = scene
            .assets
            .with_models(snapshot, &BTreeSet::from([key.clone()]))?;
        scene.install_models(&updated)?;
        assert!(scene.assets.visuals.models.contains_key(&key));
        let files = &scene.assets.menu.files;
        assert!(files.contains_key("world/models/test.glb"));
        assert!(files.same_script_sources(&original.menu.files));
        Ok(())
    };
    fs::write(scripts.join("contract.sym"), "script library; broken")?;
    assert!(recompile(&original).is_err());
    add_marker(&mut live, 1)?;
    fs::write(scripts.join("contract.sym"), CONTRACT)?;
    fs::write(
        scripts.join("camp.sym"),
        CAMP.replace("row: direction", "row: direction + 10"),
    )?;
    fs::write(scripts.join("details.sym"), DETAILS.replace("+ 39", "+ 59"))?;
    add_marker(&mut live, 2)?;
    let updated = recompile(&original)?;
    assert!(live.install_models(&updated).is_err());
    let fresh = live.entered(&updated)?;
    // At direction 3 a stale caller paired with the new menu would set 62.
    for (mut scene, flag) in [(live, 42), (fresh, 72)] {
        scene.start_event(Contact {
            key: location(1),
            direction: 3,
            blocked: false,
        })?;
        for _ in 0..4 {
            scene.idle()?;
        }
        assert!(scene.world().event_flags.contains(&flag));
        assert!(!scene.world().event_flags.contains(&62));
    }
    Ok(())
}

#[test]
fn landmark_receives_its_typed_reply_only_on_the_next_event_tick() -> Result<()> {
    let mut scene = landmark_session(DETAILS, 3)?;
    scene.idle()?;
    let operation = scene.caller.as_ref().unwrap().operation.clone();
    assert!(!scene.menu.as_ref().unwrap().at_save_point);
    assert!(scene.checkpoint().is_err());
    let prepared = scene.assets.clone();
    assert!(scene.change_language(&prepared).is_err());

    let mut cancelled = scene.fork(&mut Default::default());
    cancelled.caller.as_ref().unwrap().operation.cancel();
    cancelled.idle()?;
    assert!(cancelled.menu.is_none() && cancelled.player_has_control());
    cancelled.idle()?;
    assert!(!cancelled.world().event_flags.contains(&42));

    let tick = scene.events.tick();
    let mut predicted = scene.fork(&mut Default::default());
    for world in [&mut predicted, &mut scene] {
        assert!(operation.is_pending());
        world.idle()?;
        assert!(world.menu.is_none() && world.caller.is_none());
        assert_eq!(world.events.tick(), tick);
        assert!(!world.player_has_control());
        assert!(!world.world().event_flags.contains(&42));
        world.idle()?;
        assert!(world.world().event_flags.contains(&42));
        assert!(world.player_has_control());
    }
    assert_eq!(operation.progress().outcome, Some(Outcome::Completed(None)));
    Ok(())
}

#[test]
fn landmark_menu_faults_retire_the_task_without_choosing_zero() -> Result<()> {
    let mut scene = landmark_session(DETAILS, 0)?;
    let mut missing = scene.fork(&mut Default::default());
    missing.menu_scripts(Default::default());
    assert!(missing.idle().is_err());
    assert!(missing.player_has_control());

    scene.idle()?;
    let operation = scene.caller.as_ref().unwrap().operation.clone();
    let mut broken = scene.fork(&mut Default::default());
    broken.menu.as_mut().unwrap().recover_render_failure();
    broken.idle()?;
    assert!(broken.menu.is_none() && broken.player_has_control());
    assert!(operation.is_pending());
    let mut prediction = scene.fork(&mut Default::default());
    assert!(resonance_content::diagnostics::speculative(|| prediction.idle()).is_err());
    assert!(prediction.menu.is_none() && prediction.player_has_control());
    assert!(operation.is_pending());
    assert!(!scene.assets.menu.files.diagnostics().has_errors());
    scene.idle()?;
    assert!(scene.menu.is_none() && scene.player_has_control());
    assert!(scene.assets.menu.files.diagnostics().has_errors());
    assert_eq!(operation.progress().outcome, Some(Outcome::Cancelled));
    scene.idle()?;
    assert!(!scene.world().event_flags.contains(&0));
    assert!(scene.world().menu_request.is_none());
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
