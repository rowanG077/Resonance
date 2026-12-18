//! A standalone particle stage. Use the same effect timeline, geometry and
//! materials as an encounter, without loading a battle, title or player data.
use super::{ActorOrder, AssetsForView, LAYER, Part, RenderInstances, effects, model_particles};
use crate::{Resolution, materials::GeometryMesh, scene::SampledImages};
use anyhow::{Result, ensure};
use bevy::{
    asset::io::{AssetSourceBuilder, memory::MemoryAssetReader},
    camera::{RenderTarget, visibility::RenderLayers},
    image::{CompressedImageFormats, ImageLoaderSettings, ImageSampler},
    prelude::*,
};
use resonance_battle::{
    Activity, Actor, ActorFrame, ActorId, BattleFrame, Cue, EffectAppearance, EffectRequest,
    Effects, EquipmentAttributes, Side,
};
use resonance_content::{
    battle_effect::document, diagnostics::Diagnostics, library::Library,
    model_preview::document::TOON_RAMP, preparation::ASSET_LIMIT, prepared::Files,
};
use resonance_game::battle::encounter;
use std::{path::PathBuf, sync::Arc, time::Duration};

struct Source {
    root: PathBuf,
    mods: Vec<PathBuf>,
    key: String,
    meshes: MemoryAssetReader,
    revision: u64,
}

struct Stage {
    initial: Effects,
    playing: Effects,
    draws: effects::Effects,
    models: model_particles::Pool,
    toon: Handle<Image>,
    frame: BattleFrame,
    request: EffectRequest,
    tick: u32,
    gap: u32,
}

impl Source {
    fn load(&mut self, images: &mut Assets<Image>, server: &AssetServer) -> Result<Stage> {
        // The last request is either fully loaded or superseded. Never reuse
        // Bevy's GLB or labeled mesh handles, even after a partial failure.
        self.meshes
            .root
            .remove_dir(self.revision.to_string().as_ref());
        self.revision += 1;
        let diagnostics = Diagnostics::new(true);
        let mut files = Library::open_paths(&self.root, &self.mods)?.snapshot();
        let path = format!("{}/effect.jsonc", self.key);
        let source = Arc::new(document::capture(&mut files, &path, &diagnostics, &|| {
            false
        })?);
        let lit = source
            .actors
            .iter()
            .any(|a| a.model_visual().is_ok_and(|v| v.lit));
        if lit {
            files.read(TOON_RAMP, ASSET_LIMIT)?;
        }
        let files = Files::from_snapshot(files, || false, diagnostics.clone())?;
        let (bank, render, templates) = encounter::preview_effect(&files, &source)?;
        let appearance = EffectAppearance {
            resource: render.resource,
            member: 0,
        };
        let initial = Effects::new(vec![bank], None, 1, diagnostics.clone())?;
        let mut image = |path: &str| -> Result<_> {
            let settings = ImageLoaderSettings {
                sampler: ImageSampler::linear(),
                ..default()
            };
            Ok(images.add(crate::texture::decode(
                path,
                &settings,
                CompressedImageFormats::NONE,
                files.read(path)?.to_vec(),
            )?))
        };
        let draws = effects::Effects::load_with(vec![render], None, diagnostics, &mut image)?;
        let toon = if lit { image(TOON_RAMP)? } else { default() };
        let mut models = model_particles::Pool::default();
        for model in templates {
            let RenderInstances::Particles(offsets) = model.instances else {
                anyhow::bail!("effect preview requires particle models");
            };
            let mut parts = Vec::new();
            for spec in model.parts {
                let path = format!("{}/{}", self.revision, spec.scene.mesh);
                self.meshes
                    .root
                    .insert_asset(path.as_ref(), files.read(&spec.scene.mesh)?.to_vec());
                let gltf = server.load(format!("effect://{path}"));
                let textures = spec
                    .scene
                    .textures
                    .iter()
                    .map(|p| image(p))
                    .collect::<Result<_>>()?;
                parts.push(Part::unbound(spec.into(), gltf, textures));
            }
            models.load(model.resource, parts, offsets, model.suppressed_nodes)?;
        }
        let state = Actor::new(
            Side::Party,
            default(),
            EquipmentAttributes::new(100, 10, default()),
        );
        let actor = ActorId::from_index(0)?;
        let frame = BattleFrame {
            actors: vec![ActorFrame {
                effect_center: state.effect_origin(),
                state,
                activity: Activity::Idle,
                paralysis_recoil: false,
                normal_landing_attack: false,
                cast_releasing: false,
                cast_target: None,
                stun_remaining: 0,
                stun_struggling: false,
            }],
            ..default()
        };
        Ok(Stage {
            playing: initial.clone(),
            initial,
            draws,
            models,
            toon,
            frame,
            tick: 0,
            gap: 0,
            request: EffectRequest {
                owner: actor,
                target: actor,
                appearance,
                origin: [0.; 3],
                heading: 0.,
                follow: None,
                scale: 1.,
                tint: default(),
            },
        })
    }
}

