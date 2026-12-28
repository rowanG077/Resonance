//! A mechanical encounter shares deployment, attachments, repair and core defeat.
#[cfg(test)]
use crate::ResourceId;
use crate::{
    ActorId, Battle, Cue, MeleeAnchor, ModelRequest, MotionBinding, Pose, PreparedBattle, Side,
};
use anyhow::{Context, Result, ensure};
use resonance_content::battle_defense_system::{Messages, RepairCycle};
use std::collections::BTreeSet;

#[cfg(test)]
mod repair_tests;

#[derive(Debug, Clone, Copy)]
pub struct DefenseArm {
    pub actor: ActorId,
    pub anchor: MeleeAnchor,
}

#[derive(Debug, Clone)]
pub struct DefenseSystemDefinition {
    pub core: ActorId,
    pub core_position: [f32; 3],
    pub core_heading: f32,
    /// Repair unit and its fixed arena position.
    pub repair: (ActorId, [f32; 3]),
    pub repair_heading: f32,
    pub orbits: Vec<ActorId>,
    pub repair_cycle: RepairCycle,
    pub repair_sound: crate::Sound,
    pub repair_sound_priority: u8,
    pub messages: Messages,
    pub components: Vec<ActorId>,
    pub arms: [DefenseArm; 4],
    pub deployment: MotionBinding,
    pub deployment_ticks: u16,
    pub deployment_hp_percent: u8,
    pub deployment_pose: Pose,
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
    pub fn with_defense_system(mut self, definition: DefenseSystemDefinition) -> Result<Self> {
        ensure!(
            self.resources.defense_system.is_none(),
            "duplicate Defense System group"
        );
        definition.repair_cycle.validate()?;
        definition.messages.validate()?;
        ensure!(
            definition.deployment_ticks > 0
                && (1..=100).contains(&definition.deployment_hp_percent)
                && definition.deployment_pose.rate.is_finite()
                && definition.deployment_pose.rate > 0.,
            "empty Defense System deployment"
        );
        let mut actors = BTreeSet::new();
        for id in std::iter::once(definition.core).chain(definition.components.iter().copied()) {
            ensure!(actors.insert(id), "duplicate Defense System component");
            let actor = self
                .actors
                .get(id.index())
                .context("missing Defense System actor")?;
            ensure!(
                actor.side == Side::Enemy,
                "Defense System component is not an enemy"
            );
        }
        ensure!(
            definition
                .core_position
                .iter()
                .all(|value| value.is_finite())
                && definition.core_heading.is_finite(),
            "invalid Defense System core anchor"
        );
        let mut arms = BTreeSet::new();
        for arm in &definition.arms {
            ensure!(
                arms.insert(arm.actor) && definition.components.contains(&arm.actor),
                "invalid Defense System arm membership"
            );
            ensure!(
                arm.anchor.resource == definition.deployment.model,
                "Defense System arm belongs to another body"
            );
        }
        let (repair, position) = definition.repair;
        ensure!(
            definition.components.contains(&repair)
                && !arms.contains(&repair)
                && position.iter().all(|value| value.is_finite())
                && definition.repair_heading.is_finite(),
            "invalid Defense System repair anchor"
        );
        let mut orbits = BTreeSet::new();
        ensure!(
            (1..=2).contains(&definition.orbits.len())
                && definition.components.len() == 5 + definition.orbits.len()
                && definition.orbits.iter().all(|&actor| {
                    orbits.insert(actor)
                        && definition.components.contains(&actor)
                        && actor != repair
                        && !arms.contains(&actor)
                }),
            "invalid Defense System orbit membership"
        );
        self.actors[definition.core.index()]
            .movement
            .turning_disabled = true;
        for arm in &definition.arms {
            self.resources.actor_setup[arm.actor.index()].target_excluded = true;
            let actor = &mut self.actors[arm.actor.index()];
            actor.heading = definition.core_heading;
            actor.movement.fixed_height = true;
            if let Some(recovery) =
                &mut self.resources.actor_setup[arm.actor.index()].recovery_return
            {
                recovery.disabled = true;
            }
        }
        for (actor, target) in self.actors.iter().zip(&mut self.targets) {
            if actor.side == Side::Party && arms.contains(target) {
                *target = definition.core;
            }
        }
        if let Some(leader) = self
            .actors
            .iter()
            .position(|actor| actor.side == Side::Party)
        {
            self.targets[leader] = definition.core;
            let target = self.actors[definition.core.index()].position;
            let actor = &mut self.actors[leader];
            let direction = crate::distance::normalize(std::array::from_fn(|axis| {
                target[axis] - actor.position[axis]
            }));
            actor.movement.direction = direction;
            crate::control::face(actor, direction, 0.);
        }
        // The party takes its bearing from the formation before the machinery is installed.
        let core = &mut self.actors[definition.core.index()];
        core.position = definition.core_position;
        core.heading = definition.core_heading;
        let repair_actor = &mut self.actors[repair.index()];
        repair_actor.position = position;
        repair_actor.heading = definition.repair_heading;
        crate::steering::return_position::initialize(&mut self.actors);
        self.resources.defense_system = Some(definition);
        Ok(self)
    }
}

