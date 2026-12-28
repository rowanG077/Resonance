//! A skit in isolation, using the same selected assets, event VM and canvas
//! renderer as a conversation reached from the field.
use super::*;
use crate::{display, field_audio::preview as audio, new_game::PreparedSkit};
use bevy::image::CompressedImageFormats;
use resonance_content::{input_prompts, library::Library, skit::document::Key};
use resonance_events::EventRuntime;
use resonance_game::{
    clock::UPDATE_STEP,
    skit::{Input, Playback},
};
use std::{path::PathBuf, time::Duration};

struct Source {
    root: PathBuf,
    mods: Vec<PathBuf>,
    key: Key,
}

struct Stage {
    prepared: PreparedSkit,
    parent: EventRuntime,
    playback: Playback,
    finished: bool,
    history: BTreeMap<u32, Input>,
    font: BitmapFont,
    spec: Arc<DialogueArt>,
    dialogue: DialogueOverlay,
    inputs: crate::input_icons::Prepared,
    art: Artwork,
}

impl Source {
    fn load(&self, images: &mut Assets<Image>, materials: &mut Assets<Surface>) -> Result<Stage> {
        let library = Library::open_paths(&self.root, &self.mods)?;
        let (prepared, files) = PreparedSkit::preview(&library, &self.key)?;
        let (parent, playback) = start(&prepared)?;
        let (spec, font) = DialogueArt::select(&library, |path| files.read(path))?;
        let formats = CompressedImageFormats::NONE;
        let dialogue = DialogueOverlay::load(&spec, font, &files, materials, images, formats)?;
        let atlas = files.document_arc::<input_prompts::Atlas>(input_prompts::MANIFEST_PATH)?;
        let image = images.add(ui_image(
            input_prompts::IMAGE_PATH,
            atlas.size,
            false,
            formats,
            &|path| Ok(files.read(path)?.to_vec()),
        )?);
        let inputs = crate::input_icons::Prepared { atlas, image };
        let mut art = Artwork::new(materials, &dialogue.surfaces[FONT_ATLAS], images);
        // Own fresh handles on every reload, even when only a texture changed.
        for (&id, pose) in &portrait_catalog(&playback)?.portraits {
            let mut sources = Vec::new();
            for cutout in &pose.images {
                sources.push(images.add(ui_image(
                    &cutout.image,
                    cutout.size,
                    false,
                    formats,
                    &|path| Ok(prepared.files.read(path)?.to_vec()),
                )?));
            }
            art.images.insert(id, sources.into());
        }
        Ok(Stage {
            prepared,
            parent,
            playback,
            finished: false,
            history: BTreeMap::new(),
            font: font.clone(),
            spec,
            dialogue,
            inputs,
            art,
        })
    }
}

fn start(prepared: &PreparedSkit) -> Result<(EventRuntime, Playback)> {
    let mut parent = prepared.prepared.preview_parent()?;
    let mut playback = Playback::start(&prepared.prepared, &mut parent, true, true, None)?;
    prepared
        .audio
        .install_voice_clocks(&mut playback.events.world);
    Ok((parent, playback))
}

impl Stage {
    fn tick(&self) -> u32 {
        self.playback.events.tick()
    }

    fn inspect(&self) -> Result<()> {
        let catalog = portrait_catalog(&self.playback)?;
        let scene = self
            .playback
            .events
            .world
            .skit
            .as_ref()
            .context("missing skit scene")?;
        info!("{} · tick {}", self.playback.key, self.tick());
        for (slot, actor) in &scene.portraits {
            let key = catalog.portrait_catalogue.key(actor.resource as usize)?;
            let pose = &catalog.portraits[&actor.resource];
            let mut description = format!("Slot {slot} · {key} at {:?}", actor.drawn_position);
            if let Some(id) = actor.timeline {
                description.push_str(&format!(" · recipe {id}"));
            }
            if let Some((name, _, _)) = &actor.track {
                description.push_str(&format!(" · track {name}"));
            }
            // Read the displayed canvas, including manual edits. Use logical
            // coordinates so these positions can go straight into layer().
            let runs = pixel_runs(
                pose.size,
                &actor.tiles,
                |i| pose.images.get(i).map(|p| p.size),
                [1; 2],
                [1; 2],
            )?;
            let layers: BTreeSet<_> = runs
                .iter()
                .map(|run| {
                    let offset: [i64; 2] =
                        std::array::from_fn(|i| i64::from(run.to[i]) - i64::from(run.from[i]));
                    (run.image, offset)
                })
                .collect();
            for (image, [x, y]) in layers {
                let cutout = &pose.images[image];
                description.push_str(&format!(
                    "\n  {} at [{x}, {y}]  {}",
                    cutout.name, cutout.image
                ));
            }
            info!("{description}");
        }
        Ok(())
    }

