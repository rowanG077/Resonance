use super::*;
use crate::{
    Side::{Enemy, Party},
    tests::{
        actor, assert_vector_close, check_steps, contact_projectile, model_definition, models,
        prepared,
    },
};
use resonance_content::battle_projectile::ProjectileTurn;

impl ProjectileFrame {
    pub(crate) fn fixture(position: [f32; 3], heading: f32) -> Self {
        Self {
            id: ProjectileId(1),
            owner: ActorId(0),
            target: ActorId(1),
            position,
            velocity: [0.; 3],
            heading,
            age: 0,
            contact_active: false,
            disarmed: false,
            shadow: None,
        }
    }
}

impl Projectile {
    pub(super) fn fixture(
        definition: Arc<ProjectileDefinition>,
        position: [f32; 3],
        heading: f32,
        actors: usize,
    ) -> Self {
        Self::new(
            definition,
            ActionId(1),
            ProjectileFrame::fixture(position, heading),
            actors,
        )
    }

    pub(super) fn fly(&mut self, ticks: u32) -> Result<()> {
        for _ in 0..ticks {
            self.step()?;
        }
        Ok(())
    }

    #[track_caller]
    pub(super) fn assert_disarmed(&self) {
        assert!(self.frame.disarmed);
        assert!(!self.frame.contact_active);
    }

    #[track_caller]
    pub(super) fn assert_effect(&mut self, expected: EffectAppearance) {
        let effects = self.effects();
        assert_eq!(effects.len(), 1);
        assert_eq!(effects[0].appearance, expected);
        assert_eq!(effects[0].origin, self.frame.position);
    }

    fn travel(&mut self) -> Result<f32> {
        let before = self.frame.position;
        self.step()?;
        Ok(crate::distance::length(std::array::from_fn(|i| {
            self.frame.position[i] - before[i]
        })))
    }

    pub(super) fn initialize_seeded(&mut self, seed: u64) -> Result<Vec<Cue>> {
        let mut random = crate::Random::new(seed);
        let mut cues = Vec::new();
        self.initialize(&mut cues, |_, _| Ok(random.next_u16()), None)?;
        Ok(cues)
    }
}

#[track_caller]
pub(super) fn assert_vector_within(actual: [f32; 3], expected: [f32; 3], tolerance: f32) {
    for (actual, expected) in actual.into_iter().zip(expected) {
        assert!(
            (actual - expected).abs() < tolerance,
            "{actual} != {expected}"
        );
    }
}

fn instance(velocity: [f32; 3], motion: ProjectileMotion) -> Projectile {
    let definition = ProjectileDefinition {
        velocity,
        motion,
        ..Default::default()
    };
    Projectile::fixture(definition.into(), [0., 5., 0.], 0., 3)
}

fn guided(
    velocity: [f32; 3],
    speed: f32,
    blend: f32,
    start: u32,
    end: Option<u32>,
    planar: bool,
) -> Projectile {
    let steering = ProjectileSteering {
        blend,
        start,
        end,
        planar,
    };
    instance(
        velocity,
        ProjectileMotion {
            speed: Some(speed),
            steering: Some(steering),
            ..Default::default()
        },
    )
}

fn turns(turn: ProjectileTurn, world_direction: bool, unlimited_range: bool) -> Projectile {
    let motion = ProjectileMotion {
        world_direction,
        turn: Some(turn),
        unlimited_range,
        speed: Some(15.),
        ..Default::default()
    };
    let mut shot = instance([0., 0., 1.], motion);
    shot.frame.heading = 90.;
    shot
}

#[test]
fn contact_floor_requires_a_melee_follow_up() -> Result<()> {
    use crate::{AttackEvent, HammerProjectile, PreparedAttack, ProjectileShot};

    let mut shot = contact_projectile(false, true);
    shot.motion.origin = ProjectileOrigin::ContactFloor;
    let shot = Arc::new(shot);
    let mut attack = PreparedAttack::new(1);
    attack
        .events
        .push((0, AttackEvent::projectile(Arc::clone(&shot))));
    attack.validate()?;
    for event in [
        AttackEvent::Projectile(Arc::clone(&shot)),
        AttackEvent::HammerProjectile(Arc::new(HammerProjectile {
            fallback: Arc::clone(&shot),
            variants: vec![],
            ring: None,
        })),
        AttackEvent::ProjectileShot(Arc::new(ProjectileShot {
            definition: shot,
            offset: [0.; 3],
            heading_offset: 0.,
            scatter: None,
        })),
    ] {
        attack.events[0].1 = event;
        let error = attack.validate().unwrap_err().to_string();
        assert!(error.contains("contact_floor"), "{error}");
    }
    Ok(())
}

