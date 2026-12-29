//! Hidden martial commands reuse ordinary attack execution and TP payment.
use crate::{
    ActionKey, ActionRequest, ActorId, ActorSetup, Battle, Control, ControlInput, Cue, TechniqueId,
};
use anyhow::{Result, ensure};
use resonance_content::{battle_rules::FinisherCondition, items};

#[derive(Debug, Clone)]
pub struct MartialFinisher {
    pub trigger: MartialTrigger,
    pub output: ActionKey,
    pub learn_on_victory: Option<TechniqueId>,
}

#[derive(Debug, Clone)]
pub enum MartialTrigger {
    Replace(Vec<TechniqueId>),
    FollowUp {
        after: Vec<TechniqueId>,
        hold_attack: bool,
    },
    Overlimit {
        input: TechniqueId,
        uses: u16,
        condition: FinisherCondition,
    },
    Buttons {
        hp_below_percent: u8,
        weapon: Option<items::Key>,
        unless_equipped: Option<(ActorId, items::Key)>,
    },
}

impl MartialFinisher {
    pub(crate) fn validate(&self, setup: &ActorSetup, actors: usize) -> Result<()> {
        let has = |id| setup.techniques.iter().any(|row| row.catalogue == id);
        ensure!(
            setup
                .techniques
                .iter()
                .any(|row| row.action == self.output && row.is_martial_finisher())
                && self.learn_on_victory.is_none_or(has)
                && match &self.trigger {
                    MartialTrigger::Replace(inputs)
                    | MartialTrigger::FollowUp { after: inputs, .. } =>
                        !inputs.is_empty() && inputs.iter().copied().all(has),
                    MartialTrigger::Overlimit { input, uses, .. } => has(*input) && *uses > 0,
                    MartialTrigger::Buttons {
                        unless_equipped, ..
                    } => unless_equipped
                        .as_ref()
                        .is_none_or(|(actor, _)| actor.index() < actors),
                },
            "invalid prepared martial finisher"
        );
        Ok(())
    }
}

impl Battle {
    // Hidden outputs need not be learned. Check their requirements when selected,
    // before an approach can latch the selection or a chance rule can roll.
    pub(crate) fn finisher_output_allowed(&self, actor: ActorId, output: ActionKey) -> bool {
        self.prepared.technique(actor, output).is_none_or(|row| {
            self.prepared
                .meets_activation_requirements(&self.actors[actor.index()], *row)
        })
    }

    // An opposing stored scene locks party techniques. The button command
    // additionally checks for the party's own stored spell scene below.
    pub(crate) fn martial_finisher_blocked(&self) -> bool {
        self.unison.active()
            || self.stored_cast_blocked()
            || self.spell_scene_active(crate::Side::Enemy)
    }

    /// The output has no learned command or separate Auto toggle.
    pub(crate) fn linked_finisher_ready(
        &self,
        actor: ActorId,
        output: ActionKey,
        airborne: bool,
    ) -> bool {
        let owner = &self.actors[actor.index()];
        owner.conditions.arte_queue_allowed()
            && u32::from(owner.tp) >= self.action_quote(actor, output)
            && self.prepared.technique(actor, output).is_some_and(|row| {
                self.prepared.meets_activation_requirements(owner, *row)
                    && (row.capabilities.regal_family.is_none()
                        || self.chain_family_available(actor, *row))
                    && self.arte_posture_allows(actor, row.capabilities, !airborne, airborne)
            })
    }

    pub(crate) fn attack_finisher(&self, actor: ActorId, command: ActionKey) -> Option<ActionKey> {
        self.attack_finisher_at(actor, command, self.actors[actor.index()].position[1])
    }

