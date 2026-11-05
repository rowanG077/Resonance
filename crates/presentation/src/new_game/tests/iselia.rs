//! Exercise the real classroom start and the registry route through Iselia.
use super::*;
use crate::loading::FieldPending;
use std::time::Instant;

fn classroom(root: &Path, library: &Library) -> Result<Session> {
    let classroom = library.native_key(340)?;
    let session = Session::start(library)?;
    assert_shared_definitions(&session);
    let mut app = App::new();
    let mut resident = Resident::default();
    resident.library = Some(library.clone());
    app.insert_resource(crate::test_support::run_options(root))
        .insert_resource(session)
        .init_resource::<Assets<crate::field_audio::FieldSource>>()
        .insert_resource(resident)
        .add_systems(Update, transition);
    for tick in 0..3000 {
        if app.world().resource::<Session>().field_key() == Some(&classroom) {
            break;
        }
        if !app.world().contains_resource::<FieldPending>() {
            app.world_mut()
                .resource_mut::<Session>()
                .field_mut()
                .step(advance_story(tick))?;
        }
        app.update();
        let began = Instant::now();
        while app.world().contains_resource::<FieldPending>() {
            ensure!(began.elapsed().as_secs() < 30, "field preparation stalled");
            app.update();
            std::thread::yield_now();
        }
    }
    let mut session = app.world_mut().remove_resource::<Session>().unwrap();
    assert_eq!(session.field_key(), Some(&classroom));
    let field = session.field_mut();
    assert!(field.checkpoint().is_err());
    for tick in 0..20_000 {
        if field.checkpoint().is_ok() {
            break;
        }
        if let Some(movie) = &field.events.world.movie
            && movie.operation.is_pending()
        {
            movie.operation.complete(None).map_err(anyhow::Error::msg)?;
        }
        silent_step(field, advance_story(tick))?;
    }
    Ok(session)
}

// Saving in the menu must fail immediately and never queue a deferred save.
fn check_menu_pause(field: &mut FieldSession, before: &FieldCheckpoint) -> Result<()> {
    field.step(press(Button::Menu))?;
    assert!(field.menu.is_some());
    assert!(field.checkpoint().unwrap_err().to_string().contains("menu"));
    let paused = field.events.tick();
    for _ in 0..30 {
        field.step(direction([1., 0.]))?;
        assert_eq!(field.events.tick(), paused);
        assert!(field.checkpoint().is_err());
    }
    field.step(press(Button::Cancel))?;
    let mut menu_updates = 1 + 30 + 1; // Open, thirty movements and Cancel.
    for _ in 0..60 {
        if field.menu.is_none() {
            break;
        }
        assert!(field.checkpoint().is_err());
        field.step(default())?;
        menu_updates += 1;
        assert_eq!(field.events.tick(), paused);
    }
    assert!(field.menu.is_none(), "menu did not finish closing");
    let resumed = field.checkpoint()?;
    assert_eq!(resumed.position, before.position);
    assert_eq!(resumed.progress.tick, before.progress.tick);
    assert_eq!(resumed.played_ticks, before.played_ticks + menu_updates);
    Ok(())
}

