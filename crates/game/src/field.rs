//! Scene setup supplies the original script with cooked resource bindings.
use crate::menu::{Menu, Page, Resources, script::UiState};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    SceneClip, ScenePart,
    field::{
        FieldAssets, LOCAL_MODEL_RESOURCES, SCENERY_RESOURCE_BASE, SLIDING_SURFACE,
        document as field_doc,
    },
};
use resonance_events::{
    ACTOR_CONTACT_HEIGHT, Actor, ActorContact, Animation, EventRuntime, GameWorld, ModelKind,
    ParticleKind, ResourceKind, ResourceLibrary,
    camera::{ANCHOR_ACTOR, CameraRig},
    effect::CharacterLight,
    input::{Button, Buttons},
    menu::Target,
    party::Party,
};
use std::{collections::BTreeMap, sync::Arc};
use symphonia_constants::{EventKind, GlobalId};
use symphonia_script::Program;
mod blocks;
mod casino;
mod checkpoint;
mod conditions;
pub mod crafting;
mod movement;
pub mod navigation;
mod prediction;
mod prompt;
pub mod replay;
mod save_point;
pub(crate) mod service;
pub mod shop;
pub(crate) mod skit;
mod treasure;
pub use crate::skit::Playback as SkitPlayback;
pub use checkpoint::FieldCheckpoint;
pub use prediction::PredictionBuffer;
pub use prompt::{ActionPrompt, FieldAction};
pub use service::Service;
pub use skit::SkitPrompt;

/// Validated, specialized code owned by a prepared field, without runtime state.
#[derive(Clone)]
pub struct PreparedProgram(Arc<Program>);
impl PreparedProgram {
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        Ok(Self::new(Program::decode(bytes)?))
    }
    pub fn new(program: Program) -> Self {
        Self(Arc::new(resonance_events::prepare_field_program(program)))
    }
    pub fn for_field(program: Program, definition: &field_doc::Definition) -> Result<Self> {
        Self::check_callbacks(&program, definition)?;
        Ok(Self::new(program))
    }
    pub(crate) fn check_callbacks(
        program: &Program,
        definition: &field_doc::Definition,
    ) -> Result<()> {
        for binding in &definition.interactions {
            for &actor in &binding.actors {
                ensure!(
                    program
                        .event(EventKind::ActorInteraction.into(), actor as u32)
                        .is_some(),
                    "field interaction {} has no scenario callback for actor {actor}",
                    binding.task
                );
            }
        }
        Ok(())
    }
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    #[default]
    Arrival,
    /// Rebuild the saved scene before resolving its final camera view.
    Restore,
}

#[derive(Clone)]
pub enum CameraEntry {
    Entrance(resonance_events::camera::FieldCamera),
    Restore(resonance_events::camera::CameraSettings),
}

/// Typed field-entry data; a transition carries state, never old scene handles.
#[derive(Default)]
pub struct FieldEntry {
    /// The disposable overworld test may fall back to walking after unsupported scripts.
    pub allow_incomplete_scripts: bool,
    pub kind: EntryKind,
    /// An admitted scene shares its complete resource table across activations.
    pub prepared: Option<Arc<ResourceLibrary>>,
    pub services: Option<Arc<crate::authored::FieldServices>>,
    pub effect_palette: resonance_events::effect::Palette,
    pub play_time: crate::clock::PlayTime,
    pub persistent: resonance_events::PersistentState,

    pub available_fields: field_doc::Catalogue,
    pub position: [f32; 3],
    pub heading: f32,
    pub idle_animation: Option<resonance_content::field::ServiceMotionBinding>,
    pub camera: Option<CameraEntry>,
}

