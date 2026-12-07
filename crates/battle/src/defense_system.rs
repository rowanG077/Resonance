//! A mechanical encounter shares deployment, attachments, repair and core defeat.
#[cfg(test)]
use crate::ResourceId;
use crate::{
    ActorId, Battle, Cue, MeleeAnchor, ModelRequest, MotionBinding, Pose, PreparedBattle, Side,
};
use anyhow::{Context, Result, ensure};
use resonance_content::battle_defense_system::Definition;
#[cfg(test)]
use resonance_content::battle_defense_system::FixedMember;
use resonance_content::requirements;
use std::collections::BTreeSet;

#[cfg(test)]
mod repair_tests;

#[derive(Debug, Clone, Copy)]
pub struct DefenseArm {
    pub actor: ActorId,
    pub anchor: MeleeAnchor,
}

pub type DefenseSystemDefinition = Definition<ActorId, crate::Sound, DefenseParts>;

#[derive(Debug, Clone)]
pub struct DefenseParts {
    pub body: crate::ResourceId,
    /// Non-core actors in formation order for cancellation on defeat.
    pub components: Vec<ActorId>,
    pub arms: [DefenseArm; 4],
    pub orbits: Vec<ActorId>,
}

#[derive(Debug, Default, Clone)]
pub(crate) struct State {
    deployment_age: Option<u16>,
    attached_arms: crate::ActorSet,
    cleaned_up: bool,
    base_defense: i32,
    self_age: u32,
    repeat_delay: u32,
    orbit_ages: [u32; 2],
}

impl State {
    pub(crate) fn new(base_defense: i32) -> Self {
        Self {
            base_defense,
            ..Default::default()
        }
    }
}

impl PreparedBattle {
    pub fn with_defense_system(mut self, group: DefenseSystemDefinition) -> Result<Self> {
        requirements!("duplicate Defense System group" => self.resources.defense_system.is_none());
        group.validate_controller()?;
        let core = group.core.enemy;
        let repair = group.repair.enemy;
        let parts = &group.parts;
        let mut actors = BTreeSet::new();
        for id in std::iter::once(core).chain(parts.components.iter().copied()) {
            ensure!(actors.insert(id), "duplicate Defense System component");
            let actor = self
                .actors
                .get(id.index())
                .context("missing Defense System actor")?;
            requirements!("Defense System component is not an enemy" => actor.side == Side::Enemy);
        }
        // Claim each component once. The set cannot contain duplicate roles or orphans.
        actors.remove(&core);
        for arm in &parts.arms {
            requirements! {
                "invalid Defense System arm membership" => actors.remove(&arm.actor);
                "Defense System arm belongs to another body" =>
                    arm.anchor.resource == parts.body;
            }
        }
        requirements! {
            "invalid Defense System repair anchor" =>
                actors.remove(&repair);
            "invalid Defense System orbit membership" =>
                (1..=2).contains(&parts.orbits.len()),
                parts.orbits.iter().all(|actor| actors.remove(actor)), actors.is_empty();
        }
        let arms = parts.arms.map(|arm| arm.actor);
        self.actors[core].movement.turning_disabled = true;
        for arm in arms {
            let setup = &mut self.resources.actor_setup[arm];
            setup.target_excluded = true;
            if let Some(recovery) = &mut setup.recovery_return {
                recovery.disabled = true;
            }
            let actor = &mut self.actors[arm];
            actor.heading = group.core.heading;
            actor.movement.fixed_height = true;
        }
        for (actor, target) in self.actors.iter().zip(&mut self.targets) {
            if actor.side == Side::Party && arms.contains(target) {
                *target = core;
            }
        }
        if let Some(leader) = self
            .actors
            .iter()
            .position(|actor| actor.side == Side::Party)
        {
            self.targets[leader] = core;
            let target = self.actors[core].position;
            let actor = &mut self.actors[leader];
            let direction = crate::distance::normalize(std::array::from_fn(|axis| {
                target[axis] - actor.position[axis]
            }));
            actor.movement.direction = direction;
            crate::control::face(actor, direction, 0.);
        }
        // The party takes its bearing from the formation before the machinery is installed.
        for fixed in [group.core, group.repair] {
            let actor = &mut self.actors[fixed.enemy];
            actor.position = fixed.position;
            actor.heading = fixed.heading;
        }
        crate::steering::return_position::initialize(&mut self.actors);
        self.resources.defense_system = Some(group);
        Ok(self)
    }
}

