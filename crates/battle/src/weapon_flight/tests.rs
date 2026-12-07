use super::*;
use crate::{
    Battle, Cue, Power, Side, WeaponSlot,
    tests::{
        self, assert_cue, cue_values,
        scenario::Step::{Pause, Start, Tick, Wait},
    },
};
use resonance_content::observe;
use resonance_content::scenarios;

const OWNER: ActorId = ActorId(0);
const TARGET: ActorId = ActorId(1);
const RIGHT: (ActorId, WeaponSlot) = (OWNER, WeaponSlot(0));
const LEFT: (ActorId, WeaponSlot) = (OWNER, WeaponSlot(1));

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
            ..tests::hit()
        },
        radius: 40.,
    })
}

fn battle(launch_at: u16, definition: Arc<WeaponFlightDefinition>) -> Battle {
    battle_until(launch_at, 200, definition)
}

fn battle_until(launch_at: u16, end_at: u16, definition: Arc<WeaponFlightDefinition>) -> Battle {
    let mut owner = tests::actor(Side::Party);
    owner.movement.direction = [0., 0., 1.];
    owner.facing_direction = owner.movement.direction;
    let target = tests::actor(Side::Enemy).at([0., 0., 500.]);
    let mut prepared = tests::prepare_actors([owner, target], 17);
    let throw = crate::AttackEvent::Throw(definition);
    let mut action = crate::ActionDefinition::timeline(end_at, 0, [(launch_at, throw)]);
    tests::attack_mut(&mut action).recovery = 1;
    let key = prepared.resources.actions.insert(action);
    prepared.resources.actor_setup[0].techniques = vec![tests::technique(key, 2)];
    prepared.finish().unwrap()
}

impl Battle {
    pub(crate) fn mystic_pending(&self, victim: ActorId) -> bool {
        self.pending_mystic_combo(victim, &Default::default())
            .is_some()
    }
}

fn mystic_throw(end_at: u16) -> Result<Battle> {
    let mut battle = battle_until(2, end_at, definition(0, 8, 0.));
    let caps = &mut battle.prepared.actor_setup[0].techniques[0].capabilities;
    caps.family = Some(crate::ArteFamily::Finisher);
    caps.requires_overlimit = true;
    battle.actors[0].overlimit = crate::OverLimit::active(100)?;
    battle.play(Start(0, 0, 1))?;
    battle.actors[1].reaction.combo_hits = 1;
    battle.actors[1].reaction.contributor_hits[0] = 1;
    Ok(battle)
}

crate::tests::scenario::commands! {
    final_tick_throw_holds_the_combo_only_during_recovery(battle = mystic_throw(2)?) {
        {
            battle.play(Wait(2))?;
            let action = battle.weapon_flights[&RIGHT].action;
        } => [battle.action_recovery_remaining(action) => Some(1), battle.mystic_pending(TARGET)];
        {
            let mut interrupted = battle.clone();
            interrupted.interrupt_actor(OWNER, &mut vec![]);
        } => [
            interrupted.weapon_flights[&RIGHT].can_hit(TARGET),
            !interrupted.mystic_pending(TARGET),
        ];
        Wait(2) => [
            battle.sequence(&action).is_none(),
            battle.weapon_flights[&RIGHT].can_hit(TARGET),
            !battle.mystic_pending(TARGET),
        ];
    }

    mystic_combo_waits_for_a_throw_until_it_hits_or_is_caught(battle = mystic_throw(200)?) {
        {} => [battle.weapon_flights.is_empty(), battle.mystic_pending(TARGET)];
        Wait(2) =>
            [battle.weapon_flights.contains_key(&RIGHT), battle.mystic_pending(TARGET)];
        {
            let mut hit = battle.clone();
            hit.weapon_flights.get_mut(&RIGHT).unwrap().hit(TARGET);
        } => [!hit.mystic_pending(TARGET)];
        {
            // An unstruck target can still be hit on the return trip.
        } Wait(8) => [battle.weapon_flights[&RIGHT].age > 8, battle.mystic_pending(TARGET)];
        { battle.idle_until(100, |b, _| b.weapon_flights[&RIGHT].caught)?; } =>
            [!battle.mystic_pending(TARGET)];
    }
}