impl FieldEntry {
    /// Stage the destination without consuming the request. World transitions
    /// rebind the follow camera to the new field's party leader on entry.
    pub fn from_transition(
        previous: &crate::Live,
        request: &resonance_events::FieldTransition,
    ) -> Result<Self> {
        Ok(Self {
            play_time: previous.play_time,
            persistent: previous.events.persistent_state()?,
            position: request.position,
            heading: request.heading,
            camera: request.camera.clone().map(CameraEntry::Entrance),
            ..Default::default()
        })
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct FieldInput {
    /// Physical held buttons and any taps latched between simulation updates.
    pub held_buttons: Buttons,
    pub pressed_buttons: Buttons,
    /// Camera-relative stick input: right and forward, in [-1, 1].
    pub direction: [f32; 2],
    pub run: bool,
    /// Testing: advance dialogue without waiting for spoken audio.
    pub skip_dialogue: bool,
    /// Held page-scroll direction: up +1, down -1 (right stick / Page Up/Down).
    pub scroll_direction: i8,
    /// Page Up/Down presses retained until the next gameplay update.
    pub scroll_pressed: [bool; 2],
    /// Previous/next position presses (right stick left/right), latched like page scroll.
    pub position_pressed: [bool; 2],
    /// Held model-viewer controls: rotation and zoom (right stick).
    pub preview_direction: [f32; 2],
}
pub(crate) fn stick_axis(value: f32) -> i8 {
    if value > 0.5 {
        1
    } else if value < -0.5 {
        -1
    } else {
        0
    }
}

/// One latched button edge, including taps released between simulation ticks.
pub fn tap(button: Button) -> FieldInput {
    FieldInput {
        pressed_buttons: [button].into(),
        ..Default::default()
    }
}

impl FieldInput {
    pub fn pressed(self, button: Button) -> bool {
        self.pressed_buttons.contains(button)
    }

    /// Taps are latched until the next tick. A held direction can still be
    /// released before its repeat is due, so only predict latched navigation.
    pub fn for_menu_prediction(self) -> Self {
        Self {
            direction: [0.; 2],
            scroll_direction: 0,
            ..self
        }
    }

    /// Held and latched navigation, shared by menus, shops and crafting.
    pub(crate) fn navigation(self) -> [(bool, bool); 6] {
        [
            (self.direction[0] < -0.5, self.pressed(Button::Left)),
            (self.direction[0] > 0.5, self.pressed(Button::Right)),
            (self.direction[1] > 0.5, self.pressed(Button::Up)),
            (self.direction[1] < -0.5, self.pressed(Button::Down)),
            (self.scroll_direction > 0, self.scroll_pressed[0]),
            (self.scroll_direction < 0, self.scroll_pressed[1]),
        ]
    }
}

resonance_events::scene_state! {
/// Owns one field's gameplay and event lifetime. Presentation consumes the
/// resulting actors and operations without needing to understand bytecode.
pub struct FieldSession {
    pub allow_incomplete_scripts: bool => copy,
    entered_control: bool => copy,
    entry_wait_ticks: u32 => copy,
    diagnostics: resonance_content::diagnostics::Diagnostics => clone,
    pub live: crate::Live = crate::Live::new(events, play_time) => fork,
    /// Effect births keep their phase through menus; particle age uses field time.
    pub effect_clock: crate::clock::PresentationClock => copy,
    pub field: field_doc::Key = field => clone,
    authored_entry: Option<Arc<crate::authored::PreparedEvent>> => clone,
    menu_resources: Option<Arc<Resources>> => clone,
    pub dialogue: crate::dialogue::Players => fork,
    choices: crate::choice::ChoicePlayer => clone,
    walkmesh: navigation::WalkMesh = walkmesh => clone,
    player_fall: navigation::PlayerFall => clone,
    player_movement: movement::PlayerMovement => clone,
    light_regions: navigation::WalkMesh => clone,
    objects: save_point::FieldObjects => clone,
    blocks: blocks::Blocks => clone,
    action_hints: prompt::ActionHints => clone,
    pub voice_feedback: bool => copy,
    /// Actor -> first update of its current continuous dialogue mouth cycle.
    pub talking: BTreeMap<i32, u32> => clone,
}
fn from_events(
    events: EventRuntime,
    field: field_doc::Key,
    walkmesh: navigation::WalkMesh,
    play_time: crate::clock::PlayTime,
) -> Self;
}

fn player(world: &GameWorld) -> Option<&Actor> {
    world.actors.get(&world.controlled_actor)
}

pub(crate) fn transitioning(world: &GameWorld) -> bool {
    world.field_transition.is_some() || world.world_transition.is_some()
}

fn scene_active(world: &GameWorld) -> bool {
    !transitioning(world) && !world.blocked_by_movie()
}

fn fading(world: &GameWorld) -> bool {
    world
        .fade
        .as_ref()
        .is_some_and(|fade| world.tick < fade.start_tick.saturating_add(fade.duration))
}

fn separation_squared(a: [f32; 3], b: [f32; 3]) -> f32 {
    a.into_iter().zip(b).map(|(x, y)| (x - y).powi(2)).sum()
}

pub(crate) fn play_sound(audio: &mut Vec<resonance_events::AudioCommand>, id: i16) {
    audio.push(resonance_events::AudioCommand::Sound {
        id,
        volume: 127,
        pan: 64,
        slot: None,
    });
}

pub(crate) fn menu_sound(events: &mut EventRuntime, cue: Option<i16>) -> Result<()> {
    if let Some(id) = cue {
        ensure!(
            resonance_content::field_audio::ServiceCue::try_from(id).is_ok(),
            "menu emitted undeclared service cue {id}"
        );
        play_sound(&mut events.world.audio_commands, id);
    }
    Ok(())
}

impl FieldSession {
    pub fn authored_event_pending(&self) -> bool {
        self.authored_entry.is_some() || self.events.authored_task_active()
    }

    pub fn change_language(
        &mut self,
        program: &PreparedProgram,
        services: Arc<crate::authored::FieldServices>,
        menu: Arc<Resources>,
        text: Arc<resonance_content::session::GameText>,
        skits: Arc<resonance_content::skit::SkitCatalog>,
        notices: resonance_content::field::settings::SavePointText,
    ) -> Result<Arc<ResourceLibrary>> {
        ensure!(
            self.authored_entry.is_none(),
            "field entry is waiting to start"
        );
        self.require_main_menu()?;
        let resources = bind_scene(
            ResourceLibrary {
                memory_circle_text: notices,
                ..self.events.resources().clone()
            },
            &menu,
            &services,
            text,
            skits,
        )?;
        self.switch_language(program.0.clone(), resources.clone(), menu.clone())?;
        self.objects = save_point::FieldObjects::new(Some(services));
        self.menu_resources = Some(menu);
        Ok(resources)
    }

    pub fn menu_data(&self) -> Option<&Arc<resonance_content::menu_data::MenuData>> {
        self.menu_resources
            .as_ref()
            .map(|resources| &resources.session.rules)
    }

    pub fn set_diagnostics(&mut self, diagnostics: resonance_content::diagnostics::Diagnostics) {
        self.diagnostics = diagnostics;
    }
    pub fn dialogue_scene(&self) -> (&GameWorld, &crate::dialogue::Players) {
        self.active_skit
            .as_ref()
            .map_or((&self.events.world, &self.dialogue), |s| {
                (&s.events.world, &s.dialogue)
            })
    }
    /// Whether field input belongs to the player. Transient UI notifications
    /// do not take control and are intentionally excluded from this query.
    pub fn player_has_control(&self) -> bool {
        self.authored_entry.is_none() && self.control_available()
    }
    pub fn can_skip_event(&self) -> bool {
        (!self.player_has_control() || self.events.world.blocked_by_movie())
            && !self.menu_is_open()
            && !self.events.battle_pending()
            && crate::choice::pending_slot(self.dialogue_scene().0).is_none()
    }

    /// One ordinary simulation update; caller handles area loads between batches.
    pub fn skip_event_step(&mut self) -> anyhow::Result<bool> {
        if !self.can_skip_event() {
            return Ok(true);
        }
        self.events.world.voice = None;
        if let Some(movie) = &self.events.world.movie
            && movie.operation.is_pending()
        {
            movie.operation.complete(None).map_err(anyhow::Error::msg)?;
        }
        self.step(FieldInput {
            skip_dialogue: true,
            ..Default::default()
        })?;
        Ok(false)
    }
    pub fn recover_menu_render_failure(&mut self) -> Result<()> {
        if let Some(menu) = &mut self.menu {
            menu.recover_render_failure();
        } else {
            match &mut self.service {
                Some(Service::Shop(s)) => s.closed = true,
                Some(Service::Crafting(s)) => s.closed = true,
                Some(Service::Casino(_)) => return self.close_casino(),
                None => {}
            }
        }
        Ok(())
    }

    pub fn skit_prompt(&self) -> Option<SkitPrompt<'_>> {
        if !self.player_has_control() {
            return None;
        }
        self.skits.prompt(&self.events)
    }

    /// Preserve ambient clocks across field changes, dismissing the skit title.
    /// Saved checkpoints restart ambient services through ordinary field initialization.
    pub fn continue_ambient(&mut self, previous: &Self) {
        self.memory = previous.live.memory.clone();
        self.skits = previous.skits.next_field();
        self.effect_clock = previous.effect_clock;
    }
    pub fn action_prompt(&self) -> Option<ActionPrompt> {
        self.action_hints.prompt.filter(|_| !self.menu_is_open())
    }

    /// Colette's character state, independent of main story progression.
    pub fn colette_state(&self) -> Result<i32> {
        resonance_events::script_global(self.events.memory(), GlobalId::ColetteAngelProgress.into())
    }

    pub fn story_progress(&self) -> Result<i32> {
        resonance_events::script_global(self.events.memory(), GlobalId::Story.into())
    }
    pub fn enter(
        script: &[u8],
        assets: &FieldAssets,
        content: Arc<Resources>,
        entry: FieldEntry,
    ) -> Result<Self> {
        Self::enter_prepared(&PreparedProgram::decode(script)?, assets, content, entry)
    }

    /// Compile from the captured field namespace before activating a probe or replay.
    pub fn enter_captured(
        assets: &FieldAssets,
        content: Arc<Resources>,
        entry: FieldEntry,
    ) -> Result<Self> {
        let program = resonance_content::scenario::program(&content.files, &assets.script)?;
        Self::enter_prepared(
            &PreparedProgram::new(Arc::unwrap_or_clone(program)),
            assets,
            content,
            entry,
        )
    }

    pub fn enter_prepared(
        program: &PreparedProgram,
        assets: &FieldAssets,
        content: Arc<Resources>,
        entry: FieldEntry,
    ) -> Result<Self> {
        // Probes use the same party definitions without activating menu behavior.
        if content.scripts.is_some() {
            let session = &content.session;
            let data = &session.rules;
            data.world_map.validate_field(&assets.key)?;
            let mut techniques = session
                .characters
                .values()
                .flat_map(|c| &c.allowed_techniques);
            ensure!(
                techniques.all(|id| data.techniques.contains_key(id)),
                "character references an uncooked technique"
            );
        }
        let walkmesh = navigation::WalkMesh::new(&assets.ground)?;
        let allow_incomplete_scripts = entry.allow_incomplete_scripts;
        let services = entry.services.clone();
        let play_time = entry.play_time;
        let effect_clock = crate::clock::PresentationClock::new(entry.persistent.tick);
        let events = start_with_entry(program, assets, entry, &walkmesh, &content)?;
        let mut session = Self {
            allow_incomplete_scripts,
            menu_resources: content.scripts.is_some().then_some(content),
            effect_clock,
            objects: save_point::FieldObjects::new(services),
            light_regions: navigation::WalkMesh::regions(&assets.regions)?,
            ..Self::from_events(events, assets.key.clone(), walkmesh, play_time)
        };
        if let Some(reason) = session.events.exploration_error.clone() {
            session.enter_exploration(reason)?;
        }
        Ok(session)
    }

    /// Install a prepared entry after scenario setup or checkpoint restoration.
    /// The presentation owner starts gameplay updates after the field is ready.
    pub fn queue_authored_entry(&mut self, event: Option<Arc<crate::authored::PreparedEvent>>) {
        self.authored_entry = event;
    }
    pub fn step(&mut self, mut input: FieldInput) -> Result<()> {
        if !self.events.prepare_costumes()? {
            return Ok(());
        }
        self.events
            .world
            .input
            .sample(input.held_buttons, input.pressed_buttons);
        input.pressed_buttons = self.events.world.input.pressed;
        if self.allow_incomplete_scripts {
            if input.pressed(Button::Start)
                && !self.menu_is_open()
                && self
                    .events
                    .world
                    .party
                    .as_ref()
                    .is_some_and(|p| p.travel.overworld.is_some())
            {
                self.events.cancel();
                let resources = self.events.resources().clone();
                self.events
                    .world
                    .request_world_target(resonance_events::WorldTarget::Resume, &resources)
                    .map_err(anyhow::Error::msg)?;
                return Ok(());
            }
            self.events
                .skip_battle_as_victory()
                .map_err(anyhow::Error::msg)?;
        }
        let result = self.step_inner(input);
        if !self.allow_incomplete_scripts {
            return result;
        }
        if let Err(error) = result {
            self.enter_exploration(format!("{error:#}"))?;
        }
        if !self.entered_control {
            // A menu gives the player control. Allow the entrance script a
            // fresh timeout to resume and release walking after it closes.
            if self.menu_is_open() || self.events.world.menu_request.is_some() {
                self.entry_wait_ticks = 0;
                return Ok(());
            }
            self.entry_wait_ticks += 1;
            if self.entry_wait_ticks >= 1200
                && self.events.world.dialogue.is_empty()
                && self.events.world.choices.is_empty()
                && !transitioning(&self.events.world)
            {
                self.enter_exploration("Entrance event did not release walking controls".into())?;
            }
            self.entered_control = self.player_has_control();
        }
        Ok(())
    }
    pub fn enter_exploration(&mut self, reason: String) -> Result<()> {
        let live = &mut self.live;
        live.events.enter_exploration(reason);
        self.authored_entry = None;
        live.active_skit = None;
        live.menu = None;
        live.service = None;
        live.caller = None;
        self.dialogue.clear();
        self.choices = Default::default();
        self.talking.clear();
        self.action_hints = Default::default();
        self.objects = Default::default();
        for point in std::mem::take(&mut live.events.world.save_points) {
            live.events.world.actors.remove(&point.actor);
        }
        live.events.world.treasures.clear();
        self.player_movement.conversation_facing = None;
        if player(&live.events.world).is_none() {
            live.events.restore_field_leader()?;
        }
        let id = live.events.world.controlled_actor;
        let floor = self.walkmesh.with_world_actors(&live.events.world);
        let actor = live.events.world.actors.get_mut(&id).unwrap();
        actor.position = floor
            .exploration_start(actor.position)
            .context("field has no exploration floor")?;
        actor.visible = true;
        actor.grounded = true;
        actor.interaction_disabled = true;
        actor.appearance.model_hidden = false;
        actor.opacity = 255;
        actor.reset_model_rotation();
        actor.scale_percent = [100; 3];
        actor.scripted_animation = false;
        actor.animation = None;
        actor.autonomy = Some(resonance_events::Autonomy::new(
            resonance_events::Behavior::Player,
            0.,
            actor.position,
        ));
        let mut camera = CameraRig::following(id);
        camera.snap_follow_view(&live.events.world.actors);
        live.events.world.field_camera = Some(camera);
        self.entered_control = true;
        Ok(())
    }
    fn step_inner(&mut self, input: FieldInput) -> Result<()> {
        if self.suspended() || self.events.battle_pending() {
            return Ok(());
        }
        self.advance_clock();
        self.effect_clock.advance();
        if self.control_available()
            && let Some(event) = self.authored_entry.take()
        {
            event.start(&mut self.live.events)?;
        }
        if self.player_has_control() {
            self.live.events.replace_incapacitated_field_leader()?;
        }
        if self.live.active_skit.is_some() {
            self.step_skit(crate::skit::Input {
                confirm: input.pressed(Button::Accept),
                skip_dialogue: input.skip_dialogue,
                cancel: input.pressed(Button::Cancel),
                direction: -stick_axis(input.direction[1]),
                accelerate: input.held_buttons.contains(Button::Accept) || input.skip_dialogue,
                skip: input.pressed(Button::Menu) || input.pressed(Button::Start),
            })?;
            return Ok(());
        }
        if self.events.world.menu_request.is_some() || self.menu_is_open() {
            return self.step_screen(input);
        }
        let at_circle = self.live.events.world.save_points.iter().any(|p| p.active);
        if (input.pressed(Button::Menu) || input.pressed(Button::Accept) && at_circle)
            && let Ok(checkpoint) = self.checkpoint()
        {
            let page = if input.pressed(Button::Menu) {
                Page::Main
            } else {
                Page::Slots(crate::menu::Mode::Save)
            };
            let menu = self.new_menu(page, checkpoint, at_circle);
            return self.player_menu(menu);
        }
        if input.pressed(Button::Skit) && self.player_has_control() && self.open_skit()? {
            return Ok(());
        }
        let talking = self.step_dialogue(input)?;
        let interact = input.pressed(Button::Accept) && !talking;
        if interact {
            self.objects.interact(&mut self.live.events)?;
        }
        if !talking {
            self.live
                .events
                .activate_ring(input.pressed(Button::Ring))?;
        }
        self.blocks
            .settle(&mut self.live.events.world, &self.walkmesh);
        self.blocks.step(
            &mut self.live.events,
            &self.walkmesh,
            FieldInput {
                pressed_buttons: input.pressed_buttons.with(Button::Accept, interact),
                ..input
            },
        )?;
        let world = &self.live.events.world;
        if !talking
            && world.input_enabled
            && let Some(player) = player(world)
            && let Some((&id, _)) = world.actors.iter().find(|(_, actor)| {
                actor.visible
                    && actor.enemy.as_ref().is_some_and(|e| e.pause_ticks == 0)
                    && separation_squared(actor.position, player.position)
                        < (2. * actor.radius + player.radius).powi(2)
            })
        {
            self.live.events.contact_enemy(id)?;
        }
        let had_player_control = self.live.events.player_has_control();
        let can_trigger = had_player_control && !talking;
        let confirm = input.pressed(Button::Accept);
        let interaction_target = confirm.then(|| self.interaction_target()).flatten();
        let walkmesh = self.collision();
        let mut bodies = movement::snapshot(&self.live.events.world);
        let mut action = None;
        let falling = matches!(self.player_fall, navigation::PlayerFall::Falling { .. });
        let player_fall = &mut self.player_fall;
        let regions = &self.light_regions;
        let tick = self.effect_clock.tick();
        self.live.events.step_with_world_motion(
            tick,
            |events| {
                self.player_movement.prepare(
                    events,
                    &walkmesh,
                    can_trigger.then_some(input),
                    falling,
                    interaction_target,
                )
            },
            |_, point| walkmesh.enemy_floor_ahead(point),
            |player_destination, world, id, previous, scripted| {
                let (mesh, snapshot) = if scripted {
                    (&self.walkmesh, None)
                } else {
                    if let Some(plan) = player_destination
                        && id == plan.player
                    {
                        let actor = world.actors.get_mut(&id).unwrap();
                        actor.position = plan.target;
                        if let Some(heading) = plan.heading {
                            actor.target_heading = heading;
                        }
                    }
                    (&walkmesh, Some(&bodies))
                };
                movement::resolve_motion(mesh, player_fall, world, id, previous, snapshot);
                let body = bodies.entry(id).or_default();
                body.position = world.actors[&id].position;
                body.resolved = true;
            },
            |events, plan| {
                // Check support before carrying riders beyond the old platform geometry.
                events.step_field_footsteps(|actor| {
                    actor.ground_attributes = 0;
                    if !movement::grounded_step(actor) {
                        return None;
                    }
                    let surface = walkmesh.contact_surface(actor);
                    actor.ground_attributes = surface.map_or(0, |surface| surface.attributes)
                        | regions.region_attributes(actor.position);
                    surface.map(|s| s.normal)
                })?;
                walkmesh.carry_riders(&mut events.world);
                walkmesh.update_enemy_sight(&mut events.world);
                conditions::step(&mut events.world, tick)?;
                self.objects.step_effects(events, tick)?;
                if can_trigger && events.player_has_control() {
                    // Contacts queue scripts after movement and before VM dispatch.
                    let contact = plan.as_ref().and_then(|p| p.contact);
                    action = Self::step_triggers(events, confirm, contact)?;
                }
                Ok(())
            },
        )?;
        let mode = crate::dialogue::Sync::Instant(self.voice_feedback);
        crate::dialogue::sync_requests(&mut self.live.events.world, &mut self.dialogue, mode)?;
        if std::mem::take(&mut self.live.events.world.reset_play_time) {
            self.live.play_time = Default::default();
        }
        let free_control = !talking && self.live.events.player_has_control();
        let action = if can_trigger && free_control {
            action.or(self.interaction_action()?)
        } else {
            None
        };
        self.objects.tutorial(&mut self.live.events, free_control)?;
        let world = &self.live.events.world;
        let dragging = self.blocks.active();
        let save = world
            .save_points
            .iter()
            .any(|p| p.active)
            .then_some(FieldAction::Save);
        let action = dragging.then_some(FieldAction::Move).or(action).or(save);
        let visible = (dragging || free_control && world.input_enabled)
            && world.field_transition.is_none()
            && !world.blocked_by_movie()
            && !fading(world);
        self.action_hints.step(action, visible);
        self.live
            .skits
            .step(&self.live.events, Some(&self.field), free_control, None)?;
        self.settle_actors(&bodies, had_player_control);
        Ok(())
    }

    /// Finalize positions after VM commands, then sample lights at those positions.
    fn settle_actors(&mut self, bodies: &BTreeMap<i32, movement::Body>, had_player_control: bool) {
        let world = &mut self.live.events.world;
        self.player_movement.restore_conversation(world);
        let walkmesh = self.walkmesh.with_world_actors(world);
        let controlled = world.controlled_actor;
        for (id, actor) in &mut world.actors {
            if movement::grounded_step(actor)
                // A script can move an actor after its movement update. New
                // actors retain their spawn height until their first update;
                // cloth and hair must see that initial pose before grounding.
                && bodies.get(id).is_some_and(|b| b.resolved && b.position != actor.position)
                // Script coordinates use coarse authored heights. A teleported
                // grounded actor must reach its actual floor before the next
                // small walking step (Nova places Lloyd 36 units above it).
                && let Some(z) = walkmesh.height(actor.position, 128.)
            {
                actor.position[2] = z;
            }
        }
        if !had_player_control
            && self.live.events.player_has_control()
            && !self.has_traversal_exit()
            && matches!(self.player_fall, navigation::PlayerFall::Supported)
            && let Some(actor) = self.live.events.world.actors.get_mut(&controlled)
            && actor.grounded
            && actor.attachment.is_none()
            && !actor.interaction_anchor
            && actor.motion.is_none()
        {
            // Scripted displacement can finish beyond a walkway. Recover only
            // when control returns and there is neither support nor a floor
            // to fall onto or a scripted way out.
            let mut fall = navigation::PlayerFall::default();
            if walkmesh
                .resolve_player(actor.position, actor.position, &mut fall, false)
                .is_none()
                && let Some(position) = walkmesh.landing_near(actor.position, f32::INFINITY)
            {
                actor.position = position;
            }
        }
        let world = &mut self.live.events.world;
        for actor in world.actors.values_mut() {
            let target = self
                .light_regions
                .actor_light(&world.character_lights, actor);
            let light = &mut actor.light;
            match light {
                Some(light) => light.approach(&target),
                None => *light = Some(target),
            }
        }
    }

    /// Vendors consume the opening input. Casino and menu scripts start polling
    /// on the next update. An equipment menu temporarily owns a shop's input.
    fn step_screen(&mut self, input: FieldInput) -> Result<()> {
        if let Some(request) = self.live.events.world.menu_request.take() {
            ensure!(!self.menu_is_open(), "nested field menu");
            if !request.operation.is_pending() {
                self.live.events.cancel_screen(&request.operation);
                return Ok(());
            }
            self.live.service = Some(match request.target {
                Target::Blackjack | Target::Slots => {
                    let table = self
                        .open_casino(request.target.clone())
                        .inspect_err(|_| request.operation.cancel())?;
                    self.live.service = Some(Service::Casino(table));
                    self.live.caller = Some(request);
                    return Ok(());
                }
                Target::Shop(id) => {
                    let (menu, party, ui, scaling) = self.vendor_context()?;
                    let op = request.operation;
                    Service::Shop(shop::Shop::open(id, menu, party, op, ui, scaling)?)
                }
                Target::Crafting(id) => {
                    let (menu, party, ui, scaling) = self.vendor_context()?;
                    let op = request.operation;
                    Service::Crafting(crafting::Crafting::open(id, menu, op, party, ui, scaling)?)
                }
                Target::Main | Target::Script { .. } | Target::GradeShop | Target::ClearSave => {
                    let menu = self.event_menu(&request.target);
                    return self.scripted_menu(request, menu);
                }
            });
        }
        if matches!(self.live.service, Some(Service::Casino(_))) {
            return self.step_casino(input);
        }
        if self.menu.is_some() {
            return self.step_menu(input, service::Host::Field);
        }
        let service = self
            .live
            .service
            .as_mut()
            .context("missing field service")?;
        let party = self
            .live
            .events
            .world
            .party
            .as_mut()
            .context("missing vendor party")?;
        let cue = match service {
            Service::Shop(s) => s.step(input, party)?,
            Service::Crafting(s) => s.step(input, party)?,
            Service::Casino(_) => unreachable!(),
        };
        self.live.memory = service
            .scripts()
            .context("missing vendor script")?
            .ui()
            .retained();
        if service.closed() {
            self.live.service = None;
        } else if let Service::Shop(shop) = service
            && shop.take_equipment_request()
        {
            let mut menu = self.new_menu(Page::Equip, self.menu_checkpoint()?, false);
            menu.direct = true;
            menu.prepare_scripts()?;
            self.live.menu = Some(menu);
        }
        menu_sound(&mut self.live.events, cue.map(|cue| cue as i16))
    }

    fn vendor_context(&mut self) -> Result<(Arc<Resources>, &mut Party, UiState, bool)> {
        let resources = self
            .menu_resources
            .clone()
            .context("missing vendor resources")?;
        let world = &mut self.live.events.world;
        let party = world.party.as_mut().context("missing vendor party")?;
        let scaling = crate::menu::stats::Projection::scaling_unlocked(&world.event_flags);
        Ok((resources, party, self.live.memory.clone(), scaling))
    }

    fn event_menu(&self, target: &Target) -> Result<Menu> {
        // Only a clear save may save while a field event owns control.
        let mut menu = match target {
            Target::ClearSave => self.new_menu(
                Page::Slots(crate::menu::Mode::Save),
                self.endgame_checkpoint()?,
                true,
            ),
            Target::GradeShop => self.new_menu(Page::GradeShop, self.endgame_checkpoint()?, false),
            _ => self.new_menu(Page::Main, self.menu_checkpoint()?, false),
        };
        menu.prepare_event(target)?;
        Ok(menu)
    }

    fn new_menu(&self, page: Page, checkpoint: FieldCheckpoint, at_circle: bool) -> Menu {
        self.build_menu(
            page,
            crate::Checkpoint::Field(checkpoint),
            self.menu_resources.clone(),
            at_circle,
        )
    }

    fn step_triggers(
        events: &mut EventRuntime,
        confirm: bool,
        attempted: Option<i32>,
    ) -> Result<Option<FieldAction>> {
        let world = &events.world;
        let Some(actor) = player(world) else {
            return Ok(None);
        };
        let [x, y, z] = actor.position;
        let radius = actor.radius;
        let contact = world.actors.iter().find_map(|(&id, other)| {
            let [a, b, c] = other.position;
            (id != world.controlled_actor
                && other.contact_event
                && actor.contact == ActorContact::Cylinder
                && other.contact == ActorContact::Cylinder
                && (z - c).abs() <= ACTOR_CONTACT_HEIGHT
                && (x - a).hypot(y - b) < radius + other.radius)
                .then_some(id)
        });
        // Native contact predates penetration cancellation, so a solid
        // callback actor still gets its attempted touch.
        if let Some(id) = contact.or(attempted) {
            events.contact_actor(id)?;
        }
        // Starting a contact can release the player's locked facing.
        let world = &mut events.world;
        let angle = world.actors[&world.controlled_actor]
            .target_heading
            .to_radians();
        let ahead = [x + angle.sin() * radius, y - angle.cos() * radius, z];
        // Touch events use body contact. A confirmed door can be reached one
        // radius ahead. Collect first, then dispatch after validating the hint.
        let mut action = 0;
        let mut contacts = Vec::new();
        for (index, trigger) in world.triggers.iter_mut().enumerate() {
            let door = trigger.transition.is_some();
            let touching =
                trigger.touches([x, y, z], radius) || door && trigger.touches(ahead, radius);
            if !touching || door && confirm {
                trigger.activations = 0;
            }
            if !touching {
                continue;
            }
            if action == 0 {
                action = trigger.transition.unwrap_or(trigger.touch_metadata)[0];
            }
            if !door || confirm {
                contacts.push(index);
            }
        }
        let action = FieldAction::from_id(action)?;
        for index in contacts {
            events.contact_trigger(index)?;
        }
        Ok(action)
    }
    fn step_dialogue(&mut self, input: FieldInput) -> Result<bool> {
        let world = &mut self.live.events.world;
        let mode = crate::dialogue::Sync::Field(self.voice_feedback);
        crate::dialogue::sync_requests(world, &mut self.dialogue, mode)?;
        let choice_slot = crate::choice::pending_slot(world);
        for (slot, player) in &mut self.dialogue {
            let accepts_input = choice_slot.is_none_or(|choice| choice == *slot);
            let voices = if input.skip_dialogue && choice_slot.is_none() {
                player.skip_step()?
            } else {
                player.step_with_choice(
                    (input.pressed(Button::Accept) || input.pressed(Button::Cancel))
                        && (choice_slot.is_none() || !player.last_page() && accepts_input),
                    input.held_buttons.contains(Button::Accept) && accepts_input,
                    world.choices.get(slot),
                )?
            };
            crate::dialogue::publish_field_audio(world, voices);
        }
        let speakers: std::collections::BTreeSet<_> = self
            .dialogue
            .iter()
            .filter(|(_, p)| p.is_talking())
            .filter_map(|(slot, _)| world.dialogue[slot].speaker_actor)
            .flat_map(|id| world.scene_actor_ids(id))
            .collect();
        self.talking.retain(|actor, _| speakers.contains(actor));
        for actor in speakers {
            self.talking.entry(actor).or_insert(world.tick);
        }
        if let Some(slot) = choice_slot {
            self.choices.step_dialogue(
                crate::choice::Owner::Field(input),
                world,
                slot,
                &mut self.dialogue,
            )?;
        }
        for (slot, player) in &self.dialogue {
            world.dialogue.get_mut(slot).unwrap().status = player.status();
        }
        Ok(choice_slot.is_some()
            || self
                .dialogue
                .values()
                .any(|d| !d.closed && !d.persistent && d.operation.is_pending()))
    }
    pub fn interaction_target(&self) -> Option<i32> {
        let world = &self.live.events.world;
        let player = player(world)?;
        world
            .actors
            .iter()
            .filter_map(|(id, actor)| {
                if (!actor.visible && !actor.interaction_anchor)
                    || actor.interaction_disabled
                    || !self.live.events.has_interaction(*id)
                {
                    return None;
                }
                interaction_distance(player, actor).map(|distance| (*id, distance))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(id, _)| id)
    }
    /// Snapshot current actor geometry once for a batch of collision queries.
    pub fn collision(&self) -> navigation::WalkMesh {
        self.walkmesh.with_world_actors(&self.live.events.world)
    }
    pub fn character_light(&self, id: i32) -> CharacterLight {
        let world = &self.live.events.world;
        let Some(model) = world.field_model_actor(id) else {
            return Default::default();
        };
        // Field lighting advances after scripts, even when a node edit retains the pose.
        // A replacement actor starts its own light when its model appears.
        let actor = world
            .actors
            .get(&id)
            .filter(|actor| actor.instance == model.instance)
            .unwrap_or(model);
        actor.light.clone().unwrap_or_else(|| {
            self.light_regions
                .actor_light(&world.character_lights, actor)
        })
    }
}

impl navigation::WalkMesh {
    fn actor_light(
        &self,
        palette: &BTreeMap<i32, CharacterLight>,
        actor: &Actor,
    ) -> CharacterLight {
        // The ground attribute mesh selects the light using its low five bits.
        let selector = if actor.unlit {
            -2
        } else {
            (self.region_attributes(actor.position) & 31) as i32
        };
        let mut light = palette.get(&selector).cloned().unwrap_or_default();
        if actor.keeps_script_lighting() {
            let previous = actor.light.clone().unwrap_or_default();
            light.shade = previous.shade;
            light.bright = previous.bright;
        }
        light
    }
}

fn interaction_distance(player: &Actor, actor: &Actor) -> Option<f32> {
    const HEIGHT: f32 = 145.;
    let [dx, dy] = [
        actor.position[0] - player.position[0],
        actor.position[1] - player.position[1],
    ];
    let distance = dx.hypot(dy);
    let angle = player.heading.to_radians();
    let facing = dx * angle.sin() - dy * angle.cos();
    (distance > 0.
        && distance < (1.4 * f64::from(player.radius + actor.radius)) as f32
        && (f64::from(-facing / distance).sin() as f32).to_degrees() < -22.5
        && (actor.position[2] - player.position[2]).abs() <= HEIGHT)
        .then_some(distance)
}
fn movement_heading([x, y]: [f32; 2]) -> f32 {
    (y.atan2(x).to_degrees() + 90.).rem_euclid(360.)
}

fn scenery_handle(part: &ScenePart) -> u32 {
    SCENERY_RESOURCE_BASE + u32::from(part.resource)
}

fn service_animation(model: &ScenePart, resource: u32, declared: &SceneClip) -> Result<Animation> {
    // A field can replace a bank's file or reuse it in a different bank.
    let clip = model
        .clips
        .iter()
        .find(|clip| {
            clip.animation_resource == declared.animation_resource
                && clip.resource_slot == declared.resource_slot
        })
        .context("missing prepared service motion")?;
    use resonance_events::animation::AnimationSource;
    let (source, resource) = match clip.animation_resource {
        Some(id) => (AnimationSource::Resource, id),
        None => (AnimationSource::Model, resource),
    };
    Ok(Animation {
        source,
        ..Animation::new(resource, clip.resource_slot, clip.duration_ticks(), 0)
    })
}

/// Prepare the initial field or a suspended script's expanded scene.
/// Bind the rig and animation banks from the same primary part for both.
pub fn prepare_resource(
    assets: &FieldAssets,
    files: &resonance_content::prepared::Files,
) -> Result<ResourceLibrary> {
    let library = files.library().context("field namespace is missing")?;
    let effects = &library
        .document::<resonance_content::field::settings::Settings>(&assets.effects)?
        .effects;
    let mut resources = ResourceLibrary {
        library: Some(library.clone()),
        dynamic_resources: assets.dynamic_resources,
        local_resources: assets.local_resources.clone(),
        joint_mappings: assets.joint_mappings.clone(),
        memory_circle_text: assets.save_point.clone(),
        blink: Some(assets.blink.clone()),
        single_tick_column_stacks: effects.single_tick_column_stacks,
        halve_actor_tint_writes: effects.halve_actor_tint_writes,
        particle_only_actor_blend: effects.particle_only_actor_blend,
        texture_animations: assets.texture_animations.clone(),
        field_wind: assets.environment.wind.clone(),
        doors: assets.doors.clone(),
        camera_tracks: assets.camera_tracks.clone(),
        particles: assets
            .particles
            .iter()
            .map(|(&id, recipe)| (id, ParticleKind::Flutter(recipe.clone())))
            .collect(),
        ..Default::default()
    };
    let mut bind = |id: u32, kind| {
        resources.bindings.insert(id as i32, (kind, id));
    };
    for &id in assets.camera_tracks.keys() {
        bind(id, ResourceKind::Camera);
    }
    for geometry in &assets.unbound_geometry {
        bind(geometry.resource, ResourceKind::UnboundGeometry);
    }
    for &id in assets.overlays.keys() {
        bind(id as u32, ResourceKind::Overlay);
    }
    resources.locators.insert(24);
    let mut motions = BTreeMap::new();
    let actors = assets
        .actors
        .iter()
        .map(|a| (a.resource, &a.parts[..], Some(a)));
    let scenery = assets
        .parts
        .iter()
        .map(|p| (scenery_handle(p), std::slice::from_ref(p), None));
    for (resource, parts, actor) in actors.chain(scenery) {
        let (primary, rest) = parts.split_first().context("character has no model")?;
        let kind = if actor.is_some() {
            ModelKind::Actor
        } else {
            ModelKind::Scenery
        };
        let model = resources.bind_model(resource, primary, rest, kind)?;
        model.attachments =
            resonance_content::field::attachments::read(primary, &mut motions, files)?;
        if let Some(actor) = actor {
            let (key, declaration) = library
                .catalogue::<field_doc::Model>()?
                .entry(resource as usize)?;
            model.key = Some(key.clone());
            model.character = actor.character.clone();
            model.native_resource = actor.native_resource;
            model.collision = Arc::new(actor.collision.clone());
            model
                .hidden_nodes
                .extend(actor.hidden_nodes.iter().copied());
            for (&role, binding) in &declaration.service_motions {
                let declared = declaration
                    .parts
                    .first()
                    .and_then(|part| part.clips.iter().find(|clip| binding.matches(clip)))
                    .context("missing declared service motion")?;
                let animation = service_animation(primary, resource, declared)
                    .with_context(|| format!("model {key} service_motions.{role:?}"))?;
                model.service_motions.insert(role, animation);
            }
        }
    }
    for (&original, &handle) in &assets.model_bindings {
        let model = resources.models.get_mut(&handle).with_context(|| {
            format!("original model {original:#x} refers to an unprepared model handle {handle}")
        })?;
        // Field-local models get their selector from this scene's bindings.
        // Ring contacts use it to distinguish assemblies from individual targets.
        if LOCAL_MODEL_RESOURCES.contains(&original) {
            model.native_resource.get_or_insert(original);
        }
        resources
            .bindings
            .insert(original as i32, (ResourceKind::Model, handle));
    }
    Ok(resources)
}

/// Bind the localized services and party definitions once, before activation.
pub fn bind_scene(
    scene: ResourceLibrary,
    content: &Resources,
    services: &crate::authored::FieldServices,
    text: Arc<resonance_content::session::GameText>,
    skits: Arc<resonance_content::skit::SkitCatalog>,
) -> Result<Arc<ResourceLibrary>> {
    Ok(Arc::new(ResourceLibrary {
        library: content.files.library().cloned(),
        fields: content.files.catalogue()?.clone(),
        session_data: Some(content.session.clone()),
        text,
        skits: Some(skits),
        station_script: Some(services.station.program().clone()),
        interactions: services.interactions.clone(),
        ..scene
    }))
}

fn start_with_entry(
    program: &PreparedProgram,
    assets: &FieldAssets,
    mut entry: FieldEntry,
    walkmesh: &navigation::WalkMesh,
    content: &Resources,
) -> Result<EventRuntime> {
    assets.validate()?;
    let menu = content.scripts.as_ref().map(|_| content);
    if let Some(menu) = menu
        && let Some(party) = &mut entry.persistent.party
    {
        party.bind_rules(&menu.session);
    }
    let mut resources = match entry.prepared {
        Some(scene) => scene,
        None => Arc::new(ResourceLibrary {
            session_data: Some(content.session.clone()),
            ..prepare_resource(assets, &content.files)?
        }),
    };
    // Trace probes can restrict transitions independently of the scene's namespace.
    if !resources.fields.same_selection(&entry.available_fields) {
        Arc::make_mut(&mut resources).fields = entry.available_fields;
    }
    let (mut world, memory) = entry.persistent.into_world();
    world.played_ticks = entry.play_time.total();
    world.effects.palette = entry.effect_palette;
    world.current_field = Some(assets.key.clone());
    world.ring_scenery = assets.ring_scenery;
    if let Some((party, menu)) = world.party.as_mut().zip(menu) {
        party
            .travel
            .enter_field(&menu.session.rules.world_map, &assets.key);
    }
    let party = world
        .party
        .as_ref()
        .context("field entry requires a party")?;
    let leader = party
        .field_leader
        .as_ref()
        .context("party has no field leader")?
        .clone();
    let costume = &party
        .member(&leader)
        .context("field leader is missing from the party")?
        .costume;
    let resource = resources
        .costume_model(costume)
        .map_err(anyhow::Error::msg)?;
    world.controlled_actor = world
        .party_actor_slot(&resources, &leader)
        .map_err(anyhow::Error::msg)?;
    let initialize_view = entry.kind == EntryKind::Arrival || entry.camera.is_none();
    let camera = match entry.camera {
        Some(CameraEntry::Entrance(entry)) => Some(entry),
        Some(CameraEntry::Restore(settings)) => Some(
            settings
                .entry(world.controlled_actor)
                .map_err(anyhow::Error::msg)?,
        ),
        None => None,
    };
    world.field_camera = Some(CameraRig::for_field_entry(world.controlled_actor, camera));
    let model = resources
        .model(resource)
        .context("field leader is not cooked")?;
    let mut player = resources
        .actor(resource, entry.position, None)
        .map_err(anyhow::Error::msg)?;
    player.character = Some(leader);
    player.party_member = true;
    player.interaction_disabled = true;
    player.autonomy = Some(resonance_events::Autonomy::new(
        resonance_events::Behavior::Player,
        0.,
        [0.; 3],
    ));
    player.face(entry.heading);
    if let Some(binding) = entry.idle_animation {
        let part = assets
            .actors
            .iter()
            .find(|actor| actor.resource == resource)
            .and_then(|actor| actor.parts.first())
            .context("field leader model has no primary part")?;
        ensure!(
            part.clips
                .iter()
                .any(|clip| clip.animation_resource.is_none() && binding.matches(clip)),
            "missing local field entry idle {binding:?} for {:?}",
            model.key
        );
        player.idle_animation = binding.slot;
    }
    // Field preparation can render before the first locomotion update.
    // Start in the entry pose rather than exposing the skeleton's bind pose.
    player.animation = model
        .clips
        .get(&player.idle_animation)
        .map(|clip| Animation::new(resource, player.idle_animation, *clip, world.tick));
    world.insert_actor(world.controlled_actor, player);
    world.insert_actor(ANCHOR_ACTOR, resonance_events::camera::anchor());
    for part in &assets.parts {
        let resource = scenery_handle(part);
        // Reserved script actor IDs address the scenery layers directly.
        let actor = resonance_content::field::scenery_actor(part.resource);
        let mut instance = Actor::new(resource, [0.; 3]);
        instance.cull_outside_view = false;
        instance.grounded = false;
        instance.collidable = false;
        instance.casts_shadow = false;
        if part.autoplay {
            let clip = part
                .clips
                .first()
                .context("field autoplay clip is missing")?;
            instance.scripted_animation = true;
            instance.animation = Some(Animation::new(
                resource,
                clip.resource_slot,
                clip.duration_ticks(),
                world.tick,
            ));
        }
        world.insert_actor(actor, instance);
    }
    if initialize_view {
        // Script-rebuilt views need their initial anchor before camera commands.
        // Saved follow-camera settings settle after setup and player placement.
        world
            .field_camera
            .as_mut()
            .unwrap()
            .snap_follow_view(&world.actors);
    }
    let mut fall = Default::default();
    EventRuntime::with_state_motion(
        program.0.clone(),
        resources,
        world,
        memory,
        entry.allow_incomplete_scripts,
        |world, id, previous| {
            movement::resolve_motion(walkmesh, &mut fall, world, id, previous, None)
        },
    )
}

#[cfg(test)]
pub(crate) mod tests {
    use crate::{common::scene::Scene, test_model};
    use resonance_events::Fork;
    use resonance_events::ModelResource;
    // Each row gives the tick count and an ordinary fallible game update.
    // Check invariants on each tick and observe the final state after the row.
    macro_rules! timeline {
        ($(
            $count:expr, $update:expr
            $(, each [$($invariant:expr $(=> $value:expr)?),+ $(,)?])?
            $(=> [$($actual:expr $(=> $expected:expr)?),+ $(,)?])?;
        )+) => {{
            let mut tick = 0;
            $(
                for _ in 0..$count {
                    tick += 1;
                    if let Err(error) = $update {
                        panic!("tick {tick}: {} failed: {error:#}", stringify!($update));
                    }
                    $(observe!(format_args!("tick {tick}"); $($invariant $(=> $value)?;)+);)?
                }
                $(observe!(format_args!("tick {tick}"); $($actual $(=> $expected)?;)+);)?
            )+
        }};
    }
    pub(crate) use timeline;

    #[test]
    fn scenery_and_actors_share_external_clips_without_replacing_autoplay() {
        fn bind(resources: &mut ResourceLibrary, owner: u32, clips: Vec<SceneClip>) {
            let part = ScenePart {
                clips,
                ..Default::default()
            };
            resources
                .bind_model(owner, &part, &[], ModelKind::Actor)
                .unwrap();
        }
        let mut resources = ResourceLibrary::default();
        let clip = |resource_slot, duration_seconds, animation_resource| SceneClip {
            motion: "clips/test.glb".into(),
            resource_slot,
            duration_seconds,
            animation_resource,
            ..Default::default()
        };
        let scenery = SCENERY_RESOURCE_BASE;
        let shared = Some(0x10004);
        bind(
            &mut resources,
            scenery,
            vec![clip(0, 1., None), clip(12, 2., shared)],
        );
        bind(&mut resources, 1, vec![clip(12, 0.5, shared)]);
        assert!(resources.models[&scenery].clips.keys().copied().eq([0]));
        let source = resonance_events::animation::AnimationSource::Resource;
        let duration =
            |owner| resources.clip_duration(&Actor::new(owner, [0.; 3]), 0x10004, source, 12);
        for (owner, ticks) in [(scenery, 120), (1, 30), (2, 120)] {
            assert_eq!(duration(owner), Some(ticks), "owner {owner}");
        }
        assert!(!resources.models.contains_key(&0x10004));
        bind(
            &mut resources,
            8,
            vec![clip(12, 1., None), clip(12, 0.5, Some(8))],
        );
        resources.bindings.insert(8, (ResourceKind::Model, 8));
        assert_ne!(
            resources.models[&8].clips[&12],
            resources.animations[&8][&12]
        );
        assert_eq!(resources.resolve(8, ResourceKind::Model).unwrap(), 8);
        assert_eq!(resources.request(8).unwrap(), (ResourceKind::Animation, 8));
        resources.bindings.insert(7, (ResourceKind::Model, 8));
        assert!(resources.request(7).is_err());
        let selector = resonance_content::field::STANDALONE_MODEL_RESOURCE_BASE | 7;
        let standalone = 19;
        resources
            .models
            .insert(standalone, resources.models[&8].clone());
        let model = |id| (ResourceKind::Model, id);
        resources
            .bindings
            .insert(selector as i32, model(standalone));
        assert_eq!(resources.request(7).unwrap(), model(standalone));
        assert_eq!(resources.resolve(7, ResourceKind::Model).unwrap(), 8);
        for id in [7, 8] {
            resources.local_resources.insert(id);
            assert_eq!(
                resources.request(id as i32).unwrap(),
                model(8),
                "selector {id}"
            );
        }
    }

    use super::*;
    use crate::simulation_memory::system_calls;
    use navigation::WalkMesh;
    use resonance_content::diagnostics::{Diagnostics, speculative};
    use resonance_content::field::document::Key as FieldKey;
    use resonance_content::field::{CollisionGroup, ModelCollision};
    use resonance_content::test_support::solid_box;
    use resonance_events::{ActorMotion, Operation, Outcome, Trigger, TriggerShape};
    use resonance_events::{AudioCommand, GameWorld};
    use symphonia_script::{NativeCall, Width};

    pub(crate) use crate::common::empty_program;
    use crate::{
        bytecode::{decode, scenario},
        commands::commands,
    };

    pub(super) fn choice_session() -> FieldSession {
        choice_session_with_flags(0x100)
    }

    fn choice_session_with_flags(flags: i32) -> FieldSession {
        let code = commands! {
            ConfigureDialogue(0, 0x20, -2, 1, 0, 0, 0, 1),
            YieldCommand(3, 0),
            ConfigureDialogue(1, 0, -2, 7, 0, 0, 0, 2),
            YieldCommand(3, 1),
            ShowChoice(1, 1, 2, 0, flags),
            save_result(0x100),
            CloseDialogue(0),
            CloseDialogue(1),
            EnableMappedInput(),
        };
        dialogue_session(
            &code,
            Default::default(),
            r#"empty = j"\0"; question = j"Question?\0"; choices = j"Yes\nNo\0";"#,
        )
    }

    fn dialogue_session(words: &[u16], resources: ResourceLibrary, lines: &str) -> FieldSession {
        let program =
            resonance_content::test_support::dialogue_program(&scenario(words, &[]), lines);
        session(EventRuntime::new(Arc::new(program), Arc::new(resources)).unwrap())
    }

    fn scripted(main: Vec<u16>, resources: ResourceLibrary) -> FieldSession {
        session(runtime(scenario(&main, &[]), resources))
    }

    fn runtime(words: Vec<u16>, resources: ResourceLibrary) -> EventRuntime {
        EventRuntime::new(decode(words).unwrap(), Arc::new(resources)).unwrap()
    }

    fn named_model() -> ResourceLibrary {
        let model = test_model::named_model(["node"]);
        ResourceLibrary {
            models: [(1, model)].into(),
            ..Default::default()
        }
    }

    fn bound_model(id: u32) -> ResourceLibrary {
        ResourceLibrary {
            bindings: [(id as i32, (ResourceKind::Model, id))].into(),
            models: [(id, ModelResource::default())].into(),
            ..Default::default()
        }
    }

    pub(super) fn service_runtime(
        world: resonance_events::GameWorld,
    ) -> (Arc<crate::authored::FieldServices>, EventRuntime) {
        use crate::{authored::FieldServices, menu_fixture as source};
        use resonance_content::{
            library::Library,
            session::{GameText, SessionData},
        };
        use std::sync::LazyLock;
        use symphonia_script::authored::{AssetReference, Type};

        struct Assets<'a>(&'a Library);
        impl crate::authored::Resources for Assets<'_> {
            fn asset(&mut self, kind: &str, path: &str) -> Result<AssetReference> {
                self.0.asset_reference(kind, path)
            }
            fn message(&mut self, _: &str) -> Result<()> {
                Ok(())
            }
            fn substitution(&mut self, _: Type) -> Result<()> {
                Ok(())
            }
        }

        static STOCK: LazyLock<(Arc<FieldServices>, Arc<ResourceLibrary>)> = LazyLock::new(|| {
            let (_root, library) = source::library_with(|root| {
                for (path, name) in [
                    (source::item(3).entry_path(), "Apple Gel"),
                    ("items/memory-gem/item.jsonc".into(), "Memory Gem"),
                ] {
                    source::write(
                        root,
                        &path,
                        &serde_json::json!({
                            "category":"article", "characters":"all", "stack_limit":20,
                            "text":{"name":name,"description":"","details":""}
                        }),
                    )?;
                }
                for name in ["treasure-reward", "treasure-open", "treasure-bag"] {
                    source::write(
                        root,
                        &format!("audio/sounds/effects/{name}/sound.jsonc"),
                        &serde_json::json!({
                            "kind":"effect", "file":format!("audio/sounds/effects/{name}/sound.flac")
                        }),
                    )?;
                }
                Ok(())
            })
            .unwrap();
            let services = FieldServices::prepare(
                &resonance_script_content::modules(),
                &mut Assets(&library),
                &[],
            )
            .unwrap();
            let files = source::files(&library).unwrap();
            let resources = ResourceLibrary {
                library: Some(library),
                session_data: Some(Arc::new(SessionData::load(&files).unwrap())),
                text: Arc::new(GameText::load(&files).unwrap()),
                memory_circle_text: resonance_content::field::settings::SavePointText {
                    tutorial: serde_json::from_str::<resonance_content::font::SystemText>(
                        r#"["Press ",{"button":"a_pressed"}," to save."]"#,
                    )
                    .unwrap(),
                    ..Default::default()
                },
                ..Default::default()
            };
            (Arc::new(services), Arc::new(resources))
        });
        let (services, resources) = &*STOCK;
        let program = empty_program();
        let events =
            EventRuntime::with_state(program, resources.clone(), world, Default::default())
                .unwrap();
        (services.clone(), events)
    }

