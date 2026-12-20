//! Apply pose requests and publish animation readiness for combat transitions.
use super::weapon::Tracks;
use super::{
    DefeatAppearance, Model, ModelDefinition, MotionBinding, WeaponDefinition, weapon::Weapon,
};
use crate::prelude::*;
use crate::{ActorAvailability, BattleFrame};
use crate::{BattleClock, UnisonPhase, WeaponSlot};
use resonance_content::items::Key as ItemKey;

use glam::{Mat4, Quat, Vec3};
use resonance_content::diagnostics::Diagnostics;

const DEFEAT_INITIAL_ALPHA: u8 = 248;
const DEFEAT_ALPHA_STEP: u8 = 12;

state_record! {
    /// Playback interval and transition settings for a prepared pose.
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub struct Pose {
        fn default() -> Self {}

        pub frame: f32,
        pub end: Option<f32>,
        pub rate: f32 = 0.5,
        pub repeat: bool,
        pub blend: u8 = 4,
        pub loop_start: f32,
        /// False keeps an already selected clip running.
        pub restart: bool = true,
    }
}

impl Pose {
    pub fn new(frame: f32, rate: f32, repeat: bool, blend: u8) -> Self {
        Self {
            frame,
            rate,
            repeat,
            blend,
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommonPose {
    Idle,
    Jump,
    Backstep,
    BackstepRecovery { floating: bool },
    Taunt,
    Breakfall,
    Falling,
    Landing,
    Returning,
    Stopping,
    Chant,
    Cast,
    Stunned,
}

// All requests are actor-addressed. Declare payload, timing and application
// together so adding a command cannot omit either dispatch rule.
macro_rules! model_requests {
    (
        apply($model:ident, $owner:ident, $outgoing:ident);
        $(
            $(#[doc = $doc:literal])* $(#[cfg($cfg:meta)])?
            $phase:ident $variant:ident { $($field:ident: $ty:ty),* $(,)? } => $apply:expr,
        )*
    ) => {
        #[derive(Debug, Clone, PartialEq)]
        pub enum ModelRequest {
            $($(#[doc = $doc])* $(#[cfg($cfg)])? $variant { actor: ActorId, $($field: $ty),* },)*
        }
        impl ModelRequest {
            fn address(&self) -> (ActorId, bool) {
                match self {
                    $($(#[cfg($cfg)])?
                        Self::$variant { actor, .. } => (*actor, model_requests!(@phase $phase)),
                    )*
                }
            }

            fn apply(
                self,
                $model: &mut Model,
                $owner: &Actor,
                $outgoing: &mut bool,
            ) -> Result<()> {
                match self {
                    $($(#[cfg($cfg)])? Self::$variant { $($field,)* .. } => $apply,)*
                }
                Ok(())
            }
        }
    };
    (@phase pose) => { true };
    (@phase draw) => { false };
}

model_requests! {
    apply(model, owner, outgoing);

    pose Play { motion: MotionBinding, pose: Pose } =>
        model.start_pose(motion, pose, false, Some(outgoing))?,
    pose PartialPose { motion: MotionBinding, pose: Pose, bones: Vec<u16> } =>
        model.play_part(motion, pose, bones)?,
    pose PlayKeepingParts { motion: MotionBinding, pose: Pose } =>
        model.start_pose(motion, pose, true, Some(outgoing))?,
    pose MotionAliases { aliases: BTreeMap<u16, Option<u16>> } => model.set_motion_aliases(aliases),
    pose BoneScales { scales: Vec<(u16, [f32; 3])> } => model.set_bone_scales(scales)?,
    draw CarriedPose { slot: WeaponSlot, clip: u16, rate: f32, repeat: bool } =>
        model.carried_track(slot)?.play_carried_pose(clip, rate, repeat)?,
    draw WeaponAnimationRate { slot: WeaponSlot, rate: f32 } =>
        model.carried_track(slot)?.set_animation_rate(rate)?,
    pose AnimationRate { rate: f32 } => model.set_rate(rate)?,
    #[cfg(feature = "test-support")]
    pose FixtureClock {
        loop_start: f32, elapsed_updates: u32,
        secondary: Option<(u16, Pose)>, defeated_hidden: bool,
    } => model.restore_clock(owner, loop_start, elapsed_updates, secondary, defeated_hidden)?,
    pose Hurt { alternate: bool } => {
        if model.world_override.is_none() && model.hurt_clip(alternate).is_some() {
            model.advance_outgoing(outgoing)?;
            model.hurt(alternate)?;
        }
    },
    pose Common { pose: CommonPose } => model.common_pose(owner, pose, outgoing)?,
    draw Expression { layers: [u8; 4] } => model.set_expression(layers),
    // The knockout replaces even story-selected eyes until another expression is set.
    draw KnockoutExpression { layers: [u8; 4] } => model.shown.texture_layers = layers,
    draw ActiveExpression {} => model.set_expression(model.definition.active_expression),
    draw Tint { color: [u8; 3] } => model.tint_flash = Some(color),
    draw Weapon { slot: Option<WeaponSlot>, visible: bool } => model.weapon_visible(slot, visible)?,
    /// Replace one carried slot with another, keeping the destination's body binding.
    draw MoveWeapon { source: WeaponSlot, destination: WeaponSlot } =>
        model.move_weapon(source, destination)?,
    draw DropWeapon { slot: WeaponSlot, world: resonance_content::animation::Matrix } =>
        model.drop_weapon(slot, world)?,
    draw PrimaryWeapons { visible: bool } =>
        model.update_primary_weapons(|weapon| weapon.visible = visible),
    /// Enter result presentation and restore or hide this actor’s artwork.
    draw Result { visible: bool } => {
        model.in_results = true;
        model.shown.visible = visible;
        for weapon in &mut model.weapons {
            weapon.visible = visible;
        }
    },
    draw Equip { items: [Option<ItemKey>; 2] } => model.equip(items)?,
}

/// Geometry samples once before separation; presentation finishes at final placement.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum UpdatePhase {
    Complete(Option<ActorId>),
    PoseOnly,
    FinishPose,
}

impl crate::Battle {
    pub(crate) fn request_common(&mut self, actor: ActorId, pose: CommonPose) {
        self.model_requests
            .push(ModelRequest::Common { actor, pose });
    }

    pub(crate) fn request_pose(
        &mut self,
        actor: ActorId,
        motion: Option<MotionBinding>,
        pose: Pose,
    ) {
        if let Some(motion) = motion {
            self.model_requests.push(ModelRequest::Play {
                actor,
                motion,
                pose,
            });
        }
    }
}

state_record! {
    #[derive(Clone, Default)]
    pub struct Models {
        pub fn new(
            actors: &[Actor],
            definitions: Vec<Option<Arc<ModelDefinition>>>,
            diagnostics: Diagnostics,
        ) -> Result<Self> {
            (actors.len() == definitions.len()).require("battle model/actor count differs")?;
            let mut models = Vec::with_capacity(actors.len());
            for (index, definition) in definitions.into_iter().enumerate() {
                let model = if let Some(data) = definition {
                    let body = Model::new(data, ActorId(index as u8), &actors[index]);
                    diagnostics.attempt("battle body", body)?
                } else {
                    None
                };
                models.push(model);
            }
        }

        pub(super) models: Vec<Option<Model>> = models,
        diagnostics: Diagnostics = diagnostics,
        advanced_update: Option<u64>,
        pub(super) draw_update: Option<u64>,
        pub(super) approach_geometry_active: bool,
    }
}

/// A scene retains its original equipment across several ingredient actions.
/// An ordinary attack gives up its override as soon as it enters recovery.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WeaponOwner {
    Action(crate::ActionId),
    Unison,
    UnisonAction(crate::ActionId),
}

#[derive(Debug, Clone)]
pub(super) struct SavedWeapons {
    owner: WeaponOwner,
    ordinary: Vec<Weapon>,
    /// Temporary geometry keeps its live pose. A visibility command alone
    /// follows the slot even when the ordinary equipment changes.
    temporary: BTreeSet<Option<WeaponSlot>>,
    visibility: BTreeMap<Option<WeaponSlot>, bool>,
}

impl Models {
    pub(crate) fn prepare_approach_geometry(&mut self, actors: &[Actor]) -> Result<()> {
        self.approach_geometry_active = false;
        for (index, model) in self.models.iter_mut().enumerate() {
            let Some(model) = model else { continue };
            let actor = &actors[index];
            let advance = actor.hit_stop == 0
                && actor.time_stop == 0
                && !model.hit_stopped
                && actor.availability != ActorAvailability::Petrified;
            let placement = model.world_override.unwrap_or_else(|| super::world(actor));
            for (i, sphere) in model.definition.body_spheres.iter().enumerate() {
                let bone = model.projected_bone(sphere.bone, advance)?;
                model.approach_centers[i] = super::bone_center(placement, bone);
            }
        }
        self.approach_geometry_active = true;
        Ok(())
    }

    pub(crate) fn finish_approach_queries(&mut self) {
        self.approach_geometry_active = false;
    }

    /// Keep the outgoing pose through this update; explicit pose requests still apply.
    pub(crate) fn preserve_pose_through(&mut self, actor: ActorId, update: u64) {
        if let Some(model) = self.get_mut(actor) {
            model.preserve_pose_update = Some(update);
        }
    }

    pub(crate) fn entrance_idle(&self, actor: ActorId) -> Option<MotionBinding> {
        let model = self.get(actor)?;
        let clip = model.definition.idle_motions[0]?;
        (!model.animation.clock.repeat && model.clip() != clip && model.finishes_this_update(true))
            .then_some(model.definition.binding(clip))
    }

    /// Return control runs before the current update's pose visit.
    pub(crate) fn stop_finished_this_update(&self, actor: ActorId, advance: bool) -> bool {
        self.get(actor).is_none_or(|model| {
            model.definition.reactions.stopping != Some(model.clip())
                || model.motion_disabled(model.clip())
                || model.finishes_this_update(advance)
        })
    }

    /// Preserve completion readiness before an ongoing pose replaces this track.
    pub(crate) fn motion_finished_this_update(&self, actor: ActorId, advance: bool) -> bool {
        self.get(actor)
            .is_none_or(|model| model.finishes_this_update(advance))
    }

    pub(crate) fn begin_unison_weapons(&mut self) {
        for model in self.models.iter_mut().flatten() {
            // A companion's previous action may still have a temporary weapon equipped.
            let saved = model.save_weapons(WeaponOwner::Unison);
            if matches!(saved.owner, WeaponOwner::Action(_)) {
                model.restore_saved_weapons(true);
            }
        }
    }

    /// Apply changes in the same order as rig replacements and restores. Enqueuing
    /// a draw here could hide the successor's weapon after an interruption.
    pub(crate) fn set_weapon_visibility(
        &mut self,
        actor: ActorId,
        slot: Option<WeaponSlot>,
        visible: bool,
    ) -> Result<()> {
        if let Some(model) = self.get_mut(actor) {
            model.weapon_visible(slot, visible)?;
            if let Some(saved) = &mut model.saved_weapons
                && saved.owner != WeaponOwner::Unison
            {
                saved.visibility.insert(slot, visible);
            }
        }
        Ok(())
    }

    /// A temporary scene weapon is restored when its owning action stops attacking.
    pub(crate) fn override_action_weapons(
        &mut self,
        actor: ActorId,
        action: crate::ActionId,
        definitions: &[Arc<WeaponDefinition>],
    ) -> Result<()> {
        let model = self
            .get_mut(actor)
            .context("temporary weapon owner has no model")?;
        let saved = model.save_weapons(WeaponOwner::Action(action));
        match saved.owner {
            WeaponOwner::Unison => saved.owner = WeaponOwner::UnisonAction(action),
            WeaponOwner::Action(id) | WeaponOwner::UnisonAction(id) => {
                (id == action).require("temporary weapon already has another owner")?;
            }
        }
        if !definitions.is_empty() {
            model.replace_weapons(definitions, false)?;
        }
        Ok(())
    }

    pub(crate) fn restore_action_weapons(&mut self, actor: ActorId, action: crate::ActionId) {
        let Some(model) = self.get_mut(actor) else {
            return;
        };
        match model.saved_weapons.as_ref().map(|saved| saved.owner) {
            Some(WeaponOwner::UnisonAction(owner)) if action == owner => {
                model.restore_saved_weapons(true)
            }
            Some(WeaponOwner::Action(owner)) if action == owner => {
                model.restore_saved_weapons(false)
            }
            _ => {}
        }
    }

    pub(crate) fn select_primary_weapons(
        &mut self,
        actor: ActorId,
        definitions: &[Arc<WeaponDefinition>],
    ) -> Result<()> {
        self.get_mut(actor)
            .context("weapon group owner has no model")?
            .replace_weapons(definitions, true)
    }

    pub(crate) fn end_unison_weapons(&mut self) {
        for model in self.models.iter_mut().flatten() {
            if model
                .saved_weapons
                .as_ref()
                .is_some_and(|saved| !matches!(saved.owner, WeaponOwner::Action(_)))
            {
                model.restore_saved_weapons(false);
            }
        }
    }

    /// Consume requests once and publish the completed pose at its sampled placement.
    pub fn advance(
        &mut self,
        frame: &mut BattleFrame,
        clock: BattleClock,
        settle: bool,
    ) -> Result<()> {
        self.advance_phase(frame, clock, settle, UpdatePhase::Complete(None), &[], None)?;
        frame.place_attachments();
        Ok(())
    }

    pub(crate) fn advance_phase(
        &mut self,
        frame: &mut BattleFrame,
        clock: BattleClock,
        settle: bool,
        phase: UpdatePhase,
        hosted: &[crate::HostedParticipant],
        live: Option<(&[Actor], &[crate::ActorRuntime])>,
    ) -> Result<()> {
        if self.is_empty() {
            return Ok(());
        }
        // Contact visits read the simulation directly. Drawing may replay an
        // earlier publication, so it always uses the supplied observations.
        let participant = |index: usize| {
            if let Some((actors, runtime)) = live {
                let actor = actors.get(index)?;
                Some((actor, runtime[index].task().activity(actor)))
            } else {
                frame
                    .actors
                    .get(index)
                    .map(|row| (&row.state, row.activity))
            }
        };
        use UpdatePhase::*;
        let pose_only = phase == PoseOnly;
        let publishing = matches!(phase, Complete(_));
        let fresh = self.advanced_update != Some(frame.update);
        // Haste runs additional contact passes after this update's first
        // placement. They move eligible poses without ticking effects again.
        let extra = !fresh && !publishing;
        if !pose_only {
            self.advanced_update = Some(frame.update);
        }
        let unison = frame.unison.as_ref();
        let summon = frame.summon.as_ref().and_then(|scene| scene.owner);
        let cinematic = summon.is_some();
        let actions = &frame.actions;
        // Unison charge scenes own the final pose until the attack takes over.
        let settle = settle
            && !matches!(
                unison.map(|scene| scene.phase),
                Some(UnisonPhase::Windup | UnisonPhase::CombinationPose)
            );
        // A staged Unison target keeps its last hit pose until another hit or release.
        let held_target = unison
            .filter(|scene| !scene.selected_actions.is_empty())
            .and_then(|scene| scene.target);
        let mut requests = std::mem::take(&mut frame.model_requests);
        frame.models.clear();
        frame.weapons.clear();
        // Hosted children consume the host displacement during both simulation and drawing.
        let mut hosted_offsets = if hosted.is_empty() {
            Vec::new()
        } else {
            vec![[[0.; 3]; 2]; self.models.len()]
        };
        for index in 0..self.models.len() {
            let Some((actor, activity)) = participant(index) else {
                break;
            };
            let id = ActorId(index as u8);
            let hosted_by = hosted.iter().find(|child| child.actor == id);
            let world = if let Some(child) = hosted_by {
                let host = self
                    .get(child.host)
                    .context("hosted participant is missing its host model")?;
                (host.definition.resource == child.anchor.resource)
                    .require("hosted participant has another host body")?;
                let bone = host
                    .shown
                    .bones
                    .get(usize::from(child.anchor.bone))
                    .context("hosted participant is missing its host bone")?;
                Some(resonance_content::animation::multiply(
                    host.shown.world,
                    *bone,
                ))
            } else {
                None
            };
            let slot = &mut self.models[index];
            let actor_requests = requests.extract_if(.., |request| {
                let (owner, body) = request.address();
                owner == id && (!pose_only || body)
            });
            let Some(model) = slot else {
                actor_requests.for_each(drop);
                continue;
            };
            let ticking = fresh
                && (clock == BattleClock::Running
                    || clock == BattleClock::SummonTransition
                    || clock == BattleClock::Rescue(id)
                    || clock == BattleClock::Learning(id))
                && unison.is_none_or(|scene| scene.animates(id));
            let paused = frame.paused_actors.contains(id);
            // Playback resumes one update after the actor leaves hit-stop.
            let resuming = model.hit_stopped;
            if ticking && !pose_only {
                model.hit_stopped = !cinematic && paused && actor.time_stop == 0;
            }
            let advance = (ticking || extra && model.pose_eligible)
                && (cinematic || !paused && !resuming)
                && actor.availability != ActorAvailability::Petrified;
            if fresh && pose_only {
                model.pose_eligible = advance;
            }
            let advance_pose = advance && phase != FinishPose;
            let mut advance_outgoing = advance_pose;
            if fresh && phase != FinishPose {
                model.shown.particle_world = model.shown.world;
                model.outgoing_pose_finished = false;
            }
            model.world_override = world;
            for request in actor_requests {
                let result = request.apply(model, actor, &mut advance_outgoing);
                self.diagnostics.attempt("battle model request", result)?;
            }
            #[cfg(feature = "test-support")]
            if model.fixture_defeated_hidden && actor.availability == ActorAvailability::Active {
                model.fixture_defeated_hidden = false;
                model.shown.visible = true;
            }
            let offsets = if !frame.combat_active {
                Default::default()
            } else if let Some(child) = hosted_by {
                hosted_offsets[child.host.index()]
            } else if let Some(draw) = model
                .draw_movement
                .filter(|draw| draw.end == actor.position)
            {
                let shake = actor.reaction.hit_shake_offset();
                let root = Vec3::from_array(draw.end) + Vec3::from_array(shake);
                draw.origins
                    .map(|origin| (Vec3::from_array(origin) - root).to_array())
            } else {
                Default::default()
            };
            if let Some(offset) = hosted_offsets.get_mut(index) {
                *offset = offsets;
            }
            let [draw_offset, secondary_offset] = offsets;
            let result = (|| {
                let settle = settle
                    && match activity {
                        Activity::Idle => held_target != Some(id),
                        Activity::Recovering => actions.iter().any(|(_, owner, _)| *owner == id),
                        _ => true,
                    };
                if !model.in_results
                    && model
                        .preserve_pose_update
                        .is_none_or(|until| frame.update > until)
                    && (settle || actor.availability == ActorAvailability::Dead)
                {
                    model.settle(actor, activity, &mut advance_outgoing)?;
                }
                if pose_only {
                    return model.sample_for_geometry(actor, advance_pose);
                }
                for weapon in &mut model.weapons {
                    let flight = frame
                        .weapon_flights
                        .iter()
                        .rev()
                        .find(|row| row.owner == id && Some(row.slot) == weapon.slot());
                    if let Some(flight) = flight {
                        weapon.detach(Some(flight.placement()));
                    } else if !weapon.dropped {
                        weapon.detach(None);
                    }
                }
                let releasing = fresh
                    && clock == BattleClock::SpellTransition
                    && phase == Complete(Some(id))
                    && !paused
                    && !resuming
                    && actor.time_stop == 0;
                if releasing {
                    model.sample_tracks(Tracks::Release)?;
                }
                // Cinematic pose requests precede this update's animation visit.
                if cinematic && advance_pose && model.animation.pending_sample {
                    model.sample_tracks(Tracks::Cinematic)?;
                }
                if activity != Activity::Idle {
                    model.idle_pose_delay = None;
                } else if advance {
                    const IDLE_POSE_DELAY: u8 = 30;
                    let delay = model.idle_pose_delay.get_or_insert(IDLE_POSE_DELAY);
                    *delay = delay.saturating_sub(1);
                }
                // The caster's pose moves during the spell transition. Its hair
                // and cloth must follow it while other actors remain frozen.
                let effects = advance && fresh;
                let clocks = super::DrawClocks {
                    pose: advance_pose,
                    effects,
                    carried: ticking,
                    secondary: effects || releasing,
                    scene: None,
                };
                model.present(actor, clocks, secondary_offset)?;
                model.appearance(actor, activity, ticking);
                Ok(())
            })();
            if self
                .diagnostics
                .attempt("battle model playback", result)?
                .is_none()
            {
                *slot = None;
                continue;
            }
            // Contact passes consume the model's sampled geometry directly.
            if !publishing {
                continue;
            }
            let visible = actor.availability != ActorAvailability::Absent
                && frame.enemy_presentation.as_ref().is_none_or(|scene| {
                    scene.hidden_enemy != Some(model.shown.actor)
                        && !(actor.side == crate::Side::Party && scene.hide_party)
                })
                && model.shown.tint[3] != 0
                && summon.is_none_or(|owner| owner == id)
                && unison.is_none_or(|scene| !scene.hidden.contains(id));
            let mut body = model.render_frame(actor);
            body.visible &= visible;
            body.place_for_draw(draw_offset);
            for equipment in &model.weapons {
                let hidden = actor
                    .hidden_normal_weapons
                    .contains(&equipment.definition.slot);
                let draw_hidden = if self.draw_update == Some(frame.update) {
                    equipment.normal_draw_hidden
                } else {
                    hidden
                };
                for mut weapon in equipment.frames().cloned() {
                    weapon.visible &= visible;
                    if weapon.visible && draw_hidden != hidden {
                        weapon.normal_draw_override = Some(!draw_hidden);
                    }
                    weapon.visible &= !hidden;
                    frame.weapons.push(weapon);
                }
            }
            frame.models.push(body);
        }
        // The pose pass defers visual requests to presentation. Drop requests
        // for missing actors after the final visit, retaining the command buffer.
        if !pose_only {
            requests.clear();
        }
        frame.model_requests = requests;
        Ok(())
    }
}

impl crate::WeaponFlightFrame {
    fn placement(&self) -> resonance_content::animation::Matrix {
        let [x, y, z] = self.direction;
        let yaw = Quat::from_rotation_y(x.atan2(z));
        let pitch = Quat::from_rotation_x(std::f32::consts::PI + y.clamp(-1., 1.).acos());
        Mat4::from_rotation_translation(yaw * pitch, Vec3::from_array(self.position))
            .to_cols_array_2d()
    }
}

impl Model {
    fn finishes_this_update(&self, advance: bool) -> bool {
        self.animation
            .finished_this_update(advance && !self.hit_stopped)
    }

    fn appearance(&mut self, actor: &Actor, activity: Activity, ticking: bool) {
        let mut tint = self.definition.tint;
        if let Some(flash) = &mut self.tint_flash {
            if ticking {
                for (channel, target) in flash.iter_mut().zip(tint) {
                    *channel = target.clamp(channel.saturating_sub(1), channel.saturating_add(1));
                }
            }
            tint[..3].copy_from_slice(flash);
            if tint == self.definition.tint {
                self.tint_flash = None;
            }
        }
        self.shown.light = if self.in_results {
            tint = [64, 64, 64, 255];
            Some((Vec3::from_array(actor.position) + Vec3::new(150., 300., 200.)).to_array())
        } else {
            matches!(activity, Activity::Casting { .. }).then_some(actor.position)
        };
        let defeated = !self.in_results && actor.availability == ActorAvailability::Dead;
        let defeat = defeated.then_some(self.definition.defeat_appearance);
        match defeat {
            Some(DefeatAppearance::Fade) => {
                let alpha = self.defeat_alpha.get_or_insert(DEFEAT_INITIAL_ALPHA);
                if ticking {
                    *alpha = alpha.saturating_sub(DEFEAT_ALPHA_STEP);
                }
                tint = [0, 0, 0, *alpha];
            }
            Some(DefeatAppearance::Darken) => {
                self.tint_flash = None;
                tint = self.definition.tint;
                // A replacement keeps the outgoing motion's completion for this update.
                if !actor.airborne()
                    && (self.outgoing_pose_finished || self.animation.clock.finished)
                {
                    for (channel, previous) in tint[..3].iter_mut().zip(self.shown.tint) {
                        let minimum = (*channel >> 1) + (*channel >> 2);
                        *channel = previous.saturating_sub(u8::from(ticking)).max(minimum);
                    }
                }
            }
            _ => self.defeat_alpha = None,
        }
        self.sample_tint(tint);
        self.shown.depth_write = defeat != Some(DefeatAppearance::Fade);
        self.sample_shadow(actor);
    }

    #[cfg(feature = "test-support")]
    fn restore_clock(
        &mut self,
        owner: &Actor,
        loop_start: f32,
        elapsed_updates: u32,
        secondary: Option<(u16, Pose)>,
        defeated_hidden: bool,
    ) -> Result<()> {
        (!defeated_hidden || (owner.availability == ActorAvailability::Dead && owner.hp == 0))
            .require("hidden defeated fixture requires a dead actor")?;
        self.fixture_defeated_hidden = defeated_hidden;
        self.shown.visible = !defeated_hidden;
        self.set_loop_start(loop_start)?;
        for _ in 0..elapsed_updates {
            self.animation.clock.step();
        }
        // Settle from the restored pose without consuming its next visit.
        let pending = self.animation.pending_sample;
        self.animation.sample(
            &self.definition.skeleton,
            self.definition.motion(self.animation.clock.bound)?,
            1.,
            false,
            Some(&self.definition),
        )?;
        self.animation.pending_sample = pending;
        if let Some((clip, pose)) = secondary {
            self.weapons
                .iter_mut()
                .find(|weapon| weapon.definition.is_body())
                .context("secondary ready clock has no prepared component")?
                .restore_fixture_clock(clip, pose, elapsed_updates)?;
        }
        Ok(())
    }

    fn equip(&mut self, items: [Option<ItemKey>; 2]) -> Result<()> {
        let definitions = items
            .iter()
            .flatten()
            .filter_map(|key| self.definition.equipment.get(key))
            .flatten();
        let previous = self
            .saved_weapons
            .as_ref()
            .map_or(&self.weapons, |saved| &saved.ordinary);
        let prepared = self.prepare_weapons_from(definitions, previous);
        // A failed load removes the ordinary rig but keeps active scene overrides.
        let (mut weapons, result) = match prepared {
            Ok(weapons) => (weapons, Ok(())),
            Err(error) => (Vec::new(), Err(error)),
        };
        if let Some(saved) = &mut self.saved_weapons {
            saved.ordinary = weapons.clone();
            let temporary = |weapon: &Weapon| saved.temporary.contains(&weapon.slot());
            weapons.retain(|weapon| !temporary(weapon));
            for weapon in &mut weapons {
                if let Some(&visible) = saved.visibility.get(&weapon.slot()) {
                    weapon.visible = visible;
                    weapon.publish_visibility(self.shown.visible && visible && weapon.enabled);
                }
            }
            weapons.extend(
                self.weapons
                    .iter()
                    .filter(|weapon| temporary(weapon))
                    .cloned(),
            );
            weapons.sort_by_key(|weapon| (weapon.slot().is_none(), weapon.slot()));
        }
        self.install_weapons(weapons);
        result
    }

    fn save_weapons(&mut self, owner: WeaponOwner) -> &mut SavedWeapons {
        self.saved_weapons.get_or_insert_with(|| SavedWeapons {
            owner,
            ordinary: self.weapons.clone(),
            temporary: BTreeSet::new(),
            visibility: BTreeMap::new(),
        })
    }

    fn restore_saved_weapons(&mut self, keep_snapshot: bool) {
        let Some(mut saved) = self.saved_weapons.take() else {
            return;
        };
        let ordinary = if keep_snapshot {
            let weapons = saved.ordinary.clone();
            saved.owner = WeaponOwner::Unison;
            saved.temporary.clear();
            saved.visibility.clear();
            self.saved_weapons = Some(saved);
            weapons
        } else {
            saved.ordinary
        };
        self.restore_weapons(ordinary);
    }

    fn replace_weapons(
        &mut self,
        definitions: &[Arc<WeaponDefinition>],
        primary: bool,
    ) -> Result<()> {
        (primary || self.saved_weapons.is_some())
            .require("temporary weapons have not been saved")?;
        let mut replacements = self.prepare_weapons(definitions)?;
        if primary {
            self.update_primary_weapons(|weapon| weapon.enabled = false);
        }
        for weapon in &mut replacements {
            weapon.enabled |= primary;
            weapon.visible = true;
            weapon.publish_visibility(self.shown.visible);
        }
        self.weapons
            .retain(|weapon| !definitions.iter().any(|item| item.slot == weapon.slot()));
        self.weapons.extend(replacements);
        self.weapons
            .sort_by_key(|weapon| (weapon.slot().is_none(), weapon.slot()));
        if !primary {
            self.rebind_contacts();
            self.saved_weapons
                .as_mut()
                .unwrap()
                .temporary
                .extend(definitions.iter().map(|weapon| weapon.slot));
        }
        Ok(())
    }

    fn common_pose(&mut self, actor: &Actor, pose: CommonPose, outgoing: &mut bool) -> Result<()> {
        use CommonPose::*;
        let m = self.definition.reactions;
        // A common pose owns its clip, rate, repetition and blend as one row.
        let (clip, rate, repeat, blend) = match pose {
            Idle => {
                let (clip, blend) = self.idle_motion(actor, 8);
                (clip, 0.5, true, blend)
            }
            Jump => (m.jump, 0.5, false, 4),
            Backstep => (m.backstep, 0.5, false, 8),
            BackstepRecovery { floating: true } => (self.definition.idle_motions[0], 0.5, true, 12),
            BackstepRecovery { floating: false } => (m.landing, 0.5, false, 5),
            Taunt => (m.taunt, 0.5, false, 10),
            Breakfall => (m.breakfall, 0.5, false, 4),
            Falling => (m.airborne, 0.5, false, 4),
            Landing => (m.landing, 0.5, false, 4),
            Returning => (
                m.returning,
                actor.motion_rate(0.5, actor.conditions.effective()),
                true,
                4,
            ),
            Stopping => (m.stopping, 0.5, false, 8),
            Chant => (m.chant, m.chant_rate, !m.chant_once, 8),
            Cast => (m.cast, 0.5, false, 4),
            Stunned => (m.stunned, 0.5, true, 8),
        };
        let Some(clip) = clip.filter(|&clip| !self.motion_disabled(clip)) else {
            return Ok(());
        };
        if clip == self.clip() {
            match pose {
                Idle => {
                    self.loop_idle();
                    return Ok(());
                }
                Falling | Landing | BackstepRecovery { .. } => return Ok(()),
                Stunned if self.animation.clock.repeat => return Ok(()),
                _ => {}
            }
        }
        let mut settings = Pose::new(0., rate, repeat, blend);
        if pose == Chant {
            (m.chant_loop_start >= 0.).require("invalid battle animation loop start")?;
            settings.loop_start = m.chant_loop_start;
        }
        self.start_pose(
            self.definition.binding(clip),
            settings,
            false,
            Some(outgoing),
        )
    }
}
