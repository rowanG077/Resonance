use super::*;
use crate::WeaponSlot;
use crate::{Battle, BattleInput, Power, Side};
use anyhow::Context;

fn definition(slot: u8, outbound_ticks: u32, direction_y: f32) -> Arc<WeaponFlightDefinition> {
    Arc::new(WeaponFlightDefinition {
        slot: WeaponSlot(slot),
        origin: [0., 70., 25.],
        outbound_ticks,
        speed: 25.,
        return_speed: 25.,
        direction_y,
        hit: HitRule {
            power: Power::Fixed(10),
            ..crate::tests::hit()
        },
        radius: 40.,
    })
}

fn battle(launch_at: u16, definition: Arc<WeaponFlightDefinition>) -> Battle {
    battle_until(launch_at, 200, definition)
}

fn battle_until(launch_at: u16, end_at: u16, definition: Arc<WeaponFlightDefinition>) -> Battle {
    let mut owner = crate::tests::actor(Side::Party);
    owner.movement.direction = [0., 0., 1.];
    owner.facing_direction = owner.movement.direction;
    let mut target = crate::tests::actor(Side::Enemy);
    target.position = [0., 0., 500.];

    let mut prepared = crate::tests::prepare_actors(vec![owner, target], 17);
    let mut action = crate::tests::action(end_at);
    let attack = crate::tests::attack_mut(&mut action);
    attack.events = vec![(launch_at, crate::AttackEvent::Throw(definition))];
    attack.recovery = 1;
    let key = prepared.resources.actions.insert(action);
    prepared.resources.actor_setup[0].techniques = vec![crate::tests::technique(key, 2)];
    prepared.finish().unwrap()
}

fn start() -> BattleInput {
    BattleInput::from(crate::ActionRequest {
        actor: ActorId(0),
        target: ActorId(1),
        action: crate::ActionKey(0),
    })
}

fn mystic_throw(end_at: u16) -> Result<Battle> {
    let mut battle = battle_until(2, end_at, definition(0, 8, 0.));
    let caps = &mut battle.prepared.actor_setup[0].techniques[0].capabilities;
    caps.family = Some(crate::ArteFamily::Finisher);
    caps.requires_overlimit = true;
    battle.actors[0].overlimit = crate::OverLimit::active(100)?;
    battle.step(start())?;
    battle.actors[1].reaction.combo_hits = 1;
    battle.actors[1].reaction.contributor_hits[0] = 1;
    Ok(battle)
}

#[test]
fn final_tick_throw_holds_the_combo_only_during_recovery() -> Result<()> {
    let mut battle = mystic_throw(2)?;
    let victim = ActorId(1);
    let key = (ActorId(0), WeaponSlot(0));
    crate::tests::step_idle(&mut battle, 2)?;
    let action = battle.weapon_flights[&key].action;
    assert_eq!(battle.action_recovery_remaining(action), Some(1));
    assert!(
        battle
            .pending_mystic_combo(victim, &Default::default())
            .is_some()
    );

    let mut interrupted = battle.clone();
    interrupted.interrupt_actor(key.0, &mut vec![]);
    assert!(interrupted.weapon_flights[&key].can_hit(victim));
    assert!(
        interrupted
            .pending_mystic_combo(victim, &Default::default())
            .is_none()
    );

    crate::tests::step_idle(&mut battle, 2)?;
    assert!(battle.sequence(&action).is_none());
    assert!(battle.weapon_flights[&key].can_hit(victim));
    assert!(
        battle
            .pending_mystic_combo(victim, &Default::default())
            .is_none()
    );
    Ok(())
}

