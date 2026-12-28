//! Apply pose requests and publish animation readiness for combat transitions.
use super::{
    DefeatAppearance, Model, ModelDefinition, MotionBinding, WeaponDefinition, weapon::Weapon,
};
use crate::BattleClock;
use crate::WeaponSlot;
use crate::{Activity, Actor, ActorAvailability, ActorId, BattleFrame};

use anyhow::{Context, Result, ensure};
use glam::{Mat4, Quat, Vec3};
use resonance_content::diagnostics::Diagnostics;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

const DEFEAT_INITIAL_ALPHA: u8 = 248;
const DEFEAT_ALPHA_STEP: u8 = 12;

/// Playback interval and transition settings for a prepared pose.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    pub frame: f32,
    pub end: Option<f32>,
    pub rate: f32,
    pub repeat: bool,
    pub blend: u8,
    pub loop_start: f32,
    /// False keeps an already selected clip running.
    pub restart: bool,
}

impl Default for Pose {
    fn default() -> Self {
        Self {
            frame: 0.,
            end: None,
            rate: 0.5,
            repeat: false,
            blend: 4,
            loop_start: 0.,
            restart: true,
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

#[derive(Debug, Clone, PartialEq)]
pub enum ModelRequest {
    Play {
        actor: ActorId,
        motion: MotionBinding,
        pose: Pose,
    },
    PartialPose {
        actor: ActorId,
        motion: MotionBinding,
        pose: Pose,
        bones: Vec<u16>,
    },
    PlayKeepingParts {
        actor: ActorId,
        motion: MotionBinding,
        pose: Pose,
    },
    MotionAliases {
        actor: ActorId,
        aliases: BTreeMap<u16, Option<u16>>,
    },
    BoneScales {
        actor: ActorId,
        scales: Vec<(u16, [f32; 3])>,
    },
    CarriedPose {
        actor: ActorId,
        slot: WeaponSlot,
        clip: u16,
        rate: f32,
        repeat: bool,
    },
    WeaponAnimationRate {
        actor: ActorId,
        slot: WeaponSlot,
        rate: f32,
    },
    AnimationRate {
        actor: ActorId,
        rate: f32,
    },
    #[cfg(feature = "test-support")]
    FixtureClock {
        actor: ActorId,
        loop_start: f32,
        elapsed_updates: u32,
        secondary: Option<(u16, Pose)>,
        defeated_hidden: bool,
    },
    Hurt {
        actor: ActorId,
        alternate: bool,
    },
    Common {
        actor: ActorId,
        pose: CommonPose,
    },
    Expression {
        actor: ActorId,
        layers: [u8; 4],
    },
    KnockoutExpression {
        actor: ActorId,
        layers: [u8; 4],
    },
    ActiveExpression {
        actor: ActorId,
    },
    Tint {
        actor: ActorId,
        color: [u8; 3],
    },
    Weapon {
        actor: ActorId,
        slot: Option<WeaponSlot>,
        visible: bool,
    },
    /// Replace one carried slot with another, keeping the destination's body binding.
    MoveWeapon {
        actor: ActorId,
        source: WeaponSlot,
        destination: WeaponSlot,
    },
    DropWeapon {
        actor: ActorId,
        slot: WeaponSlot,
        world: resonance_content::animation::Matrix,
    },
    PrimaryWeapons {
        actor: ActorId,
        visible: bool,
    },
    /// Enter result presentation and restore or hide this actor’s artwork.
    Result {
        actor: ActorId,
        visible: bool,
    },
    Equip {
        actor: ActorId,
        items: [Option<u16>; 2],
    },
}

/// Geometry samples once before separation; presentation finishes at final placement.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum UpdatePhase {
    Complete,
    PoseOnly,
    FinishPose,
    ActionPose,
    ActionFinish,
}

impl ModelRequest {
    fn changes_body_pose(&self) -> bool {
        #[cfg(feature = "test-support")]
        if matches!(self, Self::FixtureClock { .. }) {
            return true;
        }
        matches!(
            self,
            Self::Play { .. }
                | Self::PlayKeepingParts { .. }
                | Self::PartialPose { .. }
                | Self::BoneScales { .. }
                | Self::MotionAliases { .. }
                | Self::AnimationRate { .. }
                | Self::Hurt { .. }
                | Self::Common { .. }
        )
    }

    fn actor(&self) -> ActorId {
        match *self {
            Self::Play { actor, .. }
            | Self::PartialPose { actor, .. }
            | Self::PlayKeepingParts { actor, .. }
            | Self::BoneScales { actor, .. }
            | Self::MotionAliases { actor, .. }
            | Self::CarriedPose { actor, .. }
            | Self::WeaponAnimationRate { actor, .. }
            | Self::AnimationRate { actor, .. }
            | Self::Hurt { actor, .. }
            | Self::Common { actor, .. }
            | Self::Expression { actor, .. }
            | Self::KnockoutExpression { actor, .. }
            | Self::ActiveExpression { actor }
            | Self::Tint { actor, .. }
            | Self::Weapon { actor, .. }
            | Self::MoveWeapon { actor, .. }
            | Self::DropWeapon { actor, .. }
            | Self::PrimaryWeapons { actor, .. }
            | Self::Result { actor, .. }
            | Self::Equip { actor, .. } => actor,
            #[cfg(feature = "test-support")]
            Self::FixtureClock { actor, .. } => actor,
        }
    }
}

impl crate::Battle {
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

#[derive(Clone)]
pub struct Models {
    pub(super) models: Vec<Option<Model>>,
    equipment: BTreeMap<(ActorId, u16), Vec<Arc<WeaponDefinition>>>,
    diagnostics: Diagnostics,
    advanced_update: Option<u64>,
    pub(super) draw_update: Option<u64>,
    hit_stopped: Vec<bool>,
    pose_eligible: crate::ActorSet,
    pub(super) approach_centers: Vec<Vec<[f32; 3]>>,
    pub(super) approach_geometry_active: bool,
    weapon_overrides: BTreeMap<ActorId, SavedWeapons>,
}

#[derive(Clone)]
struct SavedWeapons {
    action: Option<crate::ActionId>,
    ordinary: Vec<Weapon>,
    overridden: BTreeSet<Option<WeaponSlot>>,
}

impl Models {
    pub fn new(
        actors: &[Actor],
        definitions: Vec<Option<Arc<ModelDefinition>>>,
        equipment: BTreeMap<(ActorId, u16), Vec<Arc<WeaponDefinition>>>,
        diagnostics: Diagnostics,
    ) -> Result<Self> {
        ensure!(
            actors.len() == definitions.len(),
            "battle model/actor count differs"
        );
        let models: Vec<Option<Model>> = definitions
            .into_iter()
            .zip(actors)
            .enumerate()
            .map(|(index, (definition, actor))| {
                definition
                    .map(|definition| {
                        diagnostics.attempt(
                            "battle body",
                            Model::new(definition, ActorId(index as u8), actor),
                        )
                    })
                    .transpose()
                    .map(Option::flatten)
            })
            .collect::<Result<_>>()?;
        let approach_centers = models
            .iter()
            .map(|model| {
                vec![
                    [0.; 3];
                    model
                        .as_ref()
                        .map_or(0, |model| model.definition.body_spheres.len())
                ]
            })
            .collect();
        Ok(Self {
            models,
            approach_centers,
            approach_geometry_active: false,
            equipment,
            diagnostics,
            advanced_update: None,
            draw_update: None,
            hit_stopped: vec![false; actors.len()],
            pose_eligible: Default::default(),
            weapon_overrides: BTreeMap::new(),
        })
    }

    pub(crate) fn prepare_approach_geometry(&mut self, actors: &[Actor]) -> Result<()> {
        self.approach_geometry_active = false;
        for (index, model) in self.models.iter().enumerate() {
            let Some(model) = model else { continue };
            let actor = &actors[index];
            let advance = actor.hit_stop == 0
                && actor.time_stop == 0
                && !self.hit_stopped[index]
                && actor.availability != ActorAvailability::Petrified;
            let placement = model.world_override.unwrap_or_else(|| super::world(actor));
            for (center, sphere) in self.approach_centers[index]
                .iter_mut()
                .zip(&model.definition.body_spheres)
            {
                let bone = model.projected_bone(sphere.bone, advance)?;
                *center = resonance_content::animation::transform_point(
                    placement,
                    [bone[3][0], bone[3][1], bone[3][2]],
                );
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
        if let Some(model) = self.models.get_mut(actor.index()).and_then(Option::as_mut) {
            model.preserve_pose_update = Some(update);
        }
    }

    pub(crate) fn entrance_idle(&self, actor: ActorId) -> Option<MotionBinding> {
        let model = self.models.get(actor.index())?.as_ref()?;
        let clip = model.definition.idle_motions[0]?;
        (!model.animation.clock.repeat
            && model.clip != clip
            && self.motion_finished_this_update(actor, true))
        .then_some(MotionBinding {
            model: model.definition.resource,
            clip,
        })
    }

    /// Return control runs before the current update's pose visit.
    pub(crate) fn stop_finished_this_update(&self, actor: ActorId, advance: bool) -> bool {
        let Some(model) = self.models.get(actor.index()).and_then(Option::as_ref) else {
            return true;
        };
        if model.definition.reactions.stopping != Some(model.clip)
            || model.motion_disabled(model.clip)
        {
            return true;
        }
        self.motion_finished_this_update(actor, advance)
    }

    /// Preserve completion readiness before an ongoing pose replaces this track.
    pub(crate) fn motion_finished_this_update(&self, actor: ActorId, advance: bool) -> bool {
        let Some(model) = self.models.get(actor.index()).and_then(Option::as_ref) else {
            return true;
        };
        let mut clock = model.animation.clock.clone();
        if advance && !self.hit_stopped[actor.index()] && !model.animation.pending_sample {
            clock.step();
        }
        clock.finished
    }

    pub(crate) fn begin_unison_weapons(&mut self) {
        for (index, model) in self.models.iter_mut().enumerate() {
            let Some(model) = model else { continue };
            let saved = self
                .weapon_overrides
                .entry(ActorId(index as u8))
                .or_insert_with(|| SavedWeapons {
                    action: None,
                    ordinary: model.weapons.clone(),
                    overridden: BTreeSet::new(),
                });
            // A companion's previous action may still have a temporary weapon equipped.
            if saved.action.take().is_some() {
                model.install_weapons(saved.ordinary.clone());
                saved.overridden.clear();
            }
        }
    }

    /// A temporary scene weapon is restored when its owning action stops attacking.
    pub(crate) fn override_action_weapons(
        &mut self,
        actor: ActorId,
        action: crate::ActionId,
        definitions: &[Arc<WeaponDefinition>],
    ) -> Result<()> {
        let model = self
            .models
            .get(actor.index())
            .and_then(Option::as_ref)
            .context("temporary weapon owner has no model")?;
        let saved = self
            .weapon_overrides
            .entry(actor)
            .or_insert_with(|| SavedWeapons {
                action: Some(action),
                ordinary: model.weapons.clone(),
                overridden: BTreeSet::new(),
            });
        ensure!(
            saved.action.is_none_or(|owner| owner == action),
            "temporary weapon already has another owner"
        );
        self.override_weapons(actor, definitions)
    }

    pub(crate) fn restore_action_weapons(&mut self, actor: ActorId, action: crate::ActionId) {
        let Some(saved) = self.weapon_overrides.get_mut(&actor) else {
            return;
        };
        let ordinary = match saved.action {
            // The scene owns this snapshot across ingredients and combined roles.
            None => {
                saved.overridden.clear();
                saved.ordinary.clone()
            }
            Some(owner) if owner == action => {
                self.weapon_overrides.remove(&actor).unwrap().ordinary
            }
            Some(_) => return,
        };
        if let Some(model) = self.models.get_mut(actor.index()).and_then(Option::as_mut) {
            model.install_weapons(ordinary);
        }
    }

    pub(crate) fn select_primary_weapons(
        &mut self,
        actor: ActorId,
        definitions: &[Arc<WeaponDefinition>],
    ) -> Result<()> {
        let model = self
            .models
            .get_mut(actor.index())
            .and_then(Option::as_mut)
            .context("weapon group owner has no model")?;
        let mut replacements = model.prepare_weapons(definitions)?;
        model.primary_weapons_enabled(false);
        for weapon in &mut replacements {
            weapon.enabled = true;
            weapon.visible = true;
            for frame in weapon.frames_mut() {
                frame.visible = model.shown.visible;
            }
        }
        model.weapons.retain(|weapon| {
            !definitions
                .iter()
                .any(|definition| definition.slot == weapon.slot())
        });
        model.weapons.extend(replacements);
        model
            .weapons
            .sort_by_key(|weapon| (weapon.slot().is_none(), weapon.slot()));
        Ok(())
    }

    pub(crate) fn override_weapons(
        &mut self,
        actor: ActorId,
        definitions: &[Arc<WeaponDefinition>],
    ) -> Result<()> {
        if definitions.is_empty() {
            return Ok(());
        }
        let model = self
            .models
            .get_mut(actor.index())
            .and_then(Option::as_mut)
            .context("temporary weapon owner has no model")?;
        let saved = self
            .weapon_overrides
            .get_mut(&actor)
            .context("temporary weapons have not been saved")?;
        let mut replacements = model.prepare_weapons(definitions)?;
        for weapon in &mut replacements {
            weapon.visible = true;
            for frame in weapon.frames_mut() {
                frame.visible = model.shown.visible;
            }
        }
        let slots: BTreeSet<_> = definitions.iter().map(|weapon| weapon.slot).collect();
        model
            .weapons
            .retain(|weapon| !slots.contains(&weapon.slot()));
        model.weapons.extend(replacements);
        model
            .weapons
            .sort_by_key(|weapon| (weapon.slot().is_none(), weapon.slot()));
        model.rebind_contacts();
        saved.overridden.extend(slots);
        Ok(())
    }

    pub(crate) fn end_unison_weapons(&mut self) {
        self.weapon_overrides.retain(|actor, saved| {
            if saved.action.is_some() {
                return true;
            }
            if let Some(model) = self.models.get_mut(actor.index()).and_then(Option::as_mut) {
                model.install_weapons(saved.ordinary.clone());
            }
            false
        });
    }

    /// Consume requests once and publish the completed pose at its sampled placement.
    pub fn advance(
        &mut self,
        frame: &mut BattleFrame,
        clock: BattleClock,
        settle: bool,
    ) -> Result<()> {
        self.advance_with_release(frame, clock, settle, None, &[])
    }

    pub(crate) fn advance_with_release(
        &mut self,
        frame: &mut BattleFrame,
        clock: BattleClock,
        settle: bool,
        release_actor: Option<ActorId>,
        hosted: &[crate::HostedParticipant],
    ) -> Result<()> {
        self.advance_phase(
            frame,
            clock,
            settle,
            release_actor,
            UpdatePhase::Complete,
            hosted,
        )
    }

    fn advance_phase(
        &mut self,
        frame: &mut BattleFrame,
        clock: BattleClock,
        settle: bool,
        release_actor: Option<ActorId>,
        phase: UpdatePhase,
        hosted: &[crate::HostedParticipant],
    ) -> Result<()> {
        let pose_only = matches!(phase, UpdatePhase::PoseOnly | UpdatePhase::ActionPose);
        let action_phase = matches!(phase, UpdatePhase::ActionPose | UpdatePhase::ActionFinish);
        let finish_pose = matches!(phase, UpdatePhase::FinishPose | UpdatePhase::ActionFinish);
        // Unison charge scenes own the final pose until the attack takes over.
        let settle = settle
            && !frame.unison.as_ref().is_some_and(|scene| {
                matches!(
                    scene.phase,
                    crate::UnisonPhase::Windup | crate::UnisonPhase::CombinationPose
                )
            });
        if !pose_only {
            self.weapon_overrides.retain(|actor, saved| {
                let Some(action) = saved.action else {
                    return true;
                };
                if frame
                    .actions
                    .iter()
                    .any(|&(id, owner, _)| id == action && owner == *actor)
                    && frame
                        .actors
                        .get(actor.index())
                        .is_some_and(|actor| actor.activity == Activity::Action)
                {
                    return true;
                }
                if let Some(model) = self.models.get_mut(actor.index()).and_then(Option::as_mut) {
                    model.install_weapons(saved.ordinary.clone());
                }
                false
            });
        }
        let already_advanced = self.advanced_update == Some(frame.update);
        if !action_phase && pose_only {
            self.pose_eligible = Default::default();
        }
        if !pose_only && !action_phase {
            self.advanced_update = Some(frame.update);
        }
        let mut requests = std::mem::take(&mut frame.model_requests);
        frame.models.clear();
        frame.weapons.clear();
        // Hosted children consume the host displacement during both simulation and drawing.
        let mut hosted_offsets = if hosted.is_empty() {
            Vec::new()
        } else {
            vec![[[0.; 3]; 2]; self.models.len()]
        };
        for (index, actor) in frame.actors.iter().enumerate().take(self.models.len()) {
            let ticking = !already_advanced
                && !action_phase
                && (clock == BattleClock::Running
                    || clock == BattleClock::SummonTransition
                    || clock == BattleClock::Rescue(ActorId(index as u8))
                    || clock == BattleClock::Learning(ActorId(index as u8)))
                && frame
                    .unison
                    .as_ref()
                    .is_none_or(|scene| scene.animates(ActorId(index as u8)));
            let paused = frame.paused_actors.contains(&ActorId(index as u8));
            let cinematic = frame
                .summon
                .as_ref()
                .is_some_and(|scene| scene.owner.is_some());
            // Playback resumes one update after the actor leaves hit-stop.
            let resuming = self.hit_stopped[index];
            if ticking && !pose_only {
                self.hit_stopped[index] = !cinematic && paused && actor.time_stop == 0;
            }
            let advance = (ticking || action_phase)
                && (!action_phase || self.pose_eligible.contains(ActorId(index as u8)))
                && (cinematic || !paused && !resuming)
                && actor.availability != crate::ActorAvailability::Petrified;
            if !action_phase && pose_only && advance {
                self.pose_eligible.insert(ActorId(index as u8));
            }
            let advance_pose = advance && !finish_pose;
            let mut advance_outgoing = advance_pose;
            let carried = hosted.iter().find(|child| child.actor.index() == index);
            let inherited_world = carried
                .map(|child| {
                    let host = self.models[child.host.index()]
                        .as_ref()
                        .context("hosted participant is missing its host model")?;
                    ensure!(
                        host.definition.resource == child.anchor.resource,
                        "hosted participant has another host body"
                    );
                    let bone = *host
                        .shown
                        .bones
                        .get(usize::from(child.anchor.bone))
                        .context("hosted participant is missing its host bone")?;
                    let world = resonance_content::animation::multiply(host.shown.world, bone);
                    Ok::<_, anyhow::Error>((world, hosted_offsets[child.host.index()]))
                })
                .transpose()?;
            if let Some(model) = &mut self.models[index] {
                if !already_advanced && !action_phase && !finish_pose {
                    model.shown.particle_world = model.shown.world;
                    model.outgoing_pose_finished = false;
                }
                model.world_override = inherited_world.map(|(world, _)| world);
            }
            for request in requests.extract_if(.., |request| {
                request.actor().index() == index && (!pose_only || request.changes_body_pose())
            }) {
                let result = self.apply(request, &frame.actors, &mut advance_outgoing);
                self.diagnostics.attempt("battle model request", result)?;
            }
            let slot = &mut self.models[index];
            let Some(model) = slot else { continue };
            #[cfg(feature = "test-support")]
            if model.fixture_defeated_hidden && actor.availability == ActorAvailability::Active {
                model.fixture_defeated_hidden = false;
                model.shown.visible = true;
            }
            let [draw_offset, secondary_offset] = if frame.combat_active {
                inherited_world
                    .map(|(_, offset)| offset)
                    .or_else(|| {
                        let (start, end) = model.draw_movement?;
                        let origins = [start, model.secondary_origin.unwrap_or(start)];
                        (end == actor.position).then(|| {
                            let shake = actor.reaction.hit_shake_offset();
                            let root = Vec3::from_array(end) + Vec3::from_array(shake);
                            origins.map(|origin| (Vec3::from_array(origin) - root).to_array())
                        })
                    })
                    .unwrap_or_default()
            } else {
                Default::default()
            };
            if let Some(offset) = hosted_offsets.get_mut(index) {
                *offset = [draw_offset, secondary_offset];
            }
            let result = (|| {
                // A staged Unison target keeps its last hit pose until another hit or release.
                let held_target = actor.activity == Activity::Idle
                    && frame.unison.as_ref().is_some_and(|scene| {
                        !scene.selected.is_empty() && scene.target == Some(model.shown.actor)
                    });
                let settle = settle
                    && !held_target
                    && (actor.activity != Activity::Recovering
                        || frame
                            .actions
                            .iter()
                            .any(|(_, owner, _)| owner.index() == index));
                if !model.in_results
                    && model
                        .preserve_pose_update
                        .is_none_or(|until| frame.update > until)
                    && (settle || actor.availability == ActorAvailability::Dead)
                {
                    model.settle(actor, actor.activity, &mut advance_outgoing)?;
                }
                if pose_only {
                    return model.sample_for_geometry(actor, advance_pose);
                }
                model.attach_weapons();
                for flight in frame
                    .weapon_flights
                    .iter()
                    .filter(|flight| flight.owner.index() == index)
                {
                    let [x, y, z] = flight.direction;
                    let yaw = Quat::from_rotation_y(x.atan2(z));
                    let pitch =
                        Quat::from_rotation_x(std::f32::consts::PI + y.clamp(-1., 1.).acos());
                    let world = Mat4::from_rotation_translation(
                        yaw * pitch,
                        Vec3::from_array(flight.position),
                    )
                    .to_cols_array_2d();
                    model.detach_weapon(flight.slot, Some(world));
                }
                let releasing = !already_advanced
                    && clock == BattleClock::SpellTransition
                    && release_actor == Some(ActorId(index as u8))
                    && !paused
                    && !resuming
                    && actor.time_stop == 0;
                if releasing {
                    model.sample_main(true)?;
                    for weapon in &mut model.weapons {
                        weapon.advance_pose()?;
                    }
                }
                // Cinematic pose requests precede this update's animation visit.
                if cinematic && advance_pose && model.animation.pending_sample {
                    model.sample_main(false)?;
                    for weapon in &mut model.weapons {
                        weapon.sample_body_pose(true)?;
                    }
                }
                if actor.activity != Activity::Idle {
                    model.idle_pose_delay = None;
                } else if advance {
                    const IDLE_POSE_DELAY: u8 = 30;
                    model.idle_pose_delay = Some(
                        model
                            .idle_pose_delay
                            .unwrap_or(IDLE_POSE_DELAY)
                            .saturating_sub(1),
                    );
                }
                // The caster's pose moves during the spell transition. Its hair
                // and cloth must follow it while other actors remain frozen.
                model.step_with_phases(
                    actor,
                    advance_pose,
                    advance && !action_phase,
                    ticking,
                    (advance && !action_phase) || releasing,
                    secondary_offset,
                )?;
                let mut tint = model.definition.tint;
                if let Some(flash) = &mut model.tint_flash {
                    for (channel, target) in flash.iter_mut().zip(tint) {
                        if ticking {
                            *channel = match (*channel).cmp(&target) {
                                std::cmp::Ordering::Less => *channel + 1,
                                std::cmp::Ordering::Greater => *channel - 1,
                                std::cmp::Ordering::Equal => *channel,
                            };
                        }
                    }
                    tint[..3].copy_from_slice(flash);
                    if flash.as_slice() == &model.definition.tint[..3] {
                        model.tint_flash = None;
                    }
                }
                model.shown.light = if model.in_results {
                    tint = [64, 64, 64, 255];
                    Some(
                        (Vec3::from_array(actor.position) + Vec3::new(150., 300., 200.)).to_array(),
                    )
                } else if matches!(actor.activity, Activity::Casting { .. }) {
                    Some(actor.position)
                } else {
                    None
                };
                let defeat = (!model.in_results && actor.availability == ActorAvailability::Dead)
                    .then_some(model.definition.defeat_appearance);
                match defeat {
                    Some(DefeatAppearance::Fade) => {
                        let alpha = model.defeat_alpha.get_or_insert(DEFEAT_INITIAL_ALPHA);
                        if ticking {
                            *alpha = alpha.saturating_sub(DEFEAT_ALPHA_STEP);
                        }
                        tint = [0, 0, 0, *alpha];
                    }
                    Some(DefeatAppearance::Darken) => {
                        model.tint_flash = None;
                        tint = model.definition.tint;
                        // A replacement keeps the outgoing motion's completion for this update.
                        if !actor.airborne()
                            && (model.outgoing_pose_finished || model.animation.clock.finished)
                        {
                            for (channel, previous) in tint[..3].iter_mut().zip(model.shown.tint) {
                                let minimum = (*channel >> 1) + (*channel >> 2);
                                *channel = previous.saturating_sub(u8::from(ticking)).max(minimum);
                            }
                        }
                    }
                    _ => model.defeat_alpha = None,
                }
                model.sample_tint(tint);
                model.shown.depth_write = defeat != Some(DefeatAppearance::Fade);
                model.sample_shadow(actor);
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
            if phase != UpdatePhase::Complete {
                continue;
            }
            let visible = actor.availability != crate::ActorAvailability::Absent
                && frame.enemy_presentation.as_ref().is_none_or(|scene| {
                    scene.hidden_enemy != Some(model.shown.actor)
                        && !(actor.side == crate::Side::Party && scene.hide_party)
                })
                && model.shown.tint[3] != 0
                && frame
                    .summon
                    .as_ref()
                    .and_then(|scene| scene.owner)
                    .is_none_or(|owner| owner.index() == index)
                && frame
                    .unison
                    .as_ref()
                    .is_none_or(|scene| !scene.hidden.contains(&ActorId(index as u8)));
            let mut body = model.render_frame(actor);
            body.visible &= visible;
            if carried.is_some() {
                body.sole_points = None;
            }
            body.place_for_draw(draw_offset);
            if let Some(child) = carried
                && let Some(host) = frame.models.iter().find(|m| m.actor == child.host)
                && (host.sole_points.is_some() || host.grounded_host.is_some())
            {
                body.grounded_host =
                    Some(super::GroundedHost::Joint(child.host, child.anchor.bone));
                body.world = super::WeaponAttachment::Bone(child.anchor.bone).world(host);
                body.sole_lift = host.sole_lift;
            }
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
                    model.place_equipment(&body, &mut weapon);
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
        if pose_only {
            frame.model_requests = requests;
        }
        Ok(())
    }

    pub(crate) fn advance_for_contacts(
        &mut self,
        frame: &mut BattleFrame,
        clock: BattleClock,
        settle: bool,
        phase: UpdatePhase,
        hosted: &[crate::HostedParticipant],
    ) -> Result<()> {
        self.advance_phase(frame, clock, settle, None, phase, hosted)
    }

    pub fn equipment_for_items(
        &self,
        actor: ActorId,
        items: [Option<u16>; 2],
    ) -> Vec<Arc<WeaponDefinition>> {
        items
            .into_iter()
            .flatten()
            .filter_map(|item| self.equipment.get(&(actor, item)))
            .flatten()
            .cloned()
            .collect()
    }

    fn apply(
        &mut self,
        request: ModelRequest,
        actors: &[crate::ActorFrame],
        advance_outgoing: &mut bool,
    ) -> Result<()> {
        use ModelRequest::*;
        let actor = request.actor();
        let Some(model) = self.models.get_mut(actor.index()).and_then(Option::as_mut) else {
            return Ok(());
        };
        match &request {
            Play { motion, .. } | PlayKeepingParts { motion, .. } | PartialPose { motion, .. }
                if model.motion_disabled(motion.clip) =>
            {
                return Ok(());
            }
            _ => {}
        }
        match request {
            Play { motion, pose, .. } => {
                if pose.restart || !model.is_playing(motion)? {
                    let prepared = model.prepare_play(
                        motion,
                        pose.frame,
                        pose.rate,
                        pose.repeat,
                        pose.blend,
                    )?;
                    model.advance_outgoing(advance_outgoing)?;
                    model.apply_play(prepared);
                    if let Some(end) = pose.end {
                        model.set_end(end)?;
                    }
                    model.set_loop_start(pose.loop_start.max(pose.frame))?;
                }
            }
            PartialPose {
                motion,
                pose,
                bones,
                ..
            } => model.play_part(motion, pose, bones)?,
            PlayKeepingParts { motion, pose, .. } => {
                let prepared =
                    model.prepare_play(motion, pose.frame, pose.rate, pose.repeat, pose.blend)?;
                model.advance_outgoing(advance_outgoing)?;
                let parts = std::mem::take(&mut model.parts);
                model.apply_play(prepared);
                model.parts = parts;
                if let Some(end) = pose.end {
                    model.set_end(end)?;
                }
                model.set_loop_start(pose.loop_start.max(pose.frame))?;
            }
            BoneScales { scales, .. } => model.set_bone_scales(scales)?,
            MotionAliases { aliases, .. } => model.set_motion_aliases(aliases),
            CarriedPose {
                slot,
                clip,
                rate,
                repeat,
                ..
            } => model.play_carried_pose(slot, clip, rate, repeat)?,
            WeaponAnimationRate { slot, rate, .. } => model.weapon_animation_rate(slot, rate)?,
            DropWeapon { slot, world, .. } => model.drop_weapon(slot, world)?,
            AnimationRate { rate, .. } => model.set_rate(rate)?,
            #[cfg(feature = "test-support")]
            FixtureClock {
                loop_start,
                elapsed_updates,
                secondary,
                defeated_hidden,
                ..
            } => {
                ensure!(
                    !defeated_hidden
                        || (actors[actor.index()].availability == ActorAvailability::Dead
                            && actors[actor.index()].hp == 0),
                    "hidden defeated fixture requires a dead actor"
                );
                model.fixture_defeated_hidden = defeated_hidden;
                model.shown.visible = !defeated_hidden;
                model.set_loop_start(loop_start)?;
                for _ in 0..elapsed_updates {
                    model.animation.clock.step();
                }
                // Settle from the restored pose without consuming its next visit.
                let pending = model.animation.pending_sample;
                model.animation.sample(
                    &model.definition.skeleton,
                    model.definition.motion(model.bound_clip)?,
                    1.,
                    false,
                    Some((&model.definition, model.bound_clip)),
                )?;
                model.animation.sampled_clips = super::SampledClips::Single(model.bound_clip);
                model.animation.pending_sample = pending;
                if let Some((clip, pose)) = secondary {
                    model
                        .weapons
                        .iter_mut()
                        .find(|weapon| weapon.definition.is_body())
                        .context("secondary ready clock has no prepared component")?
                        .restore_fixture_clock(clip, pose, elapsed_updates)?;
                }
            }
            Hurt { alternate, .. } => {
                if model.world_override.is_some() {
                    return Ok(());
                }
                if model.hurt_clip(alternate).is_some() {
                    model.advance_outgoing(advance_outgoing)?;
                }
                model.hurt(alternate)?;
            }
            Common { pose, .. } => {
                let motions = model.definition.reactions;
                let clip = match pose {
                    CommonPose::Idle => {
                        let owner = &actors[actor.index()];
                        model.set_expression(model.definition.idle_expression);
                        model.idle_clip(owner)
                    }
                    CommonPose::Jump => motions.jump,
                    CommonPose::Backstep => motions.backstep,
                    CommonPose::BackstepRecovery { floating: true } => {
                        model.definition.idle_motions[0]
                    }
                    CommonPose::BackstepRecovery { floating: false } => motions.landing,
                    CommonPose::Taunt => motions.taunt,
                    CommonPose::Breakfall => motions.breakfall,
                    CommonPose::Falling => motions.airborne,
                    CommonPose::Landing => motions.landing,
                    CommonPose::Returning => motions.returning,
                    CommonPose::Stopping => motions.stopping,
                    CommonPose::Chant => motions.chant,
                    CommonPose::Cast => motions.cast,
                    CommonPose::Stunned => motions.stunned,
                };
                let clip = clip.filter(|&clip| !model.motion_disabled(clip));
                if pose == CommonPose::Idle && clip == Some(model.clip) {
                    model.loop_idle();
                } else if let Some(clip) = clip
                    && (!matches!(
                        pose,
                        CommonPose::Falling
                            | CommonPose::Landing
                            | CommonPose::BackstepRecovery { .. }
                    ) || model.clip != clip)
                    && (!matches!(pose, CommonPose::Idle | CommonPose::Stunned)
                        || model.clip != clip
                        || !model.animation.clock.repeat)
                {
                    let prepared = model.prepare_play(
                        MotionBinding {
                            model: model.definition.resource,
                            clip,
                        },
                        0.,
                        if pose == CommonPose::Chant {
                            motions.chant_rate
                        } else if pose == CommonPose::Returning {
                            actors[actor.index()]
                                .motion_rate(0.5, actors[actor.index()].conditions.effective())
                        } else {
                            0.5
                        },
                        matches!(
                            pose,
                            CommonPose::Idle
                                | CommonPose::Returning
                                | CommonPose::Stunned
                                | CommonPose::BackstepRecovery { floating: true }
                        ) || pose == CommonPose::Chant && !motions.chant_once,
                        match pose {
                            CommonPose::BackstepRecovery { floating: true } => 12,
                            CommonPose::BackstepRecovery { floating: false } => 5,
                            CommonPose::Taunt => 10,
                            CommonPose::Idle => model.idle_blend(Some(clip), 8),
                            CommonPose::Backstep
                            | CommonPose::Stopping
                            | CommonPose::Stunned
                            | CommonPose::Chant => 8,
                            _ => 4,
                        },
                    )?;
                    model.advance_outgoing(advance_outgoing)?;
                    model.apply_play(prepared);
                    if pose == CommonPose::Chant {
                        model.set_loop_start(motions.chant_loop_start)?;
                    }
                }
            }
            Expression { layers, .. } => model.set_expression(layers),
            // The knockout replaces even story-selected eyes until another expression is set.
            KnockoutExpression { layers, .. } => model.shown.texture_layers = layers,
            ActiveExpression { .. } => model.set_expression(model.definition.active_expression),
            Tint { color, .. } => model.tint_flash = Some(color),
            Weapon { slot, visible, .. } => model.weapon_visible(slot, visible)?,
            MoveWeapon {
                source,
                destination,
                ..
            } => model.move_weapon(source, destination)?,
            PrimaryWeapons { visible, .. } => {
                model.primary_weapons_visible(visible);
            }
            Result { visible, .. } => {
                model.in_results = true;
                model.shown.visible = visible;
                for weapon in &mut model.weapons {
                    weapon.visible = visible;
                }
            }
            Equip { items, .. } => {
                let definitions = items
                    .into_iter()
                    .flatten()
                    .filter_map(|item| self.equipment.get(&(actor, item)))
                    .flatten()
                    .cloned()
                    .collect::<Vec<_>>();
                let saved = self.weapon_overrides.get_mut(&actor);
                let prepared = model.prepare_weapons_from(
                    &definitions,
                    saved
                        .as_ref()
                        .map_or(&model.weapons, |saved| &saved.ordinary),
                );
                let (mut weapons, error) = match prepared {
                    Ok(weapons) => (weapons, None),
                    Err(error) => (Vec::new(), Some(error)),
                };
                if let Some(saved) = saved {
                    saved.ordinary = weapons.clone();
                    weapons.retain(|weapon| !saved.overridden.contains(&weapon.slot()));
                    weapons.extend(
                        model
                            .weapons
                            .iter()
                            .filter(|weapon| saved.overridden.contains(&weapon.slot()))
                            .cloned(),
                    );
                    weapons.sort_by_key(|weapon| (weapon.slot().is_none(), weapon.slot()));
                }
                model.install_weapons(weapons);
                if let Some(error) = error {
                    return Err(error);
                }
            }
        }
        Ok(())
    }
}