fn check_reload(session: &mut Session, checkpoint: &FieldCheckpoint) -> Result<()> {
    // Both aisle crossings queue empty handlers. They must still allow saving.
    for position in [[-88., -229., 0.], [-147., 79., 0.]] {
        let aisle = FieldCheckpoint {
            position,
            heading: 180.,
            ..checkpoint.clone()
        };
        session.reload(aisle)?;
        let field = session.field_mut();
        let restored = field.checkpoint()?;
        observe!(
            restored.position => position, restored.heading => 180.,
            restored.progress.script_globals => checkpoint.progress.script_globals,
            restored.played_ticks => checkpoint.played_ticks,
        );
        field.step(default())?;
        field.checkpoint()?;
    }
    session.reload(checkpoint.clone())?;
    session.field_mut().step(direction([1., 0.]))?;
    let walking = session
        .field()
        .checkpoint()
        .context("walking permits saving")?;
    assert_ne!(walking.position, checkpoint.position);
    session.reload(walking.clone())?;
    assert_eq!(session.field().checkpoint()?.position, walking.position);

    session.reload(checkpoint.clone())?;
    let mut invalid = checkpoint.clone();
    invalid.field = FieldKey::new("fields/missing")?;
    assert!(session.reload(invalid).is_err());
    let mut invalid = checkpoint.clone();
    invalid.position[0] = f32::NAN;
    assert!(session.reload(invalid).is_err());
    let mut invalid = checkpoint.clone();
    invalid.camera.as_mut().unwrap().fov_degrees = f32::NAN;
    assert!(session.reload(invalid).is_err());
    assert_checkpoint(&session.field().checkpoint()?, checkpoint)?;

    // The doorway stages Genis before speaking, sometimes beyond the setup limit.
    let mut foreground = checkpoint.clone();
    foreground.position = [-540., -320., 0.];
    let error = session.reload(foreground).unwrap_err();
    assert!(
        matches!(
            error.root_cause().to_string().as_str(),
            "saved progression restarts a foreground event"
                | "checkpoint unavailable during a scripted event"
        ),
        "the doorway scene must reject loading while it owns control: {error:#}"
    );
    let after = session.field().checkpoint()?;
    assert_eq!(after.position, checkpoint.position);
    assert_eq!(
        after.progress.script_globals,
        checkpoint.progress.script_globals
    );
    Ok(())
}

fn memory_circle(session: &mut Session) -> Result<()> {
    let field = session.field_mut();
    let world = &mut field.events.world;
    let player = world.actors.get_mut(&world.controlled_actor).unwrap();
    player.position = [1968.5966, 1005.5622, 0.];
    field.step(default())?;
    assert!(field.checkpoint().is_err());
    assert!(!field.events.world.event_flags.contains(&0x208));
    for _ in 0..1200 {
        field.step(default())?;
        assert!(field.checkpoint().is_err());
        if field
            .dialogue
            .values()
            .any(|d| d.fully_revealed() && d.accepts_input())
        {
            break;
        }
    }
    field.step(press(Button::Accept))?;
    assert!(field.checkpoint().is_err());
    for _ in 0..16 {
        field.step(default())?;
        if field.checkpoint().is_ok() {
            break;
        }
    }
    let saved = field.checkpoint()?;
    assert!(saved.progress.event_flags.contains(&0x208));
    session.reload(saved.clone())?;
    let mut cold =
        Session::load_prepared(session.field_package().clone(), Some(saved.clone()), None)?;
    for field in [session.field_mut(), cold.field_mut()] {
        let published = field.checkpoint()?;
        assert_checkpoint(&published, &saved)?;
        let points = &field.events.world.save_points;
        assert!(points.iter().any(|point| point.active));
        for _ in 0..8 {
            field.step(default())?;
        }
        let continued = field.checkpoint()?;
        observe!(
            continued.progress.tick > published.progress.tick,
            continued.played_ticks > published.played_ticks,
            continued.progress.random_state != published.progress.random_state,
        );
    }
    let dialogue = &session.events().world.dialogue;
    assert!(dialogue.values().all(|d| !d.operation.is_pending()));
    Ok(())
}

#[derive(Default)]
struct Observed {
    pages: BTreeSet<String>,
    shops: BTreeSet<resonance_content::menu_data::world_map::ShopKey>,
    choices: BTreeMap<u64, u8>,
}

impl Observed {
    fn locked(&self) -> bool {
        self.pages.iter().any(|page| page.contains("locked"))
    }

