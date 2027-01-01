//! Temporal render diagnostics using real field updates and cooked assets.
use super::{FieldSession, Session, observer::Frame};
use crate::prelude::*;
use anyhow::Result;
use bevy::{
    prelude::*,
    render::view::screenshot::{Screenshot, ScreenshotCaptured},
};
use serde::{Deserialize, Serialize};
use std::fs;

/// Five minutes at 60 Hz includes the seal scenes and their post-battle dialogue.
const MAX_SEQUENCE_UPDATES: u32 = 18_000;

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FieldSequence {
    #[serde(default)]
    pub resolution: crate::Resolution,
    /// Selected zero-based render frames; empty records every frame.
    #[serde(default)]
    pub capture_frames: Vec<u32>,
    /// Record per-frame simulation and geometry diagnostics alongside images.
    #[serde(default)]
    pub trace: bool,
    /// The simulation's starting state; no transient VM state is restored.
    #[serde(default)]
    pub scene: FieldScene,
    #[serde(default)]
    pub at: CaptureMoment,
    /// Register a random input after fixture setup, before effect commands run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub random_seed: Option<EffectSeed>,
    /// Controlled render fixture: isolate effects or selected actors on a matte.
    #[serde(default)]
    pub isolation: Option<FieldIsolation>,
    /// Original formation selectors granted victory for controlled native captures.
    #[serde(default)]
    pub battle_victories: Vec<u16>,
    pub probe: Option<crate::ClassroomProbe>,
    pub updates: u32,
    pub renders_per_update: u32,
    /// Complete held controls at each change; button edges follow transitions.
    #[serde(default)]
    pub inputs: Vec<FieldControls>,
}
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum FieldScene {
    #[default]
    Classroom,
    NewGame,
    Restore {
        checkpoint: resonance_game::field::FieldCheckpoint,
    },
    Arrival {
        checkpoint: resonance_game::field::FieldCheckpoint,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        script: Option<Vec<u16>>,
    },
}
impl FieldScene {
    pub(super) fn script(&self) -> Option<&[u16]> {
        match self {
            Self::Arrival { script, .. } => script.as_deref(),
            _ => None,
        }
    }
}
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum CaptureMoment {
    #[default]
    Control,
    Tick {
        update: u32,
    },
    Dialogue {
        prefix: String,
        hold_updates: u32,
    },
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EffectSeed {
    pub update: u32,
    pub state: u32,
    #[serde(default)]
    pub effect_tick: Option<u32>,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FieldIsolation {
    pub background: [u8; 3],
    pub visible_actors: Vec<i32>,
    #[serde(default)]
    pub camera: Option<IsolationCamera>,
    #[serde(default)]
    pub remove_actors: Vec<i32>,
    #[serde(default)]
    pub clear_effects: bool,
    /// Stop arrival scripts so an isolated ability can receive ordinary input.
    #[serde(default)]
    pub cancel_scripts: bool,
    /// Stationary scenery for refraction tests, alongside live effects.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub backdrop: Vec<super::backdrop::Backdrop>,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct IsolationCamera {
    pub position: [f32; 3],
    pub target: [f32; 3],
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FieldControls {
    pub update: u32,
    #[serde(default)]
    pub direction: [f32; 2],
    #[serde(default)]
    pub run: bool,
    #[serde(default)]
    pub buttons: Vec<resonance_events::input::Button>,
}
impl FieldSequence {
    pub(super) fn validate(&self) -> Result<Option<resonance_game::field::PreparedProgram>> {
        if let Some(seed) = &self.random_seed {
            (self.scene.script().is_some() && seed.update < self.updates).require(
                "effect random seed requires a script and an update inside the sequence",
            )?;
        }
        let program = if let Some(script) = self.scene.script() {
            matches!(self.at, CaptureMoment::Tick { update: 0 })
                .require("effect script starts at update zero")?;
            Some(resonance_game::field::PreparedProgram::decode(
                &script
                    .iter()
                    .flat_map(|v| v.to_be_bytes())
                    .collect::<Vec<_>>(),
            )?)
        } else {
            None
        };
        if let Some(isolation) = &self.isolation {
            (isolation.backdrop.len() <= 128).require("too many backdrop tiles")?;
            for tile in &isolation.backdrop {
                tile.validate()?;
            }
        }
        if let Some(camera) = self.isolation.as_ref().and_then(|i| i.camera.as_ref()) {
            (camera
                .position
                .iter()
                .chain(&camera.target)
                .all(|v| v.is_finite())
                && camera.position != camera.target)
                .require("invalid isolation camera")?;
        }
        ((1..=MAX_SEQUENCE_UPDATES).contains(&self.updates)
            && (1..=8).contains(&self.renders_per_update))
        .require("invalid sequence length/cadence")?;
        (self.capture_frames.windows(2).all(|w| w[0] < w[1])
            && self
                .capture_frames
                .iter()
                .all(|f| *f < self.updates * self.renders_per_update))
        .require("invalid capture frames")?;
        (self.inputs.windows(2).all(|w| w[0].update < w[1].update)
            && self.inputs.iter().all(|m| {
                m.update < self.updates
                    && m.direction.iter().all(|v| v.is_finite() && v.abs() <= 1.)
            }))
        .require("invalid input timeline")?;
        Ok(program)
    }

    fn input(&self, update: u32) -> resonance_game::field::FieldInput {
        let count = self.inputs.partition_point(|input| input.update <= update);
        let Some(current) = count.checked_sub(1).map(|i| &self.inputs[i]) else {
            return Default::default();
        };
        resonance_game::field::FieldInput {
            direction: current.direction,
            run: current.run,
            held_buttons: current.buttons.iter().copied().collect(),
            ..Default::default()
        }
    }
}
#[derive(Resource)]
pub(super) struct Recording {
    spec: FieldSequence,
    output: PathBuf,
    phase: Phase,
    frame: u32,
    captured: u32,
    battle_victories: usize,
    since: Instant,
}

#[derive(PartialEq)]
enum Phase {
    Settling(u8),
    Advance,
    Render,
    Readback,
    Finishing,
}

pub(super) fn install(app: &mut App, output: &Path, spec: &FieldSequence) -> Result<()> {
    (!output.exists()).require("sequence output already exists")?;
    fs::create_dir_all(output)?;
    fs::write(
        output.join("sequence.json"),
        serde_json::to_vec_pretty(spec)?,
    )?;
    app.insert_resource(Recording {
        spec: spec.clone(),
        output: output.into(),
        phase: Phase::Settling(0),
        frame: 0,
        captured: 0,
        battle_victories: 0,
        since: Instant::now(),
    })
    .add_systems(PreUpdate, advance)
    .add_systems(
        PostUpdate,
        capture
            .after(bevy::transform::TransformSystems::Propagate)
            .after(bevy::asset::AssetEventSystems)
            .after(crate::field_audit::check),
    );
    Ok(())
}
fn advance(
    mut recording: ResMut<Recording>,
    mut session: ResMut<Session>,
    mut exit: crate::diagnostics::Fatal,
) {
    match recording.advance(session.field_mut()) {
        Ok(true) => exit.success(),
        Ok(false) => {}
        Err(error) => exit.fail("field capture failed", error),
    }
}
impl Recording {
    fn frames(&self) -> u32 {
        self.spec.updates * self.spec.renders_per_update
    }

    fn advance(&mut self, field: &mut FieldSession) -> Result<bool> {
        let frames = self.frames();
        let wanted = if self.spec.capture_frames.is_empty() {
            frames
        } else {
            self.spec.capture_frames.len() as u32
        };
        if self.phase == Phase::Finishing && self.captured == wanted {
            return Ok(true);
        }
        (self.since.elapsed().as_secs() <= 60 + u64::from(frames) / 20).require_with(|| {
            format!(
                "field sequence timed out at frame {}, update {}",
                self.frame,
                field.events.tick()
            )
        })?;
        if self.phase == Phase::Advance {
            let rate = self.spec.renders_per_update;
            if self.frame.is_multiple_of(rate) {
                let update = self.frame / rate;
                self.spec.step(field, update)?;
                if !self.spec.battle_victories.is_empty() {
                    self.grant_victory(field, update)
                        .map_err(|error| error.context("field sequence battle grant failed"))?;
                }
            }
            self.frame += 1;
            self.phase = Phase::Render;
        }
        Ok(false)
    }

    fn grant_victory(&mut self, field: &mut FieldSession, update: u32) -> Result<()> {
        use resonance_content::battle_rules::Formation;
        use resonance_events::battle::Encounter;
        let events = &mut field.events;
        let grants = &self.spec.battle_victories;
        let expected = grants
            .get(self.battle_victories)
            .map(|&id| {
                let library = events.resources().namespace().map_err(anyhow::Error::msg)?;
                library
                    .native_key::<Formation>(u32::from(id))
                    .map(Encounter::Formation)
            })
            .transpose()?;
        if let Some(request) = &events.world.battle_request {
            (expected.as_ref() == Some(&request.setup.encounter)).require_with(|| {
                format!("unexpected battle in field capture: {:?}", request.setup)
            })?;
            events
                .skip_battle_as_victory()
                .map_err(anyhow::Error::msg)?;
            self.battle_victories += 1;
        }
        (update + 1 != self.spec.updates || self.battle_victories == grants.len())
            .require("unused battle victory grants")
    }
}

impl FieldSequence {
    fn step(&self, field: &mut FieldSession, update: u32) -> Result<()> {
        if let Some(isolation) = &self.isolation {
            isolation.apply(field, update == 0, self.scene.script().is_some());
        }
        if let Some(seed) = &self.random_seed
            && seed.update == update
        {
            field.events.world.random_state = seed.state;
            if let Some(tick) = seed.effect_tick {
                field.effect_clock = resonance_game::clock::PresentationClock::new(tick);
            }
        }
        if let Some(camera) = &mut field.events.world.field_camera {
            camera.view_aspect_ratio = self.resolution.aspect();
        }
        field
            .step(self.input(update))
            .map_err(|error| error.context("field sequence update failed"))?;
        let world = &mut field.events.world;
        world.audio_commands.clear();
        if let Some(isolation) = &self.isolation {
            for (index, effect) in isolation.backdrop.iter().enumerate() {
                effect.apply(world, index);
            }
        }
        Ok(())
    }
}
impl FieldIsolation {
    fn apply(&self, field: &mut FieldSession, first: bool, scripted: bool) {
        if first && self.cancel_scripts {
            field.events.cancel();
            field.dialogue.clear();
            let world = &mut field.events.world;
            world.input_enabled = true;
            world.triggers.clear();
            world.fade = Some(resonance_events::Fade {
                start_tick: world.tick,
                duration: 0,
                from: 0.,
                to: 0.,
                white: false,
            });
        }
        let world = &mut field.events.world;
        if first {
            for id in &self.remove_actors {
                world.actors.remove(id);
            }
            if self.clear_effects {
                world.effects.billboards.clear();
                world.effects.model_particles.clear();
                world.effects.refractions.clear();
            }
        }
        if first || !scripted {
            world.isolate_field_models(&self.visible_actors);
        }
        if first && scripted {
            for (&id, actor) in &mut world.actors {
                // A borrowed effect stage need not have floor under its actors.
                actor.grounded = false;
                if id != world.controlled_actor {
                    actor.autonomy = None;
                } else if let Some(ai) = &mut actor.autonomy {
                    ai.activity = resonance_events::Activity::Idle;
                    ai.remaining = i32::MAX;
                    ai.initialized = true;
                }
            }
        }
        if let Some(camera) = &self.camera {
            world.camera = None;
            let rig = world.field_camera.as_mut().unwrap();
            rig.motion = None;
            rig.position = camera.position;
            rig.target = camera.target;
            rig.current_mut().position_bounds = camera.position.map(|v| [v; 2]);
            rig.current_mut().target_bounds = camera.target.map(|v| [v; 2]);
        }
    }
}
#[allow(clippy::too_many_arguments)] // Readiness, current poses and GPU readback.
fn capture(
    mut commands: Commands,
    mut recording: ResMut<Recording>,
    scene: Frame,
    weapons: crate::field_weapons::Readiness,
    applied: Res<crate::field_audit::Applied>,
    effects: Query<(&crate::native::Stream, &Visibility), With<crate::field_effects::EffectDraw>>,
    mut clear: ResMut<ClearColor>,
    mut exit: crate::diagnostics::Fatal,
) {
    if let Some(isolation) = &recording.spec.isolation {
        let [r, g, b] = isolation.background.map(|v| f32::from(v) / 255.);
        clear.0 = Color::linear_rgb(r, g, b);
    }
    let session = scene.field.field();
    let world = &session.events.world;
    match &mut recording.phase {
        Phase::Settling(count) => {
            *count = if scene.settled() && weapons.ready(world) {
                *count + 1
            } else {
                0
            };
            if *count == 20 {
                recording.phase = Phase::Advance;
            }
            return;
        }
        Phase::Advance | Phase::Finishing => return,
        Phase::Render | Phase::Readback => {}
    }
    // Short-lived models must be ready in their birth update, as in live play.
    // Waiting here would hide flicker caused by delayed scene instantiation.
    if let Err(error) = applied
        .model_particles_ready(session.events.tick())
        .and_then(|ready| ready.require("model particle missed its birth update"))
    {
        exit.fail("field capture failed", error);
        return;
    }
    if !weapons.ready(world) || !scene.prepared() || !scene.art.has_actor_instances(world) {
        recording.phase = Phase::Render;
        return;
    }
    // Render the prepared pose once before requesting readback. New material
    // pipelines are queued during rendering, after this system has run.
    if recording.phase == Phase::Render {
        recording.phase = Phase::Readback;
        return;
    }
    let frame = recording.frame - 1;
    recording.phase = if recording.frame == recording.frames() {
        recording.frame += 1;
        Phase::Finishing
    } else {
        Phase::Advance
    };
    if !recording.spec.capture_frames.is_empty()
        && recording.spec.capture_frames.binary_search(&frame).is_err()
    {
        return;
    }
    let path = recording.output.join(format!("frame-{frame:04}.png"));
    let state = recording.spec.trace.then(|| serde_json::json!({
        "frame":frame, "tick":world.tick, "effect_tick":world.effect_tick,
        "random_state":world.random_state, "audio_device":false,
        "resolution":recording.spec.resolution,
        "output_stage":"framebuffer",
        "input_enabled":world.input_enabled,
        "battle_victories":recording.battle_victories,
        "camera":world.field_camera.as_ref().map(|c| serde_json::json!({"position":c.position,"target":c.target,"fov":c.fov_degrees(),"shake":c.shake.offset})),
        "actors":world.field_model_actors().map(|(id, model)| {
            let actor = &world.actors[id];
            serde_json::json!({
                "id": id, "resource": actor.resource, "hidden_nodes": actor.appearance.hidden_nodes,
                "position": actor.position, "visual_position": model.visual_position(),
                "autonomy": actor.autonomy, "heading": actor.heading,
                "animation": actor.animation.as_ref().map(|a| serde_json::json!({
                    "slot": a.slot, "start_tick": a.start_tick, "sample": a.sample(world.tick, 0, a.duration_ticks as f32),
                })),
            })
        }).collect::<Vec<_>>(),
        "model_particles":world.effects.model_particles.iter().map(|(id,p)|serde_json::json!({"id":id,"resource":p.resource,"position":p.position,"rotation":p.rotation,"scale":p.scale,"rgba":p.rgba})).collect::<Vec<_>>(),
        "emotes":world.emotes.iter().map(|(id,e)|serde_json::json!({"instance":id,"id":e.id,"actor":e.actor,"kind":e.kind,"start_tick":e.start_tick,"phase":e.phase})).collect::<Vec<_>>(),
        "billboards":world.effects.billboards.iter().map(|(id,p)|serde_json::json!({"id":id,"draw_order":p.draw_order,"recipe":p.recipe,"born":p.born,"lifetime":p.lifetime,"position":p.position,"rotation":p.rotation,"size":p.size,"rgba":p.rgba,"alpha":p.alpha(world.tick),"velocity":p.velocity,"size_delta":p.size_delta,"blend":p.blend})).collect::<Vec<_>>(),
        "poses":scene.pose(world.controlled_actor),
        "refractions":world.effects.refractions.iter().map(|(id,p)| {
            let (position, size, alpha) = (p.position, p.size, p.alpha(world.tick));
            serde_json::json!({"id":id,"born":p.born,"position":position,"size":size,"alpha":alpha})
        }).collect::<Vec<_>>(),
        "save_points":world.save_points.iter().map(|p|serde_json::json!({"position":p.position,"active":p.active,"glow_scale":p.glow_scale})).collect::<Vec<_>>(),
        "effects":effects.iter().filter(|(_,v)| **v != Visibility::Hidden).flat_map(|(stream,visibility)|stream.draws().iter().map(move |draw| {
            // Trace the four original corners per billboard in authoring order.
            let positions = draw.vertices.chunks_exact(6).flat_map(|quad| [0,2,1,4].map(|i|Vec3::from_slice(&quad[i].position).to_array())).collect();
            let positions=Some(bevy::mesh::VertexAttributeValues::Float32x3(positions));
            serde_json::json!({"visibility":format!("{visibility:?}"),"positions":format!("{positions:?}")})
        }).collect::<Vec<_>>()).collect::<Vec<_>>(),
        "dialogue_layouts":scene.ui.diagnostic_layouts(session),
    }));
    commands.spawn(Screenshot(scene.target.0.clone())).observe(
        move |event: On<ScreenshotCaptured>,
              mut recording: ResMut<Recording>,
              mut exit: crate::diagnostics::Fatal| {
            let result = (|| -> Result<()> {
                crate::screenshot::write(&event.image, &path, None)?;
                if let Some(state) = &state {
                    fs::write(path.with_extension("json"), serde_json::to_vec(state)?)?;
                }
                Ok(())
            })();
            if let Err(error) = result {
                exit.fail("writing field sequence capture", error);
                return;
            }
            recording.captured += 1;
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use resonance_events::input::Button;

    fn observe_frames(
        root: &Path,
        sequence: FieldSequence,
        mut observe: impl FnMut(u32, &dyn Fn(usize, usize) -> [u8; 3]) -> Result<()>,
    ) -> Result<()> {
        let directory = tempfile::tempdir()?;
        let output = directory.path().join("frames");
        crate::capture_effect_sequence(root, &output, &sequence)?;
        for frame in sequence.capture_frames {
            let path = output.join(format!("frame-{frame:04}.png"));
            let image = resonance_formats::texture::png(&fs::read(path)?)?;
            observe(frame, &|x, y| {
                let at = (y * image.width as usize + x) * 4;
                image.rgba[at..at + 3].try_into().unwrap()
            })?;
        }
        Ok(())
    }

    fn story_arrival(
        root: &Path,
        map_id: u32,
        story: i32,
        position: [f32; 3],
    ) -> Result<FieldScene> {
        let field = crate::test_support::Install::at(root.to_owned())?
            .field(map_id)?
            .story(story, |_, _| Ok(()))?;
        let checkpoint = resonance_game::field::FieldCheckpoint {
            field: field.field.field.clone(),
            new_game_plus: false,
            position,
            heading: 180.,
            camera: None,
            allow_incomplete_scripts: false,
            played_ticks: 0,
            progress: field.events.save_progress()?,
        };
        Ok(FieldScene::Arrival {
            checkpoint,
            script: None,
        })
    }

    #[test]
    #[ignore = "requires locally cooked Dirk scenes and a graphics device"]
    fn fireplace_window_stays_visible_during_the_key_crest_conversation() -> Result<()> {
        let root = crate::test_support::installed_assets()?;
        let scene = story_arrival(&root, 374, 501_000, [1., 15., -3.])?;
        let inputs: Vec<_> = (0..1401)
            .step_by(6)
            .map(|update| {
                serde_json::json!({
                    "update": update,
                    "buttons": if update % 12 == 0 { vec!["accept"] } else { vec![] }
                })
            })
            .collect();
        let sequence: FieldSequence = serde_json::from_value(serde_json::json!({
            "resolution": {"width": 1280, "height": 720},
            "scene": scene,
            "at": {"kind": "tick", "update": 0},
            "updates": 1401, "renders_per_update": 1,
            "capture_frames": [200, 1400], "inputs": inputs
        }))?;
        observe_frames(&root, sequence, |frame, rgb| {
            // The right window pane should show greenery throughout the light animation.
            // Check its area, allowing smoke and small shading differences.
            let green = (125..155)
                .flat_map(|y| (190..220).map(move |x| (x, y)))
                .filter(|&(x, y)| {
                    let [r, g, b] = rgb(x, y);
                    g > 30 && g > r && g > b
                })
                .count();
            (green > 30 * 30 / 2)
                .require_with(|| format!("window obscured at frame {frame}: {green} green pixels"))
        })
    }

    #[test]
    #[ignore = "requires locally cooked Sylvarant Base and a graphics device"]
    fn cell_guard_blends_from_standing_into_his_first_step() -> Result<()> {
        let root = crate::test_support::installed_assets()?;
        let sequence: FieldSequence = serde_json::from_value(serde_json::json!({
            "resolution": {"width": 640, "height": 480},
            "scene": story_arrival(&root, 267, 1_101_000, [0.; 3])?,
            "at": {"kind": "dialogue", "prefix": "Gotcha.", "hold_updates": 40},
            // After the other soldiers leave and the camera cuts, guard 1000
            // starts his first visible step on update 365.
            "updates": 379, "renders_per_update": 1, "capture_frames": [363, 375, 378],
            "inputs": [{"update": 2, "buttons": ["accept"]}, {"update": 3}]
        }))?;
        let mut widths = Vec::new();
        observe_frames(&root, sequence, |_, rgb| {
            // The guard's red boots draw together against the green cell floor.
            let mut boots = (200..280).filter(|&x| {
                (198..221).any(|y| {
                    let [r, g, b] = rgb(x, y);
                    r > g.saturating_mul(2) && r > b
                })
            });
            let left = boots.next().expect("guard's boots should be visible");
            let right = boots
                .next_back()
                .expect("guard's boots span multiple pixels");
            widths.push(right - left);
            Ok(())
        })?;
        assert!(
            widths[0] > widths[1] + 5 && widths[1] > widths[2] + 5,
            "{widths:?}"
        );
        Ok(())
    }

    #[test]
    fn held_controls_survive_movement_changes_and_press_again_after_release() {
        let sequence: FieldSequence = serde_json::from_value(serde_json::json!({
            "updates": 15, "renders_per_update": 1,
            "inputs": [
                {"update": 3, "buttons": ["accept", "ring"]},
                {"update": 7, "buttons": ["accept", "ring"], "direction": [1., 0.]},
                {"update": 9},
                {"update": 12, "buttons": ["accept", "ring"]}
            ]
        }))
        .unwrap();
        sequence.validate().unwrap();
        let mut buttons = resonance_events::input::Input::default();
        for update in 0..15 {
            let input = sequence.input(update);
            buttons.sample(input.held_buttons, input.pressed_buttons);
            let pressed = matches!(update, 3 | 12);
            resonance_content::observe! {format_args!("update {update}");
                buttons.pressed.contains(Button::Accept) => pressed;
                buttons.pressed.contains(Button::Ring) => pressed;
                input.held_buttons.contains(Button::Ring) => matches!(update,3..=8|12..=14);
                input.direction => if matches!(update,7..=8) { [1.,0.] } else {[0.;2]};
            }
        }
    }
}