    /// Stage an empty room with a player under ordinary map control.
    pub(super) fn walking(player: i32, start: [f32; 3], floor: &[CollisionGroup]) -> FieldSession {
        let mut field = empty_session();
        field.walkmesh = WalkMesh::new(floor).unwrap();
        field.place_player(player, start);
        field
    }

    pub(super) fn empty_session() -> FieldSession {
        session(EventRuntime::new(empty_program(), Default::default()).unwrap())
    }

    pub(crate) use super::tap as press;

    pub(super) fn walk(direction: [f32; 2]) -> FieldInput {
        FieldInput {
            direction,
            ..Default::default()
        }
    }

    pub(super) fn run(direction: [f32; 2]) -> FieldInput {
        FieldInput {
            run: true,
            ..walk(direction)
        }
    }

    pub(super) fn trigger(
        key: u32,
        shape: TriggerShape,
        height: f32,
        transition: Option<[u32; 3]>,
    ) -> Trigger {
        Trigger {
            key,
            shape,
            height,
            transition,
            ring_barrier: false,
            activations: 0,
            automatic_event: false,
            touch_metadata: [0; 3],
        }
    }

    impl FieldSession {
        fn spawn(&mut self, id: i32, model: u32, at: [f32; 3]) -> &mut Actor {
            self.events.world.insert_actor(id, Actor::new(model, at));
            self.actor_mut(id)
        }

