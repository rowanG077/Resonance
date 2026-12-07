use super::super::saves::assert_checkpoint;
use super::*;
use crate::test_support::TestApp;
use crate::{loading::Cache, overworld::Package as WorldPackage};
use resonance_content::{
    diagnostics::Diagnostics,
    library::Library,
    overworld::{Mount, Position, TravelState, World as MapWorld},
    session::SessionData,
};
use resonance_events::input::{Button, Buttons};
use resonance_events::{PersistentState, party::Party};
use resonance_game::field::{FieldInput, tap as press};
use resonance_game::overworld::travel::is_airborne;
use std::collections::BTreeMap;

use crate::saves::title::selector_tests;
use crate::test_support::{asset_root, encode_field_save, field_checkpoint, installed_assets};

use crate::test_support::{
    Install, Overlay, capture_field, capture_world, load_save, observe, scenarios, seeded,
};
mod diagnostics;
mod iselia;
mod replay_preferences;
mod world;

use crate::loading::{Pending, Resident};

use resonance_content::field::document::{self, Key as FieldKey};
use std::fs;

pub(super) fn expect_flags(
    field: &mut FieldSession,
    ticks: usize,
    present: u16,
    absent: u16,
) -> Result<()> {
    for _ in 0..ticks {
        field.step(default())?;
    }
    let flags = &field.events.world.event_flags;
    assert!(flags.contains(&present), "missing flag {present}");
    assert!(!flags.contains(&absent), "unexpected flag {absent}");
    Ok(())
}