    fn input(&mut self, field: &FieldSession, choice: u8, tick: u32) -> FieldInput {
        let mut ready = false;
        for page in field.dialogue.values().filter(|p| !p.closed) {
            self.pages.insert(page.current().text());
            ready |= !page.persistent && page.fully_revealed() && page.voice_finished();
        }
        if let Some(shop) = &field.shop {
            self.shops.insert(shop.id.clone());
        }
        let mut input = FieldInput::default();
        for pending in field
            .events
            .world
            .choices
            .values()
            .filter(|c| c.operation.is_pending())
        {
            let lines = pending.selection.lines().unwrap();
            let selected = lines.selected_line - lines.first_line;
            assert!(choice <= lines.last_line - lines.first_line);
            self.choices.insert(pending.operation.id(), selected);
            input.direction[1] = match selected.cmp(&choice) {
                std::cmp::Ordering::Less => -1.,
                std::cmp::Ordering::Greater => 1.,
                std::cmp::Ordering::Equal => 0.,
            };
            ready = true;
        }
        if tick % 30 != 10 {
            return default();
        }
        let in_menu = field.menu_is_open();
        input.pressed_buttons = Buttons::default()
            .with(
                Button::Accept,
                !in_menu && input.direction == [0., 0.] && ready,
            )
            .with(Button::Cancel, in_menu);
        input
    }
}

fn assert_camera(field: &FieldSession, expected: [f32; 6]) {
    let camera = field.events.world.field_camera.as_ref().unwrap();
    for (actual, expected) in camera
        .position
        .into_iter()
        .chain(camera.target)
        .zip(expected)
    {
        assert!(
            (actual - expected).abs() < 0.001,
            "camera {actual} != {expected}"
        );
    }
}

struct Route {
    library: Library,
    cache: Cache,
    session: Session,
    visited: BTreeSet<FieldKey>,
}

enum Action {
    Trigger(u32, bool),
    Interact(i32),
}
enum Goal {
    Story(i32),
    Choice(u8),
}

impl Route {
    fn visit(&mut self, action: Action, map: u32, goal: Goal) -> Result<Observed> {
        let session = &mut self.session;
        let expected = self.library.native_key(map)?;
        let events = session.events_mut();
        match action {
            Action::Trigger(key, confirmed) => {
                ensure!(events.trigger(key, confirmed)?, "trigger {key} unavailable")
            }
            Action::Interact(id) => ensure!(events.interact(id)?, "actor {id} unavailable"),
        }
        let mut observed = Observed::default();
        for tick in 0..20_000 {
            if let Some(request) = &session.events().world.field_transition {
                let entrance = matches!(goal, Goal::Choice(_))
                    && session.field_key() == Some(&self.library.native_key(332)?)
                    && request.map == self.library.native_key(331)?;
                let package = capture_field(&self.library, &request.map, &mut self.cache)?;
                session.change_field(Arc::new(package))?;
                assert_shared_definitions(session);
                if entrance {
                    // The neighborhood script sets separate eye and target minima.
                    assert_camera(
                        session.field(),
                        [-249., 1550.6742, 762.5896, 115., 3023., 87.],
                    );
                }
            }
            let input = match goal {
                Goal::Story(_) => advance_story(tick),
                Goal::Choice(choice) => observed.input(session.field(), choice, tick),
            };
            silent_step(session.field_mut(), input)?;
            if let Goal::Story(story) = goal
                && (session.field_key() != Some(&expected)
                    || session.field().story_progress()? != story)
            {
                continue;
            }
            if session.field().checkpoint().is_ok() {
                assert_eq!(session.field_key(), Some(&expected), "expected field {map}");
                self.visited.insert(expected);
                return Ok(observed);
            }
        }
        anyhow::bail!(
            "field {} stalled en route to {map}, story {:?}, waits {:?}",
            session.scene_name(),
            session.field().story_progress(),
            session.events().pending_operations()
        )
    }

    fn hop(&mut self, key: u32, confirmed: bool, map: u32) -> Result<Observed> {
        self.visit(Action::Trigger(key, confirmed), map, Goal::Choice(0))
            .with_context(|| format!("trigger {key} to field {map}"))
    }

    fn path(&mut self, steps: &[(u32, bool, u32)]) -> Result<()> {
        for &(trigger, confirmed, map) in steps {
            self.hop(trigger, confirmed, map)?;
        }
        Ok(())
    }