        pub(super) fn place_player(&mut self, id: i32, position: [f32; 3]) -> &mut Actor {
            self.events.world.controlled_actor = id;
            self.events.world.input_enabled = true;
            self.spawn(id, 1, position)
        }

        #[track_caller]
        fn player_after(&mut self, input: FieldInput) -> &Actor {
            self.send(input);
            self.player()
        }
    }

    pub(crate) fn flat_floor(
        surface: u32,
        [left, right]: [f32; 2],
        [bottom, top]: [f32; 2],
        z: f32,
    ) -> CollisionGroup {
        CollisionGroup {
            surface,
            vertices: vec![
                [left, bottom, z],
                [right, bottom, z],
                [right, top, z],
                [left, top, z],
            ],
            triangles: vec![[0, 1, 2], [0, 2, 3]],
        }
    }

    pub(super) fn triangle_floor(surface: u32, extent: f32, z: f32) -> CollisionGroup {
        CollisionGroup {
            surface,
            vertices: vec![[-extent, -extent, z], [extent, -extent, z], [0., extent, z]],
            triangles: vec![[0, 1, 2]],
        }
    }

    fn open_ground(extent: f32) -> WalkMesh {
        WalkMesh::new(&[triangle_floor(0, extent, 0.)]).unwrap()
    }

    // Moving platforms and docks use the opposite diagonal to the static test floors.
    fn platform_floor(x: [f32; 2], y: [f32; 2], z: f32) -> CollisionGroup {
        let mut group = flat_floor(7, x, y, z);
        group.vertices.swap(2, 3);
        group.triangles[1] = [1, 3, 2];
        group
    }

    pub(super) fn menu_session(
        script: Option<&str>,
        request: Option<(NativeCall, &[i32])>,
        diagnostics: Diagnostics,
    ) -> Result<FieldSession> {
        use crate::menu_fixture::{library_with, write};
        use resonance_content::prepared::Files;

        let (_root, library) = library_with(|root| {
            for name in ["main", "question", "casino"] {
                write(
                    root,
                    &format!("menus/{name}/screen.jsonc"),
                    &serde_json::json!({"module":"question"}),
                )?;
            }
            let controller = script.unwrap_or("pub task run() {}");
            let source = format!("script menu; use game::ui; use game::ui::Action; {controller}");
            std::fs::create_dir_all(root.join("scripts"))?;
            std::fs::write(root.join("scripts/question.sym"), source)?;
            if script.is_none() {
                crate::common::publish_menus(root)?;
            }
            Ok(())
        })?;
        let mut snapshot = library.metadata_snapshot()?;
        resonance_content::preparation::scripts(&mut snapshot, &|| false)?;
        let files = Files::from_snapshot(snapshot, || false, diagnostics)?;
        let resources = crate::common::menu_resources(files)?;
        let mut words = vec![4, 0, 0, 0];
        if let Some((command, args)) = request {
            crate::common::scripted_request(&mut words, command, args);
        }
        words.push(0x20ff);
        let program = decode(words)?;
        let mut world = GameWorld::default();
        world.party = Some(Party::new(&resources.session, Default::default())?);
        world.controlled_actor = 1;
        let mut actor = Actor::new(1, [0.; 3]);
        actor.character = Some(crate::menu_fixture::character(1));
        world.insert_actor(1, actor);
        world.field_camera = Some(resonance_events::camera::CameraRig::following(1));
        world.input_enabled = true;
        let events = crate::common::menu_events(&resources, program, world, [0x24, 0x28])?;
        let mut field = session(events);
        field.menu_resources = Some(resources);
        Ok(field)
    }

    #[test]
    fn player_menu_opening_failure_keeps_field_control_and_respects_diagnostics() -> Result<()> {
        let script =
            "session value: i32 = 0; pub task run() { value = 9; ui::select_character(-1); }";
        for paranoid in [false, true] {
            let diagnostics = Diagnostics::new(paranoid);
            let mut field = menu_session(Some(script), None, diagnostics.clone())?;
            field.live.memory.retain("question::value", 3);
            let open = press(Button::Menu);
            assert!(speculative(|| field.predict_next(open, &mut Default::default())).is_err());
            assert!(!diagnostics.has_errors());
            assert_eq!(field.step(open).is_err(), paranoid);
            assert!(field.player_has_control());
            assert_eq!(field.menu_memory().get("question::value", 0), 3);
            assert_eq!(diagnostics.entries().len(), 1);
            assert!(diagnostics.entries()[0].message.contains("menus/main"));
        }
        Ok(())
    }

