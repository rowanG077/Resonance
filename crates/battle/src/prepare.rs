use crate::ActorAvailability;
#[cfg(test)]
use crate::TechniqueId;
use crate::prelude::*;
use resonance_content::diagnostics::Diagnostics;

pub use resonance_content::battle_voice::Sound;

pub(crate) const ENTRY_PAN_UPDATES: u8 = 59;
pub(crate) const ENTRY_RESUME_UPDATE: u8 = ENTRY_PAN_UPDATES + 1;

#[derive(Debug, Clone)]
pub enum ActionDefinition {
    Attack(Arc<crate::PreparedAttack>),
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
    pub(crate) entries: Vec<ActionDefinition>,
}

impl ActionDefinitions {
    pub fn insert(&mut self, definition: ActionDefinition) -> ActionKey {
        let key = ActionKey(self.entries.len());
        self.entries.push(definition);
        key
    }

    pub fn get(&self, key: ActionKey) -> Option<&ActionDefinition> {
        self.entries.get(key.0)
    }
}

impl From<Vec<ActionDefinition>> for ActionDefinitions {
    fn from(definitions: Vec<ActionDefinition>) -> Self {
        Self {
            entries: definitions,
        }
    }
}

impl std::ops::Index<ActionKey> for ActionDefinitions {
    type Output = ActionDefinition;
    fn index(&self, key: ActionKey) -> &Self::Output {
        &self.entries[key.0]
    }
}

impl ActionDefinition {
    pub fn attack(attack: crate::PreparedAttack, tp_cost: u16) -> Self {
        Self::Attack(attack.priced(tp_cost))
    }

    pub fn casting(mut cast: crate::CastingDefinition, tp_cost: u16) -> Self {
        cast.tp_cost = tp_cost;
        Self::Casting(Arc::new(cast))
    }

    pub fn normal(
        mut attack: crate::PreparedAttack,
        role: crate::NormalAttack,
        rule: &resonance_content::battle_rules::Normal,
    ) -> Self {
        attack.chain_retry_at = rule.chain_retry_at;
        attack.normal = Some(role);
        Self::attack(attack, 0)
    }

    pub fn cost(&self) -> u16 {
        match self {
            Self::Attack(attack) => attack.tp_cost,
            Self::Casting(cast) => cast.tp_cost,
            Self::LeaveArena => 0,
        }
    }