impl Battle {
    pub(crate) fn defense_arm_waiting(&self, actor: ActorId) -> bool {
        let Some(definition) = &self.prepared.defense_system else {
            return false;
        };
        definition.parts.arms.iter().any(|arm| arm.actor == actor)
            && self
                .defense_system
                .deployment_age
                .is_none_or(|age| age < definition.deployment.ticks)
    }

    /// Run once per ordinary update, before individual enemy decisions.
    pub(crate) fn advance_defense_system(&mut self, cues: &mut Vec<Cue>) {
        self.advance_defense_system_on_clock(cues, self.phase() == crate::BattlePhase::Combat)
    }

    fn advance_defense_system_on_clock(&mut self, cues: &mut Vec<Cue>, in_combat: bool) {
        let Some(definition) = &self.prepared.defense_system else {
            return;
        };
        if self.defense_system.cleaned_up {
            return;
        }
        if !self.actors[definition.core.enemy].available() {
            for actor in definition.parts.components.clone() {
                self.cancel_actor_tasks(actor, cues);
                let component = &mut self.actors[actor];
                component.hp = 0;
                component.availability = crate::ActorAvailability::Dead;
                component.guard.active = false;
                component.time_stop = 0;
                component.hit_stop = 0;
            }
            self.defense_system.cleaned_up = true;
            return;
        }
        let repair_active = self.actors[definition.repair.enemy].available();
        let core = &mut self.actors[definition.core.enemy];
        if core.time_stop == 0 {
            core.equipment.stats.defense = if repair_active {
                self.defense_system.base_defense
            } else {
                self.defense_system.base_defense
                    / i32::from(definition.repair_cycle.defense_divisor)
                    * i32::from(definition.repair_cycle.defense_multiplier)
            };
        }
        if core.hit_stop == 0 && core.time_stop == 0 {
            if in_combat && let Some(age) = &mut self.defense_system.deployment_age {
                *age = age.saturating_add(1).min(definition.deployment.ticks);
            } else if self.defense_system.deployment_age.is_none()
                && core.hp_percent() <= i16::from(definition.deployment.hp_percent)
            {
                self.model_requests.push(ModelRequest::Play {
                    actor: definition.core.enemy,
                    motion: MotionBinding {
                        model: definition.parts.body,
                        clip: definition.deployment.clip,
                    },
                    pose: Pose::new(
                        0.,
                        definition.deployment.rate,
                        false,
                        definition.deployment.blend,
                    ),
                });
                cues.push(Cue::EffectNotice {
                    actor: definition.core.enemy,
                    text: definition.messages.deployment.clone(),
                    duration: definition.messages.duration,
                });
                self.defense_system.deployment_age = Some(0);
            }
        }
        let repair = definition.repair.enemy;
        // The repair actor owns these clocks, independently of core hit stop.
        if !in_combat || self.actors[repair].time_stop != 0 {
            return;
        }
        let cycle = definition.repair_cycle;
        let state = &mut self.defense_system;
        let dead = |id: ActorId| self.actors[id].availability == crate::ActorAvailability::Dead;
        let due = |age: &mut u32, ticks| {
            *age = age.saturating_add(1);
            if *age < ticks {
                return false;
            }
            *age = 0;
            true
        };
        let automatic = dead(repair);
        let mut revivals = [None; 2];
        let percent = if automatic {
            let delay = u32::from(cycle.self_ticks).saturating_add(state.repeat_delay);
            if !due(&mut state.self_age, delay) {
                return;
            }
            revivals[0] = Some(repair);
            state.repeat_delay = state
                .repeat_delay
                .saturating_add(u32::from(cycle.repeat_ticks));
            cycle.self_percent
        } else {
            for (i, &orbit) in definition.parts.orbits.iter().enumerate() {
                if dead(orbit) && due(&mut state.orbit_ages[i], u32::from(cycle.orbit_ticks)) {
                    revivals[i] = Some(orbit);
                }
            }
            cycle.orbit_percent
        };
        for actor in revivals.into_iter().flatten() {
            let definition = self.prepared.defense_system.as_ref().unwrap();
            let sound = Cue::sound(
                actor,
                definition.repair_sound,
                self.actors[actor].position,
                definition.repair_sound_priority,
            );
            let notice = Cue::EffectNotice {
                actor: repair,
                text: if automatic {
                    &definition.messages.automatic
                } else {
                    &definition.messages.orbit
                }
                .clone(),
                duration: definition.messages.duration,
            };
            if automatic {
                cues.extend([sound, notice]);
            } else {
                cues.extend([notice, sound]);
            }
            self.enter_revival(actor, cues);
            cues.push(self.actors[actor].recover_percent(
                actor,
                crate::RecoveryKind::Hp,
                i32::from(percent),
                true,
            ));
        }
    }