    fn from_school() -> Result<Self> {
        let library = Library::open(&asset_root(), &[])?;
        let mut cache = Cache::default();
        let classroom = library.native_key(340)?;
        let package = capture_field(&library, &classroom, &mut cache)?;
        let mut field = package.enter(FieldEntry {
            persistent: story_progress(&package.data, 1000)?,
            position: [-52., -619., 0.],
            available_fields: package.files.catalogue()?.clone(),
            ..default()
        })?;
        for _ in 0..1000 {
            silent_step(&mut field, default())?;
            if field.checkpoint().is_ok() {
                break;
            }
        }
        let session = Session::load_prepared(Arc::new(package), Some(field.checkpoint()?), None)?;
        Ok(Self {
            library,
            session,
            cache,
            visited: [classroom].into(),
        })
    }

    fn cooking(&mut self, tutorial: &FieldCheckpoint, choice: u8) -> Result<()> {
        self.session.reload(tutorial.clone())?;
        let expected = [121, 100, 86].map(|id| {
            let key = self.library.native_key(id).unwrap();
            let count = tutorial
                .progress
                .party
                .items
                .get(&key)
                .copied()
                .unwrap_or(0)
                + 3;
            (key, count)
        });
        let observed = self.visit(Action::Trigger(2003, true), 338, Goal::Choice(choice))?;
        observe!(
            observed.choices.into_values().collect::<Vec<_>>() => [choice],
            self.session.events().world.event_flags.contains(&275),
        );
        let check_items = |session: &Session| {
            let party = session.events().world.party.as_ref().unwrap();
            for (id, count) in &expected {
                assert_eq!(party.items[id], *count, "choice {choice}, item {id}");
            }
        };
        check_items(&self.session);
        let saved = self.session.field().checkpoint()?;
        self.session.reload(saved)?;
        self.hop(1000, true, 330)?;
        assert!(
            self.hop(2003, true, 338)?.choices.is_empty(),
            "tutorial repeated on re-entry"
        );
        check_items(&self.session);
        self.hop(1000, true, 330)?;
        Ok(())
    }
}

scenarios! {
    "requires the imported Steam Iselia fields; registry/loader coverage, no output devices";

    connected_iselia_packages_preserve_locks_shop_and_both_cooking_choices(r = Route::from_school()?) {
        // Registry transitions. Each hop must reach the stated field and allow a checkpoint.
        { r.hop(3001, false, 340)?; } => [r.session.field().story_progress()? => 2000];
        {
            r.path(&[(1000, true, 332), (1005, false, 331), (1002, false, 332), (1001, false, 330)])?;
        } => [r.session.field().story_progress()? => 2500, r.hop(2002, true, 330)?.locked()];
        {
            r.hop(2001, true, 333)?;
            // No camera template. The shop script relies on the standard shoulder-height offset.
            let camera = r.session.events().world.field_camera.as_ref().unwrap();
            assert_camera(r.session.field(), [-212., -845., 136.5519, -212., 551., 38.892956]);
        } => [camera.current().offset => [0., 0., 87.]];
        { let shop = r.visit(Action::Interact(501), 333, Goal::Choice(0))?; } => [
            shop.shops => [native_key(&r.library, 1)?].into(), r.session.field().player_has_control(),
        ];
        { r.path(&[(1000, true, 330), (2003, true, 338)])?; } => [
            r.visit(Action::Interact(202), 338, Goal::Choice(0))?.locked(),
        ];
        { r.path(&[(1000, true, 330), (1001, false, 331)])?; } => [r.hop(1003, true, 331)?.locked()];
        {
            r.path(&[
                (1004, true, 336), (1002, false, 337), (1001, false, 336),
                (1001, true, 331), (1002, false, 332),
            ])?;
        } => [r.hop(1010, true, 332)?.locked()];
        {
            r.path(&[(1011, true, 340), (1000, true, 332), (1001, false, 330)])?;
            let mut later = r.session.field().checkpoint()?;
            later.progress.script_globals[0x40 / 4] = 112_000;
            r.session.reload(later)?;
            r.path(&[
                (2002, true, 334), (1000, true, 330), (1001, false, 331),
                (1003, true, 335), (1000, true, 331), (1002, false, 332),
                (1010, true, 339), (1000, true, 332), (1001, false, 330),
            ])?;
        } => [r.visited => (330..=340).map(|id| r.library.native_key(id)).collect::<Result<BTreeSet<_>>>()?];
        {
            let mut tutorial = r.session.field().checkpoint()?;
            tutorial.progress.script_globals[0x40 / 4] = 202_000;
            tutorial.progress.event_flags.remove(&275);
            for choice in [0, 1] {
                r.cooking(&tutorial, choice)?;
            }
            r.hop(1001, false, 331)?;
        } => [!r.hop(1004, true, 331)?.pages.is_empty()];
    }
}