    #[test]
    fn scenario_menu_keeps_zero_result_and_status_when_main_is_scripted() -> Result<()> {
        let controller = "pub task run() { ui::set_result(42); }";
        let mut field = menu_session(
            Some(controller),
            Some((
                NativeCall::OpenMenu,
                &[symphonia_constants::MenuCommand::Main as i32],
            )),
            Diagnostics::new(true),
        )?;
        timeline! {
            1, field.idle() => [field.menu_is_open()];
            1, field.idle() => [!field.menu_is_open()];
            1, field.events.step() => [field.world().event_flags.contains(&511)];
        }
        for address in [0x20, 0x24, 0x28] {
            assert_eq!(field.events.memory().read(address, Width::S32)?, 0);
        }
        Ok(())
    }

    fn start_menu_caller(
        menu: Option<&str>,
        caller: &str,
        strict: bool,
    ) -> Result<(FieldSession, i32, Operation)> {
        let mut field = menu_session(menu, None, Diagnostics::new(strict))?;
        let files = &field.menu_resources.as_ref().unwrap().files;
        let mut sources = files.script_sources()?;
        sources.insert(
            "caller".into(),
            format!("script field; use game::ui; use game::story; {caller}"),
        );
        let caller = symphonia_script::compiler::compile(
            "caller",
            &sources,
            &resonance_events::authored::native_declarations(),
        )?;
        let handle = field
            .events
            .start_authored(Arc::new(caller.program), "caller::run", &[])?;
        field.events.step()?;
        let request = field.events.world.menu_request.as_ref().unwrap();
        let operation = request.operation.clone();
        Ok((field, handle, operation))
    }

    #[test]
    fn field_task_receives_closed_and_unavailable_from_stock_equip() -> Result<()> {
        let caller = r#"
            use menu::editor::Request;
            use menu::editor::Result;
            use menu::screens::Equip;
            pub task run() {
                let answer = await ui::open(Equip, Request::Member(0));
                match answer {
                    Result::Closed(slot) => { story::set_flag(41, slot == 0); },
                    Result::Unavailable => { return; },
                }
                let missing = await ui::open(Equip, Request::Member(1));
                match missing {
                    Result::Closed(slot) => { return; },
                    Result::Unavailable => { story::set_flag(42, true); },
                }
            }
        "#;
        let (mut field, handle, operation) = start_menu_caller(None, caller, true)?;

        // A queued request cannot be rerouted to an incompatible replacement.
        let mut wrong = field.fork(&mut Default::default());
        let request = wrong.events.world.menu_request.as_mut().unwrap();
        let Target::Script { key, .. } = &mut request.target else {
            unreachable!();
        };
        *key = resonance_content::menu_screen::Key::new("menus/question")?;
        let error = wrong.idle().unwrap_err();
        assert!(format!("{error:#}").contains("screen interface mismatch"));
        assert!(wrong.player_has_control());

        // Waiting for the player must not consume the exploration entrance timeout.
        let mut exploration = field.fork(&mut Default::default());
        exploration.allow_incomplete_scripts = true;
        exploration.entry_wait_ticks = 1199;
        timeline! {
            2, exploration.idle() => [exploration.menu_is_open(), exploration.events.is_active(handle)];
        }

        field.idle()?;
        let mut aborted = field.fork(&mut Default::default());
        assert!(
            aborted
                .events
                .finish_screen(&operation, &[0.into(), 0.into()])
                .is_err()
        );
        aborted.menu.as_mut().unwrap().closed = true;
        assert!(aborted.idle().is_err());
        assert!(aborted.player_has_control());
        assert!(!aborted.events.is_active(handle));

        field.idle()?;
        assert_eq!(field.menu.as_ref().unwrap().page(), Page::Equip);
        assert!(operation.is_pending());
        // Back out of the equipment slots, then close the character picker.
        field.advance(2, press(Button::Cancel));
        for flag in [41, 42] {
            field.until(120, FieldInput::default(), |field| !field.menu_is_open());
            assert!(!field.world().event_flags.contains(&flag));
            field.events.step()?;
            assert!(field.world().event_flags.contains(&flag));
        }
        assert!(!field.events.is_active(handle));
        Ok(())
    }

    #[test]
    fn only_a_returned_choice_resumes_the_waiting_task_tree() -> Result<()> {
        let caller = r#"
            asset Question: ui::Screen = "menus/question";
            pub task run() {
                let child = spawn ask();
                await child;
                story::set_flag(41, true);
            }
            task ask() {
                let choice = await ui::open(Question);
                story::set_flag(choice, true);
            }
        "#;
        for (body, expected) in [
            ("return;", Some(0)),
            ("ui::set_result(42);", Some(42)),
            ("ui::set_result(42); ui::select_character(-1);", None),
            ("while true { await ui::next_tick(); }", None),
        ] {
            let menu = format!("pub task run() {{ {body} }}");
            let (mut field, handle, operation) = start_menu_caller(Some(&menu), caller, false)?;
            field.idle()?;
            let mut cancelled = field.fork(&mut Default::default());
            cancelled.events.cancel_authored(handle)?;
            cancelled.idle()?;
            assert!(!cancelled.menu_is_open() && operation.is_pending());

            let escape = FieldInput {
                held_buttons: [Button::Cancel, Button::Menu].into(),
                ..Default::default()
            };
            field.until(120, escape, |field| !field.menu_is_open());
            let outcome =
                expected.map_or(Outcome::Cancelled, |value| Outcome::Completed(Some(value)));
            assert_eq!(operation.progress().outcome, Some(outcome));
            assert_eq!(field.events.is_active(handle), expected.is_some());
            for _ in 0..2 {
                field.events.step()?;
            }
            assert!(field.player_has_control());
            for flag in [0, 41, 42] {
                let set = expected.is_some_and(|choice| flag == 41 || i32::from(flag) == choice);
                assert_eq!(field.world().event_flags.contains(&flag), set);
            }
        }
        Ok(())
    }

    #[test]
    fn field_lighting_follows_the_presented_actor_instance_through_model_edits() {
        let code = commands! {
            SetEffectSetting(0, 0, 167, 148, 226),
            YieldCommand(0, 2),
            SetActorNodeVisibility(1, 0, 0),
            SetEffectSetting(0, 0, 255, 255, 255),
        };
        let mut field = scripted(code, named_model());
        field.events.world.current_field = Some(FieldKey::new("fields/scene-476").unwrap());
        for id in [1, 2] {
            field.spawn(id, 1, [2., 2., 0.]);
        }
        for expected in [[41, 37, 56], [45, 41, 60], [49, 45, 63]] {
            field.idle().unwrap();
            assert_eq!(field.character_light(2).bright, expected);
            assert_eq!(field.character_light(1).bright, expected);
        }
        field.spawn(1, 1, [2., 2., 0.]).light = Some(Default::default());
        assert_eq!(field.character_light(1).bright, [49, 45, 63]);
    }

    #[test]
    fn walking_and_running_emit_floor_material_footsteps_and_stop_when_idle() {
        use resonance_content::animation::{
            Interpolation::Linear,
            NodeTrack,
            fixture::{clip, keys},
        };
        use resonance_events::animation::slot;
        let mut model = test_model::skeletal_model(&[
            ("leg-01-left", None, [-3., 0., 0.]),
            ("leg-01-right", None, [12., 0., 0.]),
        ]);
        let rig = model.attachments.as_mut().unwrap();
        let stride = NodeTrack {
            translation: Some(keys(Linear, [0., 0.5], [[-12., 0., 0.], [-24., 0., 0.]])),
            ..NodeTrack::new(rig.skeleton.bones[0].bind)
        };
        let motion = Arc::new(clip(15., [stride]));
        for slot in [slot::IDLE, slot::WALK, slot::RUN] {
            rig.bind(None, slot, motion.clone()).unwrap();
            model.clips.insert(slot, 30);
        }
        for (run, prepared) in [(false, true), (true, true), (true, false)] {
            let mut model = model.clone();
            if !prepared {
                model.attachments = None;
            }
            let resources = ResourceLibrary {
                models: [(1, model)].into(),
                ..Default::default()
            };
            let mut field =
                session(EventRuntime::new(empty_program(), Arc::new(resources)).unwrap());
            let floor = |surface| {
                let mut slope = triangle_floor(surface, 10_000., -2500.);
                slope.vertices[2][2] = 2500.;
                slope
            };
            // An ignored coplanar surface must never supply splashes or sounds in either order.
            let ignored_water =
                floor(resonance_content::field::CollisionQuery::Player as u32 | 2 << 17 | 12 << 5);
            let mut ground = [ignored_water, floor(0)];
            if run {
                ground.reverse();
            }
            field.walkmesh = WalkMesh::new(&ground).unwrap();
            // Region attributes contribute the material independently of ground geometry.
            field.light_regions = WalkMesh::regions(&[floor(7 << 5 | 1 << 15)]).unwrap();
            field.world_mut().controlled_actor = 1;
            field.spawn(1, 1, [0.; 3]);
            field.enter_exploration("test recovery".into()).unwrap();
            if run {
                field.actor_mut(1).appearance.fixed_heading = Some(30.);
            }
            let mut count = 0;
            let input = FieldInput {
                run,
                ..walk([1., 0.])
            };
            for _ in 0..65 {
                field.send(input);
                let world = field.world();
                if let Some(mark) = world
                    .effects
                    .billboards
                    .values()
                    .last()
                    .filter(|p| p.born == world.tick)
                {
                    let actor = field.actor(1);
                    let (sin, cos) = actor.model_heading().to_radians().sin_cos();
                    let left_foot = (count % 2 == 0) == run;
                    let expected = if left_foot {
                        let elapsed = field.animation(1).sample(world.tick, 0, 30.);
                        // The left joint moves from -12 to -24 over the 30-tick clip.
                        -12. - 12. * elapsed / 30.
                    } else {
                        12.
                    };
                    let dx = mark.position[0] - actor.position[0] - expected * cos;
                    let dy = mark.position[1] - actor.position[1] - expected * sin;
                    assert!(dx.hypot(dy) < 0.001, "foot contact offset ({dx}, {dy})");
                    use resonance_events::effect::RotationOrder::Yxz;
                    let height = actor.position[2] + 4.;
                    observe!(format_args!("footstep {count}, run {run}");
                        (mark.position[2]-height).abs() < 0.001;
                        (mark.rotation[0].to_radians().tan()-0.25).abs() < 0.001;
                        mark.rotation[1] => 0.;
                        mark.rotation[2] => actor.model_heading();
                        !run || mark.rotation[2] == 30.;
                        matches!(mark.rotation_order, Yxz);
                    );
                    count += 1;
                }
            }
            let footstep = |sound: &AudioCommand| {
                matches!(
                    sound,
                    AudioCommand::Sound {
                        id: 18,
                        volume: 127,
                        pan: 64,
                        slot: None
                    }
                )
            };
            observe!(format_args!("run {run}, prepared {prepared}");
                field.audio().len() >= 4;
                field.audio().iter().all(footstep);
                count => if prepared { field.audio().len() } else { 0 };
                field.world().effects.refractions.is_empty();
            );
            field.world_mut().audio_commands.clear();
            for airborne in [false, true] {
                if airborne {
                    let player = field.actor_mut(1);
                    player.grounded = false;
                    player.position[2] = 100.;
                }
                field.advance(
                    40,
                    if airborne {
                        input
                    } else {
                        FieldInput::default()
                    },
                );
                assert!(field.audio().is_empty());
                assert_eq!(field.world().effects.billboards.len(), count);
            }
        }
    }

    #[test]
    fn automatic_menu_close_retires_compiler_context() {
        let byte = symphonia_script::COMPILER_TRANSIENT_BYTE;
        let events = runtime(
            vec![4, 0, 0, 0, 0x1000, byte, 5, 0x3010, 0x3000, 0x20ff],
            ResourceLibrary::default(),
        );
        let mut field = session(events);
        let mut menu = Menu::new(Page::Main, None, false);
        menu.closed = true;
        field.menu = Some(menu);
        assert_eq!(field.events.memory().read(byte, Width::S8).unwrap(), 5);
        field.idle().unwrap();
        assert!(field.menu.is_none());
        assert_eq!(field.events.memory().read(byte, Width::S8).unwrap(), 0);
    }

    #[test]
    fn non_modal_notice_allows_menu_without_bypassing_restrictions() {
        use resonance_events::dialogue::flags;
        let mut field = empty_session();
        let world = field.world_mut();
        world.insert_actor(world.controlled_actor, Actor::new(1, [0.; 3]));
        world.input_enabled = true;
        world.field_camera = Some(Default::default());
        world.party = Some(crate::menu_fixture::fixture().1);
        world
            .show_notice(
                resonance_events::dialogue::ResolvedMessage::from_spans(&[]),
                flags::PERSISTENT | flags::NON_MODAL | flags::INSTANT,
            )
            .unwrap();
        field.step_dialogue(FieldInput::default()).unwrap();
        assert!(!field.dialogue[&0].closed);
        field.checkpoint().unwrap();

        field.world_mut().menu_disabled = true;
        assert!(field.checkpoint().is_err());
        field.world_mut().menu_disabled = false;
        field.world_mut().dialogue.get_mut(&0).unwrap().flags &= !flags::NON_MODAL;
        assert!(field.checkpoint().is_err());
        field.world_mut().dialogue.get_mut(&0).unwrap().flags |= flags::NON_MODAL;
        field
            .world_mut()
            .show_choice_notice(
                resonance_events::dialogue::ResolvedMessage::from_spans(&[]),
                0,
                0,
            )
            .unwrap();
        field.world_mut().dialogue.get_mut(&1).unwrap().flags |= flags::NON_MODAL;
        assert!(field.checkpoint().is_err());
        field.world_mut().choices.clear();
        field.world_mut().dialogue.remove(&1);
        field.checkpoint().unwrap();
    }

    #[test]
    fn refreshed_instant_notices_draw_current_values_without_advancing_other_dialogue() {
        let code = commands! {
            ConfigureDialogue(1, 0, -2, 4, 0, 0, 0, 1),
            repeat(message in 2..6;
                ConfigureDialogue(0, 0x1806, 152, 56, 240, 48, 0, message),
                YieldCommand(0, 1)
            ),
            CloseDialogue(0)
        };
        let mut field = dialogue_session(
            &code,
            Default::default(),
            r#"
            empty = message_control(2, 0) + j"\0";
            ordinary = message_control(2, 0) + j"Ordinary dialogue\0";
            start = message_control(2, 0) + j"100\0";
            tick1 = message_control(2, 0) + j"99\0";
            tick2 = message_control(2, 0) + j"98\0";
            tick3 = message_control(2, 0) + j"97\0";"#,
        );
        for expected in ["99", "98", "97"] {
            field.idle().unwrap();
            let request = &field.world().dialogue[&0];
            let player = &field.dialogue[&0];
            assert_eq!(player.operation.id(), request.operation.id());
            assert!(player.window_visible() && player.fully_revealed());
            assert_eq!(player.current().text(), expected);
            assert_eq!(player.glyph_alpha(0), 255);
        }
        assert_eq!(field.dialogue[&1].opening_fraction(), Some(0.5));
        field.idle().unwrap();
        assert!(!field.dialogue[&0].operation.is_pending());
    }