    pub fn normal_attack(&self) -> Option<crate::NormalAttack> {
        match self {
            Self::Attack(attack) => attack.normal,
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct PeriodicSpell {
    pub interval_ticks: u32,
    pub choices: Vec<Arc<crate::PreparedSpell>>,
}

#[derive(Debug, Clone, Default)]
pub struct ActorSetup {
    /// Opening target before enemy-specific action selection. The leader always uses Nearest.
    pub entry_target: Option<crate::TargetPolicy>,
    /// Playback takes ownership once entry has installed the final actor positions.
    pub model: Option<Arc<crate::ModelDefinition>>,
    pub techniques: Vec<crate::PreparedTechnique>,
    /// A transformed actor uses the form's motions and explicit contact windows.
    pub battle_form: bool,
    /// Colette's acquired wings change backstep motion and recovery independently of flight.
    pub floating_backstep: bool,
    /// Only party members with an admitted item pose or fallback can reserve inventory.
    pub item_user: Option<crate::item::User>,
    pub inactive_item_target: bool,
    pub item_target_excluded: bool,
    /// Maximum normal-chain count before another arte needs Super Blast.
    pub arte_chain_limit: Option<u8>,
    pub control: Option<Arc<crate::ControlDefinition>>,
    /// Moved into this actor's runtime at activation. The action bindings stay here.
    pub repertoire: crate::learning::Repertoire,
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

state_record! {
    /// Encounter-wide rules fixed before activation. A fixture can select just
    /// the rules it exercises without replaying a sequence of setup calls.
    #[derive(Debug, Clone, Copy)]
    pub struct BattleSettings {
        fn default() -> Self {}

        /// Scale distant enemy engagement by the number of combined formations.
        pub formation_count: usize = 1,
        pub grade_rank: crate::Difficulty = crate::Difficulty::Normal,
        pub arena_boundary: bool,
        pub stun_sound: Option<crate::Sound>,
        pub overlimit_boosted_gain: bool,
    }
}

state_record! {
    /// Owned inputs for one battle, validated and activated by `finish`.
    /// This type is deliberately not serializable: executables never enter cooked data.
    #[derive(Debug)]
    pub struct PreparedBattle {
        pub fn new(
            participants: impl IntoIterator<Item = (Actor, ActorSetup)>,
            actions: ActionDefinitions,
            random_seed: u64,
        ) -> Result<Self> {
            let (mut actors, actor_setup): (Vec<_>, Vec<_>) = participants.into_iter().unzip();
            let actor_count = actors.len();
            ((1..=usize::from(u8::MAX) + 1).contains(&actor_count)
                    && actors.iter().filter(|a| a.side == Side::Party).count()
                        <= crate::PARTY_CAPACITY).require("battle roster exceeds participant limits or is empty")?;
            for actor in &mut actors {
                actor.validate()?;
                (actor.reaction.recoil.kind == crate::RecoilKind::Normal).require("initial actor recoil must be neutral")?;
                if actor.hp == 0 && actor.availability != ActorAvailability::Absent {
                    actor.availability = ActorAvailability::Dead;
                }
            }
            crate::steering::return_position::initialize(&mut actors);
            let first = |side| actors.iter().position(|actor| actor.side == side);
            let (party, enemy) = (first(Side::Party), first(Side::Enemy));
            // Keep formation return positions, but place anchored stages before the
            // opening camera and models can expose a temporary spawn location.
            for (index, (actor, setup)) in actors.iter_mut().zip(&actor_setup).enumerate() {
                if let Some(station) = setup.initial_station() {
                    actor.position = station.position;
                    actor.heading = station.heading;
                }
                let opponent = match actor.side {
                    Side::Party => enemy,
                    Side::Enemy => party,
                };
                actor.target = Some(ActorId(opponent.unwrap_or(index) as u8));
            }
        }

        pub(crate) enemy_presentations: Vec<crate::EnemyPresentation>,
        pub(crate) enemy_conversations: Vec<crate::EnemyConversation>,
        pub(crate) hosted_participants: Vec<crate::HostedParticipant>,
        pub(crate) unison_gauge: i16,
        pub settings: BattleSettings,
        pub unison: Option<crate::UnisonDefinition>,
        pub(crate) camera: Option<crate::camera::Camera>,
        pub(crate) entry_remaining: u8,
        pub(crate) actors: Box<[Actor]> = actors.into_boxed_slice(),
        pub(crate) random_seed: u64 = random_seed,
        pub(crate) resources: BattleResources = BattleResources::new(actor_setup, actions),
    }
}

state_record! {
    /// Action definitions and rules shared by every prediction of this encounter.
    #[derive(Debug, Clone)]
    pub(crate) struct BattleResources {
        fn new(actor_setup: Vec<ActorSetup>, actions: ActionDefinitions) -> Self {}

        pub(crate) actor_setup: Box<[ActorSetup]> = actor_setup.into_boxed_slice(),
        pub(crate) companion_level_advantage: i8,
        pub(crate) defense_system: Option<crate::DefenseSystemDefinition>,
        pub(crate) unison_available: bool,
        pub(crate) escape: Option<crate::EscapeDefinition>,
        pub(crate) items: Option<crate::item::Policies>,
        pub(crate) actions: ActionDefinitions = actions,
        /// Each variant has one base, but fighters may use different variants for the same element.
        pub(crate) elemental_variants:
            BTreeMap<crate::TechniqueId, (crate::TechniqueId, crate::Element, u16)>,
    }
}

/// Borrow a fixed slot without moving the actor or its bindings out of the roster.
pub type ParticipantMut<'a> = (&'a mut Actor, &'a mut ActorSetup);

impl PreparedBattle {
    #[cfg(any(test, feature = "test-support"))]
    pub fn from_actors(
        actors: impl IntoIterator<Item = impl Into<Actor>>,
        random_seed: u64,
    ) -> Result<Self> {
        Self::new(
            actors
                .into_iter()
                .map(|actor| (actor.into(), ActorSetup::default())),
            ActionDefinitions::default(),
            random_seed,
        )
    }

    /// Register a new action and bind its actual key to this actor's catalogue.
    pub fn bind_technique(
        &mut self,
        owner: ActorId,
        catalogue: crate::TechniqueId,
        action: ActionDefinition,
    ) -> Result<&mut crate::PreparedTechnique> {
        let setup = self
            .resources
            .actor_setup
            .get_mut(owner.index())
            .context("invalid technique owner")?;
        let key = self.resources.actions.insert(action);
        Ok(setup
            .techniques
            .push_mut(crate::PreparedTechnique::new(key, catalogue)))
    }

    /// Configure observed participants after entry defaults, before activation.
    #[cfg(feature = "test-support")]
    pub fn configure_fixture(
        mut self,
        configure: impl FnOnce(&mut [ParticipantMut<'_>]) -> Result<()>,
    ) -> Result<Self> {
        let fixed_core = self.resources.defense_system.as_ref().map(|system| {
            (
                system.core.enemy,
                self.actors[system.core.enemy].movement.steering.home,
            )
        });
        let mut participants: Vec<_> = self
            .actors
            .iter_mut()
            .zip(&mut self.resources.actor_setup)
            .collect();
        configure(&mut participants)?;
        for actor in &mut self.actors {
            actor.validate()?;
        }
        crate::steering::return_position::initialize(&mut self.actors);
        if let Some((core, position)) = fixed_core {
            // A transient entry pose does not relocate the encounter's fixed anchor.
            self.actors[core].movement.steering.home = position;
        }
        Ok(self)
    }

    /// Activate supplied models with strict diagnostics by default.
    pub fn finish(self) -> Result<crate::Battle> {
        if self
            .resources
            .actor_setup
            .iter()
            .any(|setup| setup.model.is_some())
        {
            self.finish_with_models(Diagnostics::new(true))
        } else {
            self.activate()
        }
    }

    /// Bind the whole roster, even if every optional body failed to load.
    pub fn finish_with_models(mut self, diagnostics: Diagnostics) -> Result<crate::Battle> {
        let models = self
            .resources
            .actor_setup
            .iter_mut()
            .map(|setup| setup.model.take())
            .collect();
        // Model placement uses the activated formation, including entrance staging.
        let mut battle = self.activate()?;
        battle.set_diagnostics(diagnostics.clone());
        battle.set_models(crate::Models::new(battle.actors(), models, diagnostics)?);
        Ok(battle)
    }

    /// Entry voices, escape and companion decisions use the same whole-roster averages.
    pub fn level_difference<'a>(actors: impl IntoIterator<Item = &'a Actor>) -> i8 {
        let (mut party, mut enemies) = ((0, 0), (0, 0));
        for actor in actors {
            let (total, count) = match actor.side {
                Side::Party => &mut party,
                Side::Enemy => &mut enemies,
            };
            *total += i32::from(actor.equipment.stats.level);
            *count += 1;
        }
        let average = |(sum, count): (i32, i32)| sum / count.max(1);
        (average(party) - average(enemies)).clamp(-8, 8) as i8
    }

    fn activate(mut self) -> Result<crate::Battle> {
        (self.settings.formation_count > 0).require("empty battle encounter")?;
        // Fix this difference at entry using the complete rosters.
        // Deaths and later support stat changes must not alter buff policy.
        self.resources.companion_level_advantage = Self::level_difference(&self.actors);
        self.validate_actions()?;
        self.validate_actor_setup()?;
        self.validate_escape()?;
        self.validate_elemental_variants()?;
        if self.entry_remaining != 0
            && let Some(camera) = &mut self.camera
        {
            camera.frame_entry(0);
        }
        crate::Battle::from_prepared(self)
    }

    fn validate_actions(&self) -> Result<()> {
        for (index, action) in self.resources.actions.entries.iter().enumerate() {
            let validation = match action {
                ActionDefinition::Attack(attack) => attack.validate(),
                ActionDefinition::Casting(cast) => cast.release.validate(),
                ActionDefinition::LeaveArena => Ok(()),
            };
            validation.with_context(|| {
                let key = ActionKey(index);
                let mut owners = Vec::new();
                for (actor, (owner, setup)) in self
                    .actors
                    .iter()
                    .zip(&self.resources.actor_setup)
                    .enumerate()
                {
                    if !setup.action_ids().any(|id| id == key) {
                        continue;
                    }
                    let catalogues = setup
                        .techniques
                        .iter()
                        .filter(|row| row.action == key)
                        .map(|row| row.catalogue.to_string())
                        .collect::<Vec<_>>()
                        .join(",");
                    let side = Some(owner.side);
                    owners.push(format!("actor {actor} {side:?} catalogues [{catalogues}]"));
                }
                let owners = owners.join("; ");
                format!(
                    "validate prepared action {index}, normal {:?}, owners [{owners}]",
                    action.normal_attack()
                )
            })?;
        }
        Ok(())
    }

    fn validate_actor_setup(&self) -> Result<()> {
        use crate::Control::{Auto, Enemy, Manual, SemiAuto};
        let data = &self.resources;
        let actions = &data.actions;
        for (actor, setup) in self.actors.iter().zip(&data.actor_setup) {
            let party = actor.side == Side::Party;
            if let Some(control) = &setup.control {
                let target = actor
                    .target
                    .and_then(|id| self.actors.get(id.index()))
                    .context("invalid prepared control actor")?;
                (party && matches!(actor.control, Manual | SemiAuto | Auto))
                    .require("normal controls require a party actor")?;
                (actor.side != target.side).require("control target must be an opponent")?;
                control.validate(actions)?;
            }
            if let Some(enemy) = &setup.enemy_decision {
                (actor.control == Enemy).require("enemy choice owner is not an enemy")?;
                enemy.validate(actions)?;
            }
            if let Some(d) = setup.recovery_return {
                let valid = |v: f32| v.is_finite() && v > 0.;
                (matches!(actor.control, Auto | Enemy) || setup.control.is_some()).require(
                    "recovery return needs an automatic actor or prepared party controller",
                )?;
                (valid(d.speed) && valid(d.run_speed) && d.turn_ticks != 0)
                    .require("invalid recovery return parameters")?;
            }
            (setup.companion.is_none() || party && setup.control.is_some())
                .require("companion policy needs a party actor with normal bindings")?;
            setup
                .movement_effect
                .is_none_or(|(_, interval)| interval != 0)
                .require("invalid movement effect interval")?;
            (setup.special_guard.is_none() || party)
                .require("Special Guard requires a party actor")?;
            (setup.techniques.is_empty() || party).require("techniques require a party actor")?;
            setup.validate_techniques(data, self.actors.len(), party)?;
            if let Some(periodic) = &setup.periodic_spell {
                (periodic.interval_ticks > 0 && !periodic.choices.is_empty())
                    .require("empty periodic spell schedule")?;
                for spell in &periodic.choices {
                    (spell.transition_ticks == 0 && spell.provides_support())
                        .require("periodic release requires a resident support spell")?;
                    spell.validate()?;
                }
            }
            if setup.aerial_spells {
                setup
                    .techniques
                    .iter()
                    .any(|command| self.resources.is_aerial_spell(command))
                    .require("Aerial Spell has no prepared offensive basic spell")?;
            }
        }
        Ok(())
    }

    pub fn with_camera(mut self, definition: crate::CameraDefinition) -> Result<Self> {
        let target = self
            .actors
            .get(definition.leader.index())
            .and_then(|a| a.target)
            .context("invalid camera leader")?;
        self.camera = Some(crate::camera::Camera::new(
            definition,
            &self.actors,
            target,
        )?);
        Ok(self)
    }

    /// Pan across the encounter, then enable combat on the next update.
    pub fn with_entry(mut self) -> Self {
        self.entry_remaining = ENTRY_RESUME_UPDATE;
        self
    }

    /// Handles remain valid for the life of this encounter; actor slots are never reused.
    pub fn actor_ids(&self) -> impl Iterator<Item = ActorId> + use<> {
        (0..self.actors.len()).map(|index| ActorId(index as u8))
    }
}

impl BattleResources {
    pub fn special_guard(&self, actor: ActorId) -> Option<ActionKey> {
        self.actor_setup.get(actor.index())?.special_guard
    }

    pub(crate) fn special_guard_technique(
        &self,
        actor: ActorId,
    ) -> Option<&crate::PreparedTechnique> {
        self.technique(actor, self.special_guard(actor)?)
    }
}

#[cfg(feature = "test-support")]
impl crate::Battle {
    /// Inspect a controlled actor's bound tracks in the encounter under test.
    pub fn fixture_controls(
        &self,
        actor: ActorId,
    ) -> (&ActionDefinitions, &crate::ControlDefinition) {
        (&self.prepared.actions, self.controls_for(actor))
    }

    /// Begin an observed active duration at the ready input boundary.
    pub fn restore_fixture_overlimit(&mut self, actor: ActorId, remaining: u16) -> Result<()> {
        self.actor(actor)?;
        (self.phase() == crate::BattlePhase::Combat).require("Over Limit fixture is not ready")?;
        self.actors[actor].overlimit = crate::OverLimit::active(remaining)?;
        Ok(())
    }

    /// Restore carried motion at the observed ready boundary before an action begins.
    pub fn restore_fixture_forward_speed(&mut self, actor: ActorId, speed: f32) -> Result<()> {
        self.actor(actor)?;
        (speed.is_finite()
            && (self.activity(actor) == crate::Activity::Idle
                || self.activity(actor) == crate::Activity::Defeated
                    && self.actors[actor].availability == crate::ActorAvailability::Dead))
            .require("invalid fixture movement boundary")?;
        self.actors[actor].movement.forward = speed;
        Ok(())
    }

    /// Restore observed navigation before the first simulation update.
    pub fn restore_fixture_navigation(
        &mut self,
        actor: ActorId,
        target: Option<ActorId>,
        home: Option<([f32; 3], [f32; 3])>,
    ) -> Result<()> {
        (self.update == 0).require("fixture navigation must precede updates")?;
        self.actor(actor)?;
        if let Some(target) = target {
            self.actor(target)?;
        }
        if let Some((position, offset)) = home {
            position
                .iter()
                .chain(&offset)
                .all(|value| value.is_finite())
                .require("invalid fixture formation position")?;
            // A fixed encounter anchor is not an actor's navigation destination.
            if self
                .prepared
                .defense_system
                .as_ref()
                .is_none_or(|system| system.core.enemy != actor)
            {
                let steering = &mut self.actors[actor].movement.steering;
                steering.home = position;
                steering.home_offset = offset;
            }
        }
        if let Some(target) = target {
            if self.actor(actor)?.side == self.actor(target)?.side {
                self.runtime[actor].support_target = target;
            } else {
                self.actors[actor].set_target(target);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::prelude::*;
    use crate::{
        ButtonInput, ControlInput, GuardKind,
        Side::{Enemy, Party},
        tests::{action_request, attack, base_condition, rejected, technique},
    };

    #[test]
    fn combined_roster_targets_and_advances_beyond_small_masks() -> Result<()> {
        let mut actors = [Enemy; 70];
        actors[0] = Party;
        let mut battle = prepare_actors(actors, 1).finish()?;
        let target = ActorId(69);
        battle.ledger.achievements[target].scanned = true;
        battle.ledger.achievements[ActorId(16)].scanned = true;
        battle.set_decision_target(ActorId(0), target)?;
        battle.enter_knockdown(target);
        for _ in 0..20 {
            let frame = battle.idle()?;
            observe!(format_args!("scan update {}", frame.update);
                frame.actors.len() => 70;
                frame.actors[target].scanned;
                frame.actors[ActorId(16)].scanned;
                !frame.actors[ActorId(5)].scanned;
            );
        }
        assert_eq!(battle.target(ActorId(0)), Some(target));
        assert_eq!(battle.contributor_hits(target).len(), 70);
        Ok(())
    }

    #[test]
    fn entry_animates_while_combat_waits_for_the_camera() -> Result<()> {
        let mut leader = actor(Party).at([-300., 0., 0.]).controlled(Control::Manual);
        leader.guard.recent_hurt_ticks = 200;
        let mut roster = prepare_actors([leader, actor(Enemy).at([400., 0., 0.])], 1);
        let mut model = model_definition(7, [(0, 2.), (1, 200.)]);
        model.initial.repeat = false;
        model.idle_motions = [Some(1); 2];
        roster.resources.actor_setup[FOE].model = Some(model.into());
        let mut battle = roster
            .with_entry()
            .with_camera(crate::CameraDefinition::fixture(true))?
            .finish()?;
        let mut previous_pose = None;
        for update in 1..=106_u8 {
            let previous_camera = battle.camera.as_ref().unwrap().frame();
            let frame = battle.model_step(Tick, true)?;
            let pose = (frame.models[0].clip, frame.models[0].frame);
            if update > 20 {
                assert_eq!(pose.0, 1, "finished entrance switches to idle");
                assert_ne!(Some(pose), previous_pose, "entry must keep animating");
            }
            previous_pose = Some(pose);
            if update == 70 {
                let mut paused = battle.play(Pause)?;
                let clock = paused.clock;
                battle.advance_models(&mut paused, clock, false)?;
                assert_eq!(
                    paused.models, frame.models,
                    "menu pause still freezes poses"
                );
            }
            use crate::BattlePhase::{Combat, Entry};
            observe!(format_args!("entry tick {update}");
                battle.phase() => if update <= 59 { Entry } else { Combat };
                !frame.clock.paused();
                battle.ledger.elapsed_ticks => u32::from(update);
                battle.ledger.combat_ticks => u32::from(update.saturating_sub(59));
                frame.actors[0].guard.recent_hurt_ticks => 200 - update;
            );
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
        Ok(())
    }

    const PLAYER: ActorId = ActorId(0);
    const FOE: ActorId = ActorId(1);
    const GUARD: TechniqueId = TechniqueId(34);
    const SPECIAL: ActionKey = ActionKey(7);

    fn guardian(mut owner: Actor, catalogue: u16, controlled: bool) -> Result<Battle> {
        if controlled {
            owner.control = Control::Manual;
            owner.movement.turning_disabled = true;
            owner.movement.target_direction = [1., 0., 0.];
        }
        let mut prepared = prepare_actors([owner, actor(Enemy).at([100., 0., 0.])], 0);
        let control = controlled.then(|| prepared.controls(5., attack(2)));
        let key = prepared
            .resources
            .actions
            .insert(ActionDefinition::timeline(
                2,
                2,
                [(0, crate::AttackEvent::SpecialGuard)],
            ));
        let mut row = technique(key, catalogue);
        row.player_range = [0.; 2];
        row.ai_range = [0.; 2];
        row.capabilities = crate::TechniqueCapabilities {
            family: controlled.then_some(crate::ArteFamily::Arcane),
            target: crate::TechniqueTarget::SelfTarget,
            ..Default::default()
        };
        let setup = &mut prepared.resources.actor_setup[0];
        setup.control = control;
        setup.special_guard = Some(key);
        setup.techniques.push(row);
        prepared.trained(PLAYER, &[catalogue], &[])?.finish()
    }

    fn special_battle() -> Battle {
        guardian(actor(Party), GUARD.0, true).unwrap()
    }

    // The guard button and its down edge are separate controller visits.
    fn guard(down: bool) -> ControlInput {
        ControlInput {
            stick: [0, if down { -49 } else { 0 }],
            vertical_pressed: -i8::from(down),
            guard: crate::tests::button(true),
            ..ControlInput::neutral(PLAYER)
        }
    }

    impl Battle {
        #[track_caller]
        fn check_guard(&self, active: bool, tp: u16, uses: u16) {
            let owner = &self.actors[0];
            observe!("guardian state";
                owner.guard.active => active;
                owner.tp => tp;
                self.technique_uses(PLAYER,GUARD) => Some(uses);
                !active || owner.guard.kind == GuardKind::Special;
            );
        }

        fn guard_edge(&mut self) -> Result<crate::BattleFrame> {
            self.step(guard(false).into())?;
            self.step(guard(true).into())
        }

        fn publish_threat(&mut self) -> Option<TechniqueId> {
            self.publish_special_guard_threat(
                FOE,
                PLAYER,
                crate::CastingThreat {
                    offensive: true,
                    element: Some(crate::Element::Water),
                },
            );
            self.runtime[0].special_guard_pending
        }

        fn consume_guard(&mut self, expected: bool) -> Result<()> {
            self.actors[0].control = Control::Auto;
            self.runtime[0].special_guard_pending = Some(GUARD);
            observe!("automatic guard consumption";
                self.consume_pending_special_guard(PLAYER)? => expected;
                self.runtime[0].special_guard_pending => None;
            );
            Ok(())
        }
    }

    #[test]
    fn special_guard_native_admission_pays_once_and_rejects_before_stance() -> Result<()> {
        for tp in [3, 4] {
            let mut battle = special_battle();
            battle.actors[0].tp = tp;
            let frame = battle.play(Start(0, 7, 1))?;
            if tp == 3 {
                assert!(
                    frame
                        .cues
                        .contains(&rejected(PLAYER.0, crate::Rejection::InsufficientTp))
                );
                assert!(frame.actions.is_empty());
                battle.check_guard(false, 3, 0);
            } else {
                battle.check_guard(true, 0, 1);
                battle.play(Pause)?;
                battle.play(Interrupt(frame.actions[0].0))?;
                battle.check_guard(false, 0, 1);
            }
        }
        Ok(())
    }

    #[test]
    fn special_guard_binding_accepts_a_prepared_catalogue_outside_the_initial_roster() -> Result<()>
    {
        let mut owner = actor(Party);
        owner.set_test_tp(100, 100);
        let battle = guardian(owner, 90, false)?;
        assert_eq!(battle.prepared.special_guard(PLAYER), Some(ActionKey(0)));
        assert_eq!(battle.prepared.special_guard(FOE), None);
        Ok(())
    }

    fn automatic_guardian() -> Battle {
        let mut battle = special_battle();
        battle.actors[PLAYER].control = Control::Auto;
        battle
    }

    resonance_content::scenarios! {
        automatic_special_guard_threat_is_targeted_and_policy_gated(b = automatic_guardian()) {
            {} => [
                b.publish_threat() => Some(GUARD),
                b.runtime[FOE].special_guard_pending => Some(GUARD),
            ];
            {
                for actor in &mut b.runtime {
                    actor.special_guard_pending = None;
                }
                b.actors[PLAYER].equipment.affinities[1] = crate::Affinity::Resistant;
            } => [b.publish_threat() => None];
            { *b = automatic_guardian(); } => [
                b.set_technique_enabled(PLAYER, SPECIAL, false)?,
                b.publish_threat() => None,
            ];
            {
                *b = automatic_guardian();
                b.start(action_request(0, ActionKey(0), 1))?;
            } => [b.publish_threat() => None];
            { b.interrupt_actor(PLAYER); } => [b.publish_threat() => Some(GUARD)];
        }

        special_guard_checks_activation_before_request_and_admission(
            b = special_battle(); (hp, active, requires_overlimit, automatic, manual) in [
                (50, false, false, false, false),
                (49, false, false, true, true),
                (49, false, true, false, false),
                // Auto companions keep fighting while in Over Limit.
                (49, true, true, false, true),
            ]
        ) {
            {
                let guard = &mut b.rules_mut().actor_setup[PLAYER].techniques[0];
                guard.capabilities.hp_below_percent = Some(50);
                guard.capabilities.requires_overlimit = requires_overlimit;
                let action = guard.action;
                b.actors[PLAYER].hp = hp;
                if active {
                    b.actors[PLAYER].overlimit = crate::OverLimit::active(100)?;
                }
                b.actors[PLAYER].control = Control::Auto;
                b.publish_threat();
            } => [b.special_guard_threat_pending(PLAYER) => automatic];
            { b.actors[PLAYER].control = Control::Manual; } => [
                b.start_special_guard(PLAYER, action)? => manual,
                !b.actors[PLAYER].overlimit.is_active(),
            ];
        }
    }

    #[test]
    fn automatic_special_guard_consumer_requires_learned_membership_and_unused_family() -> Result<()>
    {
        let mut battle = automatic_guardian();
        battle.runtime[PLAYER]
            .repertoire
            .training
            .as_mut()
            .unwrap()
            .forget(GUARD)?;
        battle.consume_guard(false)?;

        let mut battle = special_battle();
        assert!(battle.start_actor_command(action_request(0, SPECIAL, 0))?);
        assert!(!battle.special_guard_family_available(PLAYER));
        battle.consume_guard(false)?;
        battle.interrupt_actor(PLAYER);
        assert!(battle.special_guard_family_available(PLAYER));
        Ok(())
    }

    #[test]
    fn paralysis_interrupts_automatic_special_guard_without_spending_tp_or_counting_use()
    -> Result<()> {
        let mut battle = special_battle();
        battle.enter_player_guard(ActorId(0));
        let actor = &mut battle.actors[0];
        actor.control = Control::Auto;
        actor.guard.recovery = 15;
        actor.reaction.direction = [-1., 0., 0.];
        actor.move_and_face([1., 0., 0.]);
        actor.equipment.luck = 0;
        actor
            .conditions
            .apply_hit(crate::damage::certain_condition(Condition::Paralysis));
        for actor in &mut battle.actors {
            actor.body.collider = Some(crate::Collider::sphere(1.));
        }
        battle.runtime[0].special_guard_pending = Some(GUARD);
        let owner = &battle.actors[0];
        assert!(owner.conditions.effective().contains(Condition::Paralysis));
        let tp = owner.tp;
        battle.idle_until(60, |battle, frame| {
            assert!(frame.started_actions(PLAYER).next().is_none());
            battle.activity(PLAYER) == Activity::Hurt
        })?;
        let owner = &battle.actors[0];
        observe!("paralysis recoil";
            owner.position.iter().all(|value| value.is_finite());
            owner.tp => tp;
            battle.technique_uses(PLAYER, GUARD) => Some(0);
            battle.runtime[0].special_guard_pending => None;
        );
        Ok(())
    }

    #[test]
    fn automatic_special_guard_consumes_latch_before_strategy() -> Result<()> {
        let mut battle = special_battle();
        // A self action has no dependency on a retained opponent or approach range.
        battle.actors[0].target = Some(PLAYER);
        battle.actors[1].position[0] = 10_000.;
        battle.consume_guard(true)?;
        assert_eq!(battle.activity(PLAYER), Activity::Action);
        battle.actors[0].conditions = base_condition(Condition::Curse);
        battle.consume_guard(false)?;

        let mut battle = special_battle();
        battle.actors[0].conditions =
            crate::conditions::Conditions::equipped(Condition::ReduceItemEffect.into());
        battle.consume_guard(true)?;

        let mut battle = automatic_guardian();
        assert!(battle.set_technique_enabled(PLAYER, SPECIAL, false)?);
        battle.consume_guard(true)
    }

    crate::tests::scenario::commands! {
        assigned_special_guard_targets_self_without_approaching(
            b = special_battle(); (mode, guarding) in [
                (Control::Manual, false), (Control::Manual, true),
                (Control::SemiAuto, false), (Control::SemiAuto, true),
            ]
        ) {
            {
                b.actors[PLAYER].control = mode;
                if guarding {
                    b.step(guard(false).into())?;
                }
                let tp = b.actors[PLAYER].tp - 4;
                let input = ControlInput {
                    assigned_arte: Some(GUARD),
                    ..ControlInput::neutral(PLAYER)
                };
                let frame = b.step(input.into())?;
                let action = frame.actions.first().expect("Guardian starts").0;
            } => [b.sequence(&action).unwrap().target => PLAYER];
            {
                b.check_guard(true, tp, 1);
            } Tick => [b.actors[PLAYER].tp => tp, b.technique_uses(PLAYER, GUARD) => Some(1)];
        }

        special_guard_manual_selection_ignores_automatic_policy_disable(b = special_battle()) {
            {} => [b.set_technique_enabled(PLAYER, SPECIAL, false)?];
            {
                b.guard_edge()?;
            } Tick => [
                b.actors[PLAYER].guard.kind => GuardKind::Special,
                b.actors[PLAYER].guard.active,
                b.technique_uses(PLAYER, GUARD) => Some(1),
            ];
        }
    }

    resonance_content::scenarios! {
        setup { let mut battle = special_battle(); }
        special_guard_input_enters_action_and_cleans_up_on_finish {
            let initial_tp = battle.actors[0].tp;
            let binding = battle.prepared.special_guard(PLAYER).unwrap();
            let raw_cost = battle.prepared.actions.get(binding).unwrap().cost();
            let expected_tp =
                initial_tp - crate::tp::special_guard_debit(&battle.actors[0], raw_cost) as u16;
            battle.step(guard(false).into())?;
            let mut released = guard(true);
            released.guard = ButtonInput::default();
            let frame = battle.step(released.into())?;
            assert_eq!(frame.actors[0].activity, Activity::Idle);
            assert_eq!(battle.technique_uses(PLAYER, GUARD), Some(0));
            assert!(battle.guard_edge()?.actions.is_empty());
            battle.check_guard(false, initial_tp, 0);
            assert!(battle.play(Pause)?.actions.is_empty());
            assert_eq!(battle.actors[0].tp, initial_tp);
            battle.idle()?;
            battle.check_guard(true, expected_tp, 1);
            battle.idle_until(60, |b, _| !b.actors[0].guard.active)?;
            battle.check_guard(false, expected_tp, 1);
            assert_eq!(battle.actors[0].guard.kind, GuardKind::Normal);

            let mut interrupted = special_battle();
            interrupted.guard_edge()?;
            interrupted.interrupt_actor(PLAYER);
            assert!(interrupted.idle()?.actions.is_empty());
            interrupted.check_guard(false, initial_tp, 0);
        }

        rejected_special_guard_keeps_its_family_available_without_queuing_an_action {
            battle.step(guard(false).into())?;
            let tp = battle.actors[0].tp;
            battle.actors[0].hit_stop = 2;
            battle.trace(
                [guard(true).into(), Tick].map(|input| (input, (Activity::Guarding, true))),
                |battle, _| {
                    (
                        battle.activity(PLAYER),
                        battle.special_guard_family_available(PLAYER),
                    )
                },
            )?;
            assert_eq!(battle.actors[0].tp, tp);
        }
    }
}
