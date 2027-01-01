//! Host ownership regression without a window, GPU, or audio device. Prepared
//! resources and runtime functions are used. Tests start at the handoff boundary;
//! combat damage and field-script execution have separate integration coverage.
//! These tests make no image/audio-fidelity claim.
use super::*;
use crate::battle::fixtures::actor_id;
use crate::battle_audio::Playback;
use crate::test_support::prelude::*;
use crate::test_support::{encode_field_save, run_options, until};
use crate::{field_audio::validation, game_over, loading, new_game, saves};
use bevy::prelude::KeyCode::{ArrowDown, ArrowLeft, ArrowRight, Enter, Escape};
use resonance_formats::save::{SlotId, Store};
use resonance_game::battle::command::{InputKind, View};
use resonance_game::menu::Page;
use resonance_game::{battle::encounter::fixtures::native_formation, field::FieldCheckpoint};
use saves::title::TitleMenu;
use std::sync::{Mutex, Weak};

#[derive(Clone, Copy)]
enum Pass {
    Hud,
    Page,
    Strip,
}
use Pass::{Hud, Strip};

struct Fixture {
    app: App,
    audio: Weak<Mutex<validation::Playback>>,
    mixer: resonance_audio::playback::Offline,
    audio_entity: Entity,
    audio_handle: resonance_audio::playback::Handle,
    title_root: Entity,
    request: Request,
    saved: FieldCheckpoint,
    store: Store,
    _directory: tempfile::TempDir,
    _output: Handle<crate::materials::TitleOutput>,
    field_tick: u32,
    party: serde_json::Value,
    completions: u8,
}

fn scene_mut(world: &mut World) -> &mut Scene {
    world
        .resource_mut::<Owner>()
        .into_inner()
        .scene_mut()
        .expect("fixture has no battle scene")
}

impl Fixture {
    fn new(label: &str) -> Result<Self> {
        Self::with_entry(label, |_| {})
    }

    fn with_entry(label: &str, configure: impl FnOnce(&mut Entry)) -> Result<Self> {
        Self::configured(label, &[], |_| {}, configure, |_| {})
    }

    fn configured(
        label: &str,
        overlays: &[PathBuf],
        configure_session: impl FnOnce(&mut new_game::Session),
        configure_entry: impl FnOnce(&mut Entry),
        configure_scene: impl FnOnce(&mut World),
    ) -> Result<Self> {
        let root = crate::test_support::asset_root();
        let directory = tempfile::Builder::new()
            .prefix(&format!("resonance-host-{label}-"))
            .tempdir()?;
        let mut mods = Vec::new();
        mods.extend(std::env::var_os("RESONANCE_NAMED_TITLE_FIELDS").map(PathBuf::from));
        mods.extend_from_slice(overlays);
        let library = crate::test_support::Install::layered(root.clone(), &mods)?.base;
        let (field, saved) = crate::test_support::iselia(&library, Diagnostics::new(true))?;
        let files = field.menu().files.clone();
        let resident = loading::Resident::default();
        resident.files.install(files);
        let bytes = encode_field_save("Fatal host fixture", "Iselia", saved.clone())?;
        let mut session = crate::test_support::load_save(&root, &resident, &bytes)?;
        let audio = validation::Playback::new(
            session.audio.take().context("missing field audio")?,
            session.field_mut(),
        );
        configure_session(&mut session);
        let request = fixtures::request(
            &mut session,
            native_formation(
                &library,
                1,
                13,
                resonance_events::battle::DefeatPolicy::GameOver,
            )?,
        )?;
        let events = &session.events;
        let field_tick = events.tick();
        let party = serde_json::to_value(&events.world.party)?;
        let mut entry = super::capture_entry(&session, &request, &resident)?;
        configure_entry(&mut entry);
        let package =
            crate::test_support::await_preparation(&super::prepare_entry(entry, &resident)?)?;
        let store = Store::new(directory.path());
        store.write(&SlotId::new("001")?, &bytes)?;
        let title = crate::title_field::prepare(&library, false, resident.diagnostics.clone())?;
        let mut app = App::new();
        loading::resident_source(&mut app, &resident);
        crate::test_support::image_plugins(&mut app);
        app.init_asset::<Mesh>()
            .init_asset::<crate::model_asset::Model>()
            .init_resource::<crate::field_ui::Resident>()
            .init_asset::<crate::materials::TitleSurface>()
            .init_asset::<crate::materials::TitleOutput>()
            .init_resource::<crate::scene::FieldAssets>()
            .init_resource::<crate::scene::SampledImages>()
            .insert_resource(crate::Art::new(&title.scene.art, vec![]))
            .insert_resource(title.scene)
            .insert_resource(crate::session_screen::Title {
                events: Some(title.events),
                audio: None,
                files: Some(title.files),
                menu_scripts: title.menu_scripts,
            })
            .init_resource::<crate::field_view::Prediction>()
            .init_resource::<crate::input_icons::DeviceTracker>()
            .insert_resource(MenuMemory {
                ui: {
                    let mut ui = resonance_game::menu::script::UiState::default();
                    ui.retain("menu::title_state::opacity", 137);
                    ui.retain("menu::battle_state::character", 2);
                    ui.retain("menu::unison_state::slot", 3);
                    ui
                },
            })
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<crate::input::Controls>()
            .init_resource::<crate::display::Display>()
            .insert_resource(crate::display::OutputStage::Framebuffer)
            .init_resource::<crate::audio::MenuSounds>()
            .insert_resource(crate::Clock(Default::default()))
            .insert_resource(crate::timing::Ready(true))
            .insert_resource(crate::PendingAudio(None))
            .insert_resource(crate::Menu(Default::default()))
            .insert_resource(crate::RunOptions {
                mods,
                ..run_options(root)
            })
            .insert_resource(resident.clone())
            .insert_resource(audio.control())
            .insert_resource(session)
            .add_systems(PreUpdate, crate::input::gather)
            .add_systems(
                FixedUpdate,
                crate::field_view::advance_live
                    .in_set(crate::timing::Tick::Field)
                    .run_if(field_running),
            )
            .add_systems(FixedUpdate, fixed_visits());
        saves::install(
            &mut app,
            &saves::SaveOptions {
                directory: Some(directory.path().into()),
                ..Default::default()
            },
            false,
        )?;
        crate::timing::order(&mut app);
        game_over::install(&mut app)?;
        app.world_mut()
            .spawn((Camera::default(), Projection::default(), crate::FieldCamera));
        app.world_mut()
            .spawn((Camera::default(), crate::FieldOverlayCamera));
        let title_root = app.spawn_node((crate::scene::PartRoot, Visibility::Hidden));
        let world = app.world_mut();
        let image = world.resource_mut::<Assets<Image>>().add(Image::default());
        let output = world
            .resource_mut::<Assets<crate::materials::TitleOutput>>()
            .add(crate::materials::TitleOutput {
                overlay: None,
                source: image.clone(),
                brightness: Vec4::ONE,
            });
        configure_scene(world);
        let mut scene = construct_scene(world, package, RenderTarget::default(), &request)?;
        let art = scene.game_over.as_mut().context("fatal art missing")?;
        art.prepare(&mut world.commands());
        world.flush();
        // Construction admits CPU images. Only final GPU activation is injected;
        // these lifecycle tests make no rendering claim.
        scene.state = SceneState::Active;
        begin_audio(world, &scene)?;
        resident
            .files
            .install(app.read_resource::<new_game::Session>().files());
        resident.active.store(true, Ordering::Release);
        resident.battle.store(true, Ordering::Release);
        app.insert_resource(Owner {
            request: request.clone(),
            phase: Phase::Scene(Box::new(scene)),
            publish_field: false,
        });
        // Transfer the running decoder to the real output owner. Observations
        // retain only a weak reference, so despawning its Sink releases it.
        let source = Arc::new(Mutex::new(audio));
        let audio = Arc::downgrade(&source);
        let (control, mixer) = resonance_audio::playback::Offline::new();
        let audio_handle = control.play(false, move || {
            Ok(Box::new(std::iter::from_fn(move || {
                source.lock().unwrap().next_output_frame()
            })))
        })?;
        let audio_entity = app.spawn_node((
            crate::audio_output::Player::<crate::field_audio::FieldSource>::attached(),
            crate::audio_output::Sink(audio_handle.clone()),
        ));
        Ok(Self {
            app,
            audio,
            mixer,
            audio_entity,
            audio_handle,
            title_root,
            request,
            saved,
            store,
            _directory: directory,
            _output: output,
            field_tick,
            party,
            completions: 0,
        })
    }

