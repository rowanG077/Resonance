use super::tests::assert_vector_within;
use super::*;
use crate::{
    Control::Manual,
    Side::{Enemy, Party},
    tests::{
        assert_cue, contact_projectile,
        scenario::Step::{Pause, Tick},
        scenario::formation,
    },
};
use resonance_content::observe;

fn definition(bounce: bool, ricochet: bool) -> Arc<ProjectileDefinition> {
    let mut contact = contact_projectile(false, true).contact.unwrap();
    contact.hit.element = crate::HitElement::Inherited;
    contact.hit.cooldown = 30;
    contact.radius = 20.;
    contact.height = 20.;
    contact.shape = crate::HitShape::Box;
    Arc::new(ProjectileDefinition {
        lifetime: Some(40),
        velocity: [0., 5., 8.],
        acceleration: [0., -0.2, 0.],
        offset: [0., 75., 155.],
        clamp_ground: true,
        motion: ProjectileMotion {
            response: (bounce || ricochet).then_some(ProjectileResponse {
                bounce,
                ricochet,
                ricochet_on_deflect: false,
                ground_ricochet: false,
                restitution: 0.75,
            }),
            ..Default::default()
        },
        contact: Some(contact),
        ..Default::default()
    })
}

fn instance(bounce: bool, ricochet: bool) -> Projectile {
    let mut projectile = Projectile::fixture(definition(bounce, ricochet), [0., 100., 0.], 0., 3);
    projectile.age = 1;
    projectile
}

impl Projectile {
    #[track_caller]
    fn until_retired(&mut self, observe: impl Fn(&Projectile)) -> Result<()> {
        let lifetime = self.definition.lifetime.unwrap();
        for _ in 0..=lifetime {
            if self.retiring {
                break;
            }
            self.step()?;
            observe(self);
        }
        assert!(
            self.retiring,
            "projectile outlived its {lifetime} tick lifetime"
        );
        Ok(())
    }

    fn trace_effect(&mut self, ticks: u32, appearance: EffectAppearance) -> Result<()> {
        for _ in 0..ticks {
            self.step()?;
            self.assert_effect(appearance);
        }
        Ok(())
    }
}

#[test]
fn floor_response_bounces_or_holds_the_aimed_landing_point() -> Result<()> {
    let mut projectile = instance(true, false);
    let ground = EffectAppearance::fixture(1, 3);
    Arc::make_mut(&mut projectile.definition).effects.ground = Some(ground);
    projectile.frame.position = [1., 0.5, 2.];
    projectile.velocity = [3., -1., 4.];
    projectile.trace_effect(1, ground)?;
    observe!("first bounce";
        projectile.frame.position => [4., 0., 6.];
        (projectile.velocity[1] - 0.9).abs() < 0.000001;
        projectile.frame.contact_active;
        !projectile.frame.disarmed;
    );
    let mut bounced_again = false;
    for _ in 0..12 {
        projectile.step()?;
        bounced_again |= projectile.frame.position[1] == 0.;
        assert!(projectile.effects().is_empty());
    }
    assert!(bounced_again);

    let mut lance = instance(false, false);
    let definition = Arc::make_mut(&mut lance.definition);
    definition.lifetime = Some(60);
    definition.velocity = [0.; 3];
    definition.acceleration = [0.; 3];
    definition.offset = [0.; 3];
    definition.motion = ProjectileMotion {
        aim_at_target: true,
        stop_on_ground: true,
        speed: Some(60.),
        ..Default::default()
    };
    lance.acceleration = [0.; 3];
    lance.frame.position = [-528.80975, 300., 229.80965];
    lance.frame.heading = -90.;
    lance.target_point = [-299., 80., 0.];
    lance.initialize_seeded(1)?;
    assert_vector_within(
        lance.velocity,
        [0.58556193, -0.5605664, -0.5855617],
        0.000001,
    );
    lance.fly(9)?;
    let landing = lance.frame.position;
    assert_eq!(landing[1], 0.);
    assert!((landing[0] + 212.60623).abs() < 0.0001);
    assert_eq!(lance.velocity, [0.; 3]);
    assert!(!lance.retiring);
    lance.until_retired(|shot| assert_eq!(shot.frame.position, landing))
}

