#[cfg(test)]
use crate::TechniqueId;
use crate::{Actor, ActorId};
use anyhow::{Context, Result, ensure};
use std::{collections::BTreeSet, sync::Arc};

pub use resonance_content::battle_voice::Sound;

pub(crate) const ENTRY_PAN_UPDATES: u8 = 59;
pub(crate) const ENTRY_RESUME_UPDATE: u8 = ENTRY_PAN_UPDATES + 1;

#[derive(Debug, Clone)]
pub enum ActionExecution {
    Attack(crate::PreparedAttack),
    Casting(Arc<crate::CastingDefinition>),
    /// A living enemy walks out of the encounter without awarding defeat rewards.
    LeaveArena,
}

/// A prepared battle's shared model or effect resource handle.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ResourceId(pub u32);

impl std::fmt::Display for ResourceId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

/// Index of an immutable definition within one prepared battle.
/// Catalogue IDs and live action handles have separate lifetimes and types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ActionKey(pub usize);

impl std::fmt::Display for ActionKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

#[derive(Debug, Default, Clone)]
pub struct ActionDefinitions {
    pub(crate) entries: Vec<Arc<ActionDefinition>>,
}

impl ActionDefinitions {
    pub fn insert(&mut self, definition: ActionDefinition) -> ActionKey {
        let key = ActionKey(self.entries.len());
        self.entries.push(Arc::new(definition));
        key
    }

    pub fn get(&self, key: ActionKey) -> Option<&Arc<ActionDefinition>> {
        self.entries.get(key.0)
    }
}

impl From<Vec<ActionDefinition>> for ActionDefinitions {
    fn from(definitions: Vec<ActionDefinition>) -> Self {
        Self {
            entries: definitions.into_iter().map(Arc::new).collect(),
        }
    }
}

impl std::ops::Index<ActionKey> for ActionDefinitions {
    type Output = Arc<ActionDefinition>;
    fn index(&self, key: ActionKey) -> &Self::Output {
        &self.entries[key.0]
    }
}

#[derive(Debug, Clone)]
pub struct ActionDefinition {
    pub normal: Option<crate::NormalAttack>,
    pub execution: ActionExecution,
    pub tp_cost: u16,
}

impl ActionDefinition {
    pub fn attack(attack: crate::PreparedAttack, tp_cost: u16) -> Self {
        Self {
            normal: None,
            execution: ActionExecution::Attack(attack),
            tp_cost,
        }
    }

    pub fn normal(
        mut attack: crate::PreparedAttack,
        role: crate::NormalAttack,
        rule: &resonance_content::battle_rules::Normal,
    ) -> Self {
        attack.chain_retry_at = rule.chain_retry_at;
        Self {
            normal: Some(role),
            ..Self::attack(attack, 0)
        }
    }
}

#[derive(Debug, Clone)]
pub struct OverlimitLink {
    pub after: Vec<crate::TechniqueId>,
    pub finisher: crate::TechniqueId,
    pub hold_attack: bool,
}

#[derive(Debug, Clone)]
pub struct PeriodicSpell {
    pub interval_ticks: u32,
    pub choices: Vec<Arc<crate::PreparedSpell>>,
}

#[derive(Debug, Clone, Default)]
pub struct ActorSetup {
    pub techniques: Vec<crate::PreparedTechnique>,
    /// A transformed actor uses the form's motions and explicit contact windows.
    pub battle_form: bool,
    /// Colette's acquired wings change backstep motion and recovery independently of flight.
    pub floating_backstep: bool,
    /// Attached components can fight and receive hits without being selectable opponents.
    pub target_excluded: bool,
    /// Maximum normal-chain count before another arte needs Super Blast.
    pub arte_chain_limit: Option<u8>,
    pub control: Option<Arc<crate::ControlDefinition>>,
    /// Initial autonomous-use policy, moved into the live controller at activation.
    pub disabled_techniques: BTreeSet<ActionKey>,
    pub decision: Option<crate::DecisionDefinition>,
    pub overlimit_gain: u8,
    pub extended_overlimit: bool,
    /// Finish this enemy's authored defeat pose before the victory wash begins.
    pub wait_for_defeat_animation: bool,
    pub enemy_victory_motion: Option<crate::MotionBinding>,
    pub enemy_victory_voice: Option<crate::Sound>,
    /// Disappearing bodies keep their position throughout the fade.
    pub stationary_defeat: bool,
    pub knockout_expression: Option<[u8; 4]>,
    pub companion: Option<crate::CompanionDefinition>,
    pub enemy_decision: Option<crate::EnemyDecisionDefinition>,
    pub contact_recovery: bool,
    pub size: resonance_content::battle_profile::Size,
    pub special_guard: Option<ActionKey>,
    pub overlimit_links: Vec<OverlimitLink>,
    pub spell_charge: Option<crate::SpellChargeDefinition>,
    pub periodic_spell: Option<PeriodicSpell>,
    pub cast_replacements: Vec<crate::CastReplacement>,
    pub martial_finishers: Vec<crate::MartialFinisher>,
    pub aerial_spells: bool,
    pub recovery_return: Option<crate::RecoveryReturnDefinition>,
    /// Locomotion effect and its interval in controller updates.
    pub movement_effect: Option<(crate::EffectAppearance, u16)>,
    /// Revival pose and its prepared completion time, independent of rendered frames.
    pub revival: Option<(crate::AttackPose, u32)>,
}

impl ActorSetup {
    pub(crate) fn initial_station(
        &self,
    ) -> Option<&resonance_content::battle_action::EnemyStation> {
        match self.enemy_decision.as_ref()?.behavior.as_ref()? {
            crate::EnemyBehavior::HealthStage {
                initial_station, ..
            } => Some(initial_station),
            crate::EnemyBehavior::ThreeStations { stations, .. } => Some(&stations[0]),
            _ => None,
        }
    }