    fn scene(&self) -> &Scene {
        self.app
            .read_resource::<Owner>()
            .scene()
            .expect("fixture has no battle scene")
    }

    fn frame(&self) -> &BattleFrame {
        &self.scene().frame
    }

    fn core(&self) -> &Battle {
        &self.scene().sim.core
    }

    fn candidate(&self) -> &results::Candidate {
        self.scene().sim.lifecycle.candidate().unwrap()
    }

    fn command(&self) -> Option<command::Frame> {
        self.scene().sim.lifecycle.commands().frame().cloned()
    }

    fn view(&self) -> View {
        self.command().unwrap().view
    }

    fn command_script(&self) -> Option<&resonance_game::menu::script::Frame> {
        self.candidate().command_script()
    }

    fn session(&self) -> &new_game::Session {
        self.app.read_resource()
    }

    fn idle(&mut self, ticks: u32) -> Result<()> {
        (0..ticks).try_for_each(|_| self.step(None))
    }

    fn wait_for(&mut self, name: &str, ready: impl Fn(&World) -> bool) -> Result<()> {
        until(120, 1, &format!("{name} timed out"), || {
            if ready(self.app.world()) {
                return Ok(Some(()));
            }
            self.step(None)?;
            Ok(None)
        })
    }

    // Only GPU completion is simulated. Images use the real loader.
    fn finish_draws(world: &World) {
        if let Some(draws) = world.get_resource::<crate::field_ui::MenuDraws>() {
            draws.complete();
        }
    }

    fn visible(&self, entity: Entity) -> bool {
        self.app.world().get::<Visibility>(entity) == Some(&Visibility::Inherited)
    }

    fn visible_layers(&self) -> Vec<Entity> {
        self.scene()
            .hud
            .entities()
            .filter(|&entity| self.visible(entity))
            .collect()
    }

    fn assert_hidden(&self, layers: &[Entity]) {
        assert!(!layers.is_empty());
        for &entity in layers {
            assert_eq!(
                self.app.world().get::<Visibility>(entity),
                Some(&Visibility::Hidden)
            );
        }
    }

    fn assert_strip(&self) {
        observe!(
            self.view() => View::Strip,
            self.scene().sim.lifecycle.commands().input_kind() => InputKind::Command,
        );
    }

    fn step(&mut self, key: Option<KeyCode>) -> Result<()> {
        let world = self.app.world_mut();
        let mut keys = ButtonInput::<KeyCode>::default();
        if let Some(key) = key {
            keys.press(key);
        }
        world.insert_resource(keys);
        world.resource_mut::<crate::Clock>().0.advance();
        world.run_schedule(PreUpdate);
        world.run_schedule(FixedUpdate);
        if let Some(scene) = world.get_resource::<Owner>().and_then(Owner::scene)
            && let Some(completed) = scene.sim.lifecycle.completed()
        {
            observe!(completed.result => BattleResult::Defeat, scene.sim.lifecycle.candidate().is_none());
            self.completions += 1;
        }
        // The live schedule runs manage after field preparation, then the
        // game-over and save UI passes. No GPU preparation pass is simulated.
        manage(world);
        saves::update(world);
        if world.contains_resource::<new_game::Request>() {
            new_game::transition(world);
        }
        world.run_schedule(Update);
        world.flush();
        Self::finish_draws(world);
        (world
            .get_resource::<Owner>()
            .is_none_or(|owner| !owner.failed()))
        .require("fatal host entered failed phase")?;
        (world
            .get_resource::<Messages<AppExit>>()
            .is_none_or(|messages| messages.is_empty()))
        .require("fatal host requested application exit")?;
        self.advance_audio(534)?;
        Ok(())
    }

    fn advance_audio(&mut self, frames: u32) -> Result<()> {
        for _ in 0..frames * 2 {
            let sample = self.mixer.next().context("offline mixer ended")?;
            sample.is_finite().require("nonfinite field audio output")?;
        }
        if let Some(audio) = self.audio.upgrade() {
            audio.lock().unwrap().battle_state()?;
        } else {
            (self.app.world().get_entity(self.audio_entity).is_err() && self.audio_handle.empty())
                .require("audio decoder stopped before its owner retired")?;
        }
        Ok(())
    }

    fn sample_battle(
        &mut self,
        frames: u32,
    ) -> Result<(bool, Option<resonance_content::music::Key>)> {
        self.advance_audio(frames)?;
        self.audio
            .upgrade()
            .context("field audio owner retired")?
            .lock()
            .unwrap()
            .battle_state()
    }

    fn assert_audio_retired(&self) {
        assert!(self.app.world().get_entity(self.audio_entity).is_err());
        assert!(self.audio_handle.empty(), "retired audio sink did not stop");
        assert!(
            self.audio.upgrade().is_none(),
            "mixer retained the retired decoder"
        );
    }

    fn enter_combat(&mut self) -> Result<()> {
        for _ in 0..900 {
            if self.core().phase() != BattlePhase::Entry {
                break;
            }
            self.step(None)?;
        }
        (self.core().phase() == BattlePhase::Combat).require("encounter did not complete entry")
    }

    fn install_menu_script(&mut self, source: &str) -> Result<()> {
        let candidate = scene_mut(self.app.world_mut())
            .sim
            .lifecycle
            .candidate_mut()
            .unwrap();
        candidate.set_menu_scripts(menu_script::fixture("scripts/menu/battle.sym", source)?);
        Ok(())
    }

    fn open_commands(&mut self, paranoid: bool) -> Result<()> {
        self.enter_combat()?;
        scene_mut(self.app.world_mut()).diagnostics = Diagnostics::new(paranoid);
        self.press(KeyCode::Tab)
    }