resonance_content::scenarios! {
    setup { let mut projectile = instance(false, true); }

    floor_ricochet_preserves_forward_direction_until_above_ground {
        let definition = Arc::make_mut(&mut projectile.definition);
        definition.clamp_ground = false;
        definition.motion.response.as_mut().unwrap().ground_ricochet = true;
        definition.effects.spin_on_rebound = true;
        projectile.frame.position = [-173.961_75, 4.630753, 129.388_69];
        projectile.velocity = [-13., -14.5, 3.099995];
        projectile.acceleration = [0.; 3];
        let advance = |shot: &mut Projectile, height: f32, velocity, ground: bool| -> Result<()> {
            shot.step()?;
            assert!(
                (shot.frame.position[1] - height).abs() < 0.00001,
                "height {height}"
            );
            assert_vector_within(shot.velocity, velocity, 0.00001);
            if ground {
                assert!(!shot.bounce);
            }
            assert_eq!(shot.take_rebound(), ground.then_some(Rebound::Ground));
            Ok(())
        };
        advance(&mut projectile, -9.869247, [-1.945452, 9., 0.463915], true)?;
        observe!(projectile.acceleration => [0., -0.3, 0.], projectile.ricocheted);
        projectile.assert_disarmed();
        let rebound = projectile.velocity;
        projectile.hit(ActorId(1), false);
        advance(&mut projectile, -0.869247, rebound, true)?;
        advance(&mut projectile, 8.130753, [rebound[0], 8.7, rebound[2]], false)?;
        projectile.assert_disarmed();
    }

    subthreshold_planar_velocity_is_scaled_without_normalization {
        projectile.velocity = [0.05, 0., 0.];
        projectile.acceleration = [0.; 3];
        projectile.hit(ActorId(1), false);
        projectile.step()?;
    } => [projectile.velocity => [-0.1, 9., 0.]];

    inactive_contact_feedback_is_retained_until_an_active_visit {
        Arc::get_mut(&mut projectile.definition).unwrap().active = Some([3, 4]);
        projectile.hit(ActorId(1), false);
        for _ in 1..3 {
            projectile.step()?;
            assert!(!projectile.frame.disarmed);
        }
        projectile.step()?;
    } => [projectile.frame.disarmed];

    contact_response_disarms_once_on_the_next_update(
        (ricochet, guard, clash) in contact_cases()
    ) {
        let trail = EffectAppearance::fixture(1, 6);
        let definition = Arc::make_mut(&mut projectile.definition);
        let response = definition.motion.response.as_mut().unwrap();
        response.ricochet = ricochet;
        response.ricochet_on_deflect = !ricochet;
        let effects = &mut definition.effects;
        effects.rebound_projectile = ricochet.then(|| self::definition(false, false));
        effects.trail = Some((trail, 1));
        projectile.trace_effect(1, trail)?;
        let guarded = guard != crate::GuardResult::None;
        if clash {
            projectile.clash();
        } else {
            projectile.hit(ActorId(1), guarded);
            projectile.hit(ActorId(2), false);
        }
        assert!(projectile.take_rebound_projectile().is_none());
        let position = projectile.frame.position;
        let velocity = projectile.velocity;
        projectile.trace_effect(1, trail)?;
        observe!(projectile.frame.position => std::array::from_fn(|i| position[i] + velocity[i]));
        if !ricochet && !guarded && !clash {
            observe!("unguarded";
                !projectile.frame.disarmed && projectile.frame.contact_active;
                projectile.velocity[2] => velocity[2];
                (projectile.velocity[1] - (velocity[1] - 0.2)).abs() < 0.00001;
            );
            // A pending conditional response protects even a non-piercing shot.
            let definition = Arc::make_mut(&mut projectile.definition);
            definition.contact.as_mut().unwrap().survives_contact = false;
        } else {
            projectile.assert_disarmed();
            let child = projectile.take_rebound_projectile();
            observe!("rebound";
                projectile.velocity[0] => 0.;
                projectile.velocity[1] => 9.;
                (projectile.velocity[2] + 2.).abs() < 0.000001;
                projectile.acceleration => [0., -0.3, 0.];
                projectile.bounce;
                !projectile.retiring;
                child.map(|(target, _)| target) => (!clash && ricochet).then_some(ActorId(1));
                projectile.take_rebound_projectile().is_none();
            );
            projectile.trace_effect(3, trail)?;
            assert!(projectile.velocity[1] < 9., "the launch impulse is applied once");
        }
        projectile.until_retired(|_| {})?;
    } => [projectile.frame.age => 40];
}

fn contact_cases() -> [(bool, crate::GuardResult, bool); 7] {
    use crate::GuardResult::{Blocked, Broken, None};
    let block = |first, special| Blocked { first, special };
    [
        (true, None, false),
        (true, None, true),
        (false, None, false),
        (false, block(true, false), false),
        (false, block(false, true), false),
        (false, Broken, false),
        (false, None, true),
    ]
}