#[test]
fn mystic_combo_waits_for_a_throw_until_it_hits_or_is_caught() -> Result<()> {
    let mut battle = mystic_throw(200)?;
    let victim = ActorId(1);
    let key = (ActorId(0), WeaponSlot(0));
    assert!(battle.weapon_flights.is_empty());
    assert!(
        battle
            .pending_mystic_combo(victim, &Default::default())
            .is_some()
    );

    crate::tests::step_idle(&mut battle, 2)?;
    assert!(battle.weapon_flights.contains_key(&key));
    assert!(
        battle
            .pending_mystic_combo(victim, &Default::default())
            .is_some()
    );
    let mut hit = battle.clone();
    hit.weapon_flights.get_mut(&key).unwrap().hit(victim);
    assert!(
        hit.pending_mystic_combo(victim, &Default::default())
            .is_none()
    );

    // An unstruck target can still be hit on the return trip.
    crate::tests::step_idle(&mut battle, 8)?;
    assert!(battle.weapon_flights[&key].age > 8);
    assert!(
        battle
            .pending_mystic_combo(victim, &Default::default())
            .is_some()
    );
    for _ in 0..100 {
        battle.step(Default::default())?;
        if battle.weapon_flights[&key].caught {
            break;
        }
    }
    assert!(battle.weapon_flights[&key].caught);
    assert!(
        battle
            .pending_mystic_combo(victim, &Default::default())
            .is_none()
    );
    Ok(())
}

#[test]
fn native_launch_point_scales_and_turns_then_returns_to_the_moving_owner() -> Result<()> {
    let mut actor = crate::tests::actor(Side::Party);
    actor.position = [10., 200., 30.];
    actor.heading = 90.;
    actor.facing_direction = [1., 0., 0.];
    actor.body.scale = 2.;
    // Horizontal coordinates are relative to the release point. Each row uses
    // the moving hand and weapon position on the first update of the return.
    for (ticks, y, height, hand, expected, catch_update) in [
        (
            14,
            0.,
            65.534,
            [-54.715, 106.271, 66.727],
            [374.890, 66.753, 1.999],
            29,
        ),
        (
            8,
            0.4,
            84.155,
            [-4.421, 150.597, 12.909],
            [203.830, 175.539, 1.880],
            16,
        ),
        (
            10,
            -0.7,
            276.127,
            [-101.053, 267.133, -29.260],
            [223.804, 116.544, -1.069],
            25,
        ),
    ] {
        let mut flight = Flight::new(definition(0, ticks, y), ActionId(1), &actor);
        assert!(Vec3::from_array(flight.position).distance(Vec3::new(60., 340., 30.)) < 0.001);
        for _ in 0..ticks {
            flight.step([0., height, 0.])?;
            assert!(!flight.caught);
        }
        flight.step(hand)?;
        assert!(Vec3::from_array(flight.position).distance(Vec3::from_array(expected)) < 0.02);
        for update in 2..=catch_update {
            let target = [hand[0] + (update - 2) as f32, hand[1], hand[2]];
            let previous = Vec3::from_array(flight.position);
            flight.step(target)?;
            let position = Vec3::from_array(flight.position);
            assert_eq!(flight.caught, update == catch_update);
            if flight.caught {
                assert!((position.distance(previous) - flight.speed).abs() < 0.01);
            }
        }
    }
    actor.facing_direction = Vec3::new(1., 0., 1.).normalize().to_array();
    for (speed, return_speed, side_step) in [(0.01, 0.01, 0.), (25., 1., 0.), (25., 100., 100.)] {
        let mut thrown = definition(0, 14, 0.);
        Arc::make_mut(&mut thrown).speed = speed;
        Arc::make_mut(&mut thrown).return_speed = return_speed;
        let mut flight = Flight::new(thrown, ActionId(1), &actor);
        for age in 0..1_200 {
            let hand = [if age == 0 { 0. } else { side_step }, 0., 0.];
            flight.step(hand)?;
            if flight.caught {
                break;
            }
        }
        assert!(
            flight.caught,
            "uncaught diagonal throw at speed {return_speed}"
        );
    }
    // A tiny weapon step can round away entirely at the hand's world position.
    let mut slow = definition(0, 1, 0.);
    let profile = Arc::make_mut(&mut slow);
    profile.speed = 1e-6;
    profile.return_speed = 1e-6;
    for (hand_height, flight_height) in [(200., 200.), (0., 5.1)] {
        let mut flight = Flight::new(slow.clone(), ActionId(1), &actor);
        for (hand_x, caught) in [(200., false), (201., false), (200., true)] {
            flight.step([hand_x, hand_height, 200.])?;
            assert_eq!(flight.position, [200., flight_height, 200.]);
            assert_eq!(flight.caught, caught, "catch at hand height {hand_height}");
        }
    }

    // At arena coordinates a turn can lose both horizontal components, or only one.
    // The below-floor hand is reachable at the same floor as the outbound weapon.
    for (hand, direction, ticks, speed, return_speed) in [
        ([200., 70., 200.], Vec3::X, 1, 1e-5, 1e-5),
        ([200., 70., 0.], Vec3::Z, 14, 1e-6, 1e-6),
        ([1100., 0., 1100.], Vec3::X, 1, 0.001, 0.00008),
    ] {
        actor.facing_direction = direction.to_array();
        let mut thrown = definition(0, ticks, 0.);
        let profile = Arc::make_mut(&mut thrown);
        profile.speed = speed;
        profile.return_speed = return_speed;
        let mut flight = Flight::new(thrown, ActionId(1), &actor);
        for _ in 0..64 {
            flight.step(hand)?;
            if flight.caught {
                break;
            }
        }
        assert!(flight.caught, "return to {hand:?}");
        assert_eq!(flight.position, [hand[0], hand[1].max(5.1), hand[2]]);
    }

    // Each individual return step rounds away on both axes at this diagonal.
    // Retaining the distance brings the weapon to the moving hand.
    let mut flight = Flight::new(slow, ActionId(1), &actor);
    flight.step([200., 70., 200.])?;
    let hand = [200.00006, 70., 199.99994];
    flight.step(hand)?;
    assert!(!flight.caught);
    assert_eq!(flight.position, [200., 70., 200.]);
    for _ in 0..128 {
        flight.step(hand)?;
        if flight.caught {
            break;
        }
    }
    assert!(flight.caught);
    assert_eq!(flight.position, hand);

    let mut immediate = Flight::new(definition(0, 0, 0.), ActionId(1), &actor);
    immediate.step([10., 50., 20.])?;
    assert!(immediate.caught);
    assert_eq!(immediate.position, [10., 50., 20.]);
    Ok(())
}

