//! A team attack temporarily owns actor admission and scene placement.
use crate::{
    ActionExecution, ActionId, ActionKey, ActorId, Battle, CameraPose, Cue, EffectAppearance,
    EffectRequest, MotionBinding, Pose, Side, Sound, TechniqueId,
};
use crate::{Activity, Control, VoicePriority, damage::ContactMode};
use anyhow::{Context, Result, ensure};
use resonance_content::{battle_unison::Host, requirements};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

const WINDUP_TICKS: u16 = 60;
const OPENER_PROTECTION_TICKS: u32 = 60;
const FIRST_SELECTION_TICKS: u16 = 90;
const START_GRADE: i64 = 50;
const RETAIN_GAUGE_PERCENT: u16 = 10;
const CAMERA_MIN_RADIUS: f32 = 1800.;
const CAMERA_BASE_RADIUS: f32 = 1000.;
const CAMERA_DISTANCE_SCALE: f32 = 3.5;
const CAMERA_FOCUS_HEIGHT: f32 = 100.;
const CAMERA_PITCH: f32 = 12.5;

#[cfg(test)]
mod tests;

/// One-based position in the ordered combination catalogue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct UnisonRecipeId(pub u8);

#[derive(Debug, Clone, Copy)]
pub struct UnisonArte {
    pub action: ActionKey,
    /// Canonical arte used to match recipes. Several learned artes can share it.
    pub ingredient: TechniqueId,
    pub duration: u16,
    /// Distance between the participants' contact bodies.
    pub distance: f32,
    pub altitude: f32,
    /// Apply the spacing correction to both partners' first combined draw.
    pub draw_resolved_start: bool,
}

#[derive(Debug, Clone)]
pub struct UnisonMember {
    pub actor: ActorId,
    pub opener: ActionKey,
    pub opener_contact_ticks: u16,
    pub windup_motion: MotionBinding,
    pub windup_voice: Option<Sound>,
    pub prelude_voice: Option<Sound>,
    /// Prepared eligible actions and the independently selected Unison arte.
    pub artes: Vec<UnisonArte>,
    pub selected: Option<TechniqueId>,
    pub short_weapon: bool,
}

impl UnisonMember {
    fn selected_arte(&self, battle: &Battle) -> Option<UnisonArte> {
        let action = battle
            .prepared_technique(self.actor, self.selected?)?
            .action;
        battle.learned_technique(self.actor, action)?;
        self.artes
            .iter()
            .find(|arte| arte.action == action)
            .copied()
    }

    fn windup(
        &self,
        battle: &mut Battle,
        definition: &UnisonDefinition,
        voice: Option<Sound>,
        cues: &mut Vec<Cue>,
    ) {
        let actor = self.actor;
        let pose = Pose {
            rate: definition.host.windup_rate,
            ..Default::default()
        };
        battle.request_pose(actor, Some(self.windup_motion), pose);
        if let Some(voice) = voice {
            cues.push(battle.voice_cue(actor, voice, VoicePriority::Action, None));
        }
        let owner = &battle.actors[actor];
        cues.push(Cue::EffectDuringPause(EffectRequest {
            follow: None,
            ..definition.windup_effect.centered(actor, owner)
        }));
    }
}

#[derive(Debug, Clone)]
pub struct UnisonRecipe {
    pub id: UnisonRecipeId,
    pub duration: u16,
    pub camera_pitch: f32,
    /// Reflection affects only the prelude, never attack role order.
    pub mirrored: bool,
    /// Alternatives in authored priority order. Ingredients use canonical arte identities.
    pub ingredients: Vec<[TechniqueId; 2]>,
    /// Prepared character bindings for this recipe's two ordered roles.
    pub execution: Option<UnisonCombination>,
}

impl UnisonRecipe {
    fn roles_for(&self, actors: [ActorId; 2]) -> Option<[&UnisonRole; 2]> {
        let roles = &self.execution.as_ref()?.roles;
        let role = |index: usize| roles[index].iter().find(|r| r.actor == actors[index]);
        Some([role(0)?, role(1)?])
    }
}

pub use resonance_content::battle_unison::RolePlacement as UnisonPlacement;

#[derive(Debug, Clone)]
pub struct UnisonRole {
    pub actor: ActorId,
    pub action: ActionKey,
    pub placement: Option<UnisonPlacement>,
    pub visible: bool,
    pub temporary_weapons: Vec<Arc<crate::WeaponDefinition>>,
}

#[derive(Debug, Clone)]
pub struct UnisonCombination {
    pub roles: [Vec<UnisonRole>; 2],
    pub color: Option<[u8; 3]>,
    /// Ordered participant pair, its speaking actor, and the prepared voice.
    pub voices: Vec<([ActorId; 2], ActorId, Sound)>,
}