    fn enter_game_over(&mut self) -> Result<()> {
        // The lifecycle test owns defeat recognition and completion. This host
        // starts with that result and live music, then exercises the real transfer.
        let world = self.app.world_mut();
        let defeat_music = world
            .resource::<new_game::Session>()
            .data()
            .namespace
            .native_key::<resonance_content::music::Definition>(96)?;
        world
            .resource::<Playback>()
            .music(Some(defeat_music.clone()), 0)?;
        let gameplay_random = world
            .resource::<new_game::Session>()
            .events
            .world
            .gameplay_random;
        let scene = scene_mut(world);
        scene.sim.lifecycle.end_defeated(gameplay_random);
        self.step(None)?;
        let world = self.app.world();
        let field = self.session().field();
        observe!("transfer defeat to game over";
            world.contains_resource::<game_over::Active>(), "fatal transfer did not finish";
            field.events.tick() => self.field_tick;
            serde_json::to_value(&field.events.world.party)? => self.party;
            self.request.is_pending();
            !world.contains_resource::<Owner>();
            self.completions => 1;
            world.contains_resource::<Playback>();
            world.resource::<loading::Resident>().battle.load(Ordering::Acquire);
            self.sample_battle(1)? => (true, Some(defeat_music)), "defeat music";
        );
        let played = self.session().field().play_time.session();
        self.idle(40)?;
        assert!(self.request.is_pending());
        let field = self.session().field();
        observe!(field.events.tick() => self.field_tick, field.play_time.session() => played);
        Ok(())
    }

    fn choose(&mut self, title: bool) -> Result<()> {
        if title {
            self.step(Some(ArrowDown))?;
            self.step(None)?;
        }
        self.step(Some(Enter))?;
        observe!("confirm game-over choice"; self.sample_battle(1)?.1 => None, "music stopped";);
        self.idle(33)?;
        assert!(!self.request.is_pending());
        assert!(
            self.request
                .complete(resonance_events::battle::Outcome::Victory)
                .is_err()
        );
        assert!(!self.app.world().contains_resource::<new_game::Session>());
        Ok(())
    }

    fn wait_slots(&mut self) -> Result<()> {
        self.wait_for("load slot scan", |world| {
            !world.resource::<TitleMenu>().0.busy
                && !world.resource::<TitleMenu>().0.visible_slots_pending()
                && world
                    .get_resource::<crate::field_ui::MenuOverlay>()
                    .is_some_and(|art| art.ready(world.resource()))
        })
    }

    fn select_load(&mut self) -> Result<()> {
        self.enter_game_over()?;
        self.choose(false)?;
        self.wait_slots()?;
        let menu = &self.app.read_resource::<TitleMenu>().0;
        observe!("select first save slot";
            menu.script_frame().unwrap().value("menu::slots_state::row") => Some(0);
            matches!(menu.save_slot(0), Ok(resonance_game::menu::Slot::Saved { .. }));
        );
        Ok(())
    }

    fn press_each(&mut self, keys: &[KeyCode]) -> Result<()> {
        keys.iter().try_for_each(|&key| self.press(key))
    }

    fn press(&mut self, key: KeyCode) -> Result<()> {
        if self.app.world().contains_resource::<TitleMenu>() {
            self.wait_slots()?;
        }
        self.step(Some(key))?;
        self.step(None)
    }

    fn draw(&mut self, pass: Pass) -> Result<bool> {
        until(30, 1, "battle menu preparation timed out", || {
            let world = self.app.world_mut();
            // Publish loaded images before borrowing the rendering resources.
            world.run_schedule(PreUpdate);
            let time = HudTime {
                tick: world.resource::<crate::Clock>().0.tick(),
                ..default()
            };
            let (ready, result) = world.resource_scope(|world, mut owner: Mut<Owner>| {
                let scene = owner.scene_mut().expect("battle scene missing");
                scene.hud.prepare(&mut world.commands(), default());
                world.flush();
                let mut queue = bevy::ecs::world::CommandQueue::default();
                let commands = &mut Commands::new(&mut queue, world);
                let result = match pass {
                    Hud => render_hud(
                        scene,
                        prediction::Draw::from_time(time),
                        commands,
                        world.resource(),
                        world.resource(),
                    ),
                    Pass::Page => {
                        render_menu(scene, time, commands, world.resource(), world.resource())
                    }
                    Strip => {
                        scene.hud.windows.clear_page(commands);
                        render_command_strip(scene, default()).map(|_| false)
                    }
                };
                // Publish even a failed pass so no stale command geometry remains.
                let published = scene.hud.publish(commands);
                let result = result.and_then(|shown| published.map(|()| shown));
                queue.apply(world);
                Self::finish_draws(world);
                (scene.menu_ready, result)
            });
            let visible = result?;
            Ok((ready || !visible).then_some(visible))
        })
    }

    fn assert_menu_memory(&self) {
        let memory = self.app.read_resource::<MenuMemory>();
        assert_eq!(memory.ui.get("menu::battle_state::character", -1), 2);
        assert_eq!(memory.ui.get("menu::unison_state::slot", -1), 3);
    }

    fn assert_game_over_closed(&self) {
        let world = self.app.world();
        assert!(!world.contains_resource::<game_over::Active>());
        assert!(!world.contains_resource::<TitleMenu>());
        assert!(!world.contains_resource::<Playback>());
        let resident = world.resource::<loading::Resident>();
        assert!(!resident.battle.load(Ordering::Acquire));
    }

    fn assert_title(&mut self, selected: usize) -> Result<()> {
        self.assert_game_over_closed();
        self.assert_menu_memory();
        let world = self.app.world_mut();
        let mut roots = world.query_filtered::<Entity, With<crate::scene::PartRoot>>();
        let ui = world.resource::<saves::title::Selector>().ui();
        observe!(format_args!("title row {selected}");
            !world.contains_resource::<new_game::Session>();
            world.resource::<crate::Events>().0.tick() => 0;
            world.component::<Visibility>(self.title_root) => &Visibility::Inherited;
            roots.iter(world).collect::<Vec<_>>() => [self.title_root];
            world.contains_resource::<game_over::Returning>();
            !world.resource::<crate::timing::Ready>().0;
            ui.get("menu::title_state::selected", -1) => selected as i32;
            ui.get("menu::title_state::opacity", -1) => 137;
            world.resource::<crate::Menu>().0.tick => 0;
        );
        world.resource_mut::<crate::Menu>().0.tick = 17;
        self.idle(5)?;
        observe!("title destination runs once"; self.app.read_resource::<crate::Menu>().0.tick => 17;);
        self.assert_audio_retired();
        Ok(())
    }
}