#[test]
fn a_falling_owner_releases_and_recalls_the_weapon_from_the_pre_movement_hand() -> Result<()> {
    let mut model = crate::tests::model_definition(7, [(0, 10.)]);
    let unarmed = Arc::new(model.clone());
    model.weapons.push(Arc::new(crate::WeaponDefinition::new(
        WeaponSlot(0),
        0,
        vec![crate::WeaponLayerDefinition {
            resource: crate::ResourceId(8),
            skeleton: model.skeleton.clone(),
            motions: Default::default(),
            playback: crate::WeaponPlayback::Rigid,
            secondary_motion: vec![],
            texture_animation: None,
        }],
        vec![],
    )?));
    let model = Arc::new(model);
    for (model, hand_height) in [(Some(model), 0.), (Some(unarmed), 70.), (None, 70.)] {
        let flight = definition(0, 1, 0.);
        let mut battle = battle(0, flight.clone());
        let owner = ActorId(0);
        battle.actors[0].position[1] = 100.;
        battle.actors[0].movement.vertical = -10.;
        battle.set_models(crate::tests::models(battle.actors(), [model, None])?);
        battle.throw_weapon(owner, ActionId(1), flight);
        let before = battle.actors[0].position[1];
        let frame = battle.step(Default::default())?;
        assert_ne!(before, frame.actors[0].position[1]);
        assert!(frame.weapon_flights.is_empty());
        let release = battle.weapon_flights[&(owner, WeaponSlot(0))].position;
        assert_eq!(release[1], before + hand_height);
        let mut expected = battle.weapon_flights[&(owner, WeaponSlot(0))].clone();
        let hand = if hand_height == 0. {
            frame.actors[0].position
        } else {
            frame.actors[0].local_point(expected.definition.origin)
        };
        expected.step(hand)?;

        let frame = battle.step(Default::default())?;
        assert_eq!(frame.weapon_flights[0].position, release);
        assert_eq!(
            battle.weapon_flights[&(owner, WeaponSlot(0))].position,
            expected.position
        );
    }
    Ok(())
}