    pub(crate) fn defense_arm_positions(&self) -> Result<Option<[[f32; 3]; 4]>> {
        let Some(definition) = &self.prepared.defense_system else {
            return Ok(None);
        };
        if self.defense_system.cleaned_up || !self.actors[definition.core.enemy].available() {
            return Ok(None);
        }
        let models = self
            .models
            .as_ref()
            .context("Defense System has no model playback")?;
        let mut positions = [[0.; 3]; 4];
        for (position, arm) in positions.iter_mut().zip(definition.parts.arms) {
            if self.actors[arm.actor].available() {
                *position = models.anchor(definition.core.enemy, arm.anchor)?;
            }
        }
        Ok(Some(positions))
    }

    /// Only arms placed by the controller share the core's draw lift.
    pub(crate) fn attached_defense_core(&self, arm: ActorId) -> Option<ActorId> {
        let core = self.prepared.defense_system.as_ref()?.core.enemy;
        (self.defense_system.attached_arms.contains(arm)
            && self.actors[arm].available()
            && self.actors[core].available())
        .then_some(core)
    }

    /// Preserve fixed components and prior arm anchors after ordinary movement and pushing.
    pub(crate) fn attach_defense_arms(&mut self, positions: Option<[[f32; 3]; 4]>) {
        let Some(definition) = self.prepared.defense_system.as_ref() else {
            return;
        };
        let repair = definition.repair;
        let actor = &mut self.actors[repair.enemy];
        actor.position = repair.position;
        actor.heading = repair.heading;
        self.defense_system.attached_arms = Default::default();
        let Some(positions) = positions else {
            return;
        };
        let core = &mut self.actors[definition.core.enemy];
        core.position = core.movement.steering.home;
        core.movement.forward = 0.;
        core.movement.vertical = 0.;
        for (arm, position) in definition.parts.arms.into_iter().zip(positions) {
            if self.actors[arm.actor].available() {
                let actor = &mut self.actors[arm.actor];
                actor.position = position;
                actor.movement.vertical = 0.;
                self.defense_system.attached_arms.insert(arm.actor);
            }
        }
    }
}

#[cfg(feature = "test-support")]
impl Battle {
    /// Restore the shared phase together with the saved body poses.
    pub fn restore_fixture_defense_deployment(&mut self) -> Result<()> {
        let definition = self
            .prepared
            .defense_system
            .as_ref()
            .context("fixture has no Defense System")?;
        requirements!("fixture core is unavailable" => self.actors[definition.core.enemy].available());
        self.defense_system.deployment_age = None;
        Ok(())
    }