    #[test]
    fn dialogue_animates_visible_duplicates_of_a_hidden_speaker() {
        let code = commands! {
            SpawnActor(202, 0, 0, 0, 0, 1, 0, 0),
            SetActorProperty(202, 12, 1),
            SpawnActor(202, 0, 0, 0, 0, 1, 0, 0),
            SpawnActor(203, 0, 0, 0, 0, 1, 0, 0),
            ConfigureDialogue(0, 0, -1, 202, 0, 0, 0, 1),
        };
        let resources = bound_model(1);
        let mut field = dialogue_session(
            &code,
            resources,
            r#"speaker = j"Mithos\0"; body = j"Everyone should become lifeless beings.\0";"#,
        );
        let duplicate = *field
            .world()
            .actors
            .keys()
            .find(|id| **id != 202 && **id != 203)
            .unwrap();
        assert!(field.actor(202).appearance.model_hidden);
        assert!(!field.actor(duplicate).appearance.model_hidden);
        let mut started = None;
        for _ in 0..300 {
            field.idle().unwrap();
            if field.dialogue[&0].is_talking() {
                let start = *started.get_or_insert(field.talking[&202]);
                assert_eq!(field.talking, [(202, start), (duplicate, start)].into());
            } else if started.is_some() {
                assert!(field.talking.is_empty());
                return;
            }
        }
        panic!("dialogue did not start and finish speaking");
    }

    #[test]
    fn prediction_runs_the_next_vm_tick_without_advancing_the_live_script() {
        let code = commands! { YieldCommand(0, 1), SetEventBit(123), };
        let mut field = scripted(code, Default::default());
        let pending = field.events.pending_operations();
        for _ in 0..10 {
            let mut fork = resonance_events::OperationFork::default();
            let mut branch = field.events.fork(&mut fork);
            branch.step().unwrap();
            assert!(branch.world.event_flags.contains(&123));
            assert_eq!(field.events.tick(), 0);
            assert!(!field.world().event_flags.contains(&123));
            assert_eq!(field.events.pending_operations(), pending);
        }
        field.idle().unwrap();
        assert!(field.world().event_flags.contains(&123));
    }

    #[test]
    fn predictions_use_fresh_inputs_and_match_committed_movement_with_collision() {
        let mut field = walking(1, [0.; 3], &[triangle_floor(0, 1000., 0.)]);
        let obstacle = field.spawn(2, 2, [80., 0., 0.]);
        obstacle.radius = 25.;
        obstacle.collidable = true;
        let original_random = field.random_state();
        let positive = walk([1., 0.]);
        let negative = walk([-1., 0.]);
        let mut storage = PredictionBuffer::new().unwrap();
        let allocation_counts = system_calls();
        let right = storage.predict(&field, positive).unwrap().unwrap();
        assert!(right.actor(1).position[0] > 0.);
        drop(right);
        let left = storage.predict(&field, negative).unwrap().unwrap();
        assert!(left.actor(1).position[0] < 0.);
        assert_eq!(field.actor(1).position, [0.; 3]);
        assert_eq!(field.events.tick(), 0);
        assert_eq!(field.random_state(), original_random);
        drop(left);
        assert_eq!(system_calls(), allocation_counts);
        for _ in 0..40 {
            // Many rendered frames must not change the next authoritative result.
            let before = field.actor(1).position;
            let allocation_counts = system_calls();
            for input in [positive, negative, positive, FieldInput::default()] {
                drop(storage.predict(&field, input).unwrap());
                assert_eq!(field.actor(1).position, before);
            }
            let predicted = storage.predict(&field, positive).unwrap().unwrap();
            assert_eq!(system_calls(), allocation_counts);
            field.send(positive);
            assert_eq!(predicted.events.tick(), field.events.tick());
            assert_eq!(predicted.actor(1).position, field.actor(1).position);
            assert_eq!(predicted.actor(1).heading, field.actor(1).heading);
            assert_eq!(predicted.random_state(), field.random_state());
        }
        assert!(field.actor(1).position[0] < 80.);
    }

    #[test]
    fn a_menu_repeat_waits_for_the_committed_tick() {
        let mut field = empty_session();
        field.menu = Some(Menu::new(Page::Main, None, false));
        let right = walk([1., 0.]);
        let tap = press(Button::Right);
        let selection = |field: &FieldSession| {
            let menu = field.menu.as_ref().unwrap();
            menu.ui.get("menu::main_state::selected", 0)
        };
        let predicted = |field: &FieldSession, input| {
            selection(
                &field
                    .predict_next(input, &mut Default::default())
                    .unwrap()
                    .unwrap(),
            )
        };
        // Even a tap released between ticks is already latched.
        assert_eq!(predicted(&field, tap), 1);
        field.advance(31, right);
        assert_eq!(selection(&field), 1);
        // Either outcome is still possible on tick 32.
        assert_eq!(predicted(&field, right), 1);
        let mut released = field.fork(&mut Default::default());
        released.idle().unwrap();
        assert_eq!(selection(&released), 1);
        field.send(right);
        assert_eq!(selection(&field), 2);
    }

    /// Each speculation must release its arena before the next one starts.
    /// Keep the last prediction for comparison with the committed update.
    #[track_caller]
    pub(crate) fn predict_repeatedly<T>(mut predict: impl FnMut() -> Result<T>) -> Result<T> {
        let counts = system_calls();
        for _ in 0..3 {
            drop(predict()?);
        }
        let next = predict()?;
        assert_eq!(counts, system_calls());
        Ok(next)
    }

    #[test]
    fn menu_predictions_use_fixed_slots_while_field_time_is_paused() {
        let mut field = empty_session();
        // Load the shared program before stepping the bounded, disposable simulation.
        let mut menu = Menu::new(Page::Slots(crate::menu::Mode::Load), None, false);
        menu.prepare_scripts().unwrap();
        field.menu = Some(menu);
        let mut storage = PredictionBuffer::new().unwrap();
        for _ in 0..40 {
            let tick = field.events.tick();
            let menu_tick = field.menu.as_ref().unwrap().tick;
            let prediction =
                predict_repeatedly(|| storage.predict(&field, FieldInput::default())).unwrap();
            assert_eq!(field.menu.as_ref().unwrap().tick, menu_tick);
            let next = prediction.unwrap();
            assert_eq!(next.events.tick(), tick);
            field.idle().unwrap();
            let frame = |field: &FieldSession| {
                let menu = field.menu.as_ref().unwrap();
                (menu.tick, menu.foreground_fade())
            };
            assert_eq!(frame(&next), frame(&field));
        }
    }

    #[test]
    fn a_predicted_scene_handoff_is_discarded_without_dispatching_it() {
        let code = commands! { YieldCommand(0, 1), ChangeField(100, 10, 20, 30, 90), };
        let (_root, library) = crate::menu_fixture::library_with(|_| Ok(())).unwrap();
        let resources = ResourceLibrary {
            fields: library.catalogue().unwrap().clone(),
            library: Some(library),
            ..Default::default()
        };
        let mut field = scripted(code, resources);
        let mut storage = PredictionBuffer::new().unwrap();
        let allocation_counts = system_calls();
        for _ in 0..8 {
            let prediction = storage.predict(&field, FieldInput::default()).unwrap();
            assert!(prediction.is_none());
            assert!(field.world().field_transition.is_none());
            assert_eq!(field.events.tick(), 0);
        }
        assert_eq!(system_calls(), allocation_counts);
        field.idle().unwrap();
        assert_eq!(
            field.world().field_transition.as_ref().unwrap().map,
            FieldKey::new("fields/test").unwrap()
        );
    }

    #[test]
    fn predicting_dialogue_completion_preserves_live_tokens_and_input() {
        let mut field = choice_session();
        field.advance(100, FieldInput::default());
        let tokens: Vec<_> = field
            .world()
            .dialogue
            .values()
            .map(|d| (d.operation.clone(), d.operation.progress().outcome))
            .collect();
        assert!(!tokens.is_empty());
        let tick = field.events.tick();
        let audio = format!("{:?}", field.audio());
        let mut storage = PredictionBuffer::new().unwrap();
        let allocation_counts = system_calls();
        let skip = FieldInput {
            skip_dialogue: true,
            ..press(Button::Accept)
        };
        for _ in 0..8 {
            storage.predict(&field, skip).unwrap();
        }
        assert_eq!(system_calls(), allocation_counts);
        assert_eq!(field.events.tick(), tick);
        assert_eq!(format!("{:?}", field.audio()), audio);
        for (operation, outcome) in tokens {
            assert_eq!(operation.progress().outcome, outcome);
        }
    }

    #[test]
    fn skipping_finishes_a_blocking_movie_even_with_player_input_enabled() {
        use crate::menu_fixture::{library_with, write};
        use resonance_content::movie::{BINDINGS, Key};
        use serde_json::json;
        let (_root, library) = library_with(|root| {
            let key = Key::new("movies/test")?;
            write(
                root,
                &key.entry_path(),
                &json!({"file":"movies/test/movie.m1v","audio":"movies/test/audio.flac"}),
            )?;
            write(root, BINDINGS, &json!({"1":key.as_str()}))
        })
        .unwrap();
        let code = commands! { PlayMovieBlocking(1), };
        let mut field = scripted(
            code,
            ResourceLibrary {
                library: Some(library),
                ..Default::default()
            },
        );
        field.world_mut().input_enabled = true;
        field.world_mut().mapped_input_disabled = false;
        assert!(field.player_has_control());
        assert!(field.can_skip_event());
        assert!(!field.skip_event_step().unwrap());
        assert!(!field.world().blocked_by_movie());
        assert!(field.skip_event_step().unwrap());
    }

    #[test]
    fn skipping_stops_for_a_choice_without_selecting_it() {
        let mut field = choice_session();
        for _ in 0..200 {
            if field.skip_event_step().unwrap() {
                break;
            }
        }
        assert!(!field.can_skip_event());
        let choices = &field.world().choices;
        assert!(choices.values().any(|choice| choice.operation.is_pending()));
        assert!(!field.player_has_control());
    }

    fn triangle(surface: u32, [x, y]: [f32; 2], [right, top]: [f32; 2], z: f32) -> CollisionGroup {
        CollisionGroup {
            surface,
            vertices: vec![[x, y, z], [right, y, z], [x, top, z]],
            triangles: vec![[0, 1, 2]],
        }
    }

    fn test_floor(surface: u32, z: f32) -> CollisionGroup {
        triangle(surface, [0.; 2], [10.; 2], z)
    }

    pub(super) fn session(events: EventRuntime) -> FieldSession {
        FieldSession::from_events(
            events,
            FieldKey::new("fields/test").unwrap(),
            WalkMesh::new(&[test_floor(0, 0.)]).unwrap(),
            Default::default(),
        )
    }

    #[test]
    fn scripts_read_the_current_ground_surface_and_clear_it_in_air() {
        let code = commands! { repeat(_ in 0..4; YieldCommand(0, 1), GetActorProperty(100, 52)) };
        let mut field = scripted(code, Default::default());
        field.walkmesh = WalkMesh::new(&[test_floor(0x96, 0.), test_floor(0x96, 600.)]).unwrap();
        let mut underside = test_floor(0x8000, 3.);
        underside.triangles[0].reverse();
        field.light_regions =
            WalkMesh::regions(&[test_floor(0xC101, 2.), test_floor(0, 0.), underside]).unwrap();
        let lower_light = resonance_events::effect::CharacterLight {
            bright: [30, 40, 50],
            ..Default::default()
        };
        field
            .world_mut()
            .character_lights
            .insert(1, lower_light.clone());
        for (z, expected) in [(0., lower_light), (600., Default::default())] {
            let actor = Actor::new(1, [2., 2., z]);
            assert_eq!(
                field
                    .light_regions
                    .actor_light(&field.world().character_lights, &actor),
                expected,
                "z={z}"
            );
        }
        field.spawn(100, 1, [2., 2., 10.]);
        timeline! { 1, field.idle() => [field.read_i32(0x20) => 0xC197]; }
        field.actor_mut(100).position[2] = 600.;
        timeline! { 1, field.idle() => [field.read_i32(0x20) => 0x96]; }
        field.actor_mut(100).grounded = false;
        timeline! { 1, field.idle() => [field.read_i32(0x20) => 0]; }
        let actor = field.actor_mut(100);
        actor.grounded = true;
        actor.position = [100., 100., 0.];
        timeline! { 1, field.idle() => [field.read_i32(0x20) => 0]; }
    }

    #[test]
    fn grounding_depends_on_actor_role_instead_of_resource_number() {
        for (resource, anchor) in [
            (24, false),
            (7, true),
            (SCENERY_RESOURCE_BASE + 5, false),
            (SCENERY_RESOURCE_BASE + 5, true),
        ] {
            let mut field = empty_session();
            let actor = field.spawn(100, resource, [2., 2., 20.]);
            actor.interaction_anchor = anchor;
            actor.collidable = false;
            field.advance(2, FieldInput::default());
            assert_eq!(field.actor(100).position[2], if anchor { 20. } else { 0. });
        }
    }

    #[test]
    fn enemies_chase_past_actor_cylinders_after_a_live_barrier_opens() {
        let code = commands! { SpawnEnemyActor(2, 0, 0, 0, 0, 0, 0, 0, 8, 0, 2, 1, 0, 1, 600, 0), };
        let resources = bound_model(2);
        let mut session = scripted(code, resources);
        session.walkmesh = open_ground(500.);
        session.place_player(1, [0., -300., 0.]).grounded = false;
        session.spawn(4, 4, [0., -40., 0.]);
        let door = session.spawn(3, 3, [0., -150., 0.]);
        door.grounded = false;
        door.model_collision = Some(solid_box([-100., -10., 0.], [100., 10., 200.]));
        session.idle().unwrap();
        assert!(!session.actor(2).enemy.as_ref().unwrap().alerted);
        session.actor_mut(3).position[2] = 300.;
        session.idle().unwrap();
        assert!(session.actor(2).enemy.as_ref().unwrap().alerted);
        session.advance(16, FieldInput::default());
        let enemy = session.actor(2);
        let obstacle = session.actor(4);
        assert!(enemy.position[1] + enemy.radius < obstacle.position[1] - obstacle.radius);
    }

    #[test]
    fn sliding_ground_preserves_momentum_until_a_wall_or_ordinary_floor() {
        let floor = |surface, left, right| flat_floor(surface, [left, right], [-300., 300.], 0.);
        let ice = [floor(0, -300., 0.), floor(SLIDING_SURFACE, 0., 300.)];
        let mut session = walking(0, [-18., 0., 0.], &ice);
        let player = session.world().controlled_actor;
        // Run onto the surface, then release and try steering across the slide.
        let released = run([0.; 2]);
        session.advance(2, run([1., 0.]));
        assert_eq!(session.actor(player).position, [6., 0., 0.]);
        session.send(released);
        let actor = session.player_after(run([0., 1.]));
        assert_eq!(actor.position, [30., 0., 0.]);
        assert!(actor.motion.is_none());
        assert!(session.checkpoint().is_err());

        session.advance(60, released);
        let stopped = session.actor(player).position;
        assert!(stopped[0] > 200. && stopped[0] <= 300.);
        assert_eq!(session.player_after(released).position, stopped);
        assert!(!session.player_movement.sliding(session.actor(player)));

        // At the wall a new direction starts at sliding speed, even with Run held.
        session.send(run([0., 1.]));
        assert_eq!(
            session.player_after(released).position,
            [stopped[0], 16., 0.]
        );

        // Authored relocation discards momentum. Leaving ice restores normal stops.
        session.actor_mut(player).position = [30., 0., 0.];
        assert_eq!(session.player_after(released).position, [30., 0., 0.]);
        session.send(run([-1., 0.]));
        session.advance(10, released);
        assert_eq!(session.actor(player).position, [-2., 0., 0.]);
        session.send(run([0., 0.25]));
        assert_eq!(session.player_after(released).position, [-2., 3., 0.]);

        // With this camera, right starts a slide along +X and up-right along +Y.
        let mut camera = resonance_events::camera::CameraRig::following(player);
        camera.current_mut().angles[2] = 42.;
        camera.snap_follow_view(&session.world().actors);
        session.world_mut().field_camera = Some(camera);
        let mut launch = |direction| {
            session.actor_mut(player).position = [100., 0., 0.];
            session.player_after(run(direction)).position
        };
        assert_eq!(launch([0.85, 0.5]), [108., 0., 0.]);
        assert_eq!(launch([0.12, -0.9]), [100., -8., 0.]);
        assert_eq!(launch([0.5, -0.5]), [100., 0., 0.]);
        let diagonal = launch([1., 1.]);
        assert!(diagonal[0] == 100. && diagonal[1] > 0.);
        assert_eq!(launch([0.85, 0.51]), diagonal);
    }