impl Battle {
    pub(crate) fn defense_arm_waiting(&self, actor: ActorId) -> bool {
        let Some(definition) = &self.prepared.defense_system else {
            return false;
        };
        definition.arms.iter().any(|arm| arm.actor == actor)
            && self
                .defense_system
                .deployment_age
                .is_none_or(|age| age < definition.deployment_ticks)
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
        if !self.actors[definition.core.index()].available() {
            for actor in definition.components.clone() {
                self.release_capture_links(actor);
                self.cancel_pending_item(actor);
                self.clear_technique_command(actor);
                self.interrupt_actor(actor, cues);
                let component = &mut self.actors[actor.index()];
                component.hp = 0;
                component.availability = crate::ActorAvailability::Dead;
                component.guard.active = false;
                component.time_stop = 0;
                component.hit_stop = 0;
            }
            self.defense_system.cleaned_up = true;
            return;
        }
        let repair_active = self.actors[definition.repair.0.index()].available();
        let core = &mut self.actors[definition.core.index()];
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
                *age = age.saturating_add(1).min(definition.deployment_ticks);
            } else if self.defense_system.deployment_age.is_none()
                && core.hp_percent() <= i16::from(definition.deployment_hp_percent)
            {
                self.model_requests.push(ModelRequest::Play {
                    actor: definition.core,
                    motion: definition.deployment,
                    pose: definition.deployment_pose,
                });
                cues.push(Cue::EffectNotice {
                    actor: definition.core,
                    text: definition.messages.deployment.clone(),
                    duration: definition.messages.duration,
                });
                self.defense_system.deployment_age = Some(0);
            }
        }
        if in_combat {
            self.advance_defense_repairs(cues);
        }
    }

    fn advance_defense_repairs(&mut self, cues: &mut Vec<Cue>) {
        let definition = self.prepared.defense_system.as_ref().unwrap();
        let repair = definition.repair.0;
        // The repair actor owns these clocks, independently of core hit stop.
        if self.actors[repair.index()].time_stop != 0 {
            return;
        }
        let cycle = definition.repair_cycle;
        let state = &mut self.defense_system;
        let mut revivals = [None; 2];
        if self.actors[repair.index()].availability == crate::ActorAvailability::Dead {
            state.self_age = state.self_age.saturating_add(1);
            if state.self_age >= u32::from(cycle.self_ticks).saturating_add(state.repeat_delay) {
                revivals[0] = Some((repair, cycle.self_percent, true));
                state.repeat_delay = state
                    .repeat_delay
                    .saturating_add(u32::from(cycle.repeat_ticks));
                state.self_age = 0;
            }
        } else {
            for (index, &orbit) in definition.orbits.iter().enumerate() {
                if self.actors[orbit.index()].availability == crate::ActorAvailability::Dead {
                    state.orbit_ages[index] = state.orbit_ages[index].saturating_add(1);
                    if state.orbit_ages[index] >= u32::from(cycle.orbit_ticks) {
                        revivals[index] = Some((orbit, cycle.orbit_percent, false));
                        state.orbit_ages[index] = 0;
                    }
                }
            }
        }
        for (actor, percent, automatic) in revivals.into_iter().flatten() {
            let definition = self.prepared.defense_system.as_ref().unwrap();
            let sound = Cue::Sound {
                actor,
                sound: definition.repair_sound,
                position: self.actors[actor.index()].position,
                priority: definition.repair_sound_priority,
            };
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
            cues.push(self.actors[actor.index()].recover_percent(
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
        if self.defense_system.cleaned_up || !self.actors[definition.core.index()].available() {
            return Ok(None);
        }
        let models = self
            .models
            .as_ref()
            .context("Defense System has no model playback")?;
        let mut positions = [[0.; 3]; 4];
        for (position, arm) in positions.iter_mut().zip(definition.arms) {
            if self.actors[arm.actor.index()].available() {
                *position = models.anchor(definition.core, arm.anchor)?;
            }
        }
        Ok(Some(positions))
    }

    /// Only arms placed by the controller share the core's draw lift.
    pub(crate) fn attached_defense_arms(&self, core: ActorId) -> impl Iterator<Item = ActorId> {
        self.prepared
            .defense_system
            .iter()
            .filter(move |system| system.core == core && self.actors[core.index()].available())
            .flat_map(|system| &system.arms)
            .map(|arm| arm.actor)
            .filter(move |&actor| {
                self.defense_system.attached_arms.contains(actor)
                    && self.actors[actor.index()].available()
            })
    }

    /// Preserve fixed components and prior arm anchors after ordinary movement and pushing.
    pub(crate) fn attach_defense_arms(&mut self, positions: Option<[[f32; 3]; 4]>) {
        let Some(definition) = self.prepared.defense_system.as_ref() else {
            return;
        };
        let (repair, position) = definition.repair;
        let actor = &mut self.actors[repair.index()];
        actor.position = position;
        actor.heading = definition.repair_heading;
        self.defense_system.attached_arms = Default::default();
        let Some(positions) = positions else {
            return;
        };
        let core = &mut self.actors[definition.core.index()];
        core.position = core.movement.steering.home;
        core.movement.forward = 0.;
        core.movement.vertical = 0.;
        for (arm, position) in definition.arms.into_iter().zip(positions) {
            if self.actors[arm.actor.index()].available() {
                let actor = &mut self.actors[arm.actor.index()];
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
        ensure!(
            self.actors[definition.core.index()].available(),
            "fixture core is unavailable"
        );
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

    fn cycle() -> RepairCycle {
        RepairCycle {
            self_ticks: 1500,
            repeat_ticks: 120,
            orbit_ticks: 900,
            self_percent: 100,
            orbit_percent: 75,
            defense_divisor: 4,
            defense_multiplier: 3,
        }
    }

    fn messages() -> Messages {
        Messages {
            automatic: "Auto Repair".into(),
            orbit: "Repair".into(),
            deployment: "Alert".into(),
            duration: 90,
        }
    }

    #[test]
    fn deployment_uses_prepared_health_threshold_and_duration() -> Result<()> {
        for (threshold, ticks) in [(20, 3), (80, 7)] {
            let core = ActorId(1);
            let participants = std::iter::once(crate::tests::actor(Side::Party))
                .chain((0..8).map(|_| crate::tests::actor(Side::Enemy)))
                .map(|actor| (actor, Default::default()))
                .collect();
            let definition = DefenseSystemDefinition {
                core,
                core_position: [850., 0., 0.],
                core_heading: -90.,
                repair: (ActorId(6), [200., 0., 0.]),
                repair_heading: -90.,
                orbits: vec![ActorId(7), ActorId(8)],
                repair_cycle: cycle(),
                repair_sound: crate::Sound::Cue(104),
                repair_sound_priority: 2,
                messages: messages(),
                components: (2..9).map(ActorId).collect(),
                arms: std::array::from_fn(|index| DefenseArm {
                    actor: ActorId(index as u8 + 2),
                    anchor: MeleeAnchor {
                        group: None,
                        resource: ResourceId(7),
                        bone: index as u16,
                    },
                }),
                deployment: MotionBinding {
                    model: ResourceId(7),
                    clip: 9,
                },
                deployment_ticks: ticks,
                deployment_hp_percent: threshold,
                deployment_pose: Pose {
                    rate: 0.75,
                    blend: 2,
                    ..Default::default()
                },
            };
            let mut battle = PreparedBattle::new(participants, Default::default(), 1)?
                .with_defense_system(definition)?
                .finish()?;
            battle.actors[core.index()].hp = i32::from(threshold) + 1;
            let mut cues = Vec::new();
            battle.advance_defense_system_on_clock(&mut cues, true);
            assert!(battle.defense_system.deployment_age.is_none());
            battle.actors[core.index()].hp = i32::from(threshold);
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
        let core = ActorId(1);
        let mut participants: Vec<_> = std::iter::once(crate::tests::actor(Side::Party))
            .chain((0..8).map(|_| crate::tests::actor(Side::Enemy)))
            .map(|actor| (actor, Default::default()))
            .collect();
        participants[core.index()].0.position = [850., 0., 0.];
        participants[core.index()].0.heading = -90.;
        participants[core.index()].0.hp = 67;
        let anchor = MeleeAnchor {
            group: None,
            resource: ResourceId(7),
            bone: 0,
        };
        let repair = ActorId(6);
        let repair_position = [200., 0., 0.];
        participants[repair.index()].0.position = repair_position;
        for (actor, _) in &mut participants[7..] {
            actor.hp = 0;
            actor.availability = crate::ActorAvailability::Dead;
        }
        let definition = DefenseSystemDefinition {
            core,
            core_position: [850., 0., 0.],
            core_heading: -90.,
            repair: (repair, repair_position),
            repair_heading: 27.,
            orbits: vec![ActorId(7), ActorId(8)],
            repair_cycle: cycle(),
            repair_sound: crate::Sound::Cue(104),
            repair_sound_priority: 2,
            messages: messages(),
            components: (2..9).map(ActorId).collect(),
            arms: std::array::from_fn(|index| DefenseArm {
                actor: ActorId(index as u8 + 2),
                anchor,
            }),
            deployment: MotionBinding {
                model: ResourceId(7),
                clip: 32,
            },
            deployment_ticks: 120,
            deployment_hp_percent: 66,
            deployment_pose: Pose {
                rate: 0.5,
                blend: 0,
                ..Default::default()
            },
        };
        let prepared = PreparedBattle::new(participants, Default::default(), 1)?
            .with_entry_choices(
                (0..9)
                    .map(|actor| crate::EntryChoice {
                        actor: ActorId(actor),
                        strategy: crate::TargetPolicy::Nearest,
                    })
                    .collect(),
            )?;
        assert_eq!(prepared.targets[0], ActorId(2));
        let seed = prepared.random_seed;
        let prepared = prepared.with_defense_system(definition)?;
        assert_eq!(prepared.targets[0], core);
        assert_eq!(prepared.random_seed, seed);
        #[cfg(feature = "test-support")]
        let prepared = {
            let mut prepared = prepared.configure_fixture(|actors| {
                actors[core.index()].0.position = [0.; 3];
                Ok(())
            })?;
            assert_eq!(prepared.actors[core.index()].position, [0.; 3]);
            assert_eq!(
                prepared.actors[core.index()].movement.steering.home,
                [850., 0., 0.]
            );
            prepared.actors[core.index()].position = [850., 0., 0.];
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
        let mut model = crate::tests::model_definition(7, [(0, 30.), (32, 60.)]);
        model.skeleton.bones[0].bind.translation = [185., 0., 400.];
        model.sole_points = Some(std::sync::Arc::from([(0, [0., 0., -405.])]));
        // Deployment moves the anchor; attachments retain the completed prior pose.
        std::sync::Arc::make_mut(model.motions.get_mut(&32).unwrap())
            .tracks
            .push(resonance_content::animation::Track {
                bone: 0,
                nodes: vec![std::sync::Arc::new(
                    resonance_content::animation::NodeTrack {
                        visibility: None,
                        bind: resonance_content::animation::Transform::default(),
                        translation: Some(resonance_content::animation::Channel {
                            times: (vec![0., 60.])
                                .into_iter()
                                .map(|frame| frame / 30.)
                                .collect(),
                            interpolation: resonance_content::animation::Interpolation::Linear,
                            values: vec![[185., 0., 400.], [245., 0., 400.]],
                        }),
                        rotation: None,
                        scale: None,
                    },
                )],
            });
        let arm = crate::tests::model_definition(8, [(0, 30.)]);
        battle.set_models(crate::Models::new(
            battle.actors(),
            vec![
                None,
                Some(std::sync::Arc::new(model)),
                Some(std::sync::Arc::new(arm)),
                None,
                None,
                None,
                None,
                None,
                None,
            ],
            Default::default(),
            resonance_content::diagnostics::Diagnostics::new(true),
        )?);
        let assert_unattached = |battle: &mut Battle| -> Result<()> {
            let mut frame = battle.snapshot();
            battle.advance_models(&mut frame, crate::BattleClock::Held, false)?;
            assert_eq!(frame.models[1].grounded_host, None);
            assert_eq!(frame.models[1].world[3][1], frame.actors[2].position[1]);
            Ok(())
        };
        assert_unattached(&mut battle)?;
        for update in 0..123 {
            if update == 1 {
                battle.actors[core.index()].hp = 66;
            }
            battle.actors[core.index()].movement.direction = [1., 0., 0.];
            battle.actors[core.index()].movement.forward = 5.;
            for arm in &mut battle.actors[2..6] {
                arm.movement.direction = [1., 0., 0.];
                arm.movement.forward = 5.;
                arm.movement.vertical = -74.;
                arm.movement.gravity = -1.;
                arm.heading = 45.;
            }
            let unit = &mut battle.actors[repair.index()];
            unit.movement.direction = [1., 0., 0.];
            unit.movement.forward = 5.;
            unit.heading = 45.;
            let expected = battle.models().unwrap().anchor(core, anchor)?;
            let mut frame = battle.step(crate::BattleInput::default())?;
            assert_eq!(frame.actors[core.index()].position, [850., 0., 0.]);
            assert_eq!(frame.actors[core.index()].heading, -90.);
            assert_eq!(frame.actors[core.index()].movement.forward, 0.);
            assert_eq!(frame.actors[repair.index()].position, repair_position);
            assert_eq!(frame.actors[repair.index()].heading, 27.);
            for arm in &frame.actors[2..6] {
                assert_eq!(arm.position, expected);
                assert_eq!(arm.heading, 45.);
                assert_eq!(arm.movement.vertical, 0.);
            }
            battle.advance_models(&mut frame, crate::BattleClock::Running, true)?;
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
            battle.actors[actor.index()].availability = crate::ActorAvailability::Petrified;
            assert_unattached(&mut battle)?;
            battle.actors[actor.index()].availability = crate::ActorAvailability::Active;
        }
        // Defeating the closest helper must not redirect the party to an arm.
        battle.runtime[0].set_target(repair);
        battle.actors[repair.index()].availability = crate::ActorAvailability::Dead;
        battle.retarget_after_defeat(repair)?;
        assert_eq!(battle.target(ActorId(0)), Some(core));
        assert_eq!(
            battle.decision_target(ActorId(0), crate::TargetPolicy::Spread)?,
            Some(core)
        );

        // A carried creature inherits its host's entire pose, then moves freely
        // after that host is hurt. Its own heading and formation position do not
        // offset the attachment.
        let child = ActorId(2);
        let mut participants: Vec<_> = [Side::Party, Side::Enemy, Side::Enemy]
            .into_iter()
            .map(|side| (crate::tests::actor(side), Default::default()))
            .collect();
        participants[0].0.position = [-600., 0., 0.];
        participants[1].0.position = [100., 0., 0.];
        participants[2].0.position = [500., 0., 300.];
        participants[2].0.heading = 65.;
        participants[2].0.body.scale = 2.;
        let mut battle = PreparedBattle::new(participants, Default::default(), 1)?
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
        let mut host_model = crate::tests::model_definition(7, [(0, 30.)]);
        host_model.skeleton.bones[0].bind.translation = [50., 0., 100.];
        std::sync::Arc::make_mut(host_model.motions.get_mut(&0).unwrap())
            .tracks
            .push(resonance_content::animation::Track {
                bone: 0,
                nodes: vec![std::sync::Arc::new(
                    resonance_content::animation::NodeTrack {
                        visibility: None,
                        bind: resonance_content::animation::Transform::default(),
                        translation: Some(resonance_content::animation::Channel {
                            times: (vec![0., 30.])
                                .into_iter()
                                .map(|frame| frame / 30.)
                                .collect(),
                            interpolation: resonance_content::animation::Interpolation::Linear,
                            values: vec![[50., 0., 100.], [50., 0., 130.]],
                        }),
                        rotation: None,
                        scale: None,
                    },
                )],
            });
        let mut child_model = crate::tests::model_definition(8, [(0, 30.), (3, 10.)]);
        let mut guide = child_model.skeleton.bones[0].clone();
        guide.name = "guide".into();
        guide.parent = Some(0);
        guide.bind.translation = [8., 0., 0.];
        child_model.skeleton.bones.push(guide);
        child_model
            .secondary_motion
            .push(resonance_content::secondary_motion::Chain {
                joints: (0..2)
                    .map(|node| resonance_content::secondary_motion::Joint {
                        node,
                        gravity: 0.,
                        damping: 0.,
                    })
                    .collect(),
                attraction: 1.,
                preserve_rotation: true,
                rotation_locks: [false; 2],
                collision_plane: None,
            });
        battle.set_models(crate::Models::new(
            battle.actors(),
            vec![
                None,
                Some(std::sync::Arc::new(host_model)),
                Some(std::sync::Arc::new(child_model)),
            ],
            Default::default(),
            resonance_content::diagnostics::Diagnostics::new(true),
        )?);
        for _ in 0..3 {
            assert!(!battle.target_available(ActorId(0), child));
            let prior_anchor = battle.models().unwrap().anchor(core, anchor)?;
            battle.actors[core.index()].position[0] += 7.;
            battle.actors[core.index()].heading += 15.;
            battle.actors[core.index()].movement.vertical = 5.;
            battle.actors[child.index()].movement.forward = 8.;
            let mut frame = battle.step(crate::BattleInput::default())?;
            let position = frame.actors[child.index()].position;
            assert_eq!(
                [position[0], position[2]],
                [prior_anchor[0], prior_anchor[2]]
            );
            assert!((position[1] - prior_anchor[1] - 0.5).abs() < 0.0001);
            battle.advance_models(&mut frame, crate::BattleClock::Running, true)?;
            let host = &frame.models[0];
            assert_eq!(
                frame.models[1].world,
                resonance_content::animation::multiply(host.world, host.bones[0])
            );
            // With full attraction, the simulated root stays at the child's drawn origin.
            let root = frame.models[1].bones[0][3];
            assert!(root[..3].iter().all(|coordinate| coordinate.abs() < 0.001));
        }
        battle.begin_hurt(core, 20, &mut Vec::new());
        let mut frame = battle.step(crate::BattleInput::default())?;
        assert_eq!(
            frame.actors[child.index()].activity,
            crate::Activity::Recovering
        );
        assert_eq!(frame.actors[child.index()].movement.forward, 12.);
        assert_eq!(frame.actors[child.index()].movement.vertical, 10.);
        assert!(battle.target_available(ActorId(0), child));
        battle.advance_models(&mut frame, crate::BattleClock::Running, true)?;
        assert_eq!(frame.models[1].clip, 3);
        let position = frame.actors[child.index()].position;
        let next = battle.step(crate::BattleInput::default())?;
        assert_ne!(next.actors[child.index()].position, position);
        assert!(next.actors[child.index()].position[1] > position[1]);
        let hp = battle.actors[child.index()].hp;
        for _ in 0..60 {
            let mut frame = battle.step(crate::BattleInput::default())?;
            battle.advance_models(&mut frame, crate::BattleClock::Running, true)?;
            assert_eq!(frame.actors[child.index()].hp, hp);
            assert!(!matches!(
                frame.actors[child.index()].activity,
                crate::Activity::KnockedDown | crate::Activity::GettingUp
            ));
            if frame.actors[child.index()].activity == crate::Activity::Idle {
                break;
            }
        }
        assert_eq!(battle.activity(child), crate::Activity::Idle);
        assert_eq!(battle.actors[child.index()].position[1], 0.);
        Ok(())
    }

    #[test]
    fn core_cleanup_retires_components_without_individual_defeat_events() -> Result<()> {
        let core = ActorId(1);
        let participants = std::iter::once(crate::tests::actor(Side::Party))
            .chain((0..8).map(|_| crate::tests::actor(Side::Enemy)))
            .map(|actor| (actor, Default::default()))
            .collect();
        let definition = DefenseSystemDefinition {
            core,
            core_position: [850., 0., 0.],
            core_heading: -90.,
            repair: (ActorId(6), [200., 0., 0.]),
            repair_heading: -90.,
            orbits: vec![ActorId(7), ActorId(8)],
            repair_cycle: cycle(),
            repair_sound: crate::Sound::Cue(104),
            repair_sound_priority: 2,
            messages: messages(),
            components: (2..9).map(ActorId).collect(),
            arms: std::array::from_fn(|index| DefenseArm {
                actor: ActorId(index as u8 + 2),
                anchor: MeleeAnchor {
                    group: None,
                    resource: ResourceId(7),
                    bone: index as u16,
                },
            }),
            deployment: MotionBinding {
                model: ResourceId(7),
                clip: 32,
            },
            deployment_ticks: 120,
            deployment_hp_percent: 66,
            deployment_pose: Pose {
                rate: 0.5,
                blend: 0,
                ..Default::default()
            },
        };
        let mut battle = PreparedBattle::new(participants, Default::default(), 1)?
            .with_defense_system(definition)?
            .finish()?;
        let party_hp = battle.actors[0].hp;
        battle.actors[core.index()].availability = crate::ActorAvailability::Dead;
        let mut cues = Vec::new();
        battle.advance_defense_system(&mut cues);
        assert!(
            battle.actors[2..]
                .iter()
                .all(|actor| actor.hp == 0 && actor.availability == crate::ActorAvailability::Dead)
        );
        assert!(!cues.iter().any(|cue| matches!(cue, Cue::Defeated { .. })));
        assert_eq!(battle.actors[0].hp, party_hp);
        let first = cues.len();
        battle.advance_defense_system(&mut cues);
        assert_eq!(cues.len(), first);
        Ok(())
    }
}