    fn restart(&mut self) -> Result<()> {
        (self.parent, self.playback) = start(&self.prepared)?;
        self.finished = false;
        self.dialogue.choice_trail = default();
        Ok(())
    }

    fn step(&mut self) -> Result<()> {
        let tick = self.tick();
        let input = self.history.get(&tick).copied().unwrap_or_default();
        self.finished = self.playback.step(&mut self.parent, input)?;
        ensure!(
            self.finished || self.tick() > tick,
            "skit is waiting for a service outside the preview"
        );
        Ok(())
    }

    fn draw_dialogue(
        &mut self,
        resolution: crate::Resolution,
        commands: &mut Commands,
        materials: &mut Assets<Surface>,
    ) -> Result<()> {
        let d = &mut self.dialogue;
        if self.playback.dialogue.is_empty() {
            d.hide(commands);
            return Ok(());
        }
        d.prepare(commands, materials);
        let world = &self.playback.events.world;
        DialogueDraw {
            resolution,
            attached_positions: &BTreeMap::new(),
            font: &self.font,
            spec: &self.spec,
            images: &d.images,
            layers: &mut d.layers,
            head_heights: &mut d.head_heights,
            choice_trail: &mut d.choice_trail,
            ui: DialogueUi::Standalone(&self.inputs),
        }
        .render(
            world,
            &self.playback.dialogue,
            DialogueCamera::field(world),
            None,
            world.tick,
            &BTreeMap::new(),
            commands,
            materials,
        )
    }

    // Replay the captured script, including its timers and persistent tile
    // writes. No source or save file is reopened when scrubbing backwards.
    fn seek(&mut self, to: u32) -> Result<()> {
        if self.tick() > to {
            self.restart()?;
        }
        while self.tick() < to && !self.finished {
            self.step()?;
            self.parent.world.audio_commands.clear();
        }
        Ok(())
    }
}

#[derive(Resource)]
struct Player {
    source: Source,
    stage: Stage,
    paused: bool,
    elapsed: Duration,
    skip_delta: bool,
}