#[test]
#[ignore = "requires current cooked battle assets; CPU menu composition and pause ownership only"]
fn translucent_battle_pages_preserve_the_hud_and_pause_without_a_capture() -> Result<()> {
    let mut fixture = Fixture::new("menu-underlay")?;
    fixture.enter_combat()?;
    assert!(!fixture.draw(Hud)?);
    let ordinary_hud: Vec<_> = fixture.scene().hud.entities().collect();
    // Record combat layers before opening commands adds blinking menu ornaments.
    let underlay = fixture.visible_layers();
    assert!(!underlay.is_empty(), "combat HUD must be visible");
    {
        let scene = scene_mut(fixture.app.world_mut());
        let mut frame = scene.frame.clone();
        let target = frame
            .actors
            .iter()
            .position(|actor| actor.side == Side::Enemy)
            .context("scan needs an enemy")?;
        frame.cues = vec![resonance_battle::Cue::EnemyScanned {
            actor: actor_id(target),
        }];
        scene.hud.advance(&frame, true)?;
    }
    assert!(!fixture.draw(Hud)?);
    // Scan backgrounds use the same windows as submenus. The no-menu pass
    // must preserve the panel just drawn by the ordinary HUD.
    let scan_panel: Vec<_> = fixture
        .scene()
        .hud
        .entities()
        .filter(|entity| !ordinary_hud.contains(entity))
        .collect();
    assert!(!scan_panel.is_empty());
    assert!(scan_panel.iter().all(|&entity| fixture.visible(entity)));
    fixture.open_commands(true)?;
    assert!(fixture.command_script().unwrap().themed());
    let editor_tick = |fixture: &Fixture| {
        let owner = fixture.app.read_resource::<Owner>();
        owner.menu_editor().map(|(_, _, tick)| tick)
    };
    for right_presses in [0, 2] {
        for _ in 0..right_presses {
            fixture.press(ArrowRight)?;
        }
        assert!(!fixture.draw(Hud)?);
        fixture.press(Enter)?;
        assert!(fixture.draw(Hud)?);
        let tick = editor_tick(&fixture).context("missing battle editor clock")?;
        let combat_tick = fixture.core().ledger().combat_ticks;
        let actors = fixture.frame().actors.clone();
        // Several fixed updates can run without drawing. No capture fence may
        // block input, and the paused battle poses remain the menu background.
        fixture.idle(60)?;
        assert!(fixture.draw(Hud)?);
        assert!(editor_tick(&fixture).is_some_and(|next| next > tick));
        assert_eq!(fixture.core().ledger().combat_ticks, combat_tick);
        assert_eq!(fixture.frame().actors, actors);
        assert!(underlay.iter().all(|&entity| fixture.visible(entity)));
        let mut menu_layers = fixture.visible_layers();
        menu_layers.retain(|entity| !ordinary_hud.contains(entity));
        assert!(!menu_layers.is_empty());
        fixture.press(Escape)?;
        fixture.idle(40)?;
        assert!(!fixture.draw(Hud)?);
        assert!(editor_tick(&fixture).is_none());
        fixture.assert_hidden(&menu_layers);
    }
    Ok(())
}

#[test]
#[ignore = "requires cooked battle assets; CPU battle recorder and host shortcut ownership"]
fn battle_arte_recorder_owns_function_key_down_and_release_before_host_actions() -> Result<()> {
    for example in ["arte-bindings", "aster"] {
        check_recorder(example).with_context(|| format!("battle recorder in {example}"))?;
    }
    Ok(())
}

fn check_recorder(example: &str) -> Result<()> {
    use bevy::input::{
        ButtonState,
        keyboard::{Key, KeyboardInput},
    };
    use resonance_content::input::StandardAction;

    use crate::{input::HostInput, testing::Controls};
    use bevy::prelude::KeyCode::{F1, F3, F4, F6, F7, F8, F10};

    let mut learned = None;
    let mut fixture = Fixture::configured(
        "recorder-host-controls",
        &[Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../mods")
            .join(example)],
        |session| {
            // Teach the remembered character an arte before opening the recorder.
            let owner = session
                .data()
                .namespace
                .native_key::<resonance_content::characters::Entry>(3)
                .unwrap();
            let technique = session.data().characters[&owner]
                .allowed_techniques
                .first()
                .unwrap()
                .clone();
            let party = session.events.world.party.as_mut().unwrap();
            let index = party.member_index(&owner).unwrap();
            party.members[index]
                .training
                .techniques
                .insert(technique.clone());
            learned = Some(technique);
        },
        |_| {},
        |_| {},
    )?;
    fixture.open_commands(true)?;
    fixture.draw(Hud)?;
    fixture.press(Enter)?;
    fixture.draw(Pass::Page)?;
    if example == "aster" {
        let paused = fixture.core().ledger().combat_ticks;
        fixture.idle(181)?;
        fixture.draw(Pass::Page)?;
        let editor = fixture
            .candidate()
            .editor()
            .unwrap()
            .script_frame()
            .unwrap();
        assert!(matches!(editor.panel.as_deref(),
            Some([resonance_game::menu::script::Draw::Scene(scene)]) if scene.rect[2] >= 640.
        ));
        assert_eq!(fixture.core().ledger().combat_ticks, paused);
        fixture.press(Escape)?;
        assert_eq!(fixture.view(), View::Editor(Page::Tech));
    }
    fixture.press(Enter)?;
    assert_eq!(fixture.view(), View::Editor(Page::Tech));
    let page = fixture
        .candidate()
        .editor_roster(&[false; 4], fixture.core())?;
    let resonance_game::menu::techniques::Recording::Capturing { target, .. } = page.binding()
    else {
        panic!("expected chord capture");
    };
    assert_eq!(target.technique, learned.unwrap());

    let window = fixture
        .app
        .spawn_node((Window::default(), bevy::window::PrimaryWindow));
    fixture
        .app
        .init_resource::<crate::testing::Controls>()
        .add_message::<KeyboardInput>()
        .add_systems(
            PreUpdate,
            crate::testing::controls.in_set(crate::input::HostActions),
        );
    crate::input::install(&mut fixture.app);
    // A recorder can consume a key between two draws without a fixed tick.
    // The ordinary button sample stays identical, but the next script sees
    // a different chord. Verify reuse before the edit and a fresh branch after.
    let mut cache = field_view::Prediction::default();
    cache.reserve()?;
    cache.alpha = 0.5;
    let mut forecast = |fixture: &Fixture| {
        let world = fixture.app.world();
        let controls = &world.resource::<crate::input::Controls>().battle;
        let draw = prediction::Draw::sample(
            &mut cache,
            fixture.request.id(),
            fixture.scene(),
            controls,
            world.get_resource::<battle_audio::Playback>(),
            None,
        );
        assert!(draw.time.next.is_some());
        (cache.counts(), controls.peek(), fixture.scene().source.tick)
    };
    let (built, buttons, tick) = forecast(&fixture);
    assert_eq!(built, [1, 0]);
    assert_eq!(forecast(&fixture).0, [1, 1]);
    fixture
        .app
        .edit_resource::<ButtonInput<KeyCode>>()
        .press(F1);
    fixture.app.world_mut().run_schedule(PreUpdate);
    assert_eq!(forecast(&fixture), ([2, 1], buttons, tick));

    let send = |fixture: &mut Fixture, key_code, logical_key, state| {
        fixture.app.world_mut().write_message(KeyboardInput {
            key_code,
            logical_key,
            state,
            window,
            text: None,
            repeat: false,
        });
        fixture.step((state == ButtonState::Pressed).then_some(key_code))
    };
    let capturing = |fixture: &Fixture| {
        fixture
            .app
            .read_resource::<Owner>()
            .capturing_arte_binding()
    };
    for key_code in [F1, F3, F4, F6, F7, F8, F10] {
        if key_code != F1 {
            fixture.press(Enter)?; // Dismiss the previous protected-input error.
            fixture.draw(Pass::Page)?;
            fixture.press(Enter)?;
        }
        assert!(capturing(&fixture));
        for state in [ButtonState::Pressed, ButtonState::Released] {
            send(&mut fixture, key_code, Key::Character("test".into()), state)?;
            let world = fixture.app.world();
            let controls = world.resource::<Controls>();
            assert!(!controls.paused && !controls.skipping);
            assert_eq!(controls.speed, resonance_audio::playback::Speed::Normal);
            assert!(!world.resource::<Time<Virtual>>().is_paused());
            let host = world.resource::<HostInput>();
            assert!(!host.slow_motion);
            assert!(
                StandardAction::HOST
                    .into_iter()
                    .all(|action| !host.pressed(action))
            );
        }
        observe!(!capturing(&fixture), fixture.view() => View::Editor(Page::Tech));
        let editor = fixture
            .candidate()
            .editor_frame()
            .context("missing Tech layout")?;
        assert_eq!(
            editor.value("menu::tech_state::focus"),
            Some(if key_code == F10 { 2 } else { 3 })
        );
        fixture.draw(Pass::Page)?;
    }
    // The candidate's newly recorded arte overrides inspection even before commit.
    for state in [ButtonState::Pressed, ButtonState::Released] {
        send(&mut fixture, F10, Key::F10, state)?;
        let world = fixture.app.world();
        observe!(
            !world.resource::<HostInput>().slow_motion,
            world.resource::<Controls>().speed => resonance_audio::playback::Speed::Normal,
        );
    }
    // Once capture ends the same host handler can pause and resume.
    for paused in [true, false] {
        send(&mut fixture, F7, Key::F7, ButtonState::Pressed)?;
        assert_eq!(fixture.app.read_resource::<Controls>().paused, paused);
        fixture.step(None)?;
    }
    Ok(())
}