    pub(crate) fn turn_ticks(&self) -> Option<u8> {
        self.control
            .as_ref()
            .map(|row| row.turn_ticks)
            .or_else(|| self.enemy_decision.as_ref().map(|row| row.turn_ticks))
    }

    pub(crate) fn action_ids(&self) -> impl Iterator<Item = ActionKey> + '_ {
        self.control
            .iter()
            .flat_map(|control| control.normals.iter().map(|row| row.action))
            .chain(self.techniques.iter().map(|row| row.action))
            .chain(
                self.enemy_decision
                    .iter()
                    .flat_map(|decision| decision.choices.iter().map(|row| row.action)),
            )
    }
}

/// Owned inputs for one battle, validated and activated by `finish`.
/// This type is deliberately not serializable: executables never enter cooked data.
#[derive(Debug)]
pub struct PreparedBattle {
    pub(crate) unison: Option<crate::UnisonDefinition>,
    pub(crate) technique_learning_members: Vec<crate::learning::TechniqueLearningMember>,
    pub(crate) targets: Vec<ActorId>,
    pub(crate) camera: Option<crate::camera::Camera>,
    pub(crate) entry_remaining: u8,
    pub(crate) actors: Vec<Actor>,
    pub(crate) random_seed: u64,
    pub(crate) resources: BattleResources,
}

#[derive(Debug, Clone)]
pub(crate) struct BattleResources {
    pub(crate) actor_setup: Vec<ActorSetup>,
    pub(crate) formation_count: usize,
    pub(crate) companion_level_advantage: i8,
    pub(crate) enemy_presentations: Vec<crate::EnemyPresentation>,
    pub(crate) enemy_conversations: Vec<crate::EnemyConversation>,
    pub(crate) defense_system: Option<crate::DefenseSystemDefinition>,
    pub(crate) hosted_participants: Vec<crate::HostedParticipant>,
    pub(crate) unison_gauge: i16,
    pub(crate) unison_available: bool,
    pub(crate) escape: Option<crate::EscapeDefinition>,
    pub(crate) stun_sound: Option<crate::Sound>,
    pub(crate) overlimit_boosted_gain: bool,
    pub(crate) items: Option<crate::item::Definition>,
    pub(crate) grade_rank: crate::Difficulty,
    pub(crate) arena_boundary: bool,
    pub(crate) actions: ActionDefinitions,
    /// Each variant has one base, but fighters may use different variants for the same element.
    pub(crate) elemental_variants:
        std::collections::BTreeMap<crate::TechniqueId, (crate::TechniqueId, crate::Element, u16)>,
}

impl PreparedBattle {
    /// Configure observed participants after entry defaults, before activation.
    #[cfg(feature = "test-support")]
    pub fn configure_fixture(
        mut self,
        configure: impl FnOnce(&mut [(Actor, ActorSetup)]) -> Result<()>,
    ) -> Result<Self> {
        let fixed_core = self.resources.defense_system.as_ref().map(|system| {
            (
                system.core,
                self.actors[system.core.index()].movement.steering.home,
            )
        });
        let mut participants: Vec<_> = self
            .actors
            .into_iter()
            .zip(self.resources.actor_setup)
            .collect();
        configure(&mut participants)?;
        (self.actors, self.resources.actor_setup) = participants.into_iter().unzip();
        for actor in &mut self.actors {
            actor.validate()?;
        }
        crate::steering::return_position::initialize(&mut self.actors);
        if let Some((core, position)) = fixed_core {
            // A transient entry pose does not relocate the encounter's fixed anchor.
            self.actors[core.index()].movement.steering.home = position;
        }
        Ok(self)
    }

    pub fn finish(mut self) -> Result<crate::Battle> {
        // Fix this difference at entry using the complete rosters.
        // Deaths and later support stat changes must not alter buff policy.
        let average_level = |side| {
            let levels = self.actors.iter().filter(|actor| actor.side == side);
            let count = levels.clone().count().max(1) as i32;
            levels
                .map(|actor| i32::from(actor.equipment.stats.level))
                .sum::<i32>()
                / count
        };
        self.resources.companion_level_advantage = (average_level(crate::Side::Party)
            - average_level(crate::Side::Enemy))
        .clamp(-8, 8) as i8;
        self.validate_actions()?;
        self.validate_actor_setup()?;
        self.validate_escape()?;
        self.validate_actor_techniques()?;
        for (actor, setup) in self.actors.iter_mut().zip(&self.resources.actor_setup) {
            if actor.availability == crate::ActorAvailability::Dead && !actor.airborne() {
                actor.reaction.defeat_pose = crate::death::DefeatPose::Grounded;
            }
            if setup.control.is_some() {
                actor.movement.braking = 0.55;
                actor.movement.gravity = if actor.movement.flying { 0. } else { -1. };
            }
        }
        if self.entry_remaining != 0
            && let Some(camera) = &mut self.camera
        {
            camera.frame_entry(0);
        }
        crate::Battle::from_prepared(self)
    }