#[test]
#[ignore = "requires cooked classroom assets; no window or audio device"]
fn checkpoint_restarts_live_session_and_rejects_invalid_loads_atomically() -> Result<()> {
    let root = asset_root();
    let library = Library::open(&root, &[])?;
    let mut session = classroom(&root, &library)?;
    let checkpoint = session.field().checkpoint()?;
    check_menu_pause(session.field_mut(), &checkpoint)?;
    let bytes = encode_field_save("Classroom exploration", "Iselia school", checkpoint.clone())?;
    if let Some(output) = std::env::var_os("RESONANCE_CHECKPOINT_OUTPUT") {
        fs::write(output, &bytes)?;
    }
    let assert_restored = |loaded: &Session| -> Result<()> {
        assert_shared_definitions(loaded);
        assert_checkpoint(&loaded.field().checkpoint()?, &checkpoint)?;
        assert_eq!(loaded.field().play_time.session(), 0);
        assert!(!loaded.movie_owns_audio());
        assert!(loaded.pending_movie.is_none());
        Ok(())
    };
    let package = FieldPackage::prepare(&root, &checkpoint.field, &mut Cache::default(), || false)?;
    let (_, crate::saves::SceneCheckpoint::Field(saved)) =
        resonance_formats::save::decode(&bytes)?.into_parts()
    else {
        panic!("expected field save")
    };
    let cold = Session::load_prepared(Arc::new(package), Some(saved), None)?;
    assert_restored(&cold)?;
    session.replace_loaded(cold);
    assert_restored(&session)?;
    check_reload(&mut session, &checkpoint)?;
    let mut route = Route {
        library,
        session,
        cache: default(),
        visited: default(),
    };
    for (key, confirmed, map, story) in [
        (3001, false, 340, 2000),
        (1000, true, 332, 2500),
        (1001, false, 330, 2500),
        (1002, false, 332, 2500),
        (1011, true, 340, 2500),
    ] {
        route
            .visit(Action::Trigger(key, confirmed), map, Goal::Story(story))
            .with_context(|| format!("trigger {key} to field {map}, story {story}"))?;
        let session = &mut route.session;
        let parts = &session.field_assets().parts;
        for (actor, section) in [(999996, 0), (999997, 10), (999980, 12), (999998, 2)] {
            if parts.iter().any(|part| u32::from(part.resource) == section) {
                assert_eq!(
                    session.events().world.actors[&actor].resource,
                    Some(resonance_content::field::SCENERY_RESOURCE_BASE + section)
                );
            }
        }
        let checkpoint = session.field().checkpoint()?;
        session.reload(checkpoint.clone()).with_context(|| {
            format!("restore after trigger {key} to field {map}, story {story}")
        })?;
        assert_eq!(session.field().checkpoint()?.position, checkpoint.position);
        assert!(!session.movie_owns_audio());
        if key == 1000 {
            memory_circle(session)?;
            session.reload(checkpoint)?;
        }
    }
    Ok(())
}