#[test]
#[ignore = "requires cooked field and battle assets; CPU menu composition and input only"]
fn linked_painter_uses_the_same_menu_canvas_from_main_and_battle() -> Result<()> {
    use crate::field_ui::{MenuDraws, MenuOverlay, UiCanvas};
    use resonance_events::input::Button;
    use resonance_game::menu::Menu;

    let layer = tempfile::tempdir()?;
    resonance_content::library::init_mod(layer.path())?;
    std::fs::create_dir_all(layer.path().join("menus/kit"))?;
    std::fs::create_dir_all(layer.path().join("scripts"))?;
    std::fs::write(
        layer.path().join("menus/kit/screen.jsonc"),
        r#"{"module":"kit","paint":"kit_paint","entries":{
            "menus/main":{"label":"tech","order":1},
            "menus/battle":{"label":"Kit","order":1}
        }}"#,
    )?;
    std::fs::write(
        layer.path().join("scripts/kit.sym"),
        r#"script menu;
        use game::page;
        use game::paint;
        use game::ui;
        pub task run() {
            while true {
                if !page::begin() {
                    page::paint();
                    paint::begin_scene("preview", 32, 32, 128, 128);
                    paint::member(game::party::formation_at(0), 64, 110, 0, paint::Pose::Idle, paint::Facing::Camera);
                    paint::end_scene();
                }
                await ui::next_tick();
            }
        }"#,
    )?;
    std::fs::write(
        layer.path().join("scripts/kit_paint.sym"),
        r#"script menu;
        use game::paint;
        use game::view;
        pub task run() {
            let mut x = 0;
            let context = game::ui::context();
            if view::frame().battle {
                let names = game::strategy::presets();
                let roster = game::tech::roster(0);
                let gear = game::party::equipment(game::party::Actor::BattleActor(0));
                if context.battle && context.has_party && context.has_data && std::text::length(names[0]) > 0
                    && roster.members == game::party::summary().members && gear.stats.max_hp > 0 {
                    x = 140;
                }
            } else {
                let link = game::ui::root_link(context.parent);
                let gems = game::ex_skill::gems();
                let info = view::ex_description(gems.skills[0]);
                if link.translated && std::text::length(info.name) > 0 {
                    x = 120;
                }
            }
            paint::quad(paint::Area::Rect(f32(x), 112.0, 16.0, 16.0), paint::Brush::Solid(1.0, 0.0, 0.0, 1.0), 0.0);
        }"#,
    )?;

    // Check geometry produced entirely by the linked paint program.
    let check = |world: &World, x: f32| {
        let report = world.resource::<MenuDraws>().0.lock().unwrap();
        let mut frame = crate::materials::GeometryFrame::default();
        for entity in &report.expected {
            for draw in world.get::<UiCanvas>(entity.id()).unwrap().draws().iter() {
                draw.append_to(&mut frame);
            }
        }
        frame.finish();
        assert!(
            frame
                .vertices
                .iter()
                .any(|v| v.position == [x - 320., 120., 0.] && v.color == [1., 0., 0., 1.])
        );
    };

    let mut fixture = Fixture::configured(
        "linked-paint",
        &[layer.path().into()],
        |_| {},
        |_| {},
        |_| {},
    )?;
    fixture.open_commands(true)?;
    fixture.press_each(&[ArrowDown, Enter])?;
    let candidate = fixture.candidate();
    let linked = candidate.linked_menu().context("missing battle link")?;
    let mut main = Menu::new(
        Page::Main,
        Some(resonance_game::Checkpoint::Field(fixture.saved.clone())),
        false,
    );
    main.resources = linked.resources.clone();
    let gem = main
        .resources
        .as_ref()
        .unwrap()
        .session
        .rules
        .ex_skills
        .gem_items[0]
        .clone();
    main.checkpoint
        .as_mut()
        .unwrap()
        .progress_mut()
        .party
        .items
        .insert(gem, 1);
    assert!(candidate.replaces_command_page());
    let owner = fixture.app.read_resource::<Owner>();
    let (editor, party, tick) = owner.menu_editor().context("missing editor preview")?;
    observe!(tick => owner.scene().unwrap().source.tick, editor.checkpoint.is_none());
    let [resonance_game::menu::script::Draw::Scene(scene)] =
        editor.script_frame().unwrap().commands.as_slice()
    else {
        anyhow::bail!("missing scene in battle editor");
    };
    observe!(scene.members[0].who => party.formation[0], fixture.draw(Hud)?);
    check(fixture.app.world(), 140.);
    main.prime_page()?;
    let row = main
        .main_entry_index("menus/kit")
        .context("missing Main link")?;
    main.ui.set("menu::main_state::selected", row as i32);
    main.step(resonance_game::field::FieldInput {
        pressed_buttons: [Button::Accept].into(),
        held_buttons: [Button::Accept].into(),
        ..Default::default()
    });
    if let Some(error) = main.take_failure() {
        return Err(error);
    }
    assert_eq!(main.script_key().unwrap().as_str(), "menus/kit");
    let world = fixture.app.world_mut();
    let files = world.resource::<new_game::Session>().files();
    let mut menu = MenuOverlay::load_with(
        |path| Ok(files.read(path)?.to_vec()),
        files.library().unwrap(),
        world.resource(),
        files.diagnostics(),
        world.resource(),
    )?;
    menu.render(
        Some(&main),
        0,
        Default::default(),
        None,
        &mut world.commands(),
    )?;
    world.flush();
    check(world, 120.);
    Ok(())
}