    #[test]
    fn mapped_pause_blocks_walking_but_preserves_scripted_motion() {
        let mut session = walking(0, [0.; 3], &[triangle_floor(0, 500., 0.)]);
        let player = session.world().controlled_actor;
        session.world_mut().mapped_input_disabled = true;
        let input = walk([1., 0.]);
        assert_eq!(session.player_after(input).position, [0.; 3]);
        session.actor_mut(player).motion = Some(ActorMotion {
            target: [12., 0., 0.],
            speed: 3.,
        });
        for x in [3., 6., 9., 12.] {
            assert_eq!(session.player_after(input).position, [x, 0., 0.]);
        }
        session.world_mut().mapped_input_disabled = false;
        assert_eq!(session.player_after(input).position, [16., 0., 0.]);
    }

    #[test]
    fn control_handoff_recovers_unsupported_landings_without_changing_valid_poses_or_falls() {
        use FieldAction::{Climb, Descend, Jump, Operate};
        for (x, z, exit, recovered, walked) in [
            (-80, 0, None, [0., 0.], [4., 0.]),
            (150, 0, None, [150., 0.], [154., 0.]),
            (100, 200, None, [100., 200.], [100., 191.]),
            (-80, 0, Some(Climb), [-80., 0.], [-80., 0.]),
            (-80, 0, Some(Descend), [-80., 0.], [-80., 0.]),
            (-80, 0, Some(Jump), [-80., 0.], [-80., 0.]),
            (-80, 0, Some(Operate), [0., 0.], [4., 0.]),
        ] {
            let code = commands! {
                DisableMappedInput(),
                YieldCommand(0, 1),
                SetActorPosition(1, x, 100, z),
                EnableMappedInput(),
            };
            let mut field = scripted(code, Default::default());
            field.walkmesh = WalkMesh::new(&[flat_floor(0, [0., 400.], [0., 400.], 0.)]).unwrap();
            field.world_mut().controlled_actor = 1;
            field.spawn(1, 1, [100., 100., 0.]);
            if let Some(action) = exit {
                field.world_mut().triggers.push(trigger(
                    42,
                    TriggerShape::Triangle([[-120., 60., 0.], [-40., 60., 0.], [-80., 140., 0.]]),
                    200.,
                    Some([action as u32, 0, 0]),
                ));
            }
            assert!(!field.player_has_control());
            field.until(4, FieldInput::default(), FieldSession::player_has_control);
            let position = |[x, z]: [f32; 2]| [x, 100., z];
            assert_eq!(
                field.actor(1).position,
                position(recovered),
                "exit {exit:?}"
            );
            let actual = field.player_after(walk([1., 0.])).position;
            assert_eq!(actual, position(walked), "exit {exit:?}");
        }
    }

    #[test]
    fn moving_npcs_stop_at_authored_body_radii_without_trapping_the_player() {
        for (player_radius, npc_radius, height, collidable, movement, paused) in [
            (42., 42., 0., true, 0, false),
            (20., 70., 0., true, 0, false),
            (42., 42., 100., true, 0, false),
            (42., 42., 151., true, 0, false),
            (42., 42., 0., true, 1, false),
            (42., 42., 0., true, 2, false),
            (42., 42., 0., false, 2, false),
            (42., 42., 0., true, 2, true),
        ] {
            let layers = [0., height].map(|z| triangle_floor(0, 500., z));
            let mut session = walking(0, [0.; 3], &layers);
            let player_id = session.world().controlled_actor;
            session.actor_mut(player_id).radius = player_radius;
            let npc = session.spawn(304, 14, [0., 140., height]);
            npc.radius = npc_radius;
            npc.collidable = collidable;
            let mut autonomy = resonance_events::Autonomy::new(
                resonance_events::Behavior::Wander,
                2.,
                npc.position,
            );
            autonomy.activity = resonance_events::Activity::Walk;
            autonomy.initialized = true;
            autonomy.remaining = 1000;
            if movement == 2 {
                npc.motion = Some(ActorMotion {
                    target: [0., -400., height],
                    speed: 2.,
                });
            } else {
                if movement == 1 {
                    autonomy.behavior = resonance_events::Behavior::FollowPath;
                    npc.path.count = 1;
                    npc.path.points[0] = [0., -400., height];
                }
                npc.autonomy = Some(autonomy);
            }
            session.world_mut().mapped_input_disabled = paused;
            session.advance(90, FieldInput::default());
            let npc = session.actor(304);
            if height <= ACTOR_CONTACT_HEIGHT && collidable && !paused {
                assert!(
                    npc.position[1] >= player_radius + npc_radius,
                    "NPC penetrated the player: {:?}",
                    npc.position
                );
                assert!(npc.position[1] < player_radius + npc_radius + 2.);
            } else {
                assert!(
                    npc.position[1] < 0.,
                    "disabled, paused, or vertically separate collision must not block the NPC"
                );
            }
            session.send(walk([1., 0.]));
            assert_eq!(
                session.actor(player_id).position[0],
                if paused { 0. } else { 4. }
            );
        }
    }