fn emit_offset(battle: &mut crate::Battle, motion: ProjectileMotion) -> Result<ProjectileId> {
    let definition = ProjectileDefinition {
        velocity: [0., -5., 5.],
        offset: [0., -10., 10.],
        motion,
        ..Default::default()
    };
    definition.validate()?;
    battle.emit(
        Arc::new(definition),
        ActionId(1),
        ActorId(0),
        ActorId(1),
        battle.actors[0].position,
    )
}

#[test]
fn floor_origin_preserves_airborne_owner_horizontal_placement_and_offset() -> Result<()> {
    for (origin, height) in [
        (ProjectileOrigin::Actor, 110.),
        (ProjectileOrigin::ActorFloor, -10.),
    ] {
        let mut owner = actor(Party);
        owner.position = [100., 120., 50.];
        owner.heading = -90.;
        let mut battle = prepared(vec![owner, actor(Enemy)], 1).finish()?;
        let id = emit_offset(
            &mut battle,
            ProjectileMotion {
                origin,
                ..Default::default()
            },
        )?;
        let shot = &battle.projectiles[&id];
        assert_vector_close(shot.frame.position, [90., height, 50.], 0.0001);
        assert_vector_close(shot.velocity, [-5., -5., 0.], 0.0001);
    }
    Ok(())
}

#[test]
fn launch_policy_samples_target_or_bones_once_and_retains_actor_offset() -> Result<()> {
    use resonance_content::animation::{Bone, Transform};
    let bone_direction = Some(ProjectileBoneDirection { from: 0, to: 1 });
    for (origin, bone_direction, expected) in [
        (ProjectileOrigin::Actor, None, [90., -10., 50.]),
        (ProjectileOrigin::TargetFloor, None, [290., -10., -40.]),
        (ProjectileOrigin::Bone(1), None, [90., 30., 70.]),
        (ProjectileOrigin::Bone(1), bone_direction, [90., 30., 70.]),
        (ProjectileOrigin::Actor, bone_direction, [90., -10., 50.]),
    ] {
        let mut owner = actor(Party);
        owner.position = [100., 0., 50.];
        owner.heading = -90.;
        owner.body.scale = 2.;
        let mut target = actor(Enemy);
        target.position = [300., 80., -40.];
        let mut battle = prepared(vec![owner, target], 1).finish()?;
        let mut body = model_definition(7, [(0, 30.)]);
        body.skeleton.bones.push(Bone {
            name: "tip".into(),
            parent: Some(0),
            parent_transform: None,
            shadow_bounds: true,
            bind: Transform {
                translation: [10., 0., 20.],
                ..Default::default()
            },
        });
        battle.set_models(models(battle.actors(), [Some(Arc::new(body)), None])?);
        let id = emit_offset(
            &mut battle,
            ProjectileMotion {
                origin,
                bone_direction,
                speed: Some(30.),
                ..Default::default()
            },
        )?;
        let projectile = &battle.projectiles[&id];
        assert_vector_within(projectile.frame.position, expected, 0.0001);
        let direction = projectile.velocity;
        let expected_direction = if bone_direction.is_some() {
            [0., 0.8944272, 0.4472136]
        } else {
            [-5., -5., 0.]
        };
        assert_vector_within(direction, expected_direction, 0.0001);
        battle.actors[0].position = [-1000., 0., 0.];
        battle.actors[1].position = [900., 0., 900.];
        let mut frame = battle.publish(Vec::new());
        battle.advance_models(&mut frame, crate::BattleClock::Running, false)?;
        let projectile = battle.projectiles.get_mut(&id).unwrap();
        let position = projectile.frame.position;
        projectile.step()?;
        assert_eq!(projectile.velocity, direction);
        assert_eq!(
            projectile.frame.position,
            std::array::from_fn(|i| position[i] + direction[i] * 30.)
        );
    }
    Ok(())
}