pub(super) fn updates(limit: usize, mut update: impl FnMut() -> Result<bool>) -> Result<bool> {
    for _ in 0..limit {
        if update()? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Poll before each tick so an already-ready transition never advances its caller.
pub(super) fn drive_field(
    field: &mut FieldSession,
    limit: usize,
    input: FieldInput,
    done: impl Fn(&FieldSession) -> bool,
) -> Result<()> {
    for _ in 0..limit {
        if done(field) {
            break;
        }
        field.step(input)?;
    }
    Ok(())
}

fn silent_step(field: &mut FieldSession, input: FieldInput) -> Result<()> {
    field.step(input)?;
    field.events.world.audio_commands.clear();
    Ok(())
}

fn direction(direction: [f32; 2]) -> FieldInput {
    FieldInput {
        direction,
        ..default()
    }
}

fn advance_story(tick: u32) -> FieldInput {
    FieldInput {
        pressed_buttons: Buttons::default().with(Button::Accept, tick % 120 == 0),
        ..default()
    }
}

fn exploration_progress(data: &SessionData) -> Result<PersistentState> {
    let mut progress = story_progress(data, 14_000_000)?;
    let party = progress.party.as_mut().unwrap();
    let library = &data.namespace;
    party.formation = (1..=4)
        .map(|id| library.native_key(id))
        .collect::<Result<_>>()?;
    party.travel.saved_formation = party.formation.clone();
    Ok(progress)
}

pub(crate) fn on_foot(world: MapWorld, [x, y]: [f32; 2]) -> Result<TravelState> {
    Ok(TravelState::standing(
        world,
        Position::from_map([x, y, 0.])?,
    ))
}

/// Keep the same namespace for subsequent captures from this cache.
fn prepared_world(
    library: &Library,
    cache: &mut Cache,
    diagnostics: &Diagnostics,
) -> Result<WorldPackage> {
    let package = crate::overworld::Selection::default().capture(
        library,
        cache,
        || false,
        diagnostics.clone(),
    )?;
    assert!(
        package
            .world
            .menu
            .files
            .keys()
            .all(|p| !p.starts_with("assets/") && !p.ends_with(".preload.json"))
    );
    assert!(diagnostics.entries().is_empty());
    Ok(package)
}

impl Session {
    pub(crate) fn reload(&mut self, checkpoint: FieldCheckpoint) -> Result<()> {
        let candidate = Self::load_prepared(self.field_package().clone(), Some(&checkpoint), None)?;
        self.replace_loaded(candidate);
        Ok(())
    }
}

fn assert_shared_definitions(session: &Session) {
    let resources = session.field().events.resources();
    assert!(Arc::ptr_eq(
        &session.field_package().menu.session,
        resources.session_data.as_ref().unwrap()
    ));
    assert!(Arc::ptr_eq(
        &session.data().rules,
        session.field().menu_data().unwrap()
    ));
}

/// Exercise the script selector, including packed title IDs and admitted entries.
fn native_key<T: resonance_content::resources::Resource>(
    resources: &resonance_events::ResourceLibrary,
    original: u32,
) -> Result<resonance_content::resources::Key<T>> {
    resources
        .key(&(original as i32).into())
        .map_err(anyhow::Error::msg)
}

scenarios! {
    "requires current cooked fields; no window or audio device";

    authored_entries_prepare_on_loading_and_refresh_the_active_field(i = Install::at(asset_root())?) {
        {
            let source = "script field; use game::story; use game::field; pub task run() { await field::wait_ticks(ticks(2)); story::set_flag(2000, true); }";
            let script = i.entry(332, i.work.path(), document::EntryWhen::Entry, source)?;
            let files = i.field(332)?.menu.files.clone();
            let mut saved = field_checkpoint(&files)?;
            saved.progress.event_flags.remove(&2000);
            saved.progress.event_flags.remove(&2001);
            let bytes = encode_field_save("Authored entry fixture", "Iselia", saved)?;
            let resident = seeded(&i.open(&[i.work.path().to_owned()])?)?;
            let load = || load_save(&i.root, &resident, &bytes);
            let mut session = load()?;
            assert_shared_definitions(&session);
        } => [
            !session.field().player_has_control(), session.field().checkpoint().is_err(),
            !session.events.world.event_flags.contains(&2000),
        ];
        { expect_flags(session.field_mut(), 3, 2000, 2001)?; } => [session.field().player_has_control()];
        {
            // Reload the edit while the running session keeps its program.
            fs::write(&script, source.replace("2000", "2001"))?;
            expect_flags(load()?.field_mut(), 3, 2001, 2000)?;
            expect_flags(session.field_mut(), 0, 2000, 2001)?;
        } => [session.field().player_has_control()];
        {
            fs::write(&script, r#"script field; use game::field; pub task run() { await field::notice("☃"); }"#)?;
            let message = format!("{:#}", load().err().unwrap());
            assert!(message.contains("prepare field entry"), "{message}");
        } => [session.field().player_has_control()];
    }
}

#[test]
fn failed_entry_leaves_title_usable_in_diagnostic_mode_and_exits_in_paranoid_mode() {
    for paranoid in [false, true] {
        let diagnostics = Diagnostics::new(paranoid);
        let mut resident = Resident::default();
        resident.diagnostics = diagnostics.clone();
        let mut app = App::new();
        app.add_message::<AppExit>();
        app.insert_resource(resident);
        app.insert_resource(Request(None));
        app.insert_resource(super::super::Menu(Default::default()));
        app.insert_resource(selector_tests::revealed(1));
        entry_failed(
            app.world_mut(),
            "test field entry",
            anyhow::anyhow!("missing mandatory script"),
        );
        observe!(paranoid;
            !app.world().contains_resource::<Request>();
            !app.world().contains_resource::<Pending>();
            selector_tests::sample(app.world(), "selected") => 1;
            app.read_resource::<Messages<AppExit>>().len() => usize::from(paranoid);
            diagnostics.entries().len() => 1;
        );
    }
}

#[test]
#[ignore = "requires cooked setup script and menus; no window or audio device"]
fn clear_save_runs_grade_shop_and_starts_a_fresh_story() -> Result<()> {
    use resonance_content::grade::Benefit;
    let library = Library::open(&asset_root(), &[])?;
    let setup = Session::start(&library, None)?;
    let first = Arc::new(FieldPackage::capture(
        &library,
        &library.native_key(340)?,
        &mut Default::default(),
        || false,
        Default::default(),
    )?);
    let mut progress = setup.field().events.save_progress()?;
    progress.script_globals[0x40 / 4] = 1;
    progress.party.new_game_plus.cleared = true;
    progress.party.game_clears = 1;
    progress.party.grade_hundredths = 100_000;
    progress.party.gald = 9876;
    progress.party.settings.preferences.battle_rank = 2;
    progress.party.settings.preferences.learn_both_arte_paths = true;
    let checkpoint = FieldCheckpoint {
        allow_incomplete_scripts: false,
        field: setup.data().initial.new_game_plus_field.clone(),
        new_game_plus: true,
        position: [0.; 3],
        heading: 0.,
        camera: None,
        progress,
        played_ticks: 9000,
    };
    let directory = tempfile::tempdir()?;
    for benefit in [Benefit::PlayTime, Benefit::Gald] {
        let session =
            Session::load_prepared(setup.field_package().clone(), Some(&checkpoint), None)?;
        let mut title = World::new();
        title.init_resource::<crate::loading::Resident>();
        title.init_resource::<audio::MenuSounds>();
        title.init_resource::<PendingInput>();
        title.insert_resource(PendingAudio(None));
        title.insert_resource(crate::config::Preferences::load(
            directory.path().join("config.toml"),
        )?);
        activate(&mut title, session);
        let mut session = title.remove_resource::<Session>().unwrap();
        let party = session.events.world.party.as_ref().unwrap();
        assert_eq!(party.settings.preferences.battle_rank, 2);
        assert!(party.settings.preferences.learn_both_arte_paths);
        let cost = buy_grade_shop_benefit(&mut session, benefit)?;
        let party = session.events.world.party.as_ref().unwrap();
        // The opening script grants another 500 Gald after applying carryover.
        let inherited = if benefit == Benefit::Gald { 9876 } else { 0 };
        let ticks = session.play_time.total();
        observe!(
            party.gald => inherited + 500, party.grade_hundredths => 100_000 - cost,
            party.new_game_plus.benefits => [benefit].into(), !party.new_game_plus.cleared,
            session.field().story_progress()? => 0,
            ticks >= checkpoint.played_ticks => benefit == Benefit::PlayTime,
        );
        session.change_field(first.clone())?;
        observe!(session.play_time.total() => ticks, session.events.world.played_ticks => ticks);
    }
    Ok(())
}

fn buy_grade_shop_benefit(
    session: &mut Session,
    benefit: resonance_content::grade::Benefit,
) -> Result<u32> {
    use resonance_game::menu::Page;
    let accept = FieldInput {
        skip_dialogue: true,
        ..press(Button::Accept)
    };
    let read_shop = |field: &FieldSession, key: &str, fallback| {
        field.menu.as_ref().unwrap().ui.get(key, fallback)
    };
    let field = session.field_mut();
    drive_field(field, 600, accept, |field| field.menu.is_some())?;
    let menu = field.menu.as_ref().context("Grade Shop did not open")?;
    assert_eq!(menu.page(), Page::GradeShop);
    let shop = &menu.resources.as_ref().unwrap().session.rules.grade_shop;
    let row = shop
        .options
        .iter()
        .position(|p| p.benefit == benefit)
        .unwrap();
    let cost = shop.options[row].price * resonance_content::grade::UNITS_PER_GRADE;
    for _ in 0..row {
        field.step(press(Button::Down))?;
    }
    field.step(accept)?;
    assert_eq!(
        read_shop(field, "menu::grade_shop_state::basket", 0),
        1 << row
    );
    field.step(press(Button::Start))?;
    field.step(accept)?;
    assert_eq!(read_shop(field, "menu::grade_shop_state::choice", -1), 0);
    field.step(direction([-1., 0.]))?;
    field.step(accept)?;
    assert!(field.menu.is_none());
    drive_field(field, 600, accept, |f| {
        f.events.world.field_transition.is_some()
    })?;
    Ok(cost)
}

#[test]
#[ignore = "requires all cooked movies and the Mana Cannon field; no window or audio device"]
fn field_movies_play_after_startup_and_can_be_requested_again() -> Result<()> {
    use crate::movie::{Playback, tests};
    use resonance_content::{movie as movies, resources::NativeBindings};
    use std::time::{Duration, Instant};
    let mut app = tests::fixture();
    let root = app.read_resource::<RunOptions>().assets.clone();
    app.edit_resource::<Playback>().active = false;
    let session = Session::load(&root)?;
    let library = Library::open(&root, &[])?;
    let package = capture_field(&library, &library.native_key(80)?, &mut Cache::default())?;
    app.insert_resource(session);
    let bindings = library.document::<NativeBindings<movies::Definition>>(movies::BINDINGS)?;
    let mut resources = bindings.iter().map(|(id, _)| id).collect::<Vec<_>>();
    let package = Arc::new(package);
    // Let the scene's own movie and the ending movie finish naturally, check
    // every format on this request path, then return to the original format.
    resources.splice(0..0, [4, 7]);
    resources.push(4);
    for (playback, resource) in resources.into_iter().enumerate() {
        {
            let mut session = app.edit_resource::<Session>();
            // The ranch exit writes this stage before the field-80 script requests movie 4.
            let entry = FieldEntry {
                available_fields: session.events.resources().fields.clone(),
                persistent: story_progress(session.data(), 20_308_000)?,
                ..default()
            };
            session.activate(package.enter(entry)?, package.clone(), false);
            let field = session.field_mut();
            updates(120, || {
                field.step(default())?;
                Ok(field.events.world.movie.is_some())
            })?;
            let request = field
                .events
                .world
                .movie
                .as_mut()
                .context("missing ranch movie")?;
            assert_eq!(request.key, *bindings.target(4)?);
            request.key = bindings.target(resource)?.clone();
            request.original = Some(resource);
        }
        let start = Instant::now();
        let (mixer, mut output) = resonance_audio::playback::Offline::new();
        app.wait(
            30,
            "field movie did not start",
            |app| app.read_resource::<Playback>().active,
            |app| {
                app.run_once(super::advance);
                assert!(
                    app.should_exit().is_none(),
                    "movie {resource} failed to start"
                );
            },
        );
        let session = app.read_resource::<Session>();
        let request = session.events.world.movie.as_ref().unwrap();
        let operation = request.operation.clone();
        observe!(!session.ready_for_field, app.read_resource::<Playback>().resource => Some(resource));
        while app.read_resource::<Playback>().active {
            app.run_once(movie::controls);
            app.run_once(movie::update);
            crate::audio_output::attach_players(app.world_mut(), &mixer)?;
            let movie = app.read_resource::<Playback>();
            if movie.is_presenting() {
                movie.wait_for_audio(534)?;
                for _ in 0..534 * 2 {
                    output.next().context("offline movie output stopped")?;
                }
            }
            if playback >= 2 && movie.presented_frame.is_some() {
                break;
            }
            ensure!(
                start.elapsed() < Duration::from_secs(60),
                "field movie playback stalled"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
        tests::verify_surface(&mut app);
        if playback < 2 {
            let movie = app.read_resource::<Playback>();
            observe!(movie.completed_naturally, movie.presented_frame => movie.final_frame);
        } else {
            assert!(operation.is_pending());
            app.edit_resource::<ButtonInput<KeyCode>>()
                .press(KeyCode::Enter);
            app.run_once(movie::controls);
        }
        observe!(!app.read_resource::<Playback>().active,
            operation.progress().outcome => Some(resonance_events::Outcome::Completed(None)));
        app.run_once(movie_handoff);
        assert!(app.read_resource::<Session>().ready_for_field);
        app.edit_resource::<Session>()
            .field_mut()
            .step(Default::default())?;
        app.edit_resource::<ButtonInput<KeyCode>>().reset_all();
    }
    Ok(())
}