pub fn preview_skit(root: PathBuf, mods: Vec<PathBuf>, key: String, silent: bool) -> Result<()> {
    let source = Source {
        root,
        mods,
        key: Key::new(key)?,
    };
    let mut app = App::new();
    display::preview_window(&mut app);
    super::install(&mut app);
    let stage = app
        .world_mut()
        .resource_scope(|world, mut images: Mut<Assets<Image>>| {
            source.load(&mut images, &mut world.resource_mut::<Assets<Surface>>())
        })?;
    audio::install(&mut app, silent)?;
    app.insert_resource(Player {
        source,
        stage,
        paused: false,
        elapsed: Duration::ZERO,
        skip_delta: true,
    })
    .add_systems(
        Startup,
        |mut commands: Commands, targets: Res<display::Targets>| {
            targets.spawn_ui(&mut commands, Camera::default());
        },
    )
    .add_systems(Update, play);
    ensure!(app.run() == AppExit::Success, "skit preview stopped");
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn play(
    player: ResMut<Player>,
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
    mut window: Single<&mut Window>,
    mut commands: Commands,
    display: Res<display::Display>,
    server: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<Surface>>,
    mut audio: ResMut<audio::Player>,
    mut exit: MessageWriter<AppExit>,
) {
    if keys.just_pressed(KeyCode::Escape) {
        exit.write(AppExit::Success);
        return;
    }
    // Paused layers stay on screen. Leave a failed reload's diagnostic
    // visible until the author interacts with the preview again.
    if player.paused && keys.get_just_pressed().next().is_none() && !display.is_changed() {
        return;
    }
    let player = player.into_inner();
    let result = (|| -> Result<()> {
        let delta = if std::mem::take(&mut player.skip_delta) {
            Duration::ZERO
        } else {
            time.delta()
        };
        if keys.just_pressed(KeyCode::Space) {
            player.paused = !player.paused;
        }
        if keys.just_pressed(KeyCode::KeyI) {
            player.paused = true;
            player.stage.inspect()?;
        }
        let input = Input {
            confirm: keys.just_pressed(KeyCode::Enter),
            cancel: keys.just_pressed(KeyCode::Backspace),
            direction: i8::from(keys.just_pressed(KeyCode::ArrowDown))
                - i8::from(keys.just_pressed(KeyCode::ArrowUp)),
            ..default()
        };
        let decision = input.confirm || input.cancel || input.direction != 0;
        if decision {
            let tick = player.stage.tick();
            // A new decision replaces any branch recorded beyond this tick.
            let _ = player.stage.history.split_off(&tick);
            player.stage.history.insert(tick, input);
        }
        if keys.just_pressed(KeyCode::KeyR) {
            player.skip_delta = true;
            audio.stop();
            let mut next = player.source.load(&mut images, &mut materials)?;
            if player.paused {
                next.history = player.stage.history.clone();
                next.seek(player.stage.tick())?;
            }
            for layer in player.stage.art.layers.iter().chain(&player.stage.art.warm) {
                commands.entity(layer.entity).despawn();
            }
            for entity in player.stage.dialogue.entities() {
                commands.entity(entity).despawn();
            }
            player.stage = next;
            player.elapsed = Duration::ZERO;
        } else if keys.just_pressed(KeyCode::Home) {
            audio.stop();
            player.stage.history.clear();
            player.stage.restart()?;
            player.elapsed = Duration::ZERO;
        } else if keys.just_pressed(KeyCode::ArrowLeft)
            || keys.just_pressed(KeyCode::ArrowRight)
            || (player.paused && decision)
        {
            audio.stop();
            player.paused = true;
            player.elapsed = Duration::ZERO;
            let tick = player.stage.tick();
            player
                .stage
                .seek(if keys.just_pressed(KeyCode::ArrowLeft) {
                    tick.saturating_sub(1)
                } else {
                    tick + 1
                })?;
        } else if !player.paused {
            player.elapsed += delta;
            while player.elapsed >= UPDATE_STEP {
                player.elapsed -= UPDATE_STEP;
                if player.stage.finished {
                    audio.stop();
                    player.stage.history.clear();
                    player.stage.restart()?;
                } else {
                    player.stage.step()?;
                }
            }
        }
        let stage = &mut player.stage;
        audio.update(
            &mut stage.prepared,
            &mut stage.parent.world.audio_commands,
            player.paused,
        )?;
        stage.art.prepare(&mut commands);
        stage.art.render(
            Some(&stage.playback),
            None,
            &stage.font,
            display.0,
            &mut commands,
            &mut images,
            &mut materials,
            &server,
        )?;
        stage.draw_dialogue(display.0, &mut commands, &mut materials)?;
        let status = if player.paused { "Paused" } else { "Playing" };
        window.title = format!(
            "{} · {status} · tick {} · Space pause · ←/→ step · R reload · I inspect · Home restart · ↑/↓ select · Enter confirm",
            player.source.key,
            stage.tick()
        );
        Ok(())
    })();
    if let Err(error) = result {
        error!("Skit preview: {error:#}");
        audio.stop();
        player.paused = true;
        window.title = format!("Skit preview · {error:#} · R reload");
    }
}
