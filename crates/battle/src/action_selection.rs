//! Read-only action admission and the history of the active combo.
use crate::technique_command::{
    ArteFamily::{self, Advanced, Arcane, Basic, Finisher},
    RegalArteFamily::{Aerial, AntiAir, Ground},
    TechniqueCapabilities,
};
use crate::{ActionKey, ActionRequest, Actor, Cue};
use crate::{ActorId, Battle, PreparedTechnique, Rejection};

ex_traits! {
    pub struct ComboTraits {
        pub sky_combo: bool = SKY_COMBO,
        /// Allows compatible techniques while airborne.
        pub aerial_arte: bool = AERIAL_ARTE | AERIAL_ARTE_COMPOUND,
        pub ability_plus: bool = ABILITY_PLUS,
        pub super_chain: bool = SUPER_CHAIN,
        pub flash: bool = FLASH,
        pub counter_combo: bool = COUNTER_COMBO,
        pub jump_combo: bool = JUMP_COMBO,
        pub landing: bool = LANDING,
        pub super_blast: bool = SUPER_BLAST,
        pub combo_force: bool = COMBO_FORCE,
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct ComboHistory {
    pub basic: bool,
    pub advanced: bool,
    pub arcane: bool,
    pub finisher: bool,
    pub ground: bool,
    pub anti_air: bool,
    pub aerial: bool,
}

impl ComboHistory {
    pub fn is_empty(self) -> bool {
        self == Self::default()
    }

    fn record(&mut self, caps: TechniqueCapabilities) {
        let finisher = caps.family == Some(Finisher);
        self.finisher |= finisher;
        self.basic |= finisher || caps.family == Some(Basic);
        self.advanced |= finisher || caps.family == Some(Advanced);
        self.arcane |= finisher || caps.family == Some(Arcane);
        self.ground |= caps.regal_family == Some(Ground);
        self.anti_air |= caps.regal_family == Some(AntiAir);
        self.aerial |= caps.regal_family == Some(Aerial);
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum GroundMotion {
    #[default]
    Idle,
    Walk,
    Run,
    Stop,
    Guard,
    Taunt,
}

impl GroundMotion {
    pub(crate) fn locomotion(self) -> Option<crate::Locomotion> {
        Some(match self {
            Self::Idle => crate::Locomotion::Idle,
            Self::Walk => crate::Locomotion::Walk,
            Self::Run => crate::Locomotion::Run,
            Self::Stop => crate::Locomotion::Stop,
            Self::Guard | Self::Taunt => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct InputIntent {
    pub(crate) motion: GroundMotion,
    pub(crate) action: Option<ActionCandidate>,
    pub(crate) jump: bool,
    pub(crate) face_target: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ActionCandidate {
    pub action: ActionKey,
    pub range: [f32; 2],
}

impl ActorId {
    pub(crate) fn request(self, action: ActionKey, target: Self) -> crate::ActionRequest {
        crate::ActionRequest {
            actor: self,
            action,
            target,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BufferedAction {
    Normal(crate::NormalAttack),
    Technique(ActionKey),
}

/// History and pending successor of one active combo. Idle and interruption reset it together.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Combo {
    pub history: ComboHistory,
    pub ability_plus_used: bool,
    pub last: Option<ActionKey>,
    pub normal_links: u8,
    /// Bitset of NormalAttack variants admitted during this combo.
    pub normal_kinds: u8,
    pub confirmed_contact: bool,
    pub buffered: Option<BufferedAction>,
}

impl Combo {
    pub fn normal_recovery_ticks(&self) -> u32 {
        const RECOVERY_PER_LINK: u32 = 4;
        u32::from(self.normal_links) * RECOVERY_PER_LINK
    }

    pub fn record(&mut self, action: ActionKey, technique: Option<TechniqueCapabilities>) {
        if let Some(capabilities) = technique {
            if capabilities.family == Some(ArteFamily::Basic) && self.history.basic {
                self.ability_plus_used = true;
            }
            self.history.record(capabilities);
        } else {
            self.history = ComboHistory::default();
            self.ability_plus_used = false;
        }
        self.last = Some(action);
        self.confirmed_contact = false;
        self.buffered = None;
    }

    fn admits(self, row: PreparedTechnique, traits: ComboTraits) -> bool {
        let h = self.history;
        match (row.capabilities.regal_family, row.capabilities.family) {
            (Some(Ground), _) => !h.ground,
            (Some(AntiAir), _) => !h.anti_air,
            (Some(Aerial), _) => !h.aerial,
            (_, Some(Basic)) if h.basic => {
                !h.advanced
                    && !h.arcane
                    && traits.ability_plus
                    && !self.ability_plus_used
                    && self.last != Some(row.action)
            }
            (_, Some(Basic)) => traits.super_chain || !h.advanced && !h.arcane,
            (_, Some(Advanced)) => !h.advanced && (traits.super_chain || !h.arcane),
            (_, Some(Arcane)) => !h.arcane,
            _ => true,
        }
    }
}

impl Actor {
    pub(crate) fn weapon_range(&self, [minimum, maximum]: [f32; 2]) -> [f32; 2] {
        if !self.equipment.dagger_reach {
            return [minimum, maximum];
        }
        let reach = (maximum - 40.).max(25.);
        // Keep the preferred minimum unless it would leave no room to attack.
        // In that case shift the original interval inward, stopping at zero.
        let minimum = if minimum >= reach {
            (reach - (maximum - minimum)).max(0.)
        } else {
            minimum
        };
        [minimum, reach]
    }
}

impl PreparedTechnique {
    pub(crate) fn approach_reach(&self, owner: &Actor, autonomous: bool) -> [f32; 2] {
        let reach = if autonomous {
            self.ai_range
        } else {
            self.player_range
        };
        self.adjusted_range(owner, reach)
    }

    fn adjusted_range(&self, owner: &Actor, range: [f32; 2]) -> [f32; 2] {
        if self.capabilities.uses_weapon_reach {
            owner.weapon_range(range)
        } else {
            range
        }
    }
}

impl Battle {
    /// Normal Guard protects the newly admitted normal attack.
    pub(crate) fn apply_normal_guard(&mut self, actor: ActorId, duration: u16) {
        let chained = self.runtime[actor].combo.normal_links != 0;
        let actor = &mut self.actors[actor];
        if actor.side == crate::Side::Party && !chained && actor.equipment.normal_guard {
            actor.reaction.protection.armor(u32::from(duration));
        }
    }

    pub(crate) fn selection_range(&self, actor: ActorId, action: ActionKey) -> [f32; 2] {
        if let Some(row) = self.prepared.technique(actor, action) {
            return self.selection_technique(actor, *row).player_range;
        }
        self.prepared.actor_setup[actor]
            .control
            .as_ref()
            .zip(self.prepared.actions.get(action).and_then(|row| row.normal))
            .map_or([0., 0.], |(control, kind)| {
                let normal = &control.normals[kind as usize];
                [normal.minimum_reach, normal.reach]
            })
    }

    pub(crate) fn combo_technique(&self, actor: ActorId) -> Option<&PreparedTechnique> {
        self.prepared
            .technique(actor, self.runtime[actor].combo.last?)
    }

    pub(crate) fn action_family_available(&self, actor: ActorId, action: ActionKey) -> bool {
        let Some(row) = self.prepared.technique(actor, action) else {
            return true;
        };
        self.technique_family_available(
            actor,
            self.combo_descriptor(actor, *row, self.random, None),
        )
    }

    pub(crate) fn technique_family_available(
        &self,
        actor: ActorId,
        row: PreparedTechnique,
    ) -> bool {
        self.runtime[actor]
            .combo
            .admits(row, self.actors[actor].equipment.combo_traits)
    }

    pub(crate) fn player_arte_height_allows(
        &self,
        actor: ActorId,
        action: ActionKey,
        height: f32,
    ) -> bool {
        let Some(row) = self.prepared.technique(actor, action) else {
            return false;
        };
        let grounded = height <= crate::movement::GROUND_TOLERANCE;
        let minimum = if row.capabilities.regal_family == Some(Aerial) {
            175.
        } else {
            150.
        };
        self.arte_posture_allows(actor, row.capabilities, grounded, height > minimum)
    }

    pub(crate) fn arte_posture_allows(
        &self,
        actor: ActorId,
        capabilities: TechniqueCapabilities,
        grounded: bool,
        aerial: bool,
    ) -> bool {
        let traits = self.actors[actor].equipment.combo_traits;
        match capabilities.regal_family {
            Some(Ground | AntiAir) => grounded,
            Some(Aerial) => aerial,
            None => grounded || aerial && capabilities.aerial && traits.aerial_arte,
        }
    }

    pub(crate) fn aerial_arte_available(
        &self,
        actor: ActorId,
        capabilities: TechniqueCapabilities,
    ) -> bool {
        let airborne = self.actors[actor].airborne();
        self.arte_posture_allows(actor, capabilities, !airborne, airborne)
    }

    pub(crate) fn chain_descriptor_available(
        &self,
        actor: ActorId,
        action: ActionKey,
        random: crate::Random,
        selection: Option<ActionKey>,
    ) -> bool {
        let Some(command) = self.prepared.technique(actor, action) else {
            return true;
        };
        if !self.aerial_arte_available(actor, command.capabilities) {
            return false;
        }
        let next = self.combo_descriptor(actor, *command, random, selection);
        self.chain_family_available(actor, next)
    }

    pub(crate) fn chain_family_available(&self, actor: ActorId, next: PreparedTechnique) -> bool {
        if !self.technique_family_available(actor, next) {
            return false;
        }
        let Some(current) = self.combo_technique(actor) else {
            return true;
        };
        let from = current.capabilities;
        let to = next.capabilities;
        if let Some(family) = to.regal_family {
            return from.regal_family != Some(family)
                && !(from.regal_family == Some(Ground) && family == Aerial);
        }
        match (from.family, to.family) {
            (Some(Basic), Some(Advanced)) | (Some(Advanced), Some(Arcane)) => {
                !self.is_direct_arte_upgrade(actor, current.catalogue, next.catalogue)
            }
            (_, Some(Basic) | None) => true,
            (prev, next) => prev != next,
        }
    }

    pub(crate) fn chain_count_available(&self, actor: ActorId, count: u8) -> bool {
        self.prepared.actor_setup[actor]
            .arte_chain_limit
            .is_none_or(|limit| count < limit)
            || self.actors[actor].equipment.combo_traits.super_blast
    }

    /// Shared by direct admission and policy queries that already paid the
    /// learning and readiness checks while enumerating prepared commands.
    pub(crate) fn technique_posture_allows(
        &self,
        actor: ActorId,
        command: PreparedTechnique,
        dive: bool,
        approach: Option<ActionKey>,
    ) -> bool {
        (dive || self.aerial_arte_available(actor, command.capabilities))
            && self.technique_family_available(
                actor,
                self.combo_descriptor(actor, command, self.random, approach),
            )
    }

    /// Only callers starting movement need to resolve the selected action's reach.
    pub(crate) fn action_candidate(
        &self,
        actor: ActorId,
        action: ActionKey,
        range: [f32; 2],
    ) -> Result<ActionCandidate, Rejection> {
        self.approach_candidate(actor, action, range, false, None)
    }

    pub(crate) fn approach_candidate(
        &self,
        actor: ActorId,
        action: ActionKey,
        range: [f32; 2],
        dive: bool,
        approach: Option<ActionKey>,
    ) -> Result<ActionCandidate, Rejection> {
        let owner = &self.actors[actor];
        let range = match self.action_admission(actor, action, dive, approach)? {
            Some(row) if row.action != action => {
                // Keep the command for combo and queue checks, but use the finisher's reach and price.
                let auto = owner.control == crate::Control::Auto
                    && self.pending_technique(actor) != Some(action);
                row.approach_reach(owner, auto)
            }
            Some(row) => self
                .selection_technique(actor, row)
                .adjusted_range(owner, range),
            None if self.prepared.actions[action].normal.is_some() => owner.weapon_range(range),
            None => range,
        };
        Ok(ActionCandidate { action, range })
    }

    /// Check the live posture, combo, learning and TP rules without committing
    /// the action or consuming the lucky-attack roll. Return the effective
    /// technique, or None for a normal attack or other unbound action.
    pub(crate) fn action_admission(
        &self,
        actor: ActorId,
        action: ActionKey,
        dive: bool,
        approach: Option<ActionKey>,
    ) -> Result<Option<PreparedTechnique>, Rejection> {
        use Rejection::{InsufficientTp, Unavailable};
        let owner = &self.actors[actor];
        let definition = self.prepared.actions.get(action).ok_or(Unavailable)?;
        // Over Limit can expire while the enemy approaches its target.
        if !self.enemy_action_available(actor, action) {
            return Err(Unavailable);
        }
        let Some(&command) = self.prepared.technique(actor, action) else {
            if definition.normal == Some(crate::NormalAttack::Rising) && owner.heavy()
                || !owner.overlimit.is_active() && self.prepared.is_spirit_summon(action)
            {
                return Err(Unavailable);
            }
            return (u32::from(owner.tp) >= self.action_quote(actor, action))
                .then_some(None)
                .ok_or(InsufficientTp);
        };
        if !self.technique_posture_allows(actor, command, dive, approach) {
            return Err(Unavailable);
        }
        if self.prepared.special_guard(actor) == Some(action)
            && (!self.special_guard_learned(actor, action)
                || approach.is_some() && !self.action_family_available(actor, action)
                || !owner.conditions.arte_queue_allowed()
                || owner.airborne())
        {
            return Err(Unavailable);
        }
        // Keep the confirmed follow-up sampled before movement. Auto picks the first.
        if command.is_martial_finisher()
            && self.follow_up_if(actor, |next| {
                owner.control == crate::Control::Auto || approach == Some(next)
            }) == Some(action)
        {
            return Ok(Some(command));
        }
        if !self.learned(actor, &command) {
            return Err(Unavailable);
        }
        let selected = self.technique_readiness_for(actor, command, approach)?;
        let effective = if selected == action {
            command
        } else {
            *self
                .prepared
                .technique(actor, selected)
                .ok_or(Unavailable)?
        };
        Ok(Some(effective))
    }

    pub(crate) fn technique_readiness(
        &self,
        actor: ActorId,
        action: ActionKey,
    ) -> Result<ActionKey, Rejection> {
        let row = self
            .learned_technique(actor, action)
            .ok_or(Rejection::Unavailable)?;
        self.technique_readiness_for(actor, row, None)
    }

    pub(crate) fn technique_readiness_for(
        &self,
        actor: ActorId,
        technique: PreparedTechnique,
        approach: Option<ActionKey>,
    ) -> Result<ActionKey, Rejection> {
        let owner = &self.actors[actor];
        let action = technique.action;
        if !owner.conditions.arte_queue_allowed()
            || !self
                .prepared
                .meets_activation_requirements(owner, technique)
        {
            return Err(Rejection::Unavailable);
        }
        // Include elemental substitutions and replacements chosen on approach
        // when checking whether a finisher must wait for the camera.
        if self.martial_finisher_blocked()
            && (self
                .combo_descriptor(actor, technique, self.random, approach)
                .is_martial_finisher()
                || approach.is_some_and(|chosen| chosen != action))
        {
            return Err(Rejection::Busy);
        }
        let selected = if let Some(selected) = approach {
            if selected != action && self.used_finishers.contains(&(actor, selected)) {
                return Err(Rejection::Unavailable);
            }
            selected
        } else {
            self.attack_finisher(actor, action).unwrap_or(action)
        };
        if u32::from(owner.tp) < self.action_quote(actor, selected) {
            return Err(Rejection::InsufficientTp);
        }
        Ok(selected)
    }

    /// A guard needs an explicit learning record even for automatic control.
    pub(crate) fn learned_guard(&self, actor: ActorId) -> Option<PreparedTechnique> {
        let row = *self.prepared.special_guard_technique(actor)?;
        (self.technique_is_current(actor, row.catalogue) == Some(true)).then_some(row)
    }

    pub(crate) fn special_guard_learned(&self, actor: ActorId, action: ActionKey) -> bool {
        self.learned_guard(actor)
            .is_some_and(|row| row.action == action)
    }

    pub(crate) fn is_form_finisher(&self, actor: ActorId, key: ActionKey) -> bool {
        let setup = &self.prepared.actor_setup[actor];
        setup.battle_form
            && setup.martial_finishers.iter().any(|rule| {
                rule.output == key
                    && matches!(
                        rule.trigger,
                        crate::MartialTrigger::Replace(_) | crate::MartialTrigger::FollowUp { .. }
                    )
            })
    }

    pub(crate) fn action_rejection(
        &self,
        request: ActionRequest,
    ) -> anyhow::Result<Option<Rejection>> {
        self.action_rejection_inner(request, None, false)
    }

    /// Approaches and buffered links can retain a selection made before movement.
    pub(crate) fn action_rejection_inner(
        &self,
        request: ActionRequest,
        approach: Option<ActionKey>,
        escape_jump: bool,
    ) -> anyhow::Result<Option<Rejection>> {
        use crate::state::ActorTask::*;
        let ActionRequest { actor, action, .. } = request;
        let owner = self.actor(actor)?;
        let task = self.runtime[actor].task();
        let busy = match task {
            None | EnteringGuard => {
                task.activity(owner) == crate::Activity::Guarding
                    && self.prepared.special_guard(actor) != Some(action)
            }
            Approach(_) | Returning(_) | Escaping | Mobility(_) | Taunt { .. } => false,
            _ => true,
        };
        Ok(if self.terminal.result.is_some() && !escape_jump {
            Some(Rejection::BattleEnding)
        } else if owner.availability == crate::ActorAvailability::Petrified {
            Some(Rejection::Petrified)
        } else if !owner.available() {
            Some(Rejection::Defeated)
        } else if self.phase() == crate::BattlePhase::Entry
            || busy
            || self.unison.owns_commands(actor)
            || self.action_scene_blocks(actor)
            || owner.time_stop != 0
            || self.clock.paused()
        {
            Some(Rejection::Busy)
        } else {
            self.action_admission(actor, action, false, approach).err()
        })
    }

    pub(crate) fn start_actor_command(
        &mut self,
        request: ActionRequest,
        cues: &mut Vec<Cue>,
    ) -> anyhow::Result<bool> {
        self.start_actor_command_with_selection(request, None, cues)
    }

    pub(crate) fn start_actor_command_with_selection(
        &mut self,
        request: ActionRequest,
        selection: Option<ActionKey>,
        cues: &mut Vec<Cue>,
    ) -> anyhow::Result<bool> {
        if let Some(reason) = self.action_rejection_inner(request, selection, false)? {
            cues.push(Cue::Rejected {
                actor: request.actor,
                reason,
            });
            return Ok(false);
        }
        let finisher = match selection {
            Some(selected) => (selected != request.action).then_some(selected),
            None => self.attack_finisher(request.actor, request.action),
        };
        self.start_selected_action(request, finisher, cues)?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests;