#[test]
fn launched_weapon_keeps_direction_and_power_after_owner_changes() -> Result<()> {
    let mut damage = None;
    for next_power in [10, 200] {
        let mut definition = definition(0, 14, 0.);
        Arc::make_mut(&mut definition).hit.power = Power::Normal;
        let mut battle = battle(0, definition.clone());
        battle.actors[0].attack_power = 60;
        battle.actors[0].equipment.stats.slash = 200;
        battle.actors[0].facing_direction = [0., 0., -1.];
        battle.actors[1].body.collider = Some(crate::Collider::sphere(2.));
        battle.throw_weapon(ActorId(0), ActionId(1), definition);
        let launch = battle.weapon_flights[&(ActorId(0), WeaponSlot(0))].position;
        battle.actors[1].position = [launch[0], launch[1], launch[2] - 25.];
        battle.actors[0].facing_direction = [1., 0., 0.];
        battle.actors[0].attack_power = next_power;
        let mut contacts = crate::contact::Contacts::default();
        let mut cues = vec![];
        battle.advance_weapon_flights(ActorId(0), None, &mut contacts, &mut cues)?;
        contacts.resolve(&mut battle, &mut cues, &[])?;
        let hit = cues
            .iter()
            .find_map(|cue| match cue {
                crate::Cue::Hit {
                    actor: ActorId(1),
                    result,
                    ..
                } => Some(result.amount),
                _ => None,
            })
            .expect("thrown weapon hits along its launch direction");
        assert!(hit > 0);
        assert_eq!(hit, *damage.get_or_insert(hit));
    }
    Ok(())
}

#[test]
fn released_weapon_survives_interruption_stops_and_owner_death_without_artwork() -> Result<()> {
    let mut battle = battle(2, definition(0, 14, 0.));
    battle.step(start())?;
    for _ in 0..4 {
        battle.step(Default::default())?;
        if !battle.weapon_flights.is_empty() {
            break;
        }
    }
    let flight = battle
        .weapon_flights
        .get(&(ActorId(0), WeaponSlot(0)))
        .context("scheduled weapon launch did not occur")?;
    let action = flight.action;
    let age = battle.sequence(&action).unwrap().age;
    let owner = ActorId(0);
    let key = (owner, WeaponSlot(0));
    // Hit stop holds the fighter's action, while the detached weapon keeps moving.
    battle.actors[0].hit_stop = 7;
    for _ in 0..7 {
        let position = battle.weapon_flights[&key].position;
        let frame = battle.step(Default::default())?;
        assert_eq!(frame.weapon_flights[0].position, position);
        assert!(battle.weapon_flights[&key].position[2] > position[2]);
        assert_eq!(battle.sequence(&action).unwrap().age, age);
    }

    // An Hourglass holds the next flight step even with a target inside the box.
    let position = battle.weapon_flights[&key].position;
    let target_hp = battle.actors[1].hp;
    battle.actors[1].body.collider = Some(crate::Collider::sphere(2.));
    battle.actors[1].position = position;
    battle.actors[0].time_stop = 3;
    for (paused, remaining) in [(false, 2), (true, 2), (false, 1)] {
        let frame = battle.step(BattleInput {
            paused,
            ..Default::default()
        })?;
        assert_eq!(frame.weapon_flights[0].position, position);
        assert_eq!(battle.weapon_flights[&key].position, position);
        assert_eq!(frame.actors[0].time_stop, remaining);
        assert_eq!(frame.hourglass_actors.contains(owner), !paused);
        assert_eq!(frame.actors[1].hp, target_hp);
        assert!(
            !frame
                .cues
                .iter()
                .any(|cue| matches!(cue, crate::Cue::WeaponTrail { .. }))
        );
    }
    let frame = battle.step(Default::default())?;
    assert_eq!(frame.weapon_flights[0].position, position);
    assert!(
        frame
            .cues
            .iter()
            .any(|cue| matches!(cue, crate::Cue::WeaponTrail { actor, .. } if *actor == owner))
    );
    assert!(frame.actors[1].hp < target_hp);
    let position = battle.weapon_flights[&key].position;
    assert!(position[2] > frame.weapon_flights[0].position[2]);
    battle.begin_hurt(ActorId(0), 20, &mut vec![]);
    battle.step(Default::default())?;
    assert!(battle.weapon_flights[&(ActorId(0), WeaponSlot(0))].position[2] > position[2]);
    battle.actors[0].availability = crate::ActorAvailability::Dead;
    let mut cues = vec![];
    for _ in 0..100 {
        cues.clear();
        battle.advance_weapon_flights(ActorId(0), None, &mut Default::default(), &mut cues)?;
        if battle.weapon_flights.is_empty() {
            break;
        }
        assert!(cues.iter().any(|cue| matches!(
            cue,
            crate::Cue::WeaponTrail {
                actor: ActorId(0),
                slot: WeaponSlot(0),
                duration: crate::WeaponTrailDuration::RefreshAfterCountdown(30),
            }
        )));
    }
    assert!(battle.weapon_flights.is_empty());
    assert!(
        cues.is_empty(),
        "a caught weapon stops requesting trail samples"
    );
    assert!(!battle.is_diagnostic());
    Ok(())
}