#[test]
fn velocity_reset_runs_after_motion_without_stopping_acceleration() -> Result<()> {
    let mut projectile = instance(
        [4., 0., 0.],
        ProjectileMotion {
            world_direction: true,
            face_velocity: true,
            velocity_reset: Some(ProjectileVelocityReset {
                age: 2,
                acceleration_scale: 0.25,
            }),
            ..Default::default()
        },
    );
    projectile.frame.heading = 180.;
    projectile.acceleration = [2., 0., 0.];
    projectile.initialize_seeded(0)?;
    check_steps(
        &mut projectile,
        [
            (3, ([18., 5., 0.], [0.5, 0., 0.])),
            (1, ([18.5, 5., 0.], [2.5, 0., 0.])),
        ],
        |shot, &steps| {
            shot.fly(steps)?;
            if steps == 3 {
                assert_eq!(shot.frame.heading, 90.);
                assert!(shot.frame.contact_active && !shot.retiring);
            }
            Ok((shot.frame.position, shot.velocity))
        },
    )?;
    Ok(())
}

#[test]
fn turning_shots_respect_world_direction_and_optional_spread_rotation() -> Result<()> {
    let turn: ProjectileTurn =
        serde_json::from_str(r#"{"ticks":30,"braking":0.5,"acceleration":0.75}"#)?;
    assert!(!turn.rotate_spread);
    for (world_direction, rotate_spread, expected) in [
        (true, false, [0., 0., 1.]),
        (true, true, [0., 0., 1.]),
        (false, false, [1., 0., 0.]),
        (false, true, [0., 0., -1.]),
    ] {
        let mut projectile = turns(
            ProjectileTurn {
                rotate_spread,
                ..turn
            },
            world_direction,
            false,
        );
        projectile.initialize(&mut Vec::new(), |_, _| unreachable!(), None)?;
        assert_vector_close(projectile.frame.velocity, expected, 0.0001);
    }
    Ok(())
}

#[test]
fn water_blade_brakes_then_turns_once_and_accelerates_beyond_the_arena() -> Result<()> {
    let turn = ProjectileTurn {
        ticks: 30,
        braking: 0.5,
        acceleration: 0.75,
        rotate_spread: true,
    };
    let mut projectile = turns(turn, false, true);
    projectile.frame.position = [-700., 0., 0.];
    Arc::make_mut(&mut projectile.definition).offset = [0., 35., 0.];
    projectile.initialize_seeded(0)?;
    projectile.target_point = [1200., 100., 0.];
    projectile.fly(30)?;
    assert!((projectile.frame.position[0] + 700.).abs() < 0.001);
    assert!((projectile.frame.position[2] + 232.5).abs() < 0.001);
    assert_eq!(projectile.frame.position[1], 35.);
    let heading = projectile.velocity;
    projectile.target_point = [-1200., 0., 0.];
    assert!((projectile.travel()? - 0.5).abs() < 0.001);
    assert_eq!(projectile.velocity, heading);
    projectile.fly(89)?;
    assert!(projectile.frame.position[0] > 2200.);
    assert!(!projectile.retiring);

    let mut motion = projectile.definition.motion.clone();
    let turn = motion.turn.as_mut().unwrap();
    turn.ticks = 2;
    turn.braking = 3.;
    turn.acceleration = 2.;
    let mut edited = instance([0., 0., 1.], motion);
    edited.target_point = [100., 0., 27.];
    edited.fly(4)?;
    assert_eq!(edited.frame.position, [26., 5., 27.]);
    let definition = Arc::make_mut(&mut edited.definition);
    definition.validate()?;
    definition.motion.turn.as_mut().unwrap().ticks = 0;
    assert!(definition.validate().is_err());
    Ok(())
}

#[test]
fn homing_flight_steers_only_during_its_window_and_expires_at_its_lifetime() -> Result<()> {
    let mut projectile = guided([1., 0., 0.], 2., 0.25, 2, Some(6), false);
    Arc::get_mut(&mut projectile.definition).unwrap().lifetime = Some(12);
    projectile.target_point = [50., 25., 50.];
    projectile.initialize_seeded(1)?;
    for age in 0..=12 {
        let direction = projectile.velocity;
        assert!((projectile.travel()? - 2.).abs() < 0.00001, "age {age}");
        assert!(projectile.frame.position.iter().all(|v| v.is_finite()));
        if (2..6).contains(&age) {
            assert!(projectile.velocity[1] > direction[1]);
            assert!(projectile.velocity[2] > direction[2]);
        } else {
            assert_eq!(projectile.velocity, direction);
        }
        assert_eq!(projectile.retiring, age == 12);
    }
    assert!(projectile.frame.position[1] > 5. && projectile.frame.position[2] > 0.);
    Ok(())
}

#[test]
fn extrapolating_steering_preserves_observed_guardian_transitions() -> Result<()> {
    for (position, velocity, next_position, next_velocity) in [
        (
            [-164.4708, 133.07022, -124.24034],
            [0.; 3],
            [-164.4708, 133.07022, -124.24034],
            [0.79792905, 0., 0.60275126],
        ),
        (
            [-154.89658, 133.07022, -117.00611],
            [0.8185776, 0., 0.57439584],
            [-151.62227, 133.07022, -114.70853],
            [-0.32153502, 0., 0.9468977],
        ),
    ] {
        let mut projectile = guided(velocity, 4., 90., 0, None, true);
        projectile.definition.validate()?;
        projectile.frame.position = position;
        projectile.target_point = [0., 80., 0.];
        projectile.initialize_seeded(0)?;
        projectile.step()?;
        assert_vector_within(projectile.frame.position, next_position, 0.00002);
        assert_vector_within(projectile.velocity, next_velocity, 0.00002);
    }
    Ok(())
}

#[test]
fn feather_trajectory_matches_the_observed_launch_turn_and_ground_exit() -> Result<()> {
    let mut projectile = guided([-0.3, -0.2, 0.5], 30., 0.1, 0, Some(30), false);
    projectile.frame.position = [-500., 240., 0.];
    projectile.frame.heading = 90.00002;
    projectile.target_point = [-126.93901, 50., 45.05799];
    let cues = projectile.initialize_seeded(0)?;
    let launch_direction = cues
        .iter()
        .find_map(|cue| match cue {
            Cue::ProjectileStarted { velocity, .. } => Some(*velocity),
            _ => None,
        })
        .unwrap();
    assert_vector_within(launch_direction, [0.5, -0.2, 0.3], 0.000001);
    // Observed positions after 1, 2, 10 and 23 movements, including the turn past the target.
    let anchors = [
        (1, [-485., 234., 8.999994]),
        (2, [-460.03058, 223.54453, 21.931]),
        (10, [-251.61644, 126.721504, 87.97628]),
        (23, [50.626827, -62.1069, -28.518032]),
    ];
    let mut moved = 0;
    for (at, expected) in anchors {
        projectile.fly(at - moved)?;
        moved = at;
        if at == 1 {
            assert_ne!(projectile.frame.velocity, launch_direction);
            assert_vector_within(
                projectile.frame.velocity,
                [0.832314, -0.348516, 0.431034],
                0.00001,
            );
        }
        for (actual, expected) in projectile.frame.position.into_iter().zip(expected) {
            assert!(
                (actual - expected).abs() < 0.002,
                "movement {at}: {actual} != {expected}"
            );
        }
    }
    assert!(projectile.retiring);
    let direction = [1., 0., 0.];
    for (offset, blend) in [([0.; 3], 0.1), ([-1., 0., 0.], 0.5)] {
        assert_eq!(steer_velocity(direction, offset, blend, false), direction);
    }
    Ok(())
}

#[test]
fn hit_limits_count_contacts_independently_of_cooldown_and_never_reset() {
    for cooldown in [0, 2] {
        for limit in [0, 1, 3] {
            let mut contact = contact_projectile(false, true).contact.unwrap();
            contact.hit.element = crate::HitElement::Inherited;
            contact.cooldown = cooldown;
            contact.repeat_limit = limit;
            contact.radius = 1.;
            contact.height = 1.;
            let definition = ProjectileDefinition {
                contact: Some(contact),
                ..Default::default()
            };
            definition.validate().unwrap();
            let mut projectile = Projectile::fixture(definition.into(), [0., 5., 0.], 0., 70);
            let target = ActorId(69);
            let admitted_hits = if limit == 0 {
                u16::from(u8::MAX) + 1
            } else {
                u16::from(limit)
            };
            for _ in 0..admitted_hits {
                assert!(projectile.can_hit(target));
                projectile.hit(target, false);
                if cooldown != 0 {
                    assert!(!projectile.can_hit(target));
                    for _ in 1..cooldown {
                        projectile.step().unwrap();
                        assert!(!projectile.can_hit(target));
                    }
                    projectile.step().unwrap();
                }
                assert!(
                    projectile.can_hit(ActorId(2)),
                    "hit budget leaked between targets"
                );
            }
            for _ in 0..=u16::from(u8::MAX) + 1 {
                projectile.step().unwrap();
                assert!(!projectile.retiring);
                assert_eq!(projectile.can_hit(target), limit == 0);
            }
        }
    }
}