#[test]
#[ignore = "requires current cooked opening/title assets; CPU menu publication and input only"]
fn battle_menu_script_replaces_the_strip_and_reports_errors_once() -> Result<()> {
    let mut fixture = Fixture::new("battle-menu-script")?;
    fixture.install_menu_script(
        r#"script menu;
               use game::paint;
               use game::ui;
               use game::ui::Action;
               pub task run() {
                   while ui::action() != Action::Cancel {
                       if ui::action() == Action::Left {
                           paint::frame(0.0, 0.0, -1.0, 32.0, false, false, paint::WindowStyle::Normal);
                       }
                       paint::frame(48.0, 48.0, 144.0, 96.0, false, false, paint::WindowStyle::Normal);
                       await ui::next_tick();
                   }
               }"#,
    )?;
    fixture.open_commands(true)?;
    let command = fixture.command().unwrap();
    assert!(fixture.candidate().replaces_command_page());
    assert!(fixture.draw(Hud)?);
    fixture.press_each(&[ArrowRight, Enter])?;
    assert_eq!(fixture.command(), Some(command));
    fixture.press(Escape)?;
    assert!(fixture.command().is_none());
    assert!(fixture.command_script().is_none());

    // A runtime error closes this visit and is reported once by the live scene.
    fixture.open_commands(false)?;
    fixture.press(ArrowLeft)?;
    assert!(fixture.command().is_none());
    assert!(fixture.command_script().is_none());
    assert!(fixture.scene().diagnostics.entries().iter().any(|entry| {
        entry.scope == "battle menu script"
            && entry.message.contains("menu dimensions")
            && entry.occurrences == 1
    }));
    Ok(())
}