    /// Check the same triggers on selection and on a buffered link. The latter
    /// uses the player's height when the command was sampled, before movement.
    pub(crate) fn attack_finisher_at(
        &self,
        actor: ActorId,
        command: ActionKey,
        height: f32,
    ) -> Option<ActionKey> {
        let index = actor.index();
        let owner = &self.actors[index];
        let rules = &self.prepared.actor_setup[index].martial_finishers;
        if rules.is_empty() || !owner.overlimit.is_active() || self.martial_finisher_blocked() {
            return None;
        }
        let catalogue = self.technique_catalogue_for_action(actor, command)?;
        let combo = self.runtime[index].combo;
        let airborne = height > crate::movement::GROUND_TOLERANCE;
        let dive = !airborne && self.pending_aerial_jump(actor, Some(command));
        for rule in rules {
            if let MartialTrigger::Replace(inputs) = &rule.trigger
                && inputs.contains(&catalogue)
                && self.linked_finisher_ready(actor, rule.output, dive || airborne)
                // A queued dive checks its exact height on descent.
                && (dive || owner.control == Control::Auto
                    || self.player_arte_height_allows(actor, rule.output, height))
            {
                return Some(rule.output);
            }
            let MartialTrigger::Overlimit {
                input,
                uses,
                condition,
            } = rule.trigger
            else {
                continue;
            };
            if !matches!(owner.control, Control::Manual | Control::SemiAuto)
                || input != catalogue
                || self.technique_uses(actor, input).unwrap_or(0) < uses
            {
                continue;
            }
            let charged = owner.control_ex_state.charge;
            let eligible = match condition {
                FinisherCondition::GroundAntiAirAerialCombo => {
                    combo.history.ground && combo.history.anti_air && combo.history.aerial
                }
                _ if combo.last.is_some() => false,
                FinisherCondition::Charged => charged.charged(),
                FinisherCondition::LastSurvivorStrongCharge { maximum_hp_percent } => {
                    charged == crate::ChargeLevel::Strong
                        && owner.hp_percent() <= i16::from(maximum_hp_percent)
                        && self.actors.iter().filter(|a| a.side == owner.side).count() >= 2
                        && self
                            .actors
                            .iter()
                            .filter(|a| a.side == owner.side && a.available())
                            .count()
                            == 1
                }
                FinisherCondition::LowHp { maximum_hp_percent } => {
                    owner.hp_percent() <= i16::from(maximum_hp_percent)
                        && owner.tp >= self.prepared.actions[rule.output].tp_cost
                }
            };
            if eligible && self.finisher_output_allowed(actor, rule.output) {
                return (!self.used_finishers.contains(&(actor, rule.output)))
                    .then_some(rule.output);
            }
        }
        None
    }

    pub(crate) fn try_button_finisher(
        &mut self,
        input: ControlInput,
        cues: &mut Vec<Cue>,
    ) -> Result<bool> {
        let actor = input.actor;
        let index = actor.index();
        let owner = &self.actors[index];
        if !(input.attack.held && input.technique.held && input.guard.held)
            || input.delay_spell.held
            || self.phase() != crate::BattlePhase::Combat
            || self.martial_finisher_blocked()
            || self.spell_scene_active(crate::Side::Party)
            || !matches!(
                self.activity(actor),
                crate::Activity::Idle | crate::Activity::Guarding
            )
            || owner.hit_stop != 0
            || owner.time_stop != 0
            || owner.airborne()
            || !owner.available()
            || !owner.conditions.arte_queue_allowed()
        {
            return Ok(false);
        }
        for rule in &self.prepared.actor_setup[index].martial_finishers {
            let MartialTrigger::Buttons {
                hp_below_percent,
                weapon,
                unless_equipped,
            } = &rule.trigger
            else {
                continue;
            };
            if owner.hp_percent() >= i16::from(*hp_below_percent)
                || weapon
                    .as_ref()
                    .is_some_and(|key| owner.equipment.weapon.as_ref() != Some(key))
                || unless_equipped.as_ref().is_some_and(|(other, key)| {
                    self.actors[other.index()].equipment.weapon.as_ref() == Some(key)
                })
                || self.used_finishers.contains(&(actor, rule.output))
                || !self.finisher_output_allowed(actor, rule.output)
            {
                continue;
            }
            let action = rule.output;
            if u32::from(owner.tp) < self.action_quote(actor, action) {
                cues.push(Cue::Rejected {
                    actor,
                    reason: crate::Rejection::InsufficientTp,
                });
                return Ok(true);
            }
            let request = ActionRequest {
                actor,
                action,
                target: self.runtime[index].target,
            };
            if self.activity(actor) == crate::Activity::Guarding {
                self.reset_idle_state(actor);
            } else {
                self.actors[index].input = Default::default();
                self.actors[index].movement.forward = 0.;
            }
            self.start_selected_action(request, Some(action), cues)?;
            return Ok(true);
        }
        Ok(false)
    }

    pub(crate) fn grant_finisher_techniques(&mut self, cues: &mut Vec<Cue>) -> Result<()> {
        for (actor, action) in std::mem::take(&mut self.used_finishers) {
            if let Some(id) = self.prepared.actor_setup[actor.index()]
                .martial_finishers
                .iter()
                .find(|rule| rule.output == action)
                .and_then(|rule| rule.learn_on_victory)
            {
                self.with_command_cues(cues, |battle| {
                    battle.record_technique_acquisition(actor, id)
                })?;
            }
        }
        Ok(())
    }
}