impl Flight {
    fn at_speed(actor: &crate::Actor, ticks: u32, speed: f32, return_speed: f32) -> Self {
        let mut thrown = definition(0, ticks, 0.);
        let profile = Arc::make_mut(&mut thrown);
        profile.speed = speed;
        profile.return_speed = return_speed;
        Flight::new(thrown, ActionId(1), actor)
    }

    #[track_caller]
    fn expect_catch(&mut self, limit: u32, hand: impl Fn(u32) -> [f32; 3]) -> Result<()> {
        for age in 0..limit {
            self.step(hand(age))?;
            if self.caught {
                return Ok(());
            }
        }
        panic!(
            "no catch in {limit} ticks at {:?}, hand {:?}",
            self.position,
            hand(limit - 1)
        );
    }
}

#[test]
fn native_launch_point_scales_and_turns_then_returns_to_the_moving_owner() -> Result<()> {
    let mut actor = tests::actor(Side::Party).at([10., 200., 30.]);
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
        let mut flight = Flight::at_speed(&actor, 14, speed, return_speed);
        flight.expect_catch(1_200, |age| [if age == 0 { 0. } else { side_step }, 0., 0.])?;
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
        let mut flight = Flight::at_speed(&actor, ticks, speed, return_speed);
        flight.expect_catch(64, |_| hand)?;
        assert_eq!(flight.position, [hand[0], hand[1].max(5.1), hand[2]]);
    }

    // Each individual return step rounds away on both axes at this diagonal.
    // Retaining the distance brings the weapon to the moving hand.
    let mut flight = Flight::new(slow, ActionId(1), &actor);
    flight.step([200., 70., 200.])?;
    let hand = [200.00006, 70., 199.99994];
    flight.step(hand)?;
    observe!(!flight.caught, flight.position => [200., 70., 200.]);
    flight.expect_catch(128, |_| hand)?;
    assert_eq!(flight.position, hand);

    let mut immediate = Flight::new(definition(0, 0, 0.), ActionId(1), &actor);
    immediate.step([10., 50., 20.])?;
    observe!(immediate.caught, immediate.position => [10., 50., 20.]);
    Ok(())
}

#[test]
fn a_falling_owner_releases_and_recalls_the_weapon_from_the_pre_movement_hand() -> Result<()> {
    let mut model = tests::model_definition(7, [(0, 10.)]);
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
        battle.actors[0].position[1] = 100.;
        battle.actors[0].movement.vertical = -10.;
        battle.set_models(tests::models(battle.actors(), [model, None])?);
        battle.throw_weapon(OWNER, ActionId(1), flight);
        let before = battle.actors[0].position[1];
        let frame = battle.idle()?;
        assert_ne!(before, frame.actors[0].position[1]);
        assert!(frame.weapon_flights.is_empty());
        let release = battle.weapon_flights[&RIGHT].position;
        assert_eq!(release[1], before + hand_height);
        let mut expected = battle.weapon_flights[&RIGHT].clone();
        let hand = if hand_height == 0. {
            frame.actors[0].position
        } else {
            frame.actors[0].local_point(expected.definition.origin)
        };
        expected.step(hand)?;

        let frame = battle.idle()?;
        assert_eq!(frame.weapon_flights[0].position, release);
        assert_eq!(battle.weapon_flights[&RIGHT].position, expected.position);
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
        battle.throw_weapon(OWNER, ActionId(1), definition);
        let launch = battle.weapon_flights[&RIGHT].position;
        battle.actors[1].position = [launch[0], launch[1], launch[2] - 25.];
        battle.actors[0].facing_direction = [1., 0., 0.];
        battle.actors[0].attack_power = next_power;
        let mut contacts = crate::contact::Contacts::default();
        let mut cues = vec![];
        battle.advance_weapon_flights(OWNER, None, &mut contacts, &mut cues)?;
        contacts.resolve(&mut battle, &mut cues, &[])?;
        let hit = cue_values!(cues, Cue::Hit {actor: TARGET, result, ..} => result.amount)
            .next()
            .expect("thrown weapon hits along its launch direction");
        observe!(hit > 0, hit => *damage.get_or_insert(hit));
    }
    Ok(())
}