#[test]
fn contact_return_hops_toward_owner_then_departs_once() -> Result<()> {
    let mut projectile = instance(false, false);
    let definition = Arc::make_mut(&mut projectile.definition);
    definition.motion.departure = Some(ProjectileDeparture {
        return_speed: 4.,
        jump_speed: 10.,
        ground_speed: 12.,
        ground_reference: [1., 0.],
    });
    definition.acceleration = [0., -1., 0.];
    definition.validate()?;
    projectile.acceleration = definition.acceleration;
    for (owner, position, expected) in [
        ([24., 900., 33.], [20., 100., 30.], [3.2, 10., 2.4]),
        ([0.; 3], [3., 100., 4.], [-2.4, 10., -3.2]),
    ] {
        projectile.frame.position = position;
        projectile.velocity = [0., -3., 0.];
        projectile.target_point = owner;
        projectile.ricocheted = false;
        projectile.frame.disarmed = false;
        projectile.hit(ActorId(1), false);
        projectile.step()?;
        projectile.assert_disarmed();
        assert!(
            !projectile.can_hit(ActorId(2)),
            "return cannot hit another actor"
        );
        assert_vector_within(projectile.velocity, expected, 0.00001);
        projectile.target_point = [1000.; 3];
        projectile.step()?;
        assert_eq!(projectile.velocity[1], 9., "the return hop runs once");
        projectile.assert_disarmed();
    }
    // Two ordinary floor contacts and one independently translated projectile.
    for (position, expected) in [
        ([-293.208_2, 0.5, -13.746511], [-0.5600735, 0., 11.986923]),
        ([-263.0494, 0.5, -34.126984], [-1.5381423, 0., 11.901013]),
        ([336.95044, 0.5, 215.87302], [6.487067, 0., -10.095441]),
    ] {
        projectile.frame.position = position;
        projectile.velocity = [0., -1., 0.];
        projectile.departed = false;
        projectile.step()?;
        assert_eq!(projectile.frame.position[1], 0.);
        assert_vector_within(projectile.velocity, expected, 0.00002);
        let direction = projectile.velocity;
        projectile.step()?;
        assert_eq!(projectile.velocity, [direction[0], -1., direction[2]]);
        assert_eq!(projectile.frame.position[1], 0.);
        projectile.assert_disarmed();
    }
    Ok(())
}

#[test]
fn menu_pause_defers_pending_ricochet_until_resume() -> Result<()> {
    let rows = [(Party, Manual, [0.; 2]), (Enemy, Manual, [1000., 0.])];
    let mut battle = formation(1, None, rows).finish()?;
    let mut projectile = instance(false, true);
    let mut child = definition(false, false);
    Arc::make_mut(&mut child).offset = [0.; 3];
    let effects = &mut Arc::make_mut(&mut projectile.definition).effects;
    effects.spin_on_rebound = true;
    effects.rebound_projectile = Some(child);
    projectile.hit(ActorId(1), false);
    battle.projectiles.insert(projectile.frame.id, projectile);
    battle.next_projectile = 2;
    let before = battle.projectiles[&ProjectileId(1)].frame.clone();
    let random_before = battle.random_state();
    battle.play(Pause)?;
    assert_eq!(battle.projectiles[&ProjectileId(1)].frame, before);
    assert_eq!(battle.random_state(), random_before);
    let frame = battle.play(Tick)?;
    observe!(frame.projectiles.len() => 1, battle.projectiles[&ProjectileId(1)].frame.disarmed);
    let mut expected = crate::Random::new(random_before);
    expected.next_u16();
    assert_eq!(battle.random_state(), expected.state());
    assert_cue!(
        frame.cues,
        Cue::ProjectileRebound {
            projectile: ProjectileId(1),
            first: true,
            pitch: None
        }
    );
    let after_ricochet = frame.projectiles;
    let paused = battle.play(Pause)?;
    observe!(paused.projectiles => after_ricochet, battle.random_state() => expected.state());
    let frame = battle.play(Tick)?;
    assert_eq!(frame.projectiles.len(), 2);
    let child = &battle.projectiles[&ProjectileId(2)];
    assert_eq!(
        child.frame.position,
        std::array::from_fn(|axis| battle.actors[1].position[axis] + [0., 5., 8.][axis]),
        "the child begins moving on the update after ricochet"
    );
    assert_cue!(
        frame.cues,
        Cue::ProjectileStarted {
            projectile: ProjectileId(2),
            ..
        }
    );
    let child_origin = child.frame.position;
    let child_velocity = child.velocity;
    let frame = battle.play(Tick)?;
    assert_eq!(frame.projectiles.len(), 2, "the child is emitted only once");
    assert_eq!(
        battle.projectiles[&ProjectileId(2)].frame.position,
        std::array::from_fn(|axis| child_origin[axis] + child_velocity[axis])
    );
    assert_eq!(battle.random_state(), expected.state());
    assert_cue!(not frame.cues, Cue::ProjectileRebound { .. } | Cue::ProjectileStarted { .. });
    Ok(())
}