    #[test]
    fn overlapping_scripted_npcs_can_separate_while_player_contact_clips_each_axis() {
        for moving_npc in [false, true] {
            for separation in [0., 60.] {
                for direction in [[-1., 0.], [1., 0.], [0., 1.]] {
                    let mut session = empty_session();
                    session.walkmesh = open_ground(500.);
                    let world = session.world_mut();
                    world.input_enabled = true;
                    world.controlled_actor = 1;
                    let (moving, stationary) = if moving_npc { (304, 1) } else { (1, 304) };
                    let offset = |distance| [direction[0] * distance, direction[1] * distance, 0.];
                    world.insert_actor(moving, Actor::new(1, [0.; 3]));
                    world.insert_actor(stationary, Actor::new(2, [separation, 0., 0.]));
                    let input = if moving_npc {
                        world.actors.get_mut(&moving).unwrap().motion = Some(ActorMotion {
                            target: offset(100.),
                            speed: 4.,
                        });
                        FieldInput::default()
                    } else {
                        walk(direction)
                    };
                    session.send(input);
                    let blocked = !moving_npc || (separation > 0. && direction[0] > 0.);
                    assert_eq!(
                        session.actor(moving).position,
                        if blocked { [0.; 3] } else { offset(4.) },
                        "npc={moving_npc}, separation={separation}, direction={direction:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn falling_player_keeps_descending_with_input_and_can_walk_after_landing() {
        let mut session = empty_session();
        session.walkmesh = open_ground(500.);
        let player = session.world().controlled_actor;
        session.spawn(player, 1, [0., 0., 100.]).grounded = false;
        assert_eq!(
            session.player_after(FieldInput::default()).position[2],
            100.
        );
        session.world_mut().input_enabled = true;
        session.actor_mut(player).grounded = true;
        let right = walk([1., 0.]);
        for height in [91., 73., 46., 10., 10.] {
            assert_eq!(session.player_after(right).position, [0., 0., height]);
        }
        assert_eq!(session.player_after(right).position, [4., 0., 0.]);
    }

    fn moving_floor(z: f32, surface: CollisionGroup) -> Actor {
        let mut actor = Actor::new(SCENERY_RESOURCE_BASE, [0., 0., z]);
        actor.grounded = false;
        actor.collidable = false;
        actor.model_collision = Some(Arc::new(ModelCollision {
            floors: vec![surface],
            solids: Vec::new(),
        }));
        actor
    }

    #[test]
    fn moving_platform_carries_player_and_blocks_until_they_leave_its_surface() {
        let code = commands! { YieldCommand(0, 1), ConfigureActorAnimation(500, 0, 0, 0, 0), };
        let mut session = scripted(code, ResourceLibrary::default());
        session.world_mut().controlled_actor = 1;
        session.world_mut().input_enabled = true;
        let block = session.spawn(2, SCENERY_RESOURCE_BASE + 1, [-10., -15., 100.]);
        block.grounded = false;
        block.collidable = false;
        block.pushable = true;
        let mut platform = moving_floor(100., platform_floor([-40., 40.], [-40., 40.], 0.));
        platform.appearance.fixed_heading = Some(0.);
        session.world_mut().insert_actor(500, platform);
        for fixed_heading in [Some(0.), None] {
            session.actor_mut(500).appearance.fixed_heading = fixed_heading;
            for target in [
                [120., 0., 100.],
                [0., 120., 100.],
                [0., 0., 220.],
                [0., 0., 20.],
                [120., 0., -20.],
            ] {
                // Changing travel direction must not rotate a rider's offset,
                // whether or not the collision model keeps a fixed heading.
                let tick = session.world().tick;
                let player = session.spawn(1, 1, [10., 15., 100.]);
                player.interaction_disabled = true;
                player.scripted_animation = true;
                player.animation = Some(resonance_events::Animation::new(
                    1,
                    resonance_events::animation::slot::WALK,
                    30,
                    tick,
                ));
                session.world_mut().audio_commands.clear();
                session.actor_mut(2).position = [-10., -15., 100.];
                let platform = session.actor_mut(500);
                platform.position = [0., 0., 100.];
                platform.motion = Some(ActorMotion { target, speed: 12. });
                for _ in 0..12 {
                    session.idle().unwrap();
                    let platform = session.actor(500).position;
                    for (id, offset) in [(1, [10., 15., 0.]), (2, [-10., -15., 0.])] {
                        let position = session.actor(id).position;
                        assert!(
                            (0..3).all(|axis| (position[axis] - platform[axis] - offset[axis])
                                .abs()
                                < 0.001),
                            "rider {id}: {position:?} != {platform:?}"
                        );
                    }
                }
                assert!(matches!(
                    session.audio(),
                    [AudioCommand::Sound { id: 11, .. }]
                ));
            }
        }
        // Stepping onto a dock ends the ride, including its overlap with the
        // moving floor.
        session.walkmesh =
            WalkMesh::new(&[platform_floor([40., 200.], [-100., 100.], 100.)]).unwrap();
        session.actor_mut(1).position = [39., 0., 100.];
        let platform = session.actor_mut(500);
        platform.position = [0., 0., 100.];
        platform.face(180.);
        platform.motion = Some(ActorMotion {
            target: [0., 120., 100.],
            speed: 4.,
        });
        session.send(walk([1., 0.]));
        let player = session.actor(1).position;
        assert!(player[0] > 40. && player[2] == 100., "{player:?}");
        session.advance(4, FieldInput::default());
        assert_eq!(session.actor(1).position[1], player[1]);
    }

    #[test]
    fn live_scenery_floors_connect_a_gap_and_follow_transforms() {
        let mut session = walking(
            1,
            [0., -80., 0.],
            &[
                platform_floor([-100., 100.], [-200., 0.], 0.),
                platform_floor([-100., 100.], [240., 500.], 20.),
            ],
        );
        let mut bridge = moving_floor(10., platform_floor([0., 120.], [-80., 80.], 10.));
        bridge.visible = false;
        bridge.face(90.);
        bridge.scale_percent[0] = 200;
        bridge.ring_contact_disabled = true;
        session.world_mut().insert_actor(500, bridge);
        let forward = run([0., 1.]);
        session.advance(50, forward);
        let reached = session.actor(1).position;
        assert!(
            reached[1] > 300. && (reached[2] - 20.).abs() < 0.001,
            "{reached:?}"
        );
        let floor = session.collision().surface_below([0., 120., 40.]).unwrap();
        assert_eq!((floor.height, floor.attributes), (20., 7));

        session.actor_mut(500).position[0] = 400.;
        let moved = session.collision();
        assert!(moved.ground_surface([0., 120., 20.]).is_none());
        assert!(moved.ground_surface([400., 120., 20.]).is_some());
        session.world_mut().actors.remove(&500);
        let removed = session.collision();
        assert!(removed.surface_below([400., 120., 40.]).is_none());
        session.actor_mut(1).position = [0., -80., 0.];
        session.advance(50, forward);
        assert!(session.actor(1).position[1] < 0.);
    }

    #[test]
    fn exploration_fallback_retires_save_point_and_caption_actors() {
        let mut session = choice_session();
        let world = session.world_mut();
        world.insert_actor(world.controlled_actor, Actor::new(1, [2., 2., 0.]));
        world.insert_actor(
            500,
            Actor::new(resonance_content::field::SAVE_POINT_RESOURCE, [0.; 3]),
        );
        world.save_points.push(resonance_events::SavePoint {
            actor: 500,
            position: [0.; 3],
            resource: resonance_content::field::SAVE_POINT_RESOURCE,
            born: 0,
            active: true,
            unlock_flag: None,
            glow_scale: 1.,
        });
        world.insert_actor(999_989, Actor::empty([0.; 3]));
        world.overlays.insert(
            999_989,
            resonance_events::Overlay {
                resource: 0,
                born: 0,
                size: [0; 2],
                rgba: [255; 4],
                duration: 60,
                kind: resonance_events::OverlayKind::LocationCaption { hold_ticks: 60 },
            },
        );
        session
            .enter_exploration("unsupported event".into())
            .unwrap();
        let world = session.world();
        assert!(world.save_points.is_empty());
        assert!(world.overlays.is_empty());
        assert!(!world.actors.contains_key(&500));
        assert!(!world.actors.contains_key(&999_989));
        assert!(world.actors.contains_key(&world.controlled_actor));
    }

    #[test]
    fn exploration_fallback_recovers_initial_and_later_script_failures_and_walks() {
        for initial in [false, true] {
            let words = commands! {
                when(!initial;
                    YieldCommand(0, 2), SetActorNodeVisibility(1, 0, 0),
                    properties(1; 7 => 1, 35 => 90)
                ),
                AdjustOverlimit(0, 0), SetEventBit(123)
            };
            let program = decode(scenario(&words, &[])).unwrap();
            if initial {
                assert!(EventRuntime::new(program.clone(), Default::default()).is_err());
            }
            let mut session = empty_session();
            session.allow_incomplete_scripts = true;
            let mut world = GameWorld::default();
            world.controlled_actor = 1;
            world.current_field = Some(FieldKey::new("fields/scene-95").unwrap());
            let mut player = Actor::new(1, [2., 2., 0.]);
            player.tilt = [30, 0];
            player.visible = false;
            world.insert_actor(1, player);
            let mut prop = Actor::new(2, [0.; 3]);
            prop.model_collision = Some(solid_box([-100., -100., 0.], [100., 100., 100.]));
            world.insert_actor(2, prop);
            session.events = EventRuntime::with_state_motion(
                program,
                Arc::new(named_model()),
                world,
                Default::default(),
                true,
                |_, _, _| {},
            )
            .unwrap();
            session.walkmesh = open_ground(1000.);
            if let Some(reason) = session.events.exploration_error.clone() {
                session.enter_exploration(reason).unwrap();
            }
            for _ in 0..4 {
                session.idle().unwrap();
                if session.events.exploration_error.is_some() {
                    let player = session.world().field_model_actor(1).unwrap();
                    assert!(player.field_model_pose().visible());
                    assert_eq!(player.tilt_degrees(), [0.; 2]);
                }
            }
            assert!(session.player_has_control());
            assert!(session.events.exploration_error.is_some());
            assert_eq!(session.world().brightness(), 1.);
            assert!(!session.world().event_flags.contains(&123));
            let before = session.actor(1).position;
            session.send(walk([1., 0.]));
            assert_ne!(session.actor(1).position, before);
        }
    }

    #[test]
    fn line_contacts_dispatch_before_presenting_the_same_update() {
        for confirmed in [false, true] {
            let contact = commands! {
                DisableMappedInput(),
                SetTransitionMode(1, 20),
                YieldCommand(0, 20),
                EnableMappedInput(),
            };
            let code = scenario(
                &commands!(),
                &[(if confirmed { 2 } else { 1 }, 42, &contact)],
            );
            let mut session = session(runtime(code, ResourceLibrary::default()));
            session.walkmesh = WalkMesh::new(&[triangle(0, [-1000.; 2], [1000.; 2], 0.)]).unwrap();
            session.place_player(1, [-496., -317., 0.]);
            let world = session.world_mut();
            world.fade = Some(resonance_events::Fade {
                start_tick: 0,
                duration: 1,
                from: 0.,
                to: 0.,
                white: false,
            });
            world.triggers.push(trigger(
                42,
                TriggerShape::Line([[-540., -264., 0.], [-540., -380., 0.]]),
                200.,
                confirmed.then_some([0; 3]),
            ));
            session.send(walk([-1., 0.]));
            if confirmed {
                assert!(session.world().input_enabled);
                assert_eq!(session.world().fade.as_ref().unwrap().alpha(1), 0.);
                session.send(press(Button::Accept));
            }
            let world = session.world();
            let tick = if confirmed { 2 } else { 1 };
            assert_eq!(world.tick, tick);
            assert_eq!(world.actors[&1].position, [-500., -317., 0.]);
            assert!(!world.input_enabled);
            let fade = world.fade.as_ref().unwrap();
            assert_eq!(fade.start_tick, tick);
            assert!((fade.alpha(tick) - 13.8).abs() < 0.0001, "{fade:?}");
            session.send(walk([-1., 0.]));
            let world = session.world();
            assert_eq!(world.actors[&1].position, [-500., -317., 0.]);
            assert!((world.fade.as_ref().unwrap().alpha(tick + 1) - 26.6).abs() < 0.0001);
            session.advance(30, FieldInput::default());
            assert!(session.world().input_enabled);
            session.world_mut().fade = None;
            session.send(press(Button::Accept));
            assert_eq!(session.world().input_enabled, !confirmed);
        }
    }

    #[test]
    fn solid_actor_contact_dispatches_when_collision_prevents_penetration() {
        // The ambient script releases the player's animation on the same tick as input.
        let main = commands! {
            YieldCommand(0, 1),
            ConfigureActorAnimation(1, 0, 0, 0, 0),
            SetEventBit(78),
        };
        let code = scenario(&main, &[(0, (-2i32) as u32, &commands!(SetEventBit(77)))]);
        // At x=240 the floor ends before the player can approach the callback actor.
        for (resource, x, contact, triggered) in [
            (2, 0., true, true),
            (2, 0., false, false),
            (SCENERY_RESOURCE_BASE + 0x100, 0., true, true),
            (2, 240., true, false),
        ] {
            let mut session = session(runtime(code.clone(), ResourceLibrary::default()));
            session.walkmesh = open_ground(500.);
            session.place_player(1, [x, 0., 0.]).radius = 25.;
            let obstacle = session.spawn(42, resource, [x + 52., 0., 0.]);
            obstacle.radius = 25.;
            obstacle.contact_event = contact;
            session.send(walk([1., 0.]));
            assert_eq!(session.actor(1).position, [x, 0., 0.]);
            assert_eq!(session.world().event_flags.contains(&77), triggered);
            if !contact {
                assert!(session.world().event_flags.contains(&78));
            }
        }
    }

    #[test]
    fn small_player_moves_slower_and_can_approach_a_narrow_floor_edge() {
        use resonance_events::PlayerSize;
        let mut positions = Vec::new();
        for (size, edge) in [
            (PlayerSize::Normal, 60. ..=64.),
            (PlayerSize::Small, 86. ..=88.),
        ] {
            let mut session = empty_session();
            session.walkmesh =
                WalkMesh::new(&[flat_floor(0, [-100., 100.], [-100., 100.], 0.)]).unwrap();
            session.place_player(1, [0.; 3]);
            session.world_mut().player_size = size;
            let input = walk([1., 0.]);
            let walked = session.player_after(input).position[0];
            positions.push(walked);
            let ran = session.player_after(run([1., 0.])).position[0] - walked;
            assert!((ran - 3. * walked).abs() < 0.0001);
            session.advance(100, input);
            let x = session.actor(1).position[0];
            assert!(edge.contains(&x), "{x}");
        }
        assert!((positions[0] / positions[1] - 3.).abs() < 0.0001);
    }

    #[test]
    fn movement_heading_matches_the_input_direction() {
        for (delta, expected) in [
            ([0., -1.], 0.),
            ([1., 0.], 90.),
            ([0., 1.], 180.),
            ([-1., 0.], 270.),
        ] {
            assert_eq!(movement_heading(delta), expected);
        }
    }

    #[test]
    fn scripted_door_approach_can_leave_the_floor_while_keyboard_movement_stays_bounded() {
        let start = [-2855.4521, 1513.175, 66.4043];
        let approach = [-2935.7058, 1510.4801, 192.68102];
        for scripted in [false, true] {
            let mut session = empty_session();
            let door = triangle(0, [-2925., 1400.], [-2700., 1700.], start[2]);
            session.walkmesh = WalkMesh::new(&[door]).unwrap();
            session.world_mut().input_enabled = !scripted;
            session.world_mut().controlled_actor = 1;
            session.spawn(1, 1, start).motion = scripted.then_some(ActorMotion {
                target: approach,
                speed: 6.,
            });
            session.advance(15, walk([-1., 0.]));
            let actor = session.actor(1);
            assert_eq!(actor.position[2], start[2]);
            if scripted {
                assert_eq!(actor.position[..2], approach[..2]);
                assert!(
                    actor.motion.is_none(),
                    "approach must finish before the door timeout"
                );
            } else {
                assert!(actor.position[0] < start[0]);
                assert!(session.walkmesh.surface(actor.position, 0.).is_some());
            }
        }
    }

    fn select_next(button: Button) -> FieldInput {
        FieldInput {
            direction: [0., -1.],
            ..press(button)
        }
    }

    fn reveal_choices(session: &mut FieldSession) {
        for _ in 0..120 {
            if session.world().choices.contains_key(&1)
                && session
                    .dialogue
                    .get(&1)
                    .is_some_and(|page| page.accepts_input() && page.fully_revealed())
            {
                return;
            }
            session.idle().unwrap();
        }
        panic!("script never finished revealing the question and choices");
    }

    #[test]
    fn simultaneous_replies_close_on_the_same_confirmation() {
        let code = commands! {
            ConfigureDialogue(0, 0, -2, 1, 0, 0, 0, 0),
            ConfigureDialogue(2, 0, -2, 1, 0, 0, 0, 0),
            YieldCommand(3, 0),
        };
        let mut session = dialogue_session(&code, Default::default(), r#"reply = j"Yeah!\0";"#);
        session.advance(60, FieldInput::default());
        assert!(session.dialogue.values().all(|d| d.accepts_input()));
        session.send(press(Button::Accept));
        session.advance(10, FieldInput::default());
        assert!(session.dialogue.values().all(|d| !d.window_visible()));
    }

    #[test]
    fn fast_confirm_does_not_close_a_page_before_its_choice_activates() {
        let mut session = choice_session();
        session.until(200, press(Button::Accept), |s| s.world().input_enabled);
        assert_eq!(session.read_i32(0x100), 1);
        assert!(session.world().input_enabled);
        assert!(session.world().dialogue.is_empty());
        assert_eq!(session.events.active_instances(), 0);
    }

    #[test]
    fn persistent_question_does_not_steal_choice_input_or_release_movement() {
        let mut session = choice_session();
        // An early confirm cannot dismiss the persistent question.
        session.send(press(Button::Accept));
        reveal_choices(&mut session);
        assert!(!session.dialogue[&0].closed);
        let choice = &session.world().choices[&1];
        assert_eq!(choice.selection.lines().unwrap().selected_line, 0);
        assert!(!session.world().input_enabled);
        timeline! {
            1, session.step(press(Button::Cancel)) => [
                session.world().choices[&1].operation.progress().outcome => None
            ];
            1, session.step(select_next(Button::Accept)) => [
                session.dialogue[&1].window_visible(), !session.world().input_enabled
            ];
            4, session.idle(), each [
                !session.dialogue[&1].window_visible(), !session.world().input_enabled
            ];
            1, session.idle() => [
                session.read_i32(0x100) => 2, session.read_i32(0x24) => 0,
                session.world().dialogue.is_empty(), session.world().input_enabled,
                session.events.active_instances() => 0
            ];
        }
    }

    #[test]
    fn shoulder_buttons_confirm_only_choices_that_allow_them() {
        for allowed in [false, true] {
            for button in [Button::NextPage, Button::PreviousPage] {
                let mut session = choice_session_with_flags(if allowed { 0x300 } else { 0x100 });
                reveal_choices(&mut session);
                session.step(select_next(button)).unwrap();
                session.advance(6, FieldInput::default());
                assert_eq!(session.read_i32(0x100), if allowed { 2 } else { 0 });
                assert_eq!(session.world().input_enabled, allowed);
            }
        }
    }

    #[test]
    fn scripts_observe_dialogue_readiness_and_closure() {
        let code = commands! {
            ConfigureDialogue(1, 0, -2, 7, 0, 0, 0, 0),
            repeat(_ in 0..100; GetDialogueStatus(1), save_result(0x100), YieldCommand(0, 1))
        };
        let mut session = dialogue_session(&code, Default::default(), r#"pages = j"A\fB\0";"#);
        for expected in [4, 5, 0] {
            session.advance(30, FieldInput::default());
            assert_eq!(session.read_i32(0x100), expected);
            session.send(press(Button::Accept));
        }
    }

    #[test]
    fn number_input_edits_digits_and_returns_after_the_window_closes() {
        for (wrap, initial, maximum, expected, cancel) in [
            (false, 19, 99, 30, false),
            (true, 19, 99, 20, true),
            (false, 99, 99, 99, false),
            (true, 29, 29, 20, false),
        ] {
            let code = commands! {
                ConfigureDialogue(1, 0x1000, -2, 7, 0, 0, 0, 1),
                ShowNumberInput(1, initial, 0, maximum, i32::from(wrap)),
                save_result(0x100),
                CloseDialogue(1),
            };
            let mut session = dialogue_session(
                &code,
                Default::default(),
                r#"
                empty = j"\0";
                amount = j"Choose an amount.\fSpend: " + message_control(8, 2) + j"\0";"#,
            );
            // An early confirmation advances the explanation, but cannot submit the number.
            session.poll(
                120,
                |s| s.dialogue.get(&1).is_some_and(|p| p.page == 1),
                |s, _| s.send(press(Button::Accept)),
            );
            reveal_choices(&mut session);
            resonance_content::observe!(
                session.dialogue[&1].current().text() => format!("Spend: {initial:02}"),
                !session.can_skip_event(),
            );
            for direction in [[0., 1.], [-1., 0.], [0., 1.]] {
                session.send(walk(direction));
            }
            assert_eq!(
                session.dialogue[&1].current().text(),
                format!("Spend: {expected:02}")
            );
            let button = if cancel {
                Button::Cancel
            } else {
                Button::Accept
            };
            timeline! {
                1, session.step(press(button)) => [session.read_i32(0x100) => 0];
                6, session.idle() => [
                    session.read_i32(0x100) => expected,
                    session.read_i32(0x24) => i32::from(cancel), session.world().choices.is_empty()
                ];
            }
        }
    }

    #[test]
    fn choice_wrap_repeat_and_timeout_wait_for_revealed_text() {
        use crate::choice::{ChoiceInput, ChoicePlayer};
        use resonance_events::dialogue::ChoiceExit;
        let mut session = choice_session();
        reveal_choices(&mut session);
        let mut choice = session.world().choices[&1].clone();
        choice.timeout_ticks = Some(30);
        let mut player = ChoicePlayer::default();
        let up = ChoiceInput {
            direction: -1,
            ..Default::default()
        };
        let idle = ChoiceInput::default();
        for (ticks, input, ready, exit, moved, line) in [
            (100, up, false, None, false, None),
            (1, up, true, None, true, Some(1)), // Wrap from first to last.
            (19, up, true, None, false, None),
            (1, up, true, None, true, Some(0)),
            (8, idle, true, None, false, None),
            (1, idle, true, Some(ChoiceExit::Timeout), false, None),
        ] {
            for tick in 1..=ticks {
                assert_eq!(
                    player.step(&mut choice, input, ready),
                    (exit, moved),
                    "{input:?} tick {tick}/{ticks}"
                );
            }
            if let Some(expected) = line {
                assert_eq!(choice.selection.lines().unwrap().selected_line, expected);
            }
        }
        // A new operation resets countdown and repeat state.
        let mut fresh = choice_session();
        reveal_choices(&mut fresh);
        let choice = fresh.events.world.choices.get_mut(&1).unwrap();
        assert_eq!(player.step(choice, up, true), (None, true));
        assert_eq!(choice.selection.lines().unwrap().selected_line, 1);
    }
    #[test]
    fn menu_memory_survives_field_owners_while_main_character_resets() -> Result<()> {
        let script = r#"
            session slot: i32 = 0;
            visit transient: i32 = 0;
            pub task run() {
                if ui::action() != Action::Idle { return; }
                await ui::next_tick();
                ui::select_character(2);
                slot -= 1;
                transient = 7;
                await ui::next_tick();
            }
            "#;
        let mut field = menu_session(Some(script), None, Diagnostics::new(true))?;
        field.party_mut().formation = (1..=4).map(crate::menu_fixture::character).collect();
        let mut next = field.fork(&mut Default::default());
        let open = press(Button::Menu);
        let mut memory = UiState::default();
        memory.retain("question::slot", 3);
        memory.retain("menu::item_state::statistics", 1);
        field.set_menu_memory(memory);
        field.step(open)?;
        let menu = field.menu.as_ref().unwrap();
        assert_eq!(menu.character, 0);
        assert_eq!(menu.ui.get("question::slot", -1), 3);
        assert_eq!(menu.ui.get("menu::item_state::statistics", -1), 1);

        let predicted = field
            .predict_next(Default::default(), &mut Default::default())?
            .unwrap();
        assert_eq!(predicted.menu_memory().get("question::slot", -1), 2);
        assert_eq!(field.menu_memory().get("question::slot", -1), 3);
        field.idle()?;
        field.set_menu_memory(UiState::default());
        assert_eq!(field.menu_memory().get("question::slot", -1), 2);
        let menu = field.menu.as_ref().unwrap();
        assert_eq!(menu.character, 2);
        assert_eq!(menu.ui.get("question::transient", -1), 7);
        field.idle()?;
        assert!(field.menu.is_none());

        next.continue_ambient(&field);
        next.step(open)?;
        let menu = next.menu.as_ref().unwrap();
        assert_eq!(menu.character, 0);
        assert_eq!(menu.ui.get("question::slot", -1), 2);
        assert_eq!(menu.ui.get("menu::item_state::statistics", -1), 1);
        assert_eq!(menu.ui.get("question::transient", -1), -1);
        Ok(())
    }
}