#[test]
fn released_weapon_survives_interruption_stops_and_owner_death_without_artwork() -> Result<()> {
    let mut battle = battle(2, definition(0, 14, 0.));
    battle.play(Start(0, 0, 1))?;
    battle.idle_until(4, |b, _| !b.weapon_flights.is_empty())?;
    let action = battle.weapon_flights[&RIGHT].action;
    let age = battle.sequence(&action).unwrap().age;
    // Hit stop holds the fighter's action, while the detached weapon keeps moving.
    battle.actors[0].hit_stop = 7;
    for _ in 0..7 {
        let position = battle.weapon_flights[&RIGHT].position;
        let frame = battle.idle()?;
        assert_eq!(frame.weapon_flights[0].position, position);
        assert!(battle.weapon_flights[&RIGHT].position[2] > position[2]);
        assert_eq!(battle.sequence(&action).unwrap().age, age);
    }

    // An Hourglass holds the next flight step even with a target inside the box.
    let position = battle.weapon_flights[&RIGHT].position;
    let target_hp = battle.actors[1].hp;
    battle.actors[1].body.collider = Some(crate::Collider::sphere(2.));
    battle.actors[1].position = position;
    battle.actors[0].time_stop = 3;
    for (step, remaining) in [(Tick, 2), (Pause, 2), (Tick, 1)] {
        let active = matches!(step, Tick);
        let frame = battle.play(step)?;
        assert_eq!(frame.weapon_flights[0].position, position);
        assert_eq!(battle.weapon_flights[&RIGHT].position, position);
        assert_eq!(frame.actors[0].time_stop, remaining);
        assert_eq!(frame.hourglass_actors.contains(OWNER), active);
        assert_eq!(frame.actors[1].hp, target_hp);
        assert_cue!(not frame.cues, Cue::WeaponTrail { .. });
    }
    let frame = battle.idle()?;
    assert_eq!(frame.weapon_flights[0].position, position);
    assert_cue!(frame.cues, Cue::WeaponTrail { actor: OWNER, .. });
    assert!(frame.actors[1].hp < target_hp);
    let position = battle.weapon_flights[&RIGHT].position;
    assert!(position[2] > frame.weapon_flights[0].position[2]);
    battle.begin_hurt(OWNER, 20, &mut vec![]);
    battle.idle()?;
    assert!(battle.weapon_flights[&RIGHT].position[2] > position[2]);
    battle.actors[0].availability = crate::ActorAvailability::Dead;
    let mut cues = vec![];
    for _ in 0..100 {
        cues.clear();
        battle.advance_weapon_flights(OWNER, None, &mut Default::default(), &mut cues)?;
        if battle.weapon_flights.is_empty() {
            break;
        }
        assert_cue!(
            cues,
            Cue::WeaponTrail {
                actor: OWNER,
                slot: WeaponSlot(0),
                duration: crate::WeaponTrailDuration::RefreshAfterCountdown(30)
            }
        );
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
    battle.play(Start(0, 0, 1))?;
    battle.idle()?;
    let original = battle.weapon_flights[&RIGHT].position;
    battle.throw_weapon(OWNER, ActionId(99), definition(0, 8, 0.4));
    assert_eq!(battle.weapon_flights[&RIGHT].position, original);
    assert_ne!(battle.weapon_flights[&RIGHT].action, ActionId(99));
    battle.throw_weapon(OWNER, ActionId(2), definition(1, 10, -0.7));
    battle.weapon_flights.get_mut(&RIGHT).unwrap().hit(TARGET);
    assert!(!battle.weapon_flights[&RIGHT].can_hit(TARGET));
    assert!(battle.weapon_flights[&LEFT].can_hit(TARGET));
    assert!(battle.weapon_flights[&RIGHT].can_hit(ActorId(2)));
    for _ in 0..3 {
        battle.advance_weapon_flights(OWNER, None, &mut Default::default(), &mut vec![])?;
    }
    assert!(!battle.weapon_flights[&RIGHT].can_hit(TARGET));
    Ok(())
}

resonance_content::scenarios! {
    setup { let mut battle = battle(100, definition(0, 14, 0.)); }

    thrown_weapon_contacts_use_each_axis_of_the_authored_box(
        (offset, expected) in [
            ([89., 70., 89.], true),
            ([90.01, 70., 89.], false),
            ([89., 90.01, 89.], false),
            ([89., 70., 90.01], false),
        ]
    ) {
        battle.play(Start(0, 0, 1))?;
        let action = *battle.runtime[0].action_mut().unwrap().0;
        battle.throw_weapon(OWNER, action, definition(0, 14, 0.));
        let flight = &battle.weapon_flights[&RIGHT];
        let center = flight.position;
        let mut contacts = crate::contact::Contacts::default();
        contacts.weapon(OWNER, flight)?;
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

    a_chained_swing_only_hits_with_markers_still_carried {
        let mut model = tests::model_definition(7, [(0, 10.)]);
        model.skeleton.bones[0].name = "at00_right".into();
        let mut left = model.skeleton.bones[0].clone();
        left.name = "at01_left".into();
        left.parent = Some(0);
        left.bind.translation = [100., 0., 0.];
        model.skeleton.bones.push(left);
        let anchors = model.contact_anchors(
            &resonance_content::battle_action::ContactAttachments::Groups(vec![0, 1]),
        )?;
        battle.show_owner(model)?;
        let points = [
            battle.models().unwrap().anchor(OWNER, anchors[0])?,
            battle.models().unwrap().anchor(OWNER, anchors[1])?,
        ];
        let swing = crate::MeleeDefinition {
            duration: 1,
            attachments: crate::MeleeVolume::Attached(anchors),
            shape: crate::HitShape::Sphere,
            radius: 2.,
            height: 0.,
            hit: tests::hit(),
            trail: None,
        };
        battle.actors[1].body.collider = Some(crate::Collider::sphere(2.));
        battle.play(Start(0, 0, 1))?;
        let action = *battle.runtime[0].action_mut().unwrap().0;
        battle.throw_weapon(OWNER, action, definition(0, 0, 0.));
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
                battle.advance_weapon_flights(OWNER, None, &mut Default::default(), &mut vec![])?;
            }
            battle.actors[1].position = points[marker];
            let mut contacts = crate::contact::Contacts::default();
            let (_, sequence) = battle.runtime[0].action_mut().unwrap();
            if !frozen {
                sequence.melee = Some(crate::melee::Window {
                    definition: Arc::new(swing.clone()),
                    end_at: sequence.age + 5,
                    origins: vec![],
                    struck: Default::default(),
                });
            }
            let window = sequence.melee.as_ref().unwrap();
            if frozen {
                assert_eq!(window.origins.len(), 1);
            }
            contacts.melee_at(
                OWNER,
                action,
                &swing,
                window.struck,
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
    }
}

scenarios! {
    finishing_a_battle_with_a_thrown_weapon_seals_the_outcome(
        battle = battle(0, definition(0, 14, 0.))
    ) {
        {
            battle.play(Start(0, 0, 1))?;
            battle.idle()?;
            battle.recognize_escape(true)?;
        } => [battle.recognize_result() => Some(crate::BattleResult::Escaped)];
        { let outcome = battle.finish_result()?.outcome.unwrap(); } =>
            [battle.owns_outcome(&outcome), battle.weapon_flights.is_empty()];
        {
            let mut wrong = outcome.clone();
            wrong.result = crate::BattleResult::Victory;
        } => [!battle.owns_outcome(&wrong)];
        {
            let mut other = tests::prepared([Side::Party], 1).finish()?;
            other.recognize_escape(true)?;
            other.recognize_result();
            let foreign = other.finish_result()?.outcome.unwrap();
        } => [!battle.owns_outcome(&foreign)];
        { let finished = battle.snapshot(); } => [
            battle.finish_result().is_err(),
            battle.set_actor_vitals(OWNER, 1, 1, 0, 0).is_err(),
            battle.end_overlimit(OWNER).is_err(),
            battle.record_technique_acquisition(OWNER, crate::TechniqueId(1)).is_err(),
            battle.snapshot() => finished,
            battle.owns_outcome(&outcome),
        ];
    }
}