#[test]
fn each_slot_hits_each_target_once_and_keeps_an_occupied_launch() -> Result<()> {
    let mut battle = battle(0, definition(0, 14, 0.));
    battle.step(start())?;
    battle.step(Default::default())?;
    let original = battle.weapon_flights[&(ActorId(0), WeaponSlot(0))].position;
    battle.throw_weapon(ActorId(0), ActionId(99), definition(0, 8, 0.4));
    assert_eq!(
        battle.weapon_flights[&(ActorId(0), WeaponSlot(0))].position,
        original
    );
    assert_ne!(
        battle.weapon_flights[&(ActorId(0), WeaponSlot(0))].action,
        ActionId(99)
    );
    battle.throw_weapon(ActorId(0), ActionId(2), definition(1, 10, -0.7));
    battle
        .weapon_flights
        .get_mut(&(ActorId(0), WeaponSlot(0)))
        .unwrap()
        .hit(ActorId(1));
    assert!(!battle.weapon_flights[&(ActorId(0), WeaponSlot(0))].can_hit(ActorId(1)));
    assert!(battle.weapon_flights[&(ActorId(0), WeaponSlot(1))].can_hit(ActorId(1)));
    assert!(battle.weapon_flights[&(ActorId(0), WeaponSlot(0))].can_hit(ActorId(2)));
    for _ in 0..3 {
        battle.advance_weapon_flights(ActorId(0), None, &mut Default::default(), &mut vec![])?;
    }
    assert!(!battle.weapon_flights[&(ActorId(0), WeaponSlot(0))].can_hit(ActorId(1)));
    Ok(())
}

#[test]
fn thrown_weapon_contacts_use_each_axis_of_the_authored_box() -> Result<()> {
    for (offset, expected) in [
        ([89., 70., 89.], true),
        ([90.01, 70., 89.], false),
        ([89., 90.01, 89.], false),
        ([89., 70., 90.01], false),
    ] {
        let mut battle = battle(100, definition(0, 14, 0.));
        let owner = ActorId(0);
        battle.step(start())?;
        let action = *battle.runtime[0].action_mut().unwrap().0;
        battle.throw_weapon(owner, action, definition(0, 14, 0.));
        let flight = &battle.weapon_flights[&(owner, WeaponSlot(0))];
        let center = flight.position;
        let mut contacts = crate::contact::Contacts::default();
        contacts.weapon(owner, flight)?;
        battle.actors[1].body.collider = Some(crate::Collider::sphere(50.));
        battle.actors[1].position = std::array::from_fn(|i| center[i] + offset[i]);
        let mut cues = Vec::new();
        contacts.resolve(&mut battle, &mut cues, &[])?;
        assert_eq!(
            cues.iter().any(|cue| matches!(cue, crate::Cue::Hit { .. })),
            expected,
            "reception point offset {offset:?}"
        );
    }
    Ok(())
}