impl Stage {
    fn despawn(self, commands: &mut Commands) {
        self.draws.despawn(commands);
        self.models.despawn(commands);
    }

    fn front_view(&self) -> Vec3 {
        if self.models.stats().templates > 0 {
            Vec3::new(0., 130., 3600.)
        } else {
            Vec3::new(0., 40., 900.)
        }
    }

    fn seek(&mut self, to: u32) -> Result<()> {
        if self.tick > to {
            self.playing = self.initial.clone();
            self.tick = 0;
            self.gap = 0;
        }
        while self.tick < to {
            if self.tick == 0 {
                self.frame.cues.push(Cue::Effect(self.request.clone()));
            }
            self.frame.update = u64::from(self.tick);
            let result = self.playing.advance(&self.frame, false);
            self.frame.cues.clear();
            result?;
            self.tick += 1;
            if self.playing.is_idle() {
                self.gap += 1;
            }
        }
        Ok(())
    }
}

#[derive(Resource)]
struct Player {
    source: Source,
    stage: Stage,
    reload: Option<Stage>,
    paused: bool,
    elapsed: Duration,
    skip_delta: bool,
    view_offset: Vec3,
}

pub fn preview_effect(root: PathBuf, mods: Vec<PathBuf>, key: String) -> Result<()> {
    let meshes = MemoryAssetReader::default();
    let mut source = Source {
        root,
        mods,
        key,
        meshes: meshes.clone(),
        revision: 0,
    };
    let mut app = App::new();
    app.register_asset_source(
        "effect",
        AssetSourceBuilder::new(move || Box::new(meshes.clone())),
    );
    let size = Resolution {
        width: 960,
        height: 720,
    };
    let mut window = crate::display::window(size);
    window.present_mode = bevy::window::PresentMode::AutoVsync;
    let renderer = crate::renderer::plugin(&mut app, false);
    app.add_plugins(
        crate::render_plugins(renderer)
            .set(WindowPlugin {
                primary_window: Some(window),
                ..default()
            })
            .disable::<bevy::log::LogPlugin>()
            .disable::<bevy::gilrs::GilrsPlugin>(),
    )
    .add_plugins((
        crate::materials::install,
        crate::install_surface_material,
        crate::anti_aliasing::AntiAliasingPlugin,
        crate::battle::configure_publication,
    ))
    .init_resource::<GeometryMesh>()
    .insert_resource(crate::display::Display(size))
    .insert_resource(ClearColor(Color::srgb(0.055, 0.075, 0.12)));
    let server = app.world().resource::<AssetServer>().clone();
    let stage = source.load(
        &mut app.world_mut().resource_mut::<Assets<Image>>(),
        &server,
    )?;
    let targets = crate::display::Targets::new(
        &mut app.world_mut().resource_mut::<Assets<Image>>(),
        size,
        false,
    );
    app.insert_resource(targets);
    app.insert_resource(Player {
        source,
        view_offset: stage.front_view(),
        stage,
        reload: None,
        paused: false,
        elapsed: Duration::ZERO,
        skip_delta: false,
    })
    .add_systems(
        Startup,
        |mut commands: Commands,
         targets: Res<crate::display::Targets>,
         mut meshes: ResMut<Assets<Mesh>>,
         mut outputs: ResMut<Assets<crate::TitleOutput>>| {
            targets.spawn_output(
                &mut commands,
                &mut meshes,
                &mut outputs,
                Camera {
                    order: 1,
                    ..default()
                },
            );
            commands.spawn((
                super::scene_camera(),
                RenderLayers::layer(LAYER),
                RenderTarget::Image(targets.source.clone().into()),
                super::battle_projection(),
                Transform::default(),
                Msaa::Off,
            ));
        },
    )
    .add_systems(Update, move_camera)
    .add_systems(PostUpdate, play.in_set(crate::battle::PublishBattle));
    ensure!(app.run() == AppExit::Success, "effect preview stopped");
    Ok(())
}

fn move_camera(
    player: ResMut<Player>,
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
    mut camera: Single<&mut Transform, With<Camera3d>>,
) {
    let player = player.into_inner();
    let axis = |positive, negative| {
        (i32::from(keys.pressed(positive)) - i32::from(keys.pressed(negative))) as f32
    };
    // A ground seal is nearly edge-on in the default view. Frame a full
    // battle-sized circle from above and keep pan and zoom in screen space.
    let offset = &mut player.view_offset;
    if keys.just_pressed(KeyCode::KeyV) {
        if camera.rotation == Quat::IDENTITY {
            camera.rotation = Quat::from_rotation_x(-55_f32.to_radians());
            *offset = Vec3::new(0., 55., 4600.);
        } else {
            camera.rotation = Quat::IDENTITY;
            *offset = player.stage.front_view();
        }
    }
    if !player.skip_delta {
        let speed = time.delta_secs() * offset.z;
        offset.x += axis(KeyCode::KeyD, KeyCode::KeyA) * speed * 0.2;
        offset.y += axis(KeyCode::KeyW, KeyCode::KeyS) * speed * 0.2;
        offset.z =
            (offset.z + axis(KeyCode::ArrowDown, KeyCode::ArrowUp) * speed).clamp(60., 8000.);
    }
    camera.translation = camera.rotation * *offset;
}