#[test]
#[ignore = "requires current cooked opening/title assets; CPU menu publication and input only"]
fn failed_battle_page_hides_stale_geometry_and_returns_input_to_commands() -> Result<()> {
    for paranoid in [false, true] {
        let mut fixture = Fixture::with_entry(&format!("menu-{paranoid}"), |entry| {
            let (_, data) = entry.fixture_inputs();
            for caption in Arc::make_mut(&mut Arc::make_mut(data).rules)
                .presentation
                .strategy
                .as_mut()
                .unwrap()
                .groups
                .iter_mut()
                .flatten()
                .flatten()
            {
                caption.description = vec!["Uncooked \u{10ffff}".into()];
            }
        })?;
        fixture.open_commands(paranoid)?;
        fixture.press_each(&[ArrowRight, ArrowRight, Enter])?;
        assert!(fixture.draw(Pass::Page)?);
        fixture.idle(20)?;
        observe!(fixture.draw(Pass::Page)?, fixture.view() => View::Editor(Page::Strategy));
        let visible = fixture.visible_layers();
        let before = serde_json::to_value(fixture.candidate().strategy_page().party)?;
        // Opening settings reveals an uncooked description.
        fixture.press(Enter)?;
        let result = fixture.draw(Pass::Page);
        assert_eq!(result.is_err(), paranoid);
        assert!(
            fixture.scene().diagnostics.entries().iter().any(|entry| {
                entry.scope == "battle menu page" && entry.message.contains("glyph")
            })
        );
        fixture.assert_hidden(&visible);
        if !paranoid {
            assert!(!result?);
            fixture.assert_strip();
            fixture.press_each(&[ArrowRight, Escape])?;
            observe!(
                fixture.command().is_none(),
                serde_json::to_value(fixture.candidate().strategy_page().party)? => before,
            );
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires current cooked opening/title assets; CPU selector geometry and input only"]
fn failed_item_selector_hides_previous_actor_and_recovers_input_by_policy() -> Result<()> {
    let selection = |fixture: &Fixture| {
        let View::Ally(actors, _) = fixture.view() else {
            panic!("expected ally picker")
        };
        let row = fixture
            .command_script()
            .unwrap()
            .value("menu::battle_state::actor")
            .unwrap_or(0);
        actors[row as usize].clone()
    };
    let party = |fixture: &Fixture| serde_json::to_value(fixture.candidate().persistent_party());
    for paranoid in [false, true] {
        let mut fixture = Fixture::with_entry(&format!("selector-{paranoid}"), |entry| {
            let (party, data) = entry.fixture_inputs();
            for (slot, name) in [Some("Actor A".into()), None].into_iter().enumerate() {
                let index = party.member_index(&party.formation[slot]).unwrap();
                party.members[index].name = name;
            }
            // Unsupported saved names get a fallback glyph. Authored names stay strict.
            Arc::make_mut(&mut Arc::make_mut(data).rules)
                .initial_names
                .insert(party.formation[1].clone(), "B\u{10ffff}".into());
            let item = data
                .namespace
                .native_key::<resonance_content::items::Entry>(2)
                .unwrap();
            party.items = [(item, 5)].into();
        })?;
        fixture.open_commands(paranoid)?;
        fixture.press_each(&[ArrowRight; 4])?;
        fixture.press_each(&[Enter; 2])?;
        assert!(fixture.draw(Pass::Page)?);
        fixture.idle(30)?;
        fixture.press(Enter)?;
        fixture.idle(30)?;
        fixture.draw(Strip)?;
        let first = selection(&fixture);
        assert_eq!(first.name, "Actor A");
        let visible = fixture.visible_layers();
        let before = party(&fixture)?;
        fixture.press(ArrowRight)?;
        let second = selection(&fixture);
        assert_ne!(second.actor, first.actor);
        assert_eq!(second.name, "B\u{10ffff}");
        let result = fixture.draw(Strip);
        assert_eq!(result.is_err(), paranoid);
        fixture.assert_hidden(&visible);
        let entries = fixture.scene().diagnostics.entries();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].scope, "battle command strip");
        assert!(fixture.core().pending_item().is_none());
        assert_eq!(party(&fixture)?, before);
        if !paranoid {
            result?;
            fixture.assert_strip();
            fixture.draw(Strip)?;
            // A new confirmation must reopen user selection, never consume a stale target.
            fixture.press(Enter)?;
            assert!(matches!(fixture.view(), View::User(..)));
            assert!(fixture.core().pending_item().is_none());
            fixture.press(ArrowLeft)?;
            fixture.draw(Strip)?;
            fixture.press(Enter)?;
            observe!(matches!(fixture.view(), View::Inventory(..)), party(&fixture)? => before);
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires current cooked opening/title assets; no GPU or audio device"]
fn fatal_completion_keeps_request_and_music_then_loads_a_new_field_once() -> Result<()> {
    let mut fixture = Fixture::new("load")?;
    fixture.select_load()?;
    fixture.press_each(&[Enter; 2])?;
    fixture.wait_for("saved field load", |world| {
        world.contains_resource::<new_game::Session>()
    })?;
    fixture.assert_game_over_closed();
    fixture.assert_audio_retired();
    let session = fixture.session();
    observe!("load replaces the field";
        session.field_key() => Some(&fixture.saved.field);
        serde_json::to_value(&session.field().events.world.party)? =>
            serde_json::to_value(Some(&fixture.saved.progress.party))?;
    );
    let tick = session.field().events.tick();
    fixture.idle(5)?;
    observe!("after the load";
        fixture.session().events.tick() => tick;
        !fixture.app.world().contains_resource::<game_over::Returning>();
        !fixture.request.is_pending();
    );
    fixture.assert_menu_memory();
    Ok(())
}

#[test]
#[ignore = "requires current cooked opening/title assets; no GPU or audio device"]
fn failed_fatal_load_stays_in_menu_and_cancel_restarts_title_once() -> Result<()> {
    let mut fixture = Fixture::new("failure")?;
    fixture.select_load()?;
    // The actual load re-reads and validates a file changed after slot scanning.
    std::fs::write(
        fixture.store.path(&SlotId::new("001")?),
        b"invalid checkpoint",
    )?;
    fixture.press_each(&[Enter; 2])?;
    fixture.wait_for("invalid load notice", |world| {
        world.resource::<TitleMenu>().0.notice.is_some()
    })?;
    let world = fixture.app.world();
    assert!(world.contains_resource::<game_over::Active>());
    assert!(!world.contains_resource::<new_game::Session>());
    assert!(!world.resource::<TitleMenu>().0.busy);
    for tick in 0..120 {
        if !fixture.app.world().contains_resource::<game_over::Active>() {
            break;
        }
        fixture.step((tick % 12 == 0).then_some(Escape))?;
    }
    fixture.assert_title(1)
}

#[test]
#[ignore = "requires current cooked opening/title assets; no GPU or audio device"]
fn fatal_quit_cancels_the_request_and_restarts_title_once() -> Result<()> {
    for saved in [true, false] {
        let mut fixture = Fixture::new("title")?;
        if !saved {
            std::fs::remove_file(fixture.store.path(&SlotId::new("001")?))?;
        }
        fixture.enter_game_over()?;
        fixture.choose(true)?;
        fixture.assert_title(usize::from(saved))?;
    }
    Ok(())
}

fn completed_white_fade(session: &mut new_game::Session) {
    session.events.world.fade = Some(resonance_events::Fade {
        start_tick: 0,
        duration: 0,
        from: 255.,
        to: 255.,
        white: true,
    });
}

resonance_content::scenarios! {
    "requires current cooked opening/title assets; no GPU or audio device";
    setup {}
    battle_activation_retains_the_white_field_cover_without_a_shatter {
        let fixture = Fixture::configured("white-entry", &[], completed_white_fade, |_| {}, |_| {})?;
        let scene = fixture.scene();
        let mut frame = scene.sim.core.snapshot();
        scene.sim.lifecycle.apply_view(&mut frame)?;
        let fade = frame
            .event_fade
            .context("battle activation lost the cover")?;
        observe!((fade.color, fade.alpha) => ([255; 3], 255), fixture.request.is_pending());
    }

    shatter_releases_the_camera_on_a_fixed_update_without_a_render {
        for ready_on in [3, 26] {
            check_camera_release(ready_on)?;
        }
    }
}

fn check_camera_release(ready_on: u32) -> Result<()> {
    let mut fixture = Fixture::configured(
        "shatter-reveal",
        &[],
        completed_white_fade,
        |_| {},
        |world| {
            world.insert_resource(transition::State::captured_for_test());
        },
    )?;
    fixture
        .app
        .init_resource::<crate::boot::Playback>()
        .init_resource::<crate::movie::Playback>()
        .add_systems(
            FixedUpdate,
            crate::timing::advance_clock.in_set(crate::timing::Tick::Clock),
        );
    let world = fixture.app.world_mut();
    world
        .resource::<loading::Resident>()
        .active
        .store(false, Ordering::Release);
    {
        let scene = scene_mut(world);
        scene.state = SceneState::Activating;
        if scene.sim.feedback.entry_voice.is_none() {
            let taunt = scene.sim.feedback.resources.actors[0]
                .taunt
                .context("fixture has no battle voice")?;
            scene.sim.feedback.entry_voice = Some((actor_id(0), taunt));
        }
    }
    let initial = world.resource::<crate::Clock>().0.tick();
    let played = world.resource::<new_game::Session>().play_time.total();
    // Slow preparation holds the stationary cracks, then runs the same opening.
    let extra_wait = ready_on.saturating_sub(23);
    let mut previous_focus = 0.;
    for tick in 1..=82 + extra_wait {
        let age = if tick < ready_on {
            tick.min(22)
        } else {
            tick - extra_wait
        };
        if tick == ready_on {
            world.resource_scope(|world, mut shatter: Mut<transition::State>| {
                shatter.start_shatter(scene_mut(world));
            });
        }
        world.run_schedule(FixedUpdate);
        let shatter = world.resource::<transition::State>();
        let owner = world.resource::<Owner>();
        let scene = owner.scene().unwrap();
        let frame = &scene.frame;
        let battle_update = age.saturating_sub(22);
        observe!(format_args!("shatter tick {tick}, age {age}, ready on {ready_on}");
            world.resource::<crate::Clock>().0.tick() - initial => age;
            world.resource::<new_game::Session>().play_time.total() - played => u64::from(age);
            owner.view_ready() => tick >= ready_on;
            owner.presenting() => tick >= ready_on && age >= 22;
            scene.source.tick => battle_update;
            frame.event_fade.is_none(), "unexpected entry cover";
            frame.update => u64::from(battle_update);
            scene.failure.is_none();
            scene.sim.feedback.entry_voice.is_some() => tick < ready_on;
            shatter.entry_voice.is_some() => tick >= ready_on && age <= 56;
            shatter.finished() => battle_update == 60;
            scene.sim.core.ledger().combat_ticks => u32::from(battle_update == 60);
        );
        let focus = frame.camera.context("opening frame has no camera")?.focus[0];
        if (1..=59).contains(&battle_update) {
            assert!(focus < previous_focus, "camera held at shatter age {age}");
        }
        previous_focus = focus;
    }
    Ok(())
}

#[test]
#[ignore = "requires current cooked opening/title assets; no GPU or audio device"]
fn field_motor_stays_silent_from_battle_entry_through_retirement() -> Result<()> {
    use bevy::input::gamepad::GamepadRumbleRequest::{self, Add, Stop};
    use resonance_events::rumble::Rumble;
    let mut fixture = Fixture::new("motor-handoff")?;
    let app = &mut fixture.app;
    app.insert_resource(crate::display::OutputStage::Scanout)
        .init_resource::<Time>()
        .init_resource::<Time<Fixed>>()
        .init_resource::<rumble::State>()
        .add_message::<GamepadRumbleRequest>();
    let pad = app.spawn_node(Gamepad::default());
    let world = app.world_mut();
    let owner = world.remove_resource::<Owner>().unwrap();
    let resident = world.resource::<loading::Resident>().clone();
    resident.battle.store(false, Ordering::Release);
    {
        let mut session = world.resource_mut::<new_game::Session>();
        let field = &mut session.events.world;
        field.party.as_mut().unwrap().settings.preferences.rumble = true;
        field.rumble = Some(Rumble::new(0, -1, false, field.tick).unwrap());
    }
    let mut schedule = Schedule::default();
    schedule.add_systems(rumble::present);
    let mut present = |world: &mut World| {
        schedule.run(world);
        world
            .resource_mut::<Messages<GamepadRumbleRequest>>()
            .drain()
            .collect::<Vec<_>>()
    };
    assert!(matches!(&present(world)[..], [Add { gamepad, .. }] if *gamepad == pad));
    assert!(present(world).is_empty());
    // The field's request has already been taken. Its rumble is retained and
    // its clock suspended throughout the battle and any game-over transition.
    resident.battle.store(true, Ordering::Release);
    world.insert_resource(owner);
    scene_mut(world).state = SceneState::Activating;
    assert!(matches!(&present(world)[..], [Stop { gamepad }] if *gamepad == pad));
    scene_mut(world).state = SceneState::Active;
    assert!(present(world).is_empty());
    world.remove_resource::<Owner>();
    assert!(present(world).is_empty());
    resident.battle.store(false, Ordering::Release);
    assert!(matches!(&present(world)[..], [Add { gamepad, .. }] if *gamepad == pad));
    Ok(())
}

#[test]
#[ignore = "requires current cooked opening/title assets; no GPU or audio device"]
fn invalid_battle_music_keeps_field_audio_and_state() -> Result<()> {
    let mut fixture = Fixture::new("music-failure")?;
    let random_before = fixture.session().field().events.world.gameplay_random;
    let mut owner = fixture.app.world_mut().remove_resource::<Owner>().unwrap();
    let playback = fixture
        .app
        .world_mut()
        .remove_resource::<Playback>()
        .unwrap();
    playback.finish(&mut fixture.app.edit_resource(), true)?;
    let field_music = fixture.sample_battle(1)?;
    assert!(!field_music.0);
    let scene = owner.scene_mut().unwrap();
    scene.music = resonance_content::music::Key::new("audio/music/missing")?;
    assert!(begin_audio(fixture.app.world_mut(), scene).is_err());
    assert!(!fixture.app.world().contains_resource::<Playback>());
    retire(fixture.app.world_mut(), owner, true);
    assert!(!fixture.app.world().contains_resource::<Playback>());
    assert_eq!(fixture.sample_battle(1)?, field_music);
    let session = fixture.session();
    observe!(
        session.field().events.tick() => fixture.field_tick,
        session.field().events.world.gameplay_random => random_before,
        serde_json::to_value(&session.field().events.world.party)? => fixture.party,
        fixture.request.is_pending(),
    );
    Ok(())
}

#[test]
#[ignore = "requires freshly cooked battle assets; CPU prediction and model/particle publication only"]
fn demon_fang_predicts_weapon_trails_without_changing_committed_battle() -> Result<()> {
    use crate::battle::fixtures::emitted;
    let mut fixture = Fixture::new("demon-fang-attachment")?;
    fixture.enter_combat()?;
    let demon_fang = native_technique(
        &fixture.session().files(),
        symphonia_constants::TechniqueId::DemonFangLloyd,
    )?;
    let actor = actor_id(0);
    {
        let core = &mut scene_mut(fixture.app.world_mut()).sim.core;
        core.record_technique_acquisition(actor, demon_fang)?;
        let action = core
            .prepared_technique(actor, demon_fang)
            .context("Demon Fang was not prepared")?
            .action;
        core.set_control_mode(actor, resonance_battle::Control::Auto)?;
        core.queue_technique(actor, action)?
            .require("Demon Fang was not queued")?;
    }
    let mut measurements = crate::test_support::PredictionMeasurements::new()?;
    let initial_uses = fixture.core().technique_uses(actor, demon_fang).unwrap();
    let mut sampled_swing = false;
    for _ in 0..120 {
        let scene = fixture.scene();
        let input = fixture
            .app
            .read_resource::<crate::input::Controls>()
            .battle
            .peek();
        let before = scene.sim.core.snapshot();
        let random = scene.sim.core.random_state();
        let visit = super::Visit::new(scene, input, VoiceActivity::default());
        let (branch, sources) = measurements.measure(|storage| {
            storage.branch(|sources| prediction::Branch::predict(scene, &visit, sources))
        })?;
        let mut branch = branch.context("Demon Fang prediction")?;
        let predicted = &branch.next;
        assert_eq!(scene.sim.core.snapshot(), before);
        assert_eq!(scene.sim.core.random_state(), random);
        assert!(sources.sources_unchanged());
        let from = &scene.frame;
        if let Some(slot) = emitted!(from,
            resonance_battle::Cue::WeaponTrail { actor: owner, slot, duration, .. }
                if *owner == actor && duration.apply(0) > 0 => *slot
        )
        .next()
        {
            let tip = |f: &BattleFrame| -> Result<Vec3> {
                let sword = f
                    .weapons
                    .iter()
                    .find(|w| w.owner == actor && w.slot == Some(slot) && w.visible)
                    .context("Demon Fang ribbon has no sword")?;
                sword
                    .attachment
                    .is_some()
                    .require("Demon Fang sword lost its attachment")?;
                let bone = sword.bones.last().context("Demon Fang sword has no tip")?;
                Ok(
                    (Mat4::from_cols_array_2d(&sword.world) * Mat4::from_cols_array_2d(bone))
                        .transform_point3(Vec3::ZERO),
                )
            };
            let (a, b) = (tip(from)?, tip(&predicted.frame)?);
            let travel = a.distance(b);
            if travel > 0.02 {
                let frame = branch.blend.sample(from, &predicted.frame, 0.5);
                let mid = tip(frame)?;
                assert!(
                    [a, b]
                        .iter()
                        .all(|end| (0.005..travel).contains(&mid.distance(*end))),
                    "Demon Fang tip at the ribbon cue: {a:?}, {mid:?}, {b:?}"
                );
                sampled_swing = true;
            }
        }
        fixture.step(None)?;
        assert_eq!(predicted.frame, *fixture.frame());
        assert_eq!(predicted.frame.particles, fixture.frame().particles);
    }
    assert!(
        fixture.core().technique_uses(actor, demon_fang).unwrap() > initial_uses,
        "Demon Fang did not execute: clock {:?}, activity {:?}",
        fixture.frame().clock,
        fixture.core().activity(actor)
    );
    sampled_swing.require("Demon Fang did not sample a moving sword during its ribbon cue")?;
    measurements.report("Battle arena 13");
    Ok(())
}