#[test]
fn a_chained_swing_only_hits_with_markers_still_carried() -> Result<()> {
    let mut battle = battle(100, definition(0, 14, 0.));
    let owner = ActorId(0);
    let mut model = crate::tests::model_definition(7, [(0, 10.)]);
    model.skeleton.bones[0].name = "at00_right".into();
    let mut left = model.skeleton.bones[0].clone();
    left.name = "at01_left".into();
    left.parent = Some(0);
    left.bind.translation = [100., 0., 0.];
    model.skeleton.bones.push(left);
    let anchors = model.contact_anchors(
        &resonance_content::battle_action::ContactAttachments::Groups(vec![0, 1]),
    )?;
    battle.set_models(crate::tests::models(
        battle.actors(),
        [Some(Arc::new(model)), None],
    )?);
    let points = [
        battle.models().unwrap().anchor(owner, anchors[0])?,
        battle.models().unwrap().anchor(owner, anchors[1])?,
    ];
    let swing = crate::MeleeDefinition {
        volume: crate::MeleeVolume::Attached {
            anchors,
            shape: crate::HitShape::Sphere,
            radius: 2.,
            half_height: 0.,
        },
        hit: crate::tests::hit(),
        trail: None,
    };
    battle.actors[1].body.collider = Some(crate::Collider::sphere(2.));
    battle.step(start())?;
    let action = *battle.runtime[0].action_mut().unwrap().0;
    battle.throw_weapon(owner, action, definition(0, 0, 0.));
    // The carried left marker still hits. The right marker becomes eligible
    // on the update after its catch, when the hand starts a carried swing.
    for (phase, marker, advance, frozen, hits) in [
        ("airborne hand", 0, false, false, false),
        ("carried hand", 1, false, true, true),
        ("returning hand", 0, true, false, false),
        ("catch during the same swing", 0, true, true, false),
        ("new swing after the catch", 0, false, false, true),
    ] {
        if advance {
            battle.advance_weapon_flights(owner, None, &mut Default::default(), &mut vec![])?;
        }
        battle.actors[1].position = points[marker];
        let mut contacts = crate::contact::Contacts::default();
        let (_, sequence) = battle.runtime[0].action_mut().unwrap();
        if !frozen {
            sequence.melee = Some(crate::melee::Window {
                definition: Arc::new(swing.clone()),
                end_at: sequence.age + 5,
                origins: vec![],
                struck: vec![],
            });
        }
        let window = sequence.melee.as_ref().unwrap();
        if frozen {
            assert_eq!(window.origins.len(), 1);
        }
        contacts.melee_at(
            owner,
            action,
            &swing,
            &window.struck,
            frozen.then_some(&window.origins),
        )?;
        let mut cues = Vec::new();
        contacts.resolve(&mut battle, &mut cues, &[])?;
        assert_eq!(
            cues.iter().any(|cue| matches!(cue, crate::Cue::Hit { .. })),
            hits,
            "{phase}"
        );
    }
    Ok(())
}

#[test]
fn finishing_a_battle_with_a_thrown_weapon_seals_the_outcome() -> Result<()> {
    let mut battle = battle(0, definition(0, 14, 0.));
    battle.step(start())?;
    battle.step(Default::default())?;
    battle.recognize_escape(true)?;
    assert_eq!(
        battle.recognize_result(),
        Some(crate::BattleResult::Escaped)
    );
    let outcome = battle.finish_result()?.outcome.unwrap();
    assert!(battle.owns_outcome(&outcome));
    assert!(battle.weapon_flights.is_empty());
    let mut wrong = outcome.clone();
    wrong.result = crate::BattleResult::Victory;
    assert!(!battle.owns_outcome(&wrong));
    let mut other =
        crate::tests::prepared(vec![crate::tests::actor(crate::Side::Party)], 1).finish()?;
    other.recognize_escape(true)?;
    other.recognize_result();
    let foreign = other.finish_result()?.outcome.unwrap();
    assert!(!battle.owns_outcome(&foreign));
    let finished = battle.snapshot();
    assert!(battle.finish_result().is_err());
    assert!(battle.set_actor_vitals(ActorId(0), 1, 1, 0, 0).is_err());
    assert!(battle.end_overlimit(ActorId(0)).is_err());
    assert!(
        battle
            .record_technique_acquisition(ActorId(0), crate::TechniqueId(1))
            .is_err()
    );
    assert_eq!(battle.snapshot(), finished);
    assert!(battle.owns_outcome(&outcome));
    Ok(())
}
