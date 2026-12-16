//! A standalone particle stage. Use the same effect timeline, geometry and
//! materials as an encounter, without loading a battle, title or player data.
use super::{ActorOrder, LAYER, effects};
use crate::{Resolution, materials::GeometryMesh, scene::SampledImages};
use anyhow::{Result, ensure};
use bevy::{
    camera::{RenderTarget, visibility::RenderLayers},
    image::{CompressedImageFormats, ImageLoaderSettings, ImageSampler},
    prelude::*,
};
use resonance_battle::{
    Activity, Actor, ActorFrame, ActorId, BattleFrame, Cue, EffectRequest, Effects,
    EquipmentAttributes, ResourceId, Side,
};
use resonance_content::{
    battle_effect::document, diagnostics::Diagnostics, library::Library, preparation::ASSET_LIMIT,
};
use resonance_game::battle::{ActionResources, EffectResource, effect_program, encounter};
use std::{path::PathBuf, sync::Arc, time::Duration};

struct Source {
    root: PathBuf,
    mods: Vec<PathBuf>,
    key: String,
}

struct Stage {
    initial: Effects,
    playing: Effects,
    draws: effects::Effects,
    frame: BattleFrame,
    request: EffectRequest,
    tick: u32,
    gap: u32,
}

impl Source {
    fn load(&self, images: &mut Assets<Image>) -> Result<Stage> {
        let diagnostics = Diagnostics::new(true);
        let mut files = Library::open_paths(&self.root, &self.mods)?.snapshot();
        let path = format!("{}/effect.jsonc", self.key);
        let source = Arc::new(document::capture(&mut files, &path, &diagnostics, &|| {
            false
        })?);
        let resource = ResourceId(0);
        // A particle can trigger another program on contact with the floor.
        let mut requests = ActionResources::default();
        let appearance = requests.effect_member(
            &EffectResource {
                bank: Some(source.clone()),
                resource,
                members: Vec::new(),
                models: default(),
            },
            0,
        )?;
        let members = &requests.effects[&resource].members;
        let bank = effect_program::prepare(
            &source,
            resource,
            members,
            Default::default(),
            &mut |_| Ok(None),
            &diagnostics,
        )?;
        let initial = Effects::new(vec![bank], None, 1, diagnostics.clone())?;
        let render = encounter::render_effects(resource, &source, members, None, &diagnostics)?;
        // R must re-read changed texture bytes, even when the path is unchanged.
        let draws = effects::Effects::load_with(vec![render], None, diagnostics, |path| {
            let settings = ImageLoaderSettings {
                sampler: ImageSampler::linear(),
                ..default()
            };
            Ok(images.add(crate::texture::decode(
                path,
                &settings,
                CompressedImageFormats::NONE,
                files.read(path, ASSET_LIMIT)?.to_vec(),
            )?))
        })?;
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
    paused: bool,
    elapsed: Duration,
    skip_delta: bool,
    view_offset: Vec3,
}

pub fn preview_effect(root: PathBuf, mods: Vec<PathBuf>, key: String) -> Result<()> {
    let source = Source { root, mods, key };
    let mut app = App::new();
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
        crate::install_surface_material,
        crate::anti_aliasing::AntiAliasingPlugin,
    ))
    .init_resource::<GeometryMesh>()
    .insert_resource(crate::display::Display(size))
    .insert_resource(ClearColor(Color::srgb(0.055, 0.075, 0.12)));
    let stage = source.load(&mut app.world_mut().resource_mut::<Assets<Image>>())?;
    let targets = crate::display::Targets::new(
        &mut app.world_mut().resource_mut::<Assets<Image>>(),
        size,
        false,
    );
    app.insert_resource(targets);
    app.insert_resource(Player {
        source,
        stage,
        paused: false,
        elapsed: Duration::ZERO,
        skip_delta: false,
        view_offset: Vec3::new(0., 40., 900.),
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
    .add_systems(Update, play);
    ensure!(app.run() == AppExit::Success, "effect preview stopped");
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn play(
    player: ResMut<Player>,
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
    mut window: Single<&mut Window>,
    mut camera: Single<&mut Transform, With<Camera3d>>,
    mut commands: Commands,
    mesh: Res<GeometryMesh>,
    mut surfaces: ResMut<Assets<crate::TitleSurface>>,
    mut images: ResMut<Assets<Image>>,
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
    if keys.just_pressed(KeyCode::KeyR) {
        player.skip_delta = true;
        match player.source.load(&mut images) {
            Ok(stage) => {
                std::mem::replace(&mut player.stage, stage)
                    .draws
                    .despawn(&mut commands);
                player.elapsed = Duration::ZERO;
                info!("Reloaded {}", player.source.key);
            }
            Err(error) => error!("Could not reload effect: {error:#}"),
        }
    }
    if keys.just_pressed(KeyCode::Space) {
        player.paused = !player.paused;
    }
    let stage = &mut player.stage;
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
    let axis = |positive, negative| {
        (i32::from(keys.pressed(positive)) - i32::from(keys.pressed(negative))) as f32
    };
    // A ground seal is nearly edge-on in the default view. Frame a full
    // battle-sized circle from above and keep pan and zoom in screen space.
    let offset = &mut player.view_offset;
    if keys.just_pressed(KeyCode::KeyV) {
        if camera.rotation == Quat::IDENTITY {
            camera.rotation = Quat::from_rotation_x(-55_f32.to_radians());
            *offset = Vec3::new(0., 20., 1800.);
        } else {
            camera.rotation = Quat::IDENTITY;
            *offset = Vec3::new(0., 40., 900.);
        }
    }
    let speed = delta.as_secs_f32() * offset.z;
    offset.x += axis(KeyCode::KeyD, KeyCode::KeyA) * speed * 0.2;
    offset.y += axis(KeyCode::KeyW, KeyCode::KeyS) * speed * 0.2;
    offset.z = (offset.z + axis(KeyCode::ArrowDown, KeyCode::ArrowUp) * speed).clamp(60., 3500.);
    camera.translation = camera.rotation * *offset;
    let result = (|| -> Result<()> {
        stage.seek(next)?;
        stage.draws.prepare(
            &mut commands,
            &mesh.0,
            (&mut surfaces, &mut images),
            &mut sampled,
            None,
            &mut default(),
        )?;
        stage.draws.apply(
            (&stage.frame, &[]),
            &default(),
            &stage.playing.frames(),
            &[],
            Mat3::from_quat(camera.rotation),
            &mut commands,
            &ActorOrder {
                actors: vec![0],
                independent: vec![],
            },
        )
    })();
    if let Err(error) = result {
        error!("Effect preview: {error:#}");
        exit.write(AppExit::error());
    }
    window.title = format!(
        "{} · tick {} {}  |  Space pause   ← → step   V view   ↑ ↓ zoom   WASD pan   Home replay   R reload",
        player.source.key,
        stage.tick.saturating_sub(1),
        if player.paused { "paused" } else { "" }
    );
}
