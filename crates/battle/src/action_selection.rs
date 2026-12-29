//! Read-only action admission and the history of the active combo.
use crate::conditions::Condition;
use crate::technique_command::{ArteFamily, RegalArteFamily, TechniqueCapabilities};
use crate::{ActorId, Battle, PreparedTechnique, Rejection};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ComboTraits {
    pub sky_combo: bool,
    /// Allows compatible techniques while airborne.
    pub aerial_arte: bool,
    pub ability_plus: bool,
    pub super_chain: bool,
    pub flash: bool,
    pub counter_combo: bool,
    pub jump_combo: bool,
    pub landing: bool,
    pub super_blast: bool,
    pub combo_force: bool,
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
    fn record(&mut self, capabilities: TechniqueCapabilities) {
        match capabilities.family {
            Some(ArteFamily::Basic) => self.basic = true,
            Some(ArteFamily::Advanced) => self.advanced = true,
            Some(ArteFamily::Arcane) => self.arcane = true,
            Some(ArteFamily::Finisher) => {
                self.basic = true;
                self.advanced = true;
                self.arcane = true;
                self.finisher = true;
            }
            None => {}
        }
        match capabilities.regal_family {
            Some(RegalArteFamily::Ground) => self.ground = true,
            Some(RegalArteFamily::AntiAir) => self.anti_air = true,
            Some(RegalArteFamily::Aerial) => self.aerial = true,
            None => {}
        }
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
    pub action: crate::ActionKey,
    pub range: [f32; 2],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BufferedAction {
    Normal(crate::NormalAttack),
    Technique(crate::ActionKey),
}

/// History and pending successor of one active combo. Idle and interruption reset it together.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Combo {
    pub history: ComboHistory,
    pub ability_plus_used: bool,
    pub last: Option<crate::ActionKey>,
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

    pub fn record(&mut self, action: crate::ActionKey, technique: Option<TechniqueCapabilities>) {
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

    fn basic_family_available(self, action: crate::ActionKey, traits: ComboTraits) -> bool {
        if self.history.basic && !self.history.advanced && !self.history.arcane {
            traits.ability_plus && !self.ability_plus_used && self.last != Some(action)
        } else {
            !self.history.basic
                && (traits.super_chain || !self.history.advanced && !self.history.arcane)
        }
    }
}

impl crate::Actor {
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
    pub(crate) fn adjusted_range(&self, owner: &crate::Actor, range: [f32; 2]) -> [f32; 2] {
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
        let chained = self.runtime[actor.index()].combo.normal_links != 0;
        let actor = &mut self.actors[actor.index()];
        if actor.side == crate::Side::Party && !chained && actor.equipment.normal_guard {
            actor.reaction.protection.armor(u32::from(duration));
        }
    }

    pub(crate) fn selection_range(&self, actor: ActorId, action: crate::ActionKey) -> [f32; 2] {
        if let Some(row) = self.prepared.technique(actor, action) {
            return self.selection_technique(actor, *row).player_range;
        }
        self.prepared.actor_setup[actor.index()]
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
            .technique(actor, self.runtime[actor.index()].combo.last?)
    }

    pub(crate) fn action_family_available(&self, actor: ActorId, action: crate::ActionKey) -> bool {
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
        let owner = &self.actors[actor.index()];
        let selection = self.runtime[actor.index()].combo;
        let history = selection.history;
        if let Some(family) = row.capabilities.regal_family {
            match family {
                RegalArteFamily::Ground => !history.ground,
                RegalArteFamily::AntiAir => !history.anti_air,
                RegalArteFamily::Aerial => !history.aerial,
            }
        } else {
            match row.capabilities.family {
                Some(ArteFamily::Basic) => {
                    selection.basic_family_available(row.action, owner.equipment.combo_traits)
                }
                Some(ArteFamily::Advanced) => {
                    !history.advanced
                        && (owner.equipment.combo_traits.super_chain || !history.arcane)
                }
                Some(ArteFamily::Arcane) => !history.arcane,
                _ => true,
            }
        }
    }

    pub(crate) fn player_arte_height_allows(
        &self,
        actor: ActorId,
        action: crate::ActionKey,
        height: f32,
    ) -> bool {
        let Some(row) = self.prepared.technique(actor, action) else {
            return false;
        };
        let grounded = height <= crate::movement::GROUND_TOLERANCE;
        let minimum = if row.capabilities.regal_family == Some(RegalArteFamily::Aerial) {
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
        let traits = self.actors[actor.index()].equipment.combo_traits;
        match capabilities.regal_family {
            Some(RegalArteFamily::Ground | RegalArteFamily::AntiAir) => grounded,
            Some(RegalArteFamily::Aerial) => aerial,
            None => grounded || aerial && capabilities.aerial && traits.aerial_arte,
        }
    }

    pub(crate) fn aerial_arte_available(
        &self,
        actor: ActorId,
        capabilities: TechniqueCapabilities,
    ) -> bool {
        let airborne = self.actors[actor.index()].airborne();
        self.arte_posture_allows(actor, capabilities, !airborne, airborne)
    }

    pub(crate) fn chain_descriptor_available(
        &self,
        actor: ActorId,
        action: crate::ActionKey,
        selection: Option<crate::ActionKey>,
    ) -> bool {
        self.chain_descriptor_available_at(actor, action, self.random, selection)
    }

    pub(crate) fn chain_descriptor_available_at(
        &self,
        actor: ActorId,
        action: crate::ActionKey,
        random: crate::Random,
        selection: Option<crate::ActionKey>,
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
        if next.capabilities.regal_family.is_some() {
            !matches!(
                (
                    current.capabilities.regal_family,
                    next.capabilities.regal_family
                ),
                (
                    Some(RegalArteFamily::Ground),
                    Some(RegalArteFamily::Ground | RegalArteFamily::Aerial)
                ) | (
                    Some(RegalArteFamily::AntiAir),
                    Some(RegalArteFamily::AntiAir)
                ) | (Some(RegalArteFamily::Aerial), Some(RegalArteFamily::Aerial))
            )
        } else if matches!(
            (current.capabilities.family, next.capabilities.family),
            (Some(ArteFamily::Basic), Some(ArteFamily::Advanced))
                | (Some(ArteFamily::Advanced), Some(ArteFamily::Arcane))
        ) {
            !self.is_direct_arte_upgrade(actor, current.catalogue, next.catalogue)
        } else {
            current.capabilities.family != next.capabilities.family
                || matches!(next.capabilities.family, Some(ArteFamily::Basic) | None)
        }
    }

    pub(crate) fn chain_count_available(&self, actor: ActorId, count: u8) -> bool {
        self.prepared.actor_setup[actor.index()]
            .arte_chain_limit
            .is_none_or(|limit| count < limit)
            || self.actors[actor.index()]
                .equipment
                .combo_traits
                .super_blast
    }

    pub(crate) fn action_candidate(
        &self,
        actor: ActorId,
        action: crate::ActionKey,
        range: [f32; 2],
    ) -> Result<ActionCandidate, Rejection> {
        self.approach_candidate(actor, action, range, false, None)
    }

    pub(crate) fn approach_candidate(
        &self,
        actor: ActorId,
        action: crate::ActionKey,
        mut range: [f32; 2],
        jump_before_attack: bool,
        approach: Option<crate::ActionKey>,
    ) -> Result<ActionCandidate, Rejection> {
        let owner = &self.actors[actor.index()];
        let definition = self
            .prepared
            .actions
            .get(action)
            .ok_or(Rejection::Unavailable)?;
        let normal = definition.normal;
        // Over Limit can expire while the enemy approaches its target.
        if !self.enemy_action_available(actor, action) {
            return Err(Rejection::Unavailable);
        }
        if let Some(command) = self.prepared.technique(actor, action) {
            let effective = self.selection_technique(actor, *command);
            if (!jump_before_attack && !self.aerial_arte_available(actor, command.capabilities))
                || !self.technique_family_available(
                    actor,
                    self.combo_descriptor(actor, *command, self.random, approach),
                )
                || self.prepared.special_guard(actor).is_some_and(|row| {
                    row == action && !self.special_guard_admission_allowed(actor, action)
                })
            {
                return Err(Rejection::Unavailable);
            }
            // Keep the confirmed follow-up sampled before movement. Auto picks the first.
            let selected = if command.is_martial_finisher()
                && self.follow_up_if(actor, |next| {
                    owner.control == crate::Control::Auto || approach == Some(next)
                }) == Some(action)
            {
                action
            } else {
                self.check_technique_selection(actor, action, approach)?
            };
            range = if selected == action {
                effective.adjusted_range(owner, range)
            } else {
                // Keep the learned command for combo and queue checks. Approach
                // using the same finisher that supplied the TP quote.
                let finisher = self
                    .prepared
                    .technique(actor, selected)
                    .ok_or(Rejection::Unavailable)?;
                let reach = if owner.control == crate::Control::Auto
                    && self.pending_technique(actor) != Some(action)
                {
                    finisher.ai_range
                } else {
                    finisher.player_range
                };
                finisher.adjusted_range(owner, reach)
            };
        } else {
            if (normal == Some(crate::NormalAttack::Rising)
                && owner.conditions.effective().contains(Condition::Heavy))
                || (!owner.overlimit.is_active() && self.prepared.is_spirit_summon(action))
            {
                return Err(Rejection::Unavailable);
            }
            if u32::from(owner.tp) < self.action_quote(actor, action) {
                return Err(Rejection::InsufficientTp);
            }
            if normal.is_some() {
                range = owner.weapon_range(range);
            }
        }
        Ok(ActionCandidate { action, range })
    }
}

#[cfg(test)]
mod tests;