#[derive(Debug, Clone)]
pub struct UnisonDefinition {
    /// Formation order also determines simultaneous selection priority.
    pub members: Vec<UnisonMember>,
    /// Explicit placement durations for automatic substitutions, independent of assignment.
    pub variant_durations: BTreeMap<ActionKey, u16>,
    pub host: Host,
    pub immune_targets: BTreeSet<ActorId>,
    pub retain_gauge: bool,
    pub windup_effect: EffectAppearance,
    pub windup_sound: Sound,
    /// Recipes in combination priority order.
    pub recipes: Vec<UnisonRecipe>,
    pub damage_bonus: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnisonInput {
    Activate(ActorId),
    Select { pressed_slots: u8 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnisonPhase {
    Windup,
    Opening,
    Selecting,
    Staging,
    Executing,
    CombinationPose,
    Combined,
    Restoring,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnisonCompletion {
    Cancelled,
    NoCombination,
    CombinationPending {
        id: UnisonRecipeId,
        actors: [ActorId; 2],
    },
    CombinationExecuted {
        id: UnisonRecipeId,
        actors: [ActorId; 2],
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnisonCombinationFrame {
    pub id: UnisonRecipeId,
    pub actors: [ActorId; 2],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct UnisonFeedback {
    pub generation: u64,
    pub expansion: u8,
    pub alpha: u8,
    pub limit: u8,
    pub remaining: u16,
}

impl UnisonFeedback {
    /// Advance the bounded zoom, then let it recede until the layer disappears.
    pub fn advance(mut self) -> Option<Self> {
        if self.remaining != 0 {
            self.remaining -= 1;
            self.expansion = self.expansion.saturating_add(1).min(self.limit);
        } else {
            self.expansion = self.expansion.saturating_sub(1);
            if self.expansion == 0 {
                return None;
            }
        }
        Some(self)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct UnisonFrame {
    pub generation: u64,
    pub phase: UnisonPhase,
    pub initiator: ActorId,
    pub target: Option<ActorId>,
    pub elapsed: u32,
    pub blocked_slots: u8,
    pub selected_actions: Vec<(ActorId, ActionKey)>,
    pub hidden: crate::ActorSet,
    pub stage_color: Option<[u8; 3]>,
    pub completion: Option<UnisonCompletion>,
    pub combination: Option<UnisonCombinationFrame>,
    pub feedback: Option<UnisonFeedback>,
}

use UnisonPhase::*;

impl UnisonFrame {
    pub(crate) fn animates(&self, actor: ActorId) -> bool {
        match self.phase {
            Windup => actor == self.initiator,
            Opening => true,
            Executing => {
                self.target == Some(actor)
                    || self.selected_actions.iter().any(|&(id, _)| id == actor)
            }
            CombinationPose | Combined => {
                (self.phase == Combined && self.target == Some(actor))
                    || self
                        .combination
                        .as_ref()
                        .is_some_and(|row| row.actors.contains(&actor))
            }
            Selecting | Staging | Restoring => false,
        }
    }
}

#[derive(Clone, Copy)]
struct Selection {
    actor: ActorId,
    arte: UnisonArte,
    started_at: u32,
    tracked_action: Option<ActionId>,
}

impl Selection {
    fn track(self, battle: &Battle) -> Option<&crate::action::Sequence> {
        battle.runtime[self.actor].sequence(self.tracked_action?)
    }
}

use crate::action_scene::Placement;

#[derive(Clone)]
struct Orbit {
    yaw: f32,
    speed: f32,
    pitch: f32,
}

impl Orbit {
    fn new(random: &mut crate::Random, pitch: f32) -> Self {
        let yaw = f32::from(random.next_u16() % 360);
        let speed = loop {
            let speed = (random.next_u16() as i16) % 50;
            if speed != 0 {
                break f32::from(speed) * 0.01;
            }
        };
        Self { yaw, speed, pitch }
    }
}

/// A staged role has a new body placement before its previous center is republished.
#[derive(Clone, Copy)]
pub(crate) struct EntryBody {
    pub(crate) previous_center: [f32; 3],
    pub(crate) position: [f32; 3],
}

// Keep only the selected binding. The prepared recipe owns all weapon resources.
#[derive(Clone)]
struct Pair {
    recipe: usize,
    actors: [ActorId; 2],
    visible: [bool; 2],
    draw_resolved_start: bool,
    entry_bodies: [Option<EntryBody>; 2],
}

state_record! {
    #[derive(Clone)]
    struct Run {
        fn windup(
            initiator: ActorId,
            blocked: u8,
            opening_combo_target: Option<ActorId>,
            generation: u64,
        ) -> Self {
            let feedback = UnisonFeedback {
                generation,
                expansion: 1,
                alpha: 176,
                limit: 2,
                remaining: WINDUP_TICKS - 1,
            };
        }

        initiator: ActorId = initiator,
        phase: UnisonPhase = Windup,
        // Each participant can add an arte and recovery. The clock must also tick
        // past the inclusive deadline, even for a single maximum-length phase.
        elapsed: u32 = 1,
        deadline: u32 = u32::from(WINDUP_TICKS),
        blocked: u8 = blocked,
        geometric_contact: Option<ActorId>,
        effective_contact: Option<ActorId>,
        opener_action: Option<ActionId>,
        opening_combo_target: Option<ActorId> = opening_combo_target,
        target: Option<ActorId>,
        selections: Vec<Selection>,
        placements: Vec<Placement>,
        pending_defeat: Option<bool>,
        orbit: Option<Orbit>,
        camera: Option<CameraPose>,
        completion: Option<UnisonCompletion>,
        combined: Option<Pair>,
        color: Option<[u8; 3]>,
        feedback: Option<UnisonFeedback> = Some(feedback),
        feedback_request_update: Option<u64>,
    }
}

#[derive(Default, Clone)]
pub(crate) struct State {
    definition: Option<Arc<UnisonDefinition>>,
    run: Option<Run>,
    generation: u64,
    completion: Option<UnisonCompletion>,
    feedback_generation: u64,
}

#[must_use]
pub struct UnisonArteEdit<'a> {
    selected: Option<&'a mut Option<TechniqueId>>,
    value: Option<TechniqueId>,
}
impl UnisonArteEdit<'_> {
    pub fn commit(self) {
        if let Some(selected) = self.selected {
            *selected = self.value;
        }
    }
}

use crate::action::nonnegative;
impl State {
    pub(crate) fn reorder_party(&mut self, order: &[ActorId]) {
        if let Some(definition) = &mut self.definition {
            Arc::make_mut(definition)
                .members
                .sort_by_key(|member| order.iter().position(|&actor| actor == member.actor));
        }
    }

    pub(crate) fn release_immunity(&mut self, actor: ActorId) {
        if let Some(definition) = &mut self.definition {
            Arc::make_mut(definition).immune_targets.remove(&actor);
        }
    }

    pub(crate) fn active(&self) -> bool {
        self.run.is_some()
    }

    /// Without an elemental substitution, luck is rolled at playback, after launch.
    pub(crate) fn track_lucky_entry(&mut self, actor: ActorId, action: ActionId) {
        if let Some(run) = &mut self.run
            && run.phase == Executing
            && let Some(selection) = run.selections.iter_mut().find(|s| s.actor == actor)
        {
            selection.tracked_action = Some(action);
        }
    }

    pub(crate) fn camera_update(&self) -> Option<crate::camera::Update> {
        let run = self.run.as_ref()?;
        match run.phase {
            Windup => Some(crate::camera::Update::CloseUp(run.initiator)),
            Selecting => Some(crate::camera::Update::PausedTracking),
            _ => None,
        }
    }

    fn staged_run(&self) -> Option<&Run> {
        self.run.as_ref().filter(|run| !run.placements.is_empty())
    }

    pub(crate) fn staged(&self) -> bool {
        self.staged_run().is_some()
    }

    pub(crate) fn holds_world(&self) -> bool {
        self.run
            .as_ref()
            .is_some_and(|run| !run.executing() && run.phase != Opening)
    }

    pub(crate) fn holds_actor(&self, actor: ActorId) -> bool {
        self.run.as_ref().is_some_and(|run| match run.phase {
            Opening => false,
            Executing | Combined => run.performer(actor).is_none(),
            _ => true,
        })
    }

    pub(crate) fn entry_body(&self, actor: ActorId) -> Option<EntryBody> {
        let run = self.run.as_ref()?;
        if run.phase != Combined || run.elapsed != 1 {
            return None;
        }
        let combined = run.combined.as_ref()?;
        let role = combined.actors.iter().position(|&id| id == actor)?;
        combined.entry_bodies[role]
    }

    pub(crate) fn includes_body(&self, actor: ActorId) -> bool {
        self.staged_run()
            .is_none_or(|run| run.executing() && run.visible(actor))
    }

    pub(crate) fn owns_commands(&self, actor: ActorId) -> bool {
        self.run
            .as_ref()
            .is_some_and(|run| run.phase != Opening || run.initiator == actor)
    }

    pub(crate) fn target(&self) -> Option<ActorId> {
        self.staged_run()?.target
    }

    pub(crate) fn combined(&self) -> bool {
        self.run.as_ref().is_some_and(|run| run.phase == Combined)
    }

    pub(crate) fn holds_opening_combo(&self, actor: ActorId) -> bool {
        self.run
            .as_ref()
            .is_some_and(|run| run.phase == Opening && run.opening_combo_target == Some(actor))
    }

    pub(crate) fn camera(&self) -> Option<CameraPose> {
        self.run.as_ref().and_then(|run| run.camera)
    }

    pub(crate) fn frame(&self, actors: usize) -> Option<UnisonFrame> {
        let run = self.run.as_ref()?;
        let definition = self.definition.as_ref().unwrap();
        let hidden = if self.staged() && run.phase != Staging {
            (0..actors)
                .map(|index| ActorId(index as u8))
                .filter(|&id| !run.visible(id))
                .collect()
        } else {
            Default::default()
        };
        Some(UnisonFrame {
            generation: self.generation,
            phase: run.phase,
            initiator: run.initiator,
            target: run.target,
            elapsed: run.elapsed,
            blocked_slots: run.blocked,
            selected_actions: run
                .selections
                .iter()
                .map(|s| (s.actor, s.arte.action))
                .collect(),
            hidden,
            stage_color: run
                .color
                .or((run.phase == Windup).then_some(definition.host.windup_color)),
            completion: run.completion.clone(),
            feedback: run.feedback,
            combination: run
                .combined
                .as_ref()
                .map(|combined| UnisonCombinationFrame {
                    id: definition.recipes[combined.recipe].id,
                    actors: combined.actors,
                }),
        })
    }
}

impl UnisonDefinition {
    fn member(&self, actor: ActorId) -> Option<&UnisonMember> {
        self.members.iter().find(|member| member.actor == actor)
    }

    fn eligible_target(&self, battle: &Battle, target: ActorId) -> bool {
        battle.actors[target].available()
            && !self.immune_targets.contains(&target)
            && !battle.enemy_conversations.active(target)
    }
}

impl crate::Actor {
    pub(crate) fn can_perform_unison_arte(&self) -> bool {
        self.available() && !self.conditions.sleeping() && self.conditions.arte_queue_allowed()
    }
}

impl Battle {
    pub fn unison_arte(&self, actor: ActorId) -> Option<TechniqueId> {
        self.unison.definition.as_ref()?.member(actor)?.selected
    }

    pub fn can_assign_unison_arte(&self, actor: ActorId, technique: TechniqueId) -> bool {
        let Some(row) = self.prepared_technique(actor, technique) else {
            return false;
        };
        row.capabilities.unison_eligible()
            && self.learned_technique(actor, row.action).is_some()
            // Solo encounters can save a loadout for the next full party.
            && self.unison.definition.as_ref().is_none_or(|definition| {
                definition.member(actor).is_some_and(|member| member.artes.iter().any(|arte| arte.action == row.action))
            })
    }

    pub fn prepare_unison_arte(
        &mut self,
        actor: ActorId,
        value: Option<TechniqueId>,
    ) -> Result<UnisonArteEdit<'_>> {
        requirements! {
            "Unison loadout requires ordinary combat" =>
                self.phase() == crate::BattlePhase::Combat, !self.unison.active();
            "Unison loadout requires a party member" => self.actor(actor)?.side == Side::Party;
            "Arte is unavailable for Unison" =>
                value.is_none_or(|id| self.can_assign_unison_arte(actor, id));
        }
        let selected = self.unison.definition.as_mut().and_then(|definition| {
            Arc::make_mut(definition)
                .members
                .iter_mut()
                .find(|member| member.actor == actor)
                .map(|member| &mut member.selected)
        });
        Ok(UnisonArteEdit { selected, value })
    }
    fn place_unison_actor(
        &mut self,
        owner: ActorId,
        target: ActorId,
        direction: [f32; 3],
        distance: f32,
        altitude: f32,
    ) -> Result<[f32; 3]> {
        let direction = crate::distance::normalize(direction);
        let center = self.actors[target].position;
        let actor = &mut self.actors[owner];
        let start = [
            center[0] + direction[0] * distance,
            altitude,
            center[2] + direction[2] * distance,
        ];
        actor.position = start;
        let facing = [-direction[0], 0., -direction[2]];
        actor.facing_direction = facing;
        actor.heading = facing[0].atan2(facing[2]).to_degrees();
        actor.movement.direction = facing;
        // Sample the retained pose at this placement before binding the next action.
        let gap = match &self.models {
            Some(models) => models
                .body_gap(owner, &self.actors[owner], target, &self.actors[target])
                .context("Unison placement needs prepared body spheres")?,
            None => self.body_gap(owner, target),
        };
        let correction = distance - gap;
        self.actors[owner].position[0] += direction[0] * correction;
        self.actors[owner].position[2] += direction[2] * correction;
        Ok(start)
    }

    /// Install already prepared artwork and action bindings before receiving battle input.
    pub fn configure_unison(&mut self, definition: UnisonDefinition) -> Result<()> {
        requirements! {
            "Unison is already configured or battle has advanced" =>
                self.update == 0, self.unison.definition.is_none();
            "Unison needs two to four party members" =>
                (2..=crate::PARTY_CAPACITY).contains(&definition.members.len());
        }
        definition.host.validate()?;
        let prelude = &definition.host.prelude;
        ensure!(
            (prelude.first_x + prelude.spacing).is_finite(),
            "invalid Unison prelude placement"
        );
        let attack = |key| {
            self.prepared
                .actions
                .get(key)
                .is_some_and(|action| matches!(action.execution, ActionExecution::Attack(_)))
        };
        let mut actors = BTreeSet::new();
        for member in &definition.members {
            requirements! {
                "invalid Unison member" =>
                    actors.insert(member.actor), self.actor(member.actor)?.side == Side::Party;
                "invalid Unison opener" => attack(member.opener);
                "missing Unison opener deadline" => member.opener_contact_ticks > 0;
            }
            let mut actions = BTreeSet::new();
            for arte in &member.artes {
                requirements! {
                    "invalid Unison arte placement" =>
                        nonnegative(arte.distance), arte.altitude.is_finite();
                    "unprepared Unison arte" =>
                        actions.insert(arte.action),
                        self
                            .prepared
                            .technique(member.actor, arte.action)
                            .is_some_and(|row| row.capabilities.unison_eligible());
                }
            }
        }
        for &target in &definition.immune_targets {
            requirements!("invalid Unison immunity target" =>
                self.actor(target)?.side == Side::Enemy
            );
        }
        let mut ids = BTreeSet::new();
        for recipe in &definition.recipes {
            requirements!("invalid Unison combination recipe" =>
                recipe.id.0 != 0,
                ids.insert(recipe.id),
                recipe.duration > 0, recipe.camera_pitch.is_finite()
            );
            let Some(execution) = &recipe.execution else {
                continue;
            };
            for role in &execution.roles {
                let mut bound = BTreeSet::new();
                ensure!(!role.is_empty(), "Unison combination has an unbound role");
                for performer in role {
                    requirements!("invalid Unison combination action" =>
                        actors.contains(&performer.actor),
                        bound.insert(performer.actor),
                        attack(performer.action)
                    );
                    if let Some(placement) = performer.placement {
                        requirements!("invalid Unison combination placement" =>
                            nonnegative(placement.distance),
                            Host::valid_direction(&placement.direction)
                        );
                    }
                }
            }
            for &(pair, speaker, _) in &execution.voices {
                requirements!("invalid Unison combination speaker" =>
                    pair[0] != pair[1], pair.contains(&speaker), recipe.roles_for(pair).is_some()
                );
            }
        }
        self.unison.definition = Some(Arc::new(definition));
        Ok(())
    }

    pub fn last_unison_completion(&self) -> Option<&UnisonCompletion> {
        self.unison.completion.as_ref()
    }

    pub(crate) fn step_unison(
        &mut self,
        input: Option<UnisonInput>,
        cues: &mut Vec<Cue>,
    ) -> Result<()> {
        let mut state = std::mem::take(&mut self.unison);
        let result = state.step(self, input, cues);
        self.unison = state;
        result
    }

    pub(crate) fn unison_contact_allowed(&self, owner: ActorId, target: ActorId) -> bool {
        self.unison
            .target()
            .is_none_or(|held| target == held && !self.unison.holds_actor(owner))
    }

    pub(crate) fn unison_opener_contact(
        &mut self,
        owner: ActorId,
        action: ActionId,
        target: ActorId,
        effective: bool,
    ) {
        if let Some(run) = &mut self.unison.run
            && run.opener(owner, action)
        {
            run.geometric_contact = Some(target);
            if effective {
                run.effective_contact = Some(target);
            }
        }
    }

    pub(crate) fn defer_unison_defeat(&mut self, target: ActorId, finisher: bool) -> bool {
        if self.unison.target() != Some(target) {
            return false;
        }
        self.unison.run.as_mut().unwrap().pending_defeat = Some(finisher);
        true
    }

    pub(crate) fn unison_defeat_pending(&self, target: ActorId) -> bool {
        self.unison
            .staged_run()
            .is_some_and(|run| run.target == Some(target) && run.pending_defeat.is_some())
    }

    pub(crate) fn unison_feedback(&mut self, duration: u16, limit: u8) {
        let Some(run) = &mut self.unison.run else {
            return;
        };
        if run.feedback_request_update != Some(self.update) {
            self.unison.feedback_generation += 1;
            run.feedback_request_update = Some(self.update);
        }
        run.feedback = Some(UnisonFeedback {
            generation: self.unison.feedback_generation,
            expansion: run
                .feedback
                .map_or(1, |feedback| feedback.expansion)
                .min(limit),
            // A shallow zoom leaves the previous frame nearly on top of
            // the actor. Reduce its opacity along with the expansion.
            alpha: limit.saturating_mul(20).min(160),
            limit,
            remaining: duration.saturating_sub(1),
        });
    }

    pub(crate) fn unison_contact_mode(&self, owner: ActorId, action: ActionId) -> ContactMode {
        let Some(run) = &self.unison.run else {
            return ContactMode::Ordinary;
        };
        let held = self.unison.staged();
        if !held && !run.opener(owner, action) {
            return ContactMode::Ordinary;
        }
        ContactMode::Unison {
            held,
            bonus: held && self.unison.definition.as_ref().unwrap().damage_bonus,
        }
    }

    fn clear_unison_work(&mut self, cues: &mut Vec<Cue>) {
        for actor in self.actor_ids() {
            self.cancel_pending_item(actor);
            self.clear_technique_command(actor);
            self.interrupt_actor(actor, cues);
            self.actors[actor].stored_spell = None;
        }
        self.retire_scene_attacks(cues);
        self.clear_hourglass();
        self.timed_hold = None;
    }

    fn clear_unison_scene(&mut self, cues: &mut Vec<Cue>) {
        if let Some(camera) = &mut self.camera {
            camera.clear_scene();
        }
        cues.extend([Cue::ClearEffects, Cue::ClearStageTint]);
    }
}

impl State {
    fn step(
        &mut self,
        battle: &mut Battle,
        input: Option<UnisonInput>,
        cues: &mut Vec<Cue>,
    ) -> Result<()> {
        let Some(run) = &mut self.run else {
            if let Some(UnisonInput::Activate(actor)) = input {
                self.activate(battle, actor, cues)?;
            }
            return Ok(());
        };
        let definition = self.definition.as_ref().unwrap();
        run.feedback = run.feedback.and_then(UnisonFeedback::advance);
        if run.phase == Staging {
            battle.clear_unison_scene(cues);
            let target = run.target.unwrap();
            battle.actors[target].position = [0.; 3];
            run.phase = Executing;
            run.elapsed = 0;
            run.launch(battle, definition, cues)?;
            let performer = battle.actors[run.selections[0].actor].position;
            let target = &mut battle.actors[target];
            let facing = crate::distance::planar_direction(
                performer,
                target.position,
                target.facing_direction,
            );
            crate::control::snap_heading(target, facing);
            run.orbit = Some(Orbit::new(&mut battle.random, CAMERA_PITCH));
        }
        if let Some(UnisonInput::Select { pressed_slots }) = input
            && matches!(run.phase, Selecting | Executing)
        {
            for member in &definition.members {
                let actor = &battle.actors[member.actor];
                let button = 1 << actor.control_slot.index();
                if pressed_slots & button == 0
                    || run.blocked & button != 0
                    || !actor.can_perform_unison_arte()
                {
                    continue;
                }
                let Some(mut arte) = member.selected_arte(battle) else {
                    continue;
                };
                if member.short_weapon {
                    arte.distance = (arte.distance - definition.host.short_weapon_penalty)
                        .max(definition.host.minimum_distance);
                }
                run.blocked |= button;
                run.selections.push(Selection {
                    actor: member.actor,
                    arte,
                    started_at: 0,
                    tracked_action: None,
                });
                if run.phase == Selecting {
                    run.stage(battle, definition, cues)?;
                    return Ok(());
                }
                run.launch(battle, definition, cues)?;
                break;
            }
        }
        if run.phase == Executing {
            run.schedule_artes(battle, definition.host.entry_recovery);
        }
        match run.phase {
            Windup if run.elapsed > run.deadline => {
                let member = definition.member(run.initiator).unwrap();
                let target = battle
                    .target(run.initiator)
                    .context("Unison opener has no target")?;
                battle.interrupt_actor(run.initiator, cues);
                let (id, mut sequence) =
                    battle.allocate_sequence(member.opener, run.initiator, target)?;
                sequence.unison = true;
                sequence.combo = None;
                battle.put_sequence(id, sequence);
                run.opener_action = Some(id);
                cues.push(Cue::Started {
                    definition: Some(member.opener),
                    action: id,
                    actor: run.initiator,
                });
                run.phase = Opening;
                run.elapsed = 1;
                run.deadline = u32::from(member.opener_contact_ticks);
                return Ok(());
            }
            Opening if run.elapsed >= run.deadline => {
                let eligible = |target| definition.eligible_target(battle, target);
                if run.effective_contact.is_some_and(eligible) {
                    run.target = run
                        .geometric_contact
                        .filter(|target| eligible(*target))
                        .or(run.effective_contact);
                    run.phase = Selecting;
                    run.elapsed = 0;
                    run.deadline = u32::from(FIRST_SELECTION_TICKS);
                    return Ok(());
                }
                return self.cancel();
            }
            Selecting if run.elapsed > run.deadline => return self.cancel(),
            CombinationPose if run.elapsed > run.deadline => {
                run.launch_combination(battle, definition, cues)?;
            }
            Executing | Combined if run.elapsed > run.deadline => {
                if let Some(combined) = &run.combined {
                    run.completion = Some(UnisonCompletion::CombinationExecuted {
                        id: definition.recipes[combined.recipe].id,
                        actors: combined.actors,
                    });
                } else if run.begin_combination(battle, definition, cues) {
                    return Ok(());
                }
                run.finish(battle, cues)?;
                run.phase = Restoring;
                run.elapsed = 0;
                return Ok(());
            }
            Restoring => {
                run.restore(battle, cues);
                self.completion = run.completion.take();
                self.run = None;
                return Ok(());
            }
            _ => {}
        }
        if run.executing() {
            run.frame_camera(battle);
        }
        if run.phase == Combined && run.elapsed >= run.deadline.saturating_sub(15) {
            run.color = None;
        }
        run.elapsed += 1;
        Ok(())
    }

    fn cancel(&mut self) -> Result<()> {
        self.completion = Some(UnisonCompletion::Cancelled);
        self.run = None;
        Ok(())
    }

    fn activate(&mut self, battle: &mut Battle, actor: ActorId, cues: &mut Vec<Cue>) -> Result<()> {
        let Some(definition) = &self.definition else {
            return Ok(());
        };
        let Some(member) = definition.member(actor) else {
            return Ok(());
        };
        let owner = battle.actor(actor)?;
        let available = definition
            .members
            .iter()
            .filter(|m| battle.actors[m.actor].available());
        if !battle.prepared.unison_available
            || battle.unison_gauge != crate::MAX_UNISON_GAUGE
            || battle.phase() != crate::BattlePhase::Combat
            || battle.enemy_presentation.defeat_started
            || battle.is_paused()
            || battle.action_scene_blocks(actor)
            || !owner.available()
            || owner.time_stop != 0
            || owner.airborne()
            || !matches!(owner.control, Control::Manual | Control::SemiAuto)
            // Finisher artes lock the rest of their chain. The final normal
            // strike remains cancellable into the opening team attack.
            || battle.runtime[actor].combo.history.finisher
            || matches!(
                battle.activity(actor),
                Activity::Hurt
                    | Activity::KnockedDown
                    | Activity::GettingUp
                    | Activity::Sleeping
                    | Activity::Stunned
            )
            || available.count() < 2
        {
            return Ok(());
        }
        let mut blocked = u8::MAX;
        for member in &definition.members {
            let actor = &battle.actors[member.actor];
            if actor.can_perform_unison_arte() && member.selected_arte(battle).is_some() {
                blocked &= !(1 << actor.control_slot.index());
            }
        }
        if !definition.retain_gauge || battle.random.next_u16() % 100 >= RETAIN_GAUGE_PERCENT {
            battle.unison_gauge = 0;
        }
        // Accepted activation hands the selected opponent's live combo to the
        // opener. Its recovery resumes on a miss; an already ended combo is not
        // revived, and geometric contact cannot transfer this ownership.
        let opening_combo_target = battle.target(actor).filter(|&target| {
            definition.eligible_target(battle, target)
                && battle.actors[target].reaction.combo_hits > 0
        });
        battle.interrupt_actor(actor, cues);
        battle.actors[actor]
            .reaction
            .protection
            .protect_transition(OPENER_PROTECTION_TICKS);
        member.windup(battle, definition, member.windup_voice, cues);
        cues.push(Cue::sound(
            actor,
            definition.windup_sound,
            battle.actors[actor].position,
            2,
        ));
        let starts = &mut battle.ledger.achievements[actor].unison_starts;
        *starts = starts.saturating_add(1);
        battle.ledger.adjust(START_GRADE);
        self.generation += 1;
        self.feedback_generation += 1;
        self.completion = None;
        self.run = Some(Run::windup(
            actor,
            blocked,
            opening_combo_target,
            self.feedback_generation,
        ));
        Ok(())
    }
}

impl Run {
    fn opener(&self, owner: ActorId, action: ActionId) -> bool {
        self.phase == Opening && self.initiator == owner && self.opener_action == Some(action)
    }

    fn executing(&self) -> bool {
        matches!(self.phase, Executing | Combined)
    }

    /// Hidden partners still own their actions. Only visible performers supply
    /// bodies and draw with the target during an attack.
    fn performer(&self, actor: ActorId) -> Option<bool> {
        match &self.combined {
            Some(pair) => pair
                .actors
                .iter()
                .position(|&id| id == actor)
                .map(|i| pair.visible[i]),
            None => self
                .selections
                .iter()
                .any(|entry| entry.actor == actor)
                .then_some(true),
        }
    }

    fn visible(&self, actor: ActorId) -> bool {
        // The two-person pose excludes the target until the attack starts.
        if self.phase == CombinationPose {
            self.performer(actor).is_some()
        } else {
            self.target == Some(actor) || self.performer(actor) == Some(true)
        }
    }

    fn stage(
        &mut self,
        battle: &mut Battle,
        definition: &UnisonDefinition,
        cues: &mut Vec<Cue>,
    ) -> Result<()> {
        self.placements = battle.formation(Some(definition.host.restore_height));
        if let Some(models) = &mut battle.models {
            models.clear_draw_movement();
            models.begin_unison_weapons();
        }
        battle.clear_unison_work(cues);
        for actor in battle.actor_ids() {
            battle.end_overlimit(actor)?;
            battle.actors[actor].reaction.protection = Default::default();
            if battle.actors[actor].available() {
                if Some(actor) == self.target {
                    battle.reset_idle_state(actor);
                } else {
                    battle.enter_idle(actor);
                }
            }
            battle.actors[actor].hit_stop = 0;
        }
        self.phase = Staging;
        self.elapsed = 0;
        Ok(())
    }

    fn launch(
        &mut self,
        battle: &mut Battle,
        definition: &UnisonDefinition,
        cues: &mut Vec<Cue>,
    ) -> Result<()> {
        let selection = self.selections.last_mut().unwrap();
        let slot = battle.actors[selection.actor].control_slot.index();
        let target = self.target.unwrap();
        battle.place_unison_actor(
            selection.actor,
            target,
            definition.host.placement[slot],
            selection.arte.distance,
            selection.arte.altitude,
        )?;
        selection.started_at = self.elapsed;
        let request = selection.actor.request(selection.arte.action, target);
        selection.tracked_action = battle.start_unison_arte(request, cues)?;
        // The spell's placement includes its release gesture and volley. Keep
        // the selected ingredient and allow a longer substitution to finish.
        if let Some(spell) = selection.track(battle)
            && spell.elemental_change
            && matches!(spell.definition.execution, ActionExecution::Casting(_))
            && let Some(&duration) = definition.variant_durations.get(&spell.action)
        {
            selection.arte.duration = selection.arte.duration.max(duration);
        }
        Ok(())
    }

    // Entry tracks can resolve in actor order. Apply recovery in selection order
    // so an arte ending inside the previous recovery adds no extra time.
    fn schedule_artes(&mut self, battle: &Battle, recovery: u16) {
        self.deadline = 0;
        for selection in &mut self.selections {
            // Entry rolls and steals resolve during attack playback. A landing
            // or open hit window can keep that attack active past its last event.
            let elapsed = self.elapsed - selection.started_at;
            if elapsed > 0
                && let Some(sequence) = selection.track(battle)
                && matches!(sequence.execution, crate::action::Execution::Attack(_))
                && let ActionExecution::Attack(attack) = &sequence.definition.execution
            {
                selection.arte.duration = selection
                    .arte
                    .duration
                    .max(attack.end_at)
                    .max(u16::try_from(elapsed).unwrap_or(u16::MAX));
            }
            let end = selection.started_at + u32::from(selection.arte.duration);
            if end > self.deadline {
                self.deadline = end + u32::from(recovery);
            }
        }
    }

    fn begin_combination(
        &mut self,
        battle: &mut Battle,
        definition: &UnisonDefinition,
        cues: &mut Vec<Cue>,
    ) -> bool {
        let selected = |ingredient| {
            self.selections
                .iter()
                .filter(move |selection| selection.arte.ingredient == ingredient)
                .map(|selection| selection.actor)
                .filter(|&actor| battle.actors[actor].can_perform_unison_arte())
        };
        let mut pending = None;
        for (recipe_index, recipe) in definition.recipes.iter().enumerate() {
            for &[left, right] in &recipe.ingredients {
                let pairs = selected(left).flat_map(|first| {
                    selected(right)
                        .filter_map(move |second| (first != second).then_some([first, second]))
                });
                for actors in pairs {
                    // Matching artes alone do not guarantee both performers have tracks.
                    let Some(roles) = recipe.roles_for(actors) else {
                        pending.get_or_insert(UnisonCompletion::CombinationPending {
                            id: recipe.id,
                            actors,
                        });
                        continue;
                    };
                    self.combined = Some(Pair {
                        recipe: recipe_index,
                        actors,
                        visible: roles.map(|role| role.visible),
                        draw_resolved_start: self.selections.iter().any(|entry| {
                            actors.contains(&entry.actor) && entry.arte.draw_resolved_start
                        }),
                        entry_bodies: [None; 2],
                    });
                    self.combination_pose(battle, definition, recipe.mirrored, cues);
                    return true;
                }
            }
        }
        self.completion = Some(pending.unwrap_or(UnisonCompletion::NoCombination));
        false
    }

    fn combination_pose(
        &mut self,
        battle: &mut Battle,
        definition: &UnisonDefinition,
        mirrored: bool,
        cues: &mut Vec<Cue>,
    ) {
        let prelude = &definition.host.prelude;
        let xs = [prelude.first_x, prelude.first_x + prelude.spacing];
        let combined = self.combined.as_mut().unwrap();
        battle.clear_unison_work(cues);
        battle.clear_unison_scene(cues);
        let target = &mut battle.actors[self.target.unwrap()];
        target.position = [0.; 3];
        target.movement.forward = 0.;
        target.movement.vertical = 0.;
        for (&actor, x) in combined.actors.iter().zip(xs) {
            let member = definition.member(actor).unwrap();
            let owner = &mut battle.actors[actor];
            owner.position = [if mirrored { -x } else { x }, 0., 0.];
            owner.heading = 0.;
            owner.facing_direction = [0., 0., 1.];
            owner.movement.forward = 0.;
            owner.movement.vertical = 0.;
            owner.hit_stop = 0;
            member.windup(battle, definition, None, cues);
        }
        let speaker = combined.actors[usize::from(battle.random.next_u16()) % 2];
        if let Some(voice) = definition.member(speaker).unwrap().prelude_voice {
            cues.push(battle.voice_cue(speaker, voice, VoicePriority::Action, None));
        }
        cues.push(Cue::sound(
            speaker,
            definition.windup_sound,
            battle.actors[speaker].position,
            2,
        ));
        self.phase = CombinationPose;
        self.deadline = u32::from(prelude.duration);
        self.elapsed = 1;
        self.orbit = None;
        self.camera = Some(CameraPose::looking_at(
            prelude.camera_eye,
            prelude.camera_target,
        ));
        self.color = Some(prelude.color);
    }

    fn launch_combination(
        &mut self,
        battle: &mut Battle,
        definition: &UnisonDefinition,
        cues: &mut Vec<Cue>,
    ) -> Result<()> {
        let combined = self.combined.as_mut().unwrap();
        let recipe = &definition.recipes[combined.recipe];
        let execution = recipe.execution.as_ref().unwrap();
        let target = self.target.unwrap();
        battle.clear_unison_work(cues);
        let roles = recipe
            .roles_for(combined.actors)
            .expect("matched Unison roles");
        for (index, role) in roles.into_iter().enumerate() {
            if let Some(placement) = role.placement {
                let previous_center = battle.actors[role.actor].effect_origin();
                let start = battle.place_unison_actor(
                    role.actor,
                    target,
                    placement.direction,
                    placement.distance,
                    0.,
                )?;
                combined.entry_bodies[index] = Some(EntryBody {
                    previous_center,
                    position: start,
                });
                if let Some(models) = &mut battle.models {
                    models.set_unison_start(role.actor, start, combined.draw_resolved_start);
                }
            }
            battle.start_unison_combination(role.actor.request(role.action, target), cues)?;
            if !role.temporary_weapons.is_empty() {
                battle
                    .models
                    .as_mut()
                    .context("Unison temporary weapons need prepared models")?
                    .override_weapons(role.actor, &role.temporary_weapons)?;
            }
        }
        self.phase = Combined;
        self.elapsed = 0;
        self.deadline =
            u32::from(recipe.duration) + u32::from(definition.host.combination_recovery);
        self.color = execution.color;
        if let Some((_, speaker, sound)) = execution
            .voices
            .iter()
            .find(|(actors, _, _)| *actors == combined.actors)
        {
            cues.push(battle.voice_cue(*speaker, *sound, VoicePriority::Action, None));
        }
        let mut orbit = Orbit::new(&mut battle.random, CAMERA_PITCH + recipe.camera_pitch);
        // Frame the strike at a three-quarter angle to its lane. Allow
        // for the first 45 updates of travel from the start of the orbit.
        if let Some(placement) = roles[0].placement {
            let [x, _, z] = placement.direction;
            let side = if orbit.yaw < 180. { 0. } else { 180. };
            orbit.yaw = z.atan2(x).to_degrees() + side + 45. + orbit.yaw % 25. - orbit.speed * 45.;
        }
        self.orbit = Some(orbit);
        Ok(())
    }

    // Both camera focus and kill credit follow the last selection or the first combined role.
    fn lead_actor(&self) -> ActorId {
        match &self.combined {
            Some(combined) => combined.actors[0],
            None => self.selections.last().unwrap().actor,
        }
    }

    fn finish(&mut self, battle: &mut Battle, cues: &mut Vec<Cue>) -> Result<()> {
        if let Some(finisher) = self.pending_defeat.take() {
            let target = self.target.unwrap();
            if battle.actors[target].hp != 0 {
                return Ok(());
            }
            let attacker = self.lead_actor();
            battle.record_technical_smash(target, true, finisher, cues);
            battle.enter_contact_death(target, cues);
            if finisher {
                battle.ledger.finisher();
            }
            battle.ledger.kill(attacker);
            if battle.actors[attacker].available() {
                battle.recover_after_kill(attacker, cues);
            }
            battle.retarget_after_defeat(target)?;
        }
        Ok(())
    }

    fn restore(&mut self, battle: &mut Battle, cues: &mut Vec<Cue>) {
        battle.clear_unison_work(cues);
        battle.clear_unison_scene(cues);
        if let Some(models) = &mut battle.models {
            models.end_unison_weapons();
        }
        for (index, saved) in self.placements.iter().enumerate() {
            let actor = battle.restore_placement(index, *saved);
            actor.hit_stop = 0;
            if actor.available() {
                let id = ActorId(index as u8);
                if Some(id) == self.target && actor.reaction.profile.can_knock_down {
                    // The surviving victim leaves the scene in its authored
                    // down recovery. Entering idle here would end the received
                    // combo before ordinary recovery or a follow-up contact.
                    battle.enter_knockdown(id, cues);
                    battle.initialize_knockdown_window(id, cues);
                } else {
                    battle.enter_idle(id);
                }
            }
        }
    }

    fn frame_camera(&mut self, battle: &Battle) {
        let actor = battle.actors[self.lead_actor()].position;
        let Some(orbit) = &mut self.orbit else {
            return;
        };
        let target = battle.actors[self.target.unwrap()].position;
        // Keep the ground in view through launches, including when a
        // second participant has already taken over the horizontal focus.
        let height = |actor: ActorId| battle.actors[actor].position[1];
        let lift = if let Some(combined) = &self.combined {
            combined.actors.map(height).into_iter().fold(0., f32::max)
        } else {
            self.selections
                .iter()
                .map(|s| height(s.actor))
                .fold(0., f32::max)
        }
        .min(300.);
        let radius = (CAMERA_DISTANCE_SCALE * (actor[0] - target[0]).hypot(actor[2] - target[2])
            + CAMERA_BASE_RADIUS)
            .max(CAMERA_MIN_RADIUS)
            + lift * 2.5;
        let focus = [
            (actor[0] + target[0]) * 0.5,
            CAMERA_FOCUS_HEIGHT + lift * 0.5,
            (actor[2] + target[2]) * 0.5,
        ];
        let (sin, cos) = orbit.yaw.to_radians().sin_cos();
        self.camera = Some(CameraPose {
            eye: [
                focus[0] + cos * radius,
                focus[1] + orbit.pitch.to_radians().sin() * radius,
                focus[2] + sin * radius,
            ],
            focus,
            pitch: orbit.pitch,
            yaw: orbit.yaw,
            radius,
        });
        orbit.yaw += orbit.speed;
    }
}