#[allow(clippy::too_many_arguments)]
fn play(
    player: ResMut<Player>,
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
    mut window: Single<&mut Window>,
    camera: Single<&Transform, With<Camera3d>>,
    mut commands: Commands,
    server: Res<AssetServer>,
    mut assets: AssetsForView,
    mut sampled: ResMut<SampledImages>,
    mut exit: MessageWriter<AppExit>,
) {
    let player = player.into_inner();
    if keys.just_pressed(KeyCode::Escape) {
        exit.write(AppExit::Success);
        return;
    }
    // Bevy includes the time spent loading in the next frame's delta.
    let delta = if std::mem::take(&mut player.skip_delta) {
        Duration::ZERO
    } else {
        time.delta()
    };
    if player.stage.tick > 0 && keys.just_pressed(KeyCode::KeyR) {
        player.skip_delta = true;
        player.reload = match player.source.load(&mut assets.images, &server) {
            Ok(stage) => Some(stage),
            Err(error) => {
                error!("Could not reload effect: {error:#}");
                None
            }
        };
    }
    if keys.just_pressed(KeyCode::Space) {
        player.paused = !player.paused;
    }
    let stage = &player.stage;
    let mut next = stage.tick.max(1);
    if keys.just_pressed(KeyCode::Home) {
        next = 1;
    } else if keys.just_pressed(KeyCode::ArrowLeft) || keys.just_pressed(KeyCode::ArrowRight) {
        player.paused = true;
        next = if keys.just_pressed(KeyCode::ArrowLeft) {
            next.saturating_sub(1).max(1)
        } else {
            next + 1
        };
    } else if !player.paused && stage.tick > 0 {
        player.elapsed += delta;
        while player.elapsed >= resonance_game::clock::UPDATE_STEP {
            player.elapsed -= resonance_game::clock::UPDATE_STEP;
            next += 1;
        }
        if stage.gap >= 25 {
            next = 1;
        }
    }
    let mut publish = |stage: &mut Stage, tick, commands: &mut Commands| -> Result<bool> {
        if stage.tick == 0 {
            if !stage.models.prepare(
                &mut default(),
                &server,
                &mut assets,
                &mut sampled,
                &stage.toon,
                &stage.draws.model_styles(),
                &Diagnostics::new(true),
            )? {
                return Ok(false);
            }
            stage.draws.prepare(
                commands,
                &assets.geometry_mesh.0,
                (&mut assets.surfaces, &mut assets.images),
                &mut sampled,
                None,
                &mut default(),
            )?;
        }
        stage.seek(tick)?;
        let particles = stage.playing.frames();
        let order = ActorOrder {
            actors: vec![0],
            independent: vec![],
        };
        stage.draws.apply_models(
            &mut stage.models,
            &particles,
            &order,
            [300., 800., -200.],
            commands,
            &mut assets.surfaces,
        )?;
        stage.draws.apply(
            (&stage.frame, &[]),
            &default(),
            &particles,
            &[],
            Mat3::from_quat(camera.rotation),
            commands,
            &order,
        )?;
        Ok(true)
    };
    // Keep playing the last good version until the replacement's first
    // frame succeeds, including asynchronous GLB loading and draw setup.
    let mut reloaded = false;
    if let Some(mut reload) = player.reload.take() {
        match publish(&mut reload, 1, &mut commands) {
            Ok(false) => player.reload = Some(reload),
            Ok(true) => {
                std::mem::replace(&mut player.stage, reload).despawn(&mut commands);
                player.elapsed = Duration::ZERO;
                reloaded = true;
                info!("Reloaded {}", player.source.key);
            }
            Err(error) => {
                reload.despawn(&mut commands);
                error!("Could not reload effect: {error:#}");
            }
        }
    }
    if !reloaded && let Err(error) = publish(&mut player.stage, next, &mut commands) {
        error!("Effect preview: {error:#}");
        exit.write(AppExit::error());
    }
    window.title = format!(
        "{} · tick {} {}  |  Space pause   ← → step   V view   ↑ ↓ zoom   WASD pan   Home replay   R reload",
        player.source.key,
        player.stage.tick.saturating_sub(1),
        if player.paused { "paused" } else { "" }
    );
}