    fn validate_actions(&self) -> Result<()> {
        for (index, action) in self.resources.actions.entries.iter().enumerate() {
            let validation = match &action.execution {
                ActionExecution::Attack(attack) => attack.validate(),
                ActionExecution::Casting(cast) => cast.release.validate(),
                ActionExecution::LeaveArena => {
                    ensure!(
                        action.normal.is_none() && action.tp_cost == 0,
                        "enemy departure cannot be a normal attack or cost TP"
                    );
                    Ok(())
                }
            };
            validation.with_context(|| {
                let owners = self
                    .resources
                    .actor_setup
                    .iter()
                    .enumerate()
                    .filter(|(_, setup)| setup.action_ids().any(|key| key == ActionKey(index)))
                    .map(|(actor, setup)| {
                        let catalogues = setup
                            .techniques
                            .iter()
                            .filter(|technique| technique.action == ActionKey(index))
                            .map(|technique| technique.catalogue.to_string())
                            .collect::<Vec<_>>()
                            .join(",");
                        format!(
                            "actor {actor} {:?} catalogues [{catalogues}]",
                            self.actors.get(actor).map(|actor| actor.side)
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("; ");
                format!(
                    "validate prepared action {index}, normal {:?}, owners [{owners}]",
                    action.normal
                )
            })?;
        }
        Ok(())
    }

    fn validate_actor_setup(&self) -> Result<()> {
        self.validate_actor_controls()?;
        self.validate_actor_enemy_decisions()?;
        self.validate_actor_special_guards()?;
        self.validate_actor_recovery_returns()?;
        for (index, setup) in self.resources.actor_setup.iter().enumerate() {
            ensure!(
                setup.companion.is_none()
                    || self.actors[index].side == crate::Side::Party && setup.control.is_some(),
                "companion policy needs a party actor with normal bindings"
            );
            ensure!(
                setup
                    .movement_effect
                    .is_none_or(|(_, interval)| interval != 0),
                "invalid movement effect interval"
            );
            if let Some(periodic) = &setup.periodic_spell {
                ensure!(
                    periodic.interval_ticks > 0 && !periodic.choices.is_empty(),
                    "empty periodic spell schedule"
                );
                for spell in &periodic.choices {
                    ensure!(
                        spell.transition_ticks == 0 && spell.provides_support(),
                        "periodic release requires a resident support spell"
                    );
                    spell.validate()?;
                }
            }
            if setup.aerial_spells {
                ensure!(
                    setup
                        .techniques
                        .iter()
                        .any(|command| self.resources.is_aerial_spell(command)),
                    "Aerial Spell has no prepared offensive basic spell"
                );
            }
        }
        Ok(())
    }

    pub fn with_overlimit_boost(mut self, boosted_gain: bool) -> Self {
        self.resources.overlimit_boosted_gain = boosted_gain;
        self
    }

    pub(crate) fn validate_actor_special_guards(&self) -> Result<()> {
        for (index, setup) in self.resources.actor_setup.iter().enumerate() {
            let Some(definition) = &setup.special_guard else {
                continue;
            };
            ensure!(
                self.resources
                    .technique(ActorId(index as u8), *definition)
                    .is_some(),
                "Special Guard has no prepared technique metadata"
            );
            let actor = &self.actors[index];

            ensure!(
                actor.side == crate::Side::Party,
                "Special Guard requires a party actor"
            );
            ensure!(
                self.resources
                    .actions
                    .get(*definition)
                    .is_some_and(|action| {
                        matches!(&action.execution, crate::ActionExecution::Attack(_))
                    }),
                "Special Guard action is not a prepared actor action"
            );
        }
        Ok(())
    }

    pub fn with_camera(mut self, definition: crate::CameraDefinition) -> Result<Self> {
        let target = *self
            .targets
            .get(definition.leader.index())
            .context("invalid camera leader")?;
        self.camera = Some(crate::camera::Camera::new(
            definition,
            &self.actors,
            target,
        )?);
        Ok(self)
    }

    pub fn with_unison(mut self, definition: crate::UnisonDefinition) -> Result<Self> {
        ensure!(self.unison.is_none(), "Unison is already prepared");
        self.unison = Some(definition);
        Ok(self)
    }

    /// Pan across the encounter, then enable combat on the next update.
    pub fn with_entry(mut self) -> Self {
        self.entry_remaining = ENTRY_RESUME_UPDATE;
        self
    }

    pub fn new(
        participants: Vec<(Actor, ActorSetup)>,
        actions: ActionDefinitions,
        random_seed: u64,
    ) -> Result<Self> {
        let (mut actors, actor_setup): (Vec<_>, Vec<_>) = participants.into_iter().unzip();
        ensure!(
            !actors.is_empty()
                && actors
                    .iter()
                    .filter(|a| a.side == crate::Side::Party)
                    .count()
                    <= crate::PARTY_CAPACITY
                && actors.len() <= usize::from(u8::MAX) + 1,
            "battle roster exceeds participant limits or is empty"
        );
        let actor_count = actors.len();
        for actor in &mut actors {
            actor.reaction.contributor_hits.resize(actor_count, 0);
            actor.validate()?;
            ensure!(
                actor.reaction.recoil.kind == crate::RecoilKind::Normal,
                "initial actor recoil must be neutral"
            );
            if actor.hp == 0 && actor.availability != crate::ActorAvailability::Absent {
                actor.availability = crate::ActorAvailability::Dead;
            }
        }
        crate::steering::return_position::initialize(&mut actors);
        // Keep formation return positions, but place anchored stages before the
        // opening camera and models can expose a temporary spawn location.
        for (actor, setup) in actors.iter_mut().zip(&actor_setup) {
            if let Some(station) = setup.initial_station() {
                actor.position = station.position;
                actor.heading = station.heading;
            }
        }
        Ok(Self {
            unison: None,
            targets: actors
                .iter()
                .enumerate()
                .map(|(index, actor)| {
                    ActorId(
                        actors
                            .iter()
                            .position(|a| a.side != actor.side)
                            .unwrap_or(index) as u8,
                    )
                })
                .collect(),
            technique_learning_members: Vec::new(),
            camera: None,
            entry_remaining: 0,
            actors,
            random_seed,
            resources: BattleResources {
                actor_setup,
                formation_count: 1,
                companion_level_advantage: 0,
                enemy_presentations: Vec::new(),
                enemy_conversations: Vec::new(),
                defense_system: None,
                hosted_participants: Vec::new(),
                items: None,
                grade_rank: crate::Difficulty::Normal,
                overlimit_boosted_gain: false,
                escape: None,
                stun_sound: None,
                unison_gauge: 0,
                unison_available: false,
                arena_boundary: false,
                actions,
                elemental_variants: Default::default(),
            },
        })
    }

    /// Handles remain valid for the life of this encounter; actor slots are never reused.
    pub fn actor_ids(&self) -> impl Iterator<Item = ActorId> + '_ {
        (0..self.actors.len()).map(|index| ActorId(index as u8))
    }
}

impl BattleResources {
    pub fn special_guard(&self, actor: ActorId) -> Option<crate::ActionKey> {
        self.actor_setup
            .get(actor.index())
            .and_then(|setup| setup.special_guard.as_ref())
            .copied()
    }
}

#[cfg(feature = "test-support")]
impl crate::Battle {
    /// Begin an observed active duration at the ready input boundary.
    pub fn restore_fixture_overlimit(&mut self, actor: ActorId, remaining: u16) -> Result<()> {
        self.actor(actor)?;
        ensure!(
            self.phase() == crate::BattlePhase::Combat,
            "Over Limit fixture is not ready"
        );
        self.actors[actor.index()].overlimit = crate::OverLimit::active(remaining)?;
        Ok(())
    }

    /// Restore carried motion at the observed ready boundary before an action begins.
    pub fn restore_fixture_forward_speed(&mut self, actor: ActorId, speed: f32) -> Result<()> {
        self.actor(actor)?;
        ensure!(
            speed.is_finite()
                && (self.activity(actor) == crate::Activity::Idle
                    || self.activity(actor) == crate::Activity::Defeated
                        && self.actors[actor.index()].availability
                            == crate::ActorAvailability::Dead),
            "invalid fixture movement boundary"
        );
        self.actors[actor.index()].movement.forward = speed;
        Ok(())
    }

    /// Restore observed navigation before the first simulation update.
    pub fn restore_fixture_navigation(
        &mut self,
        actor: ActorId,
        target: Option<ActorId>,
        home: Option<([f32; 3], [f32; 3])>,
    ) -> Result<()> {
        ensure!(self.update == 0, "fixture navigation must precede updates");
        self.actor(actor)?;
        if let Some(target) = target {
            self.actor(target)?;
        }
        if let Some((position, offset)) = home {
            ensure!(
                position
                    .iter()
                    .chain(&offset)
                    .all(|value| value.is_finite()),
                "invalid fixture formation position"
            );
            // A fixed encounter anchor is not an actor's navigation destination.
            if self
                .prepared
                .defense_system
                .as_ref()
                .is_none_or(|system| system.core != actor)
            {
                let steering = &mut self.actors[actor.index()].movement.steering;
                steering.home = position;
                steering.home_offset = offset;
            }
        }
        if let Some(target) = target {
            if self.actor(actor)?.side == self.actor(target)?.side {
                self.runtime[actor.index()].support_target = target;
            } else {
                self.runtime[actor.index()].set_target(target);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conditions::Condition;
    use crate::{Battle, BattleInput, ButtonInput, Control, ControlDefinition, ControlInput, Side};
    use std::sync::Arc;

    #[test]
    fn combined_roster_targets_and_advances_beyond_small_masks() -> Result<()> {
        let mut actors = vec![(crate::tests::actor(Side::Enemy), ActorSetup::default()); 70];
        actors[0].0.side = Side::Party;
        let mut battle = PreparedBattle::new(actors, ActionDefinitions::default(), 1)?.finish()?;
        let target = ActorId(69);
        battle.items.revealed.insert(target);
        battle.items.revealed.insert(ActorId(16));
        battle.set_decision_target(ActorId(0), target)?;
        battle.enter_knockdown(target, &mut Vec::new());
        for _ in 0..20 {
            let frame = battle.step(BattleInput::default())?;
            assert_eq!(frame.actors.len(), 70);
            assert!(frame.scanned_enemies.contains(target));
            assert!(frame.scanned_enemies.contains(ActorId(16)));
            assert!(!frame.scanned_enemies.contains(ActorId(5)));
        }
        assert_eq!(battle.target(ActorId(0)), Some(target));
        assert_eq!(battle.actors[69].reaction.contributor_hits.len(), 70);
        Ok(())
    }

    #[test]
    fn entry_animates_while_combat_waits_for_the_camera() {
        let mut leader = crate::tests::actor(Side::Party);
        leader.control = Control::Manual;
        leader.position[0] = -300.;
        leader.guard.recent_hurt_ticks = 200;
        let mut enemy = crate::tests::actor(Side::Enemy);
        enemy.position[0] = 400.;
        let mut battle = PreparedBattle::new(
            vec![
                (leader, ActorSetup::default()),
                (enemy, ActorSetup::default()),
            ],
            ActionDefinitions::default(),
            1,
        )
        .unwrap()
        .with_entry()
        .with_camera(crate::CameraDefinition {
            leader: ActorId(0),
            stage_pitch: 0.,
            auto_zoom: true,
            yaw_limits: None,
        })
        .unwrap()
        .finish()
        .unwrap();
        let mut model = crate::tests::model_definition(7, [(0, 2.), (1, 200.)]);
        model.initial.repeat = false;
        model.idle_motions = [Some(1); 2];
        battle.set_models(
            crate::Models::new(
                battle.actors(),
                vec![None, Some(Arc::new(model))],
                Default::default(),
                Default::default(),
            )
            .unwrap(),
        );
        let mut previous_pose = None;
        for update in 1..=106_u8 {
            let previous_camera = battle.camera.as_ref().unwrap().frame();
            let mut frame = battle.step(BattleInput::default()).unwrap();
            let clock = frame.clock;
            battle.advance_models(&mut frame, clock, true).unwrap();
            let pose = (frame.models[0].clip, frame.models[0].frame);
            if update > 20 {
                assert_eq!(pose.0, 1, "finished entrance switches to idle");
                assert_ne!(Some(pose), previous_pose, "entry must keep animating");
            }
            previous_pose = Some(pose);
            if update == 70 {
                let mut paused = battle
                    .step(BattleInput {
                        paused: true,
                        ..Default::default()
                    })
                    .unwrap();
                let clock = paused.clock;
                battle.advance_models(&mut paused, clock, false).unwrap();
                assert_eq!(
                    paused.models, frame.models,
                    "menu pause still freezes poses"
                );
            }
            assert_eq!(
                battle.phase(),
                if update <= 59 {
                    crate::BattlePhase::Entry
                } else {
                    crate::BattlePhase::Combat
                }
            );
            assert!(!frame.clock.paused());
            assert_eq!(battle.ledger.elapsed_ticks, u32::from(update));
            assert_eq!(
                battle.ledger.combat_ticks,
                u32::from(update.saturating_sub(59))
            );
            assert_eq!(frame.actors[0].guard.recent_hurt_ticks, 200 - update);
            if update <= 60 {
                let camera = frame.camera.unwrap();
                assert!(
                    (camera.focus[0] - 700. * (1. - f32::from(update.min(59)) / 59.)).abs() < 0.01
                );
                assert_eq!(camera.radius, 4200.);
                // The eye catches up as focus moves continuously across the arena.
                let entry_height = 120. + 4200. * 8_f32.to_radians().sin();
                match update {
                    1 => assert!((camera.eye[1] - entry_height - 35.94).abs() < 0.01),
                    2 => assert!((camera.eye[1] - entry_height - 64.42).abs() < 0.01),
                    60 => assert_eq!(camera, previous_camera),
                    8.. => assert!((camera.eye[1] - entry_height - 120.).abs() < 0.01),
                    _ => {}
                }
            } else if update == 61 {
                assert!(frame.camera.unwrap().focus[0] > 0.);
            }
        }
    }

    fn action() -> ActionDefinition {
        ActionDefinition {
            normal: None,
            tp_cost: 2,
            execution: ActionExecution::Attack(crate::PreparedAttack {
                events: vec![(0, crate::AttackEvent::SpecialGuard)],
                ..crate::PreparedAttack::new(2)
            }),
        }
    }

    fn special_battle() -> Battle {
        let mut owner = crate::tests::actor(Side::Party);
        owner.control = Control::Manual;
        owner.tp = 40;
        owner.equipment.max_tp = 40;
        owner.movement.turning_disabled = true;
        owner.movement.target_direction = [1., 0., 0.];
        let mut target = crate::tests::actor(Side::Enemy);
        target.position[0] = 100.;
        let mut actions = ActionDefinitions::default();
        let normals =
            crate::tests::normal_controls(&mut actions, crate::tests::attack(2), [0., 120.]);
        actions.insert(action());
        let prepared = PreparedBattle::new(
            (vec![owner, target])
                .into_iter()
                .zip(vec![
                    ActorSetup {
                        techniques: vec![crate::PreparedTechnique {
                            player_range: [0.; 2],
                            ai_range: [0.; 2],
                            capabilities: crate::TechniqueCapabilities {
                                family: Some(crate::ArteFamily::Arcane),
                                target: crate::TechniqueTarget::SelfTarget,
                                ..Default::default()
                            },
                            ..crate::tests::technique(crate::ActionKey(7), 34)
                        }],
                        special_guard: Some(crate::ActionKey(7)),
                        control: Some(Arc::new(ControlDefinition {
                            normals,
                            walk_speed: 5.,
                            run_speed: 10.,
                            turn_ticks: 8,
                            motions: None,
                        })),
                        ..Default::default()
                    },
                    ActorSetup::default(),
                ])
                .collect(),
            actions,
            0,
        )
        .unwrap()
        .with_technique_learning_members(vec![crate::tests::counted_techniques(
            ActorId(0),
            &[34],
            &[],
        )])
        .unwrap();
        prepared.finish().unwrap()
    }

    #[test]
    fn special_guard_native_admission_pays_once_and_rejects_before_stance() -> Result<()> {
        for tp in [3, 4] {
            let mut battle = special_battle();
            battle.actors[0].tp = tp;
            let frame = battle.step(BattleInput::from(crate::ActionRequest {
                actor: ActorId(0),
                action: crate::ActionKey(7),
                target: ActorId(1),
            }))?;
            if tp == 3 {
                assert!(frame.cues.contains(&crate::Cue::Rejected {
                    actor: ActorId(0),
                    reason: crate::Rejection::InsufficientTp
                }));
                assert!(frame.actions.is_empty());
                assert!(!battle.actors[0].guard.active);
                assert_eq!(battle.actors[0].tp, 3);
                assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(34)), Some(0));
            } else {
                assert_eq!(battle.actors[0].tp, 0);
                assert_eq!(battle.actors[0].guard.kind, crate::GuardKind::Special);
                assert!(battle.actors[0].guard.active);
                assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(34)), Some(1));
                battle.step(BattleInput {
                    paused: true,
                    ..Default::default()
                })?;
                battle.step(BattleInput {
                    interrupt: vec![frame.actions[0].0],
                    ..Default::default()
                })?;
                assert!(!battle.actors[0].guard.active);
                assert_eq!(battle.actors[0].tp, 0);
                assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(34)), Some(1));
            }
        }
        Ok(())
    }

    #[test]
    fn special_guard_binding_accepts_a_prepared_catalogue_outside_the_initial_roster() {
        let mut owner = crate::tests::actor(Side::Party);
        owner.equipment.max_tp = 100;
        owner.tp = 100;
        let mut target = crate::tests::actor(Side::Enemy);
        target.position[0] = 100.;
        let prepared = PreparedBattle::new(
            (vec![owner, target])
                .into_iter()
                .zip(vec![
                    ActorSetup {
                        techniques: vec![crate::PreparedTechnique {
                            player_range: [0.; 2],
                            ai_range: [0.; 2],
                            capabilities: crate::TechniqueCapabilities {
                                target: crate::TechniqueTarget::SelfTarget,
                                ..Default::default()
                            },
                            ..crate::tests::technique(crate::ActionKey(0), 90)
                        }],
                        special_guard: Some(crate::ActionKey(0)),
                        ..Default::default()
                    },
                    ActorSetup::default(),
                ])
                .collect(),
            (vec![action()]).into(),
            0,
        )
        .unwrap()
        .with_technique_learning_members(vec![crate::tests::counted_techniques(
            ActorId(0),
            &[90],
            &[],
        )])
        .unwrap();
        let battle = prepared.finish().unwrap();
        assert_eq!(
            battle.prepared.special_guard(ActorId(0)).unwrap(),
            crate::ActionKey(0)
        );
        assert_eq!(battle.prepared.special_guard(ActorId(1)), None);
    }

    #[test]
    fn automatic_special_guard_threat_is_targeted_and_policy_gated() {
        let mut battle = special_battle();
        battle.actors[0].control = Control::Auto;
        let threat = crate::CastingThreat {
            offensive: true,
            element: Some(crate::Element::Water),
        };
        battle.publish_special_guard_threat(ActorId(1), ActorId(0), threat);
        assert_eq!(
            battle.runtime[0].special_guard_pending,
            Some(TechniqueId(34))
        );
        assert_eq!(
            battle.runtime[1].special_guard_pending,
            Some(TechniqueId(34))
        );

        battle.runtime[0].special_guard_pending = None;
        battle.runtime[1].special_guard_pending = None;
        battle.actors[0].equipment.affinities[1] = crate::Affinity::Resistant;
        battle.publish_special_guard_threat(ActorId(1), ActorId(0), threat);
        assert_eq!(battle.runtime[0].special_guard_pending, None);

        let mut battle = special_battle();
        battle.actors[0].control = Control::Auto;
        assert!(
            battle
                .set_technique_enabled(ActorId(0), crate::ActionKey(7), false)
                .unwrap()
        );
        battle.publish_special_guard_threat(ActorId(1), ActorId(0), threat);
        assert_eq!(battle.runtime[0].special_guard_pending, None);

        let mut battle = special_battle();
        battle.actors[0].control = Control::Auto;
        battle
            .start(
                crate::ActionRequest {
                    actor: ActorId(0),
                    target: ActorId(1),
                    action: crate::ActionKey(0),
                },
                &mut vec![],
            )
            .unwrap();
        battle.publish_special_guard_threat(ActorId(1), ActorId(0), threat);
        assert_eq!(battle.runtime[0].special_guard_pending, None);

        battle.interrupt_actor(ActorId(0), &mut vec![]);
        battle.publish_special_guard_threat(ActorId(1), ActorId(0), threat);
        assert_eq!(
            battle.runtime[0].special_guard_pending,
            Some(TechniqueId(34))
        );
    }

    #[test]
    fn special_guard_checks_activation_before_request_and_admission() -> Result<()> {
        let actor = ActorId(0);
        let threat = crate::CastingThreat {
            offensive: true,
            element: Some(crate::Element::Water),
        };
        for (hp, active, requires_overlimit, automatic, manual) in [
            (50, false, false, false, false),
            (49, false, false, true, true),
            (49, false, true, false, false),
            // Auto companions keep fighting while in Over Limit.
            (49, true, true, false, true),
        ] {
            let mut battle = special_battle();
            let guard = &mut battle.prepared.actor_setup[0].techniques[0];
            guard.capabilities.hp_below_percent = Some(50);
            guard.capabilities.requires_overlimit = requires_overlimit;
            let action = guard.action;
            battle.actors[0].hp = hp;
            if active {
                battle.actors[0].overlimit = crate::OverLimit::active(100)?;
            }
            battle.actors[0].control = Control::Auto;
            battle.publish_special_guard_threat(ActorId(1), actor, threat);
            assert_eq!(battle.special_guard_threat_pending(actor), automatic);
            battle.actors[0].control = Control::Manual;
            let started = battle.start_special_guard(actor, action, &mut vec![])?;
            assert_eq!(started, manual);
            assert!(!battle.actors[0].overlimit.is_active());
        }
        Ok(())
    }

    #[test]
    fn automatic_special_guard_consumer_requires_learned_membership_and_unused_family() -> Result<()>
    {
        let mut battle = special_battle();
        battle.actors[0].control = Control::Auto;
        battle.learning_members[0].member.forget(TechniqueId(34))?;
        battle.runtime[0].special_guard_pending = Some(TechniqueId(34));
        assert!(!battle.consume_pending_special_guard(ActorId(0), &mut vec![])?);
        assert_eq!(battle.runtime[0].special_guard_pending, None);

        let mut battle = special_battle();
        assert!(battle.start_actor_command(
            crate::ActionRequest {
                actor: ActorId(0),
                target: ActorId(0),
                action: crate::ActionKey(7)
            },
            &mut vec![]
        )?);
        assert!(!battle.special_guard_family_available(ActorId(0)));
        battle.actors[0].control = Control::Auto;
        battle.runtime[0].special_guard_pending = Some(TechniqueId(34));
        assert!(!battle.consume_pending_special_guard(ActorId(0), &mut vec![])?);
        battle.interrupt_actor(ActorId(0), &mut vec![]);
        assert!(battle.special_guard_family_available(ActorId(0)));
        Ok(())
    }

    #[test]
    fn paralysis_interrupts_automatic_special_guard_without_spending_tp_or_counting_use()
    -> Result<()> {
        let mut battle = special_battle();
        battle.enter_player_guard(0);
        let actor = &mut battle.actors[0];
        actor.control = Control::Auto;
        actor.guard.recovery = 15;
        actor.reaction.direction = [-1., 0., 0.];
        actor.movement.direction = [1., 0., 0.];
        actor.facing_direction = [1., 0., 0.];
        actor.equipment.luck = 0;
        actor.conditions.apply_hit(crate::HitCondition {
            condition: resonance_content::battle_action::Condition::Paralysis,
            chance: 100,
            value: 0,
        });
        battle.actors[0].body.collider = Some(crate::Collider::sphere(1.));
        battle.actors[1].body.collider = Some(crate::Collider::sphere(1.));
        battle.runtime[0].special_guard_pending = Some(TechniqueId(34));
        assert!(
            battle.actors[0]
                .conditions
                .effective()
                .contains(Condition::Paralysis)
        );
        let tp = battle.actors[0].tp;
        const ACTION_START_BUDGET: usize = 60;
        for _ in 0..ACTION_START_BUDGET {
            let frame = battle.step(BattleInput::default())?;
            assert!(!frame.cues.iter().any(|cue| matches!(
                cue,
                crate::Cue::Started {
                    actor: ActorId(0),
                    ..
                }
            )));
            if battle.activity(ActorId(0)) == crate::Activity::Hurt {
                break;
            }
        }
        let actor = &battle.actors[0];
        assert_eq!(battle.activity(ActorId(0)), crate::Activity::Hurt);
        assert!(actor.position.iter().all(|value| value.is_finite()));
        assert_eq!(actor.tp, tp);
        assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(34)), Some(0));
        assert_eq!(battle.runtime[0].special_guard_pending, None);
        Ok(())
    }

    #[test]
    fn automatic_special_guard_consumes_latch_before_strategy() -> Result<()> {
        let mut battle = special_battle();
        // A self action has no dependency on a retained opponent or approach range.
        battle.runtime[0].target = ActorId(0);
        battle.actors[1].position[0] = 10_000.;
        battle.actors[0].control = Control::Auto;
        battle.runtime[0].special_guard_pending = Some(TechniqueId(34));
        assert!(battle.consume_pending_special_guard(ActorId(0), &mut vec![])?);
        assert_eq!(battle.runtime[0].special_guard_pending, None);
        assert_eq!(battle.activity(ActorId(0)), crate::Activity::Action);

        battle.runtime[0].special_guard_pending = Some(TechniqueId(34));
        battle.actors[0].conditions =
            crate::conditions::Conditions::new(crate::conditions::Layers {
                base: Condition::Curse.into(),
                ..Default::default()
            });
        assert!(!battle.consume_pending_special_guard(ActorId(0), &mut vec![])?);
        assert_eq!(battle.runtime[0].special_guard_pending, None);

        let mut battle = special_battle();
        battle.actors[0].control = Control::Auto;
        battle.actors[0].conditions =
            crate::conditions::Conditions::new(crate::conditions::Layers {
                equipment_overlay: Condition::ReduceItemEffect.into(),
                ..Default::default()
            });
        battle.runtime[0].special_guard_pending = Some(TechniqueId(34));
        assert!(battle.consume_pending_special_guard(ActorId(0), &mut vec![])?);

        let mut battle = special_battle();
        battle.actors[0].control = Control::Auto;
        assert!(
            battle
                .set_technique_enabled(ActorId(0), crate::ActionKey(7), false)
                .unwrap()
        );
        battle.runtime[0].special_guard_pending = Some(TechniqueId(34));
        assert!(battle.consume_pending_special_guard(ActorId(0), &mut vec![])?);
        Ok(())
    }

    #[test]
    fn assigned_special_guard_targets_self_without_approaching() -> Result<()> {
        for mode in [Control::Manual, Control::SemiAuto] {
            for guarding in [false, true] {
                let mut battle = special_battle();
                battle.actors[0].control = mode;
                if guarding {
                    battle.step(BattleInput::from(ControlInput {
                        guard: ButtonInput {
                            held: true,
                            pressed: true,
                            released: false,
                        },
                        ..ControlInput::neutral(ActorId(0))
                    }))?;
                }
                let initial_tp = battle.actors[0].tp;
                let frame = battle.step(BattleInput::from(ControlInput {
                    assigned_arte: Some(TechniqueId(34)),
                    ..ControlInput::neutral(ActorId(0))
                }))?;
                let action = frame.actions.first().expect("Guardian starts").0;
                assert_eq!(battle.sequence(&action).unwrap().target, ActorId(0));
                assert!(battle.actors[0].guard.active);
                assert_eq!(battle.actors[0].guard.kind, crate::GuardKind::Special);
                assert_eq!(battle.actors[0].tp, initial_tp - 4);
                battle.step(BattleInput::default())?;
                assert_eq!(battle.actors[0].tp, initial_tp - 4);
                assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(34)), Some(1));
            }
        }
        Ok(())
    }

    #[test]
    fn special_guard_input_enters_action_and_cleans_up_on_finish() -> Result<()> {
        let mut battle = special_battle();
        let initial_tp = battle.actors[0].tp;
        let binding = battle.prepared.special_guard(ActorId(0)).unwrap();
        let raw_cost = battle.prepared.actions.get(binding).unwrap().tp_cost;
        let expected_tp = battle.actors[0].tp
            - crate::tp::special_guard_debit(&battle.actors[0], raw_cost) as u16;
        let guard = || {
            BattleInput::from(ControlInput {
                stick: [0, 0],
                guard: ButtonInput {
                    held: true,
                    pressed: true,
                    released: false,
                },
                ..ControlInput::neutral(ActorId(0))
            })
        };
        let input = || {
            BattleInput::from(ControlInput {
                stick: [0, -49],
                vertical_pressed: -1,
                guard: ButtonInput {
                    held: true,
                    pressed: true,
                    released: false,
                },
                ..ControlInput::neutral(ActorId(0))
            })
        };
        battle.step(guard())?;
        let mut released = input();
        released.controllers[0].guard = ButtonInput::default();
        let frame = battle.step(released)?;
        assert_eq!(frame.actors[0].activity, crate::Activity::Idle);
        assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(34)), Some(0));
        battle.step(guard())?;
        let selected = battle.step(input())?;
        assert!(selected.actions.is_empty());
        assert!(!battle.actors[0].guard.active);
        assert_eq!(battle.actors[0].tp, initial_tp);
        assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(34)), Some(0));
        let held = battle.step(BattleInput {
            paused: true,
            ..Default::default()
        })?;
        assert!(held.actions.is_empty());
        assert_eq!(battle.actors[0].tp, initial_tp);
        battle.step(BattleInput::default())?;
        const ACTION_COMPLETION_BUDGET: usize = 60;
        assert!(battle.actors[0].guard.active);
        assert_eq!(battle.actors[0].guard.kind, crate::GuardKind::Special);
        assert_eq!(battle.actors[0].tp, expected_tp);
        assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(34)), Some(1));
        for _ in 0..ACTION_COMPLETION_BUDGET {
            battle.step(BattleInput::default())?;
            if !battle.actors[0].guard.active {
                break;
            }
        }
        assert!(!battle.actors[0].guard.active);
        assert_eq!(battle.actors[0].guard.kind, crate::GuardKind::Normal);
        assert_eq!(battle.actors[0].tp, expected_tp);
        assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(34)), Some(1));

        let mut interrupted = special_battle();
        interrupted.step(guard())?;
        interrupted.step(input())?;
        interrupted.interrupt_actor(ActorId(0), &mut vec![]);
        let frame = interrupted.step(BattleInput::default())?;
        assert!(frame.actions.is_empty());
        assert!(!interrupted.actors[0].guard.active);
        assert_eq!(interrupted.actors[0].tp, initial_tp);
        assert_eq!(
            interrupted.technique_uses(ActorId(0), TechniqueId(34)),
            Some(0)
        );
        Ok(())
    }

    #[test]
    fn special_guard_manual_selection_ignores_automatic_policy_disable() -> Result<()> {
        let mut battle = special_battle();
        assert!(
            battle
                .set_technique_enabled(ActorId(0), crate::ActionKey(7), false)
                .unwrap()
        );
        let guard = || {
            BattleInput::from(ControlInput {
                guard: ButtonInput {
                    held: true,
                    pressed: true,
                    released: false,
                },
                ..ControlInput::neutral(ActorId(0))
            })
        };
        let input = || {
            BattleInput::from(ControlInput {
                stick: [0, -49],
                vertical_pressed: -1,
                guard: ButtonInput {
                    held: true,
                    pressed: true,
                    released: false,
                },
                ..ControlInput::neutral(ActorId(0))
            })
        };
        battle.step(guard())?;
        battle.step(input())?;
        battle.step(BattleInput::default())?;
        assert_eq!(battle.actors[0].guard.kind, crate::GuardKind::Special);
        assert!(battle.actors[0].guard.active);
        assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(34)), Some(1));
        Ok(())
    }

    #[test]
    fn rejected_special_guard_keeps_its_family_available_without_queuing_an_action() -> Result<()> {
        let mut battle = special_battle();
        let guard = || {
            BattleInput::from(ControlInput {
                guard: ButtonInput {
                    held: true,
                    pressed: true,
                    released: false,
                },
                ..ControlInput::neutral(ActorId(0))
            })
        };
        battle.step(guard())?;
        let tp = battle.actors[0].tp;
        battle.actors[0].hit_stop = 2;
        battle.step(BattleInput::from(ControlInput {
            stick: [0, -49],
            vertical_pressed: -1,
            guard: ButtonInput {
                held: true,
                pressed: true,
                released: false,
            },
            ..ControlInput::neutral(ActorId(0))
        }))?;
        assert_eq!(battle.activity(ActorId(0)), crate::Activity::Guarding);
        assert!(battle.special_guard_family_available(ActorId(0)));
        battle.step(BattleInput::default())?;
        assert_eq!(battle.activity(ActorId(0)), crate::Activity::Guarding);
        assert!(battle.special_guard_family_available(ActorId(0)));
        assert_eq!(battle.actors[0].tp, tp);
        Ok(())
    }
}
