use super::tests::assert_vector_within;
use super::*;
use crate::{
    Control, Side,
    tests::{
        actor, assert_cue, contact_projectile, prepare_actors,
        scenario::Step::{Pause, Tick},
    },
};

fn definition(bounce: bool, ricochet: bool) -> Arc<ProjectileDefinition> {
    let mut contact = contact_projectile(false, true).contact.unwrap();
    contact.hit.element = crate::HitElement::Inherited;
    contact.cooldown = 30;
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

#[test]
fn floor_response_bounces_or_holds_the_aimed_landing_point() {
    let mut projectile = instance(true, false);
    let ground = EffectAppearance {
        resource: crate::ResourceId(1),
        member: 3,
    };
    Arc::make_mut(&mut projectile.definition).effects.ground = Some(ground);
    projectile.frame.position = [1., 0.5, 2.];
    projectile.velocity = [3., -1., 4.];
    projectile.step().unwrap();
    assert_eq!(projectile.frame.position, [4., 0., 6.]);
    assert!((projectile.velocity[1] - 0.9).abs() < 0.000001);
    assert!(projectile.frame.contact_active);
    assert!(!projectile.frame.disarmed);
    projectile.assert_effect(ground);
    let mut bounced_again = false;
    for _ in 0..12 {
        projectile.step().unwrap();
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
    lance.initialize_seeded(1).unwrap();
    assert_vector_within(
        lance.velocity,
        [0.58556193, -0.5605664, -0.5855617],
        0.000001,
    );
    lance.fly(9).unwrap();
    let landing = lance.frame.position;
    assert_eq!(landing[1], 0.);
    assert!((landing[0] + 212.60623).abs() < 0.0001);
    assert_eq!(lance.velocity, [0.; 3]);
    assert!(!lance.retiring);
    for _ in 0..=60 {
        if lance.retiring {
            break;
        }
        lance.step().unwrap();
        assert_eq!(lance.frame.position, landing);
    }
    assert!(lance.retiring);
}

#[test]
fn floor_ricochet_preserves_forward_direction_until_above_ground() -> Result<()> {
    let mut projectile = instance(false, true);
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
    assert_eq!(projectile.acceleration, [0., -0.3, 0.]);
    assert!(projectile.ricocheted);
    projectile.assert_disarmed();
    let rebound = projectile.velocity;
    projectile.hit(ActorId(1), false);
    advance(&mut projectile, -0.869247, rebound, true)?;
    advance(
        &mut projectile,
        8.130753,
        [rebound[0], 8.7, rebound[2]],
        false,
    )?;
    projectile.assert_disarmed();
    Ok(())
}

#[test]
fn contact_response_disarms_once_on_the_next_update() {
    let trail = EffectAppearance {
        resource: crate::ResourceId(1),
        member: 6,
    };
    use crate::GuardResult::{Blocked, Broken, None};
    let block = |first, special| Blocked { first, special };
    for (ricochet, guard, clash) in [
        (true, None, false),
        (true, None, true),
        (false, None, false),
        (false, block(true, false), false),
        (false, block(false, true), false),
        (false, Broken, false),
        (false, None, true),
    ] {
        let mut projectile = instance(false, true);
        let definition = Arc::make_mut(&mut projectile.definition);
        let response = definition.motion.response.as_mut().unwrap();
        response.ricochet = ricochet;
        response.ricochet_on_deflect = !ricochet;
        let effects = &mut definition.effects;
        effects.rebound_projectile = ricochet.then(|| self::definition(false, false));
        effects.trail = Some((trail, 1));
        projectile.step().unwrap();
        projectile.assert_effect(trail);
        if clash {
            projectile.clash();
        } else {
            projectile.hit(ActorId(1), guard != None);
            projectile.hit(ActorId(2), false);
        }
        assert!(projectile.take_rebound_projectile().is_none());
        let position = projectile.frame.position;
        let velocity = projectile.velocity;
        projectile.step().unwrap();
        projectile.assert_effect(trail);
        assert_eq!(
            projectile.frame.position,
            std::array::from_fn(|i| position[i] + velocity[i])
        );
        if !ricochet && guard == None && !clash {
            assert!(!projectile.frame.disarmed && projectile.frame.contact_active);
            assert_eq!(projectile.velocity[2], velocity[2]);
            assert!((projectile.velocity[1] - (velocity[1] - 0.2)).abs() < 0.00001);
            // A pending conditional response protects even a non-piercing shot.
            let contact = Arc::make_mut(&mut projectile.definition)
                .contact
                .as_mut()
                .unwrap();
            contact.survives_contact = false;
        } else {
            assert_eq!(projectile.velocity[0], 0.);
            assert_eq!(projectile.velocity[1], 9.);
            assert!((projectile.velocity[2] + 2.).abs() < 0.000001);
            assert_eq!(projectile.acceleration, [0., -0.3, 0.]);
            assert!(projectile.bounce);
            projectile.assert_disarmed();
            assert!(!projectile.retiring);
            let child = projectile.take_rebound_projectile();
            assert_eq!(
                child.map(|(target, _)| target),
                (!clash && ricochet).then_some(ActorId(1))
            );
            assert!(projectile.take_rebound_projectile().is_none());
            for _ in 0..3 {
                projectile.step().unwrap();
                projectile.assert_effect(trail);
            }
            assert!(
                projectile.velocity[1] < 9.,
                "the launch impulse is applied once"
            );
        }
        for _ in 0..=40 {
            if projectile.retiring {
                break;
            }
            projectile.step().unwrap();
        }
        assert!(projectile.retiring, "response failed to retire");
        assert_eq!(
            projectile.frame.age, 40,
            "response preserves authored lifetime"
        );
    }
}

#[test]
fn contact_return_hops_toward_owner_then_departs_once() {
    let mut projectile = instance(false, false);
    let definition = Arc::make_mut(&mut projectile.definition);
    definition.motion.departure = Some(ProjectileDeparture {
        return_speed: 4.,
        jump_speed: 10.,
        ground_speed: 12.,
        ground_reference: [1., 0.],
    });
    definition.acceleration = [0., -1., 0.];
    definition.validate().unwrap();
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
        projectile.step().unwrap();
        projectile.assert_disarmed();
        assert!(
            !projectile.can_hit(ActorId(2)),
            "return cannot hit another actor"
        );
        assert_vector_within(projectile.velocity, expected, 0.00001);
        projectile.target_point = [1000.; 3];
        projectile.step().unwrap();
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
        projectile.step().unwrap();
        assert_eq!(projectile.frame.position[1], 0.);
        assert_vector_within(projectile.velocity, expected, 0.00002);
        let direction = projectile.velocity;
        projectile.step().unwrap();
        assert_eq!(projectile.velocity, [direction[0], -1., direction[2]]);
        assert_eq!(projectile.frame.position[1], 0.);
        projectile.assert_disarmed();
    }
}

#[test]
fn subthreshold_planar_velocity_is_scaled_without_normalization() {
    let mut projectile = instance(false, true);
    projectile.velocity = [0.05, 0., 0.];
    projectile.acceleration = [0.; 3];
    projectile.hit(ActorId(1), false);
    projectile.step().unwrap();
    assert_eq!(projectile.velocity, [-0.1, 9., 0.]);
}

#[test]
fn inactive_contact_feedback_is_retained_until_an_active_visit() {
    let mut projectile = instance(false, true);
    Arc::get_mut(&mut projectile.definition).unwrap().active = Some([3, 4]);
    projectile.hit(ActorId(1), false);
    for _ in 1..3 {
        projectile.step().unwrap();
        assert!(!projectile.frame.disarmed);
    }
    projectile.step().unwrap();
    assert!(projectile.frame.disarmed);
}

#[test]
fn menu_pause_defers_pending_ricochet_until_resume() -> Result<()> {
    let mut owner = actor(Side::Party);
    owner.control = Control::Manual;
    let mut target = actor(Side::Enemy);
    target.control = Control::Manual;
    target.position[0] = 1000.;
    let mut battle = prepare_actors(vec![owner, target], 1).finish()?;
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
    assert_eq!(frame.projectiles.len(), 1);
    assert!(battle.projectiles[&ProjectileId(1)].frame.disarmed);
    let mut expected = crate::Random::new(random_before);
    expected.next_u16();
    assert_eq!(battle.random_state(), expected.state());
    assert!(frame.cues.contains(&Cue::ProjectileRebound {
        projectile: ProjectileId(1),
        first: true,
        pitch: None
    }));
    let after_ricochet = frame.projectiles;
    let paused = battle.play(Pause)?;
    assert_eq!(paused.projectiles, after_ricochet);
    assert_eq!(battle.random_state(), expected.state());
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