    /// Replay the encounter controller during the saved noncombat entry visits.
    pub fn advance_fixture_defense_deployment(
        &mut self,
        frame: &mut crate::BattleFrame,
    ) -> Result<()> {
        self.advance_defense_system_on_clock(&mut frame.cues, frame.combat_active);
        let positions = self.defense_arm_positions()?;
        self.attach_defense_arms(positions);
        for (frame_actor, actor) in frame.actors.iter_mut().zip(&self.actors) {
            frame_actor.state = actor.clone();
        }
        frame.model_requests.append(&mut self.model_requests);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::tests::{anchor, linear_track, secondary_chain};
    use crate::{
        Activity, ActorAvailability, BattleClock, ModelDefinition,
        tests::{
            actor, assert_cue, model_definition, models, prepare_actors, scenario::Step::Tick,
        },
    };
    use resonance_content::animation::multiply;
    use std::sync::Arc;

    pub(super) fn participants() -> Vec<crate::Actor> {
        std::iter::once(actor(Side::Party))
            .chain((0..8).map(|_| actor(Side::Enemy)))
            .collect()
    }

    pub(super) fn defense() -> DefenseSystemDefinition {
        let fixture = resonance_content::battle_defense_system::fixture();
        let mut group = fixture
            .try_map(
                |id| {
                    Ok::<_, anyhow::Error>(match id {
                        11 => ActorId(1),
                        14 => ActorId(6),
                        _ => unreachable!("unknown fixed member {id}"),
                    })
                },
                |sound| Ok(crate::Sound::Cue(sound)),
                |_| {
                    Ok(DefenseParts {
                        body: ResourceId(7),
                        orbits: vec![ActorId(7), ActorId(8)],
                        components: (2..9).map(ActorId).collect(),
                        arms: std::array::from_fn(|index| DefenseArm {
                            actor: ActorId(index as u8 + 2),
                            anchor: anchor(ResourceId(7), index as u16),
                        }),
                    })
                },
            )
            .unwrap();
        group.deployment.rate = 0.5;
        group.deployment.blend = 0;
        group
    }

    /// Both attachments sample the first two enemy models at the previous pose.
    pub(super) fn bind_models(
        battle: &mut Battle,
        core: ModelDefinition,
        arm: Option<ModelDefinition>,
    ) -> Result<()> {
        let mut definitions = vec![None; battle.actors().len()];
        definitions[1] = Some(Arc::new(core));
        definitions[2] = arm.map(Arc::new);
        battle.set_models(models(battle.actors(), definitions)?);
        Ok(())
    }

    fn animate_anchor(model: &mut ModelDefinition, clip: u16, start: [f32; 3], end: [f32; 3]) {
        model.skeleton.bones[0].bind.translation = start;
        let motion = model.clip_mut(clip);
        motion
            .tracks
            .push(linear_track(0, motion.duration_frames, [start, end]));
    }

    fn encounter(definition: DefenseSystemDefinition) -> Result<Battle> {
        prepare_actors(participants(), 1)
            .with_defense_system(definition)?
            .finish()
    }

    #[test]
    fn deployment_uses_prepared_health_threshold_and_duration() -> Result<()> {
        for (threshold, ticks) in [(20, 3), (80, 7)] {
            let mut definition = defense();
            let core = definition.core.enemy;
            definition.deployment.clip = 9;
            definition.deployment.ticks = ticks;
            definition.deployment.hp_percent = threshold;
            definition.deployment.rate = 0.75;
            definition.deployment.blend = 2;
            let mut battle = encounter(definition)?;
            battle.actors[core].hp = i32::from(threshold) + 1;
            let mut cues = Vec::new();
            battle.advance_defense_system_on_clock(&mut cues, true);
            assert!(battle.defense_system.deployment_age.is_none());
            battle.actors[core].hp = i32::from(threshold);
            battle.advance_defense_system_on_clock(&mut cues, true);
            assert_eq!(battle.defense_system.deployment_age, Some(0));
            assert!(battle.model_requests.iter().any(|request| matches!(request,
                ModelRequest::Play { actor, motion, pose }
                if *actor == core && motion.clip == 9 && pose.rate == 0.75 && pose.blend == 2)));
            for age in 1..=ticks {
                assert!(battle.defense_arm_waiting(ActorId(2)));
                battle.advance_defense_system_on_clock(&mut cues, true);
                assert_eq!(battle.defense_system.deployment_age, Some(age));
            }
            assert!(!battle.defense_arm_waiting(ActorId(2)));
        }
        Ok(())
    }

    #[test]
    fn fixed_components_and_deployed_arms_survive_ordinary_movement() -> Result<()> {
        let mut definition = defense();
        let core = definition.core.enemy;
        let anchor = definition.parts.arms[0].anchor;
        let FixedMember {
            enemy: repair,
            position: repair_position,
            ..
        } = definition.repair;
        let mut participants = participants();
        participants[core.index()].position = [850., 0., 0.];
        participants[core.index()].heading = -90.;
        participants[core.index()].hp = 67;
        participants[repair.index()].position = repair_position;
        for actor in &mut participants[7..] {
            actor.hp = 0;
            actor.availability = ActorAvailability::Dead;
        }
        definition.repair.heading = 27.;
        for arm in &mut definition.parts.arms {
            arm.anchor = anchor;
        }
        let prepared = prepare_actors(participants, 1)
            .with_entry_choices(&[crate::TargetPolicy::Nearest; 9])?;
        assert_eq!(prepared.targets[0], ActorId(2));
        let seed = prepared.random_seed;
        let prepared = prepared.with_defense_system(definition)?;
        resonance_content::observe!(prepared.targets[0] => core, prepared.random_seed => seed);
        #[cfg(feature = "test-support")]
        let prepared = {
            let mut prepared = prepared.configure_fixture(|actors| {
                actors[core.index()].0.position = [0.; 3];
                Ok(())
            })?;
            assert_eq!(prepared.actors[core].position, [0.; 3]);
            assert_eq!(prepared.actors[core].movement.steering.home, [850., 0., 0.]);
            prepared.actors[core].position = [850., 0., 0.];
            prepared
        };
        let mut battle = prepared.with_arena_boundary().finish()?;
        assert_eq!(battle.target(ActorId(0)), Some(core));
        for policy in [crate::TargetPolicy::Nearest, crate::TargetPolicy::Spread] {
            assert!(matches!(
                battle.decision_target(ActorId(0), policy)?,
                Some(target) if target == core || target == repair
            ));
        }
        let mut model = model_definition(7, [(0, 30.), (32, 60.)]);
        model.sole_points = Some(Arc::from([(0, [0., 0., -405.])]));
        // Deployment moves the anchor; attachments retain the completed prior pose.
        animate_anchor(&mut model, 32, [185., 0., 400.], [245., 0., 400.]);
        bind_models(&mut battle, model, Some(model_definition(8, [(0, 30.)])))?;
        let assert_unattached = |battle: &mut Battle| -> Result<()> {
            let mut frame = battle.snapshot();
            battle.advance_models(&mut frame, BattleClock::Held, false)?;
            assert_eq!(frame.models[1].grounded_host, None);
            assert_eq!(frame.models[1].world[3][1], frame.actors[2].position[1]);
            Ok(())
        };
        assert_unattached(&mut battle)?;
        for update in 0..123 {
            if update == 1 {
                battle.actors[core].hp = 66;
            }
            for actor in &mut battle.actors[core.index()..=repair.index()] {
                actor.movement.direction = [1., 0., 0.];
                actor.movement.forward = 5.;
            }
            for arm in &mut battle.actors[2..6] {
                arm.movement.vertical = -74.;
                arm.movement.gravity = -1.;
                arm.heading = 45.;
            }
            battle.actors[repair].heading = 45.;
            let expected = battle.models().unwrap().anchor(core, anchor)?;
            let mut frame = battle.idle()?;
            let fixed = &frame.actors[core];
            assert_eq!(fixed.position, [850., 0., 0.]);
            assert_eq!(fixed.heading, -90.);
            assert_eq!(fixed.movement.forward, 0.);
            let unit = &frame.actors[repair];
            resonance_content::observe!(unit.position => repair_position, unit.heading => 27.);
            for arm in &frame.actors[2..6] {
                assert_eq!(arm.position, expected);
                assert_eq!(arm.heading, 45.);
                assert_eq!(arm.movement.vertical, 0.);
            }
            battle.advance_models(&mut frame, BattleClock::Running, true)?;
            assert_eq!(frame.models[0].clip, if update == 0 { 0 } else { 32 });
            let lift = frame.models[0].sole_lift;
            assert!((lift - 5.).abs() < 0.001);
            let mut drawn = crate::model::world_at(&frame.actors[2], expected);
            drawn[3][1] += lift;
            assert_eq!(frame.models[1].world, drawn);
            assert_eq!(battle.defense_arm_waiting(ActorId(2)), update <= 120);
            for arm in (2..6).map(ActorId) {
                assert!(!battle.target_available(ActorId(0), arm));
            }
        }
        for actor in [ActorId(2), core] {
            battle.actors[actor].availability = ActorAvailability::Petrified;
            assert_unattached(&mut battle)?;
            battle.actors[actor].availability = ActorAvailability::Active;
        }
        // Defeating the closest helper must not redirect the party to an arm.
        battle.runtime[0].set_target(repair);
        battle.actors[repair].availability = ActorAvailability::Dead;
        battle.retarget_after_defeat(repair)?;
        resonance_content::observe!(
            battle.target(ActorId(0)) => Some(core),
            battle.decision_target(ActorId(0), crate::TargetPolicy::Spread)? => Some(core),
        );

        check_carried_creature(core, anchor)
    }

    fn check_carried_creature(core: ActorId, anchor: MeleeAnchor) -> Result<()> {
        // A carried creature inherits its host's entire pose, then moves freely
        // after that host is hurt. Its own heading and formation position do not
        // offset the attachment.
        let child = ActorId(2);
        let mut participants = [Side::Party, Side::Enemy, Side::Enemy].map(actor);
        participants[0].position = [-600., 0., 0.];
        participants[1].position = [100., 0., 0.];
        participants[2].position = [500., 0., 300.];
        participants[2].heading = 65.;
        participants[2].body.scale = 2.;
        let mut battle = prepare_actors(participants, 1)
            .with_hosted_participants(vec![crate::HostedParticipant {
                actor: child,
                host: core,
                anchor,
                release: resonance_content::battle_profile::HostedBody {
                    release_on_hurt: true,
                    release_below_half_health: false,
                    release_on_defeat: false,
                    launch_on_release: true,
                },
                released_hurt: [Some(MotionBinding {
                    model: ResourceId(8),
                    clip: 3,
                }); 2],
            }])?
            .finish()?;
        let mut host_model = model_definition(7, [(0, 30.)]);
        animate_anchor(&mut host_model, 0, [50., 0., 100.], [50., 0., 130.]);
        let mut child_model = model_definition(8, [(0, 30.), (3, 10.)]);
        child_model.add_bone("guide", 0, [8., 0., 0.]);
        let mut chain = secondary_chain(0..2, 0., 0.);
        chain.attraction = 1.;
        chain.preserve_rotation = true;
        child_model.secondary_motion.push(chain);
        bind_models(&mut battle, host_model, Some(child_model))?;
        for _ in 0..3 {
            assert!(!battle.target_available(ActorId(0), child));
            let prior_anchor = battle.models().unwrap().anchor(core, anchor)?;
            battle.actors[core].position[0] += 7.;
            battle.actors[core].heading += 15.;
            battle.actors[core].movement.vertical = 5.;
            battle.actors[child].movement.forward = 8.;
            let mut frame = battle.idle()?;
            let position = frame.actors[child].position;
            resonance_content::observe!(
                [position[0], position[2]] => [prior_anchor[0], prior_anchor[2]],
                (position[1] - prior_anchor[1] - 0.5).abs() < 0.0001,
            );
            battle.advance_models(&mut frame, BattleClock::Running, true)?;
            let host = &frame.models[0];
            assert_eq!(frame.models[1].world, multiply(host.world, host.bones[0]));
            // With full attraction, the simulated root stays at the child's drawn origin.
            let root = frame.models[1].bones[0][3];
            assert!(root[..3].iter().all(|coordinate| coordinate.abs() < 0.001));
        }
        battle.begin_hurt(core, 20, &mut Vec::new());
        let mut frame = battle.idle()?;
        assert_eq!(frame.actors[child].activity, Activity::Recovering);
        assert_eq!(frame.actors[child].movement.forward, 12.);
        assert_eq!(frame.actors[child].movement.vertical, 10.);
        assert!(battle.target_available(ActorId(0), child));
        battle.advance_models(&mut frame, BattleClock::Running, true)?;
        assert_eq!(frame.models[1].clip, 3);
        let position = frame.actors[child].position;
        let next = battle.idle()?;
        assert_ne!(next.actors[child].position, position);
        assert!(next.actors[child].position[1] > position[1]);
        let hp = battle.actors[child].hp;
        for _ in 0..60 {
            let frame = battle.model_step(Tick, true)?;
            let state = &frame.actors[child];
            resonance_content::observe!(
                state.hp => hp,
                !matches!(state.activity, Activity::KnockedDown | Activity::GettingUp),
            );
            if state.activity == Activity::Idle {
                break;
            }
        }
        assert_eq!(battle.activity(child), Activity::Idle);
        assert_eq!(battle.actors[child].position[1], 0.);
        Ok(())
    }

    #[test]
    fn core_cleanup_retires_components_without_individual_defeat_events() -> Result<()> {
        let definition = defense();
        let core = definition.core.enemy;
        let mut battle = encounter(definition)?;
        let party_hp = battle.actors[0].hp;
        battle.actors[core].availability = ActorAvailability::Dead;
        let mut cues = Vec::new();
        battle.advance_defense_system(&mut cues);
        assert!(
            battle.actors[2..]
                .iter()
                .all(|actor| actor.hp == 0 && actor.availability == ActorAvailability::Dead)
        );
        assert_cue!(not cues, Cue::Defeated { .. });
        assert_eq!(battle.actors[0].hp, party_hp);
        let first = cues.len();
        battle.advance_defense_system(&mut cues);
        assert_eq!(cues.len(), first);
        Ok(())
    }
}
