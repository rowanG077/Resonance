//! Device-free gameplay regressions using test-only progression fixtures.
//! Runtime menus and destination shortcuts do not participate in these tests.
use resonance_events::input::Button;
mod crafting;
mod exploration;
mod fixtures;
mod fog;
mod iselia;
mod movement;
use crate::field_test::{SCENE_TIMEOUT, Scene, dialogue_input};
use crate::new_game;
use anyhow::{Context as ContextExt, Result};
use fixtures::*;
use resonance_game::field::{FieldInput, FieldSession};
use std::path::PathBuf;

#[test]
#[ignore = "requires locally cooked fields; no devices"]
fn fixed_camera_save_rebuilds_the_room_view() -> Result<()> {
    let root = assets_root()?;
    let mut field = configured(ASGARD_RANCH, 211, |entry| {
        entry.position = [-400., -1500., -100.];
        entry
            .persistent
            .memory
            .write(0xe0, symphonia_script::Width::S32, 3200)?;
        Ok(())
    })?;
    field.advance_until(FieldSession::player_has_control)?;
    let camera = field.events.world.field_camera.as_ref().unwrap();
    assert!(!camera.current().anchor_to_actor);
    let eye = camera.current().position;
    let saved = field.checkpoint()?;
    assert!(saved.camera.is_none());
    let package =
        new_game::FieldPackage::prepare(&root, &saved.field, &mut Default::default(), || false)?;
    let (mut restored, checkpoint) = package.restore(&saved, package.files.catalogue()?.clone())?;
    crate::saves::assert_checkpoint(&checkpoint.unwrap(), &saved)?;
    let camera = restored.events.world.field_camera.as_ref().unwrap();
    assert!(!camera.current().anchor_to_actor);
    for (actual, expected) in camera.position.into_iter().zip(eye) {
        assert!((actual - expected).abs() < 0.01, "camera changed on load");
    }
    restored.step(Default::default())?;
    assert!(restored.player_has_control());
    Ok(())
}

fn assets_root() -> Result<PathBuf> {
    Ok(PathBuf::from(
        std::env::var_os("RESONANCE_TEST_ASSETS").context("set RESONANCE_TEST_ASSETS")?,
    ))
}
fn native<T: resonance_content::resources::Resource>(
    id: u32,
) -> Result<resonance_content::resources::Key<T>> {
    let library = resonance_content::library::Library::open(&assets_root()?, &[])?;
    library.native_key::<T>(id)
}
fn native_field(id: u32) -> Result<resonance_content::field::document::Key> {
    native(id)
}
fn configured(
    fixture: StoryFixture,
    map: u32,
    configure: impl FnOnce(&mut resonance_game::field::FieldEntry) -> Result<()>,
) -> Result<Scene> {
    let package = Scene::prepare(&assets_root()?, map)?;
    let mut entry = fixture.entry(package.data.clone(), package.files.catalogue()?.clone())?;
    configure(&mut entry)?;
    Scene::enter(&package, entry)
}
fn enter(fixture: StoryFixture, map: u32, story: Option<i32>) -> Result<Scene> {
    configured(fixture, map, |entry| {
        if let Some(story) = story {
            entry
                .persistent
                .memory
                .write(0x40, symphonia_script::Width::S32, story)?;
        }
        Ok(())
    })
}

#[test]
#[ignore = "requires locally cooked fields; no devices"]
fn speculative_ticks_match_real_field_steps_and_report_cpu_cost() -> Result<()> {
    let mut field = enter(MARTEL_START, 308, Some(107_000))?;
    field.advance_until(FieldSession::player_has_control)?;
    let mut baseline = enter(MARTEL_START, 308, Some(107_000))?;
    baseline.advance_until(FieldSession::player_has_control)?;
    let mut measurements = crate::test_support::PredictionMeasurements::new()?;
    let assert_poses = |actual: &FieldSession, expected: &FieldSession| {
        assert_eq!(
            actual.events.world.actors.len(),
            expected.events.world.actors.len()
        );
        for (id, actor) in &actual.events.world.actors {
            let other = &expected.events.world.actors[id];
            assert_eq!(
                (actor.position, actor.heading),
                (other.position, other.heading)
            );
        }
    };
    let mut endpoints = 0;
    for tick in 0..240 {
        let input = FieldInput {
            direction: if tick % 60 < 30 {
                [0.25, 0.]
            } else {
                [-0.25, 0.]
            },
            // Exercise real ring scripts, particles, RNG and owned operations.
            pressed_buttons: if tick == 120 {
                [Button::Ring].into()
            } else {
                Default::default()
            },
            ..Default::default()
        };
        let before_tick = field.events.tick();
        let before_audio = format!("{:?}", field.events.world.audio_commands);
        let before_random = field.events.world.random_state;
        let before_gameplay_random = field.events.world.gameplay_random;
        let waits = field.events.pending_operations();
        let mut next = None;
        for _ in 0..4 {
            next = measurements.measure(|storage| {
                drop(next.take());
                Ok(storage.predict(&field, input)?.state)
            })?;
        }
        assert_eq!(field.events.tick(), before_tick);
        assert_eq!(field.events.pending_operations(), waits);
        assert_eq!(field.events.world.random_state, before_random);
        assert_eq!(field.events.world.gameplay_random, before_gameplay_random);
        assert_eq!(
            format!("{:?}", field.events.world.audio_commands),
            before_audio
        );
        field.step(input)?;
        baseline.step(input)?;
        assert_eq!(
            field.events.world.random_state,
            baseline.events.world.random_state
        );
        assert_eq!(
            field.events.world.gameplay_random,
            baseline.events.world.gameplay_random
        );
        assert_eq!(
            field.events.world.event_flags,
            baseline.events.world.event_flags
        );
        assert_poses(&field, &baseline);
        if let Some(next) = next {
            endpoints += 1;
            assert_eq!(next.events.tick(), field.events.tick());
            assert_poses(&next, &field);
        }
    }
    assert!(endpoints >= 200, "only {endpoints} eligible predictions");
    measurements.report("Field 308");
    Ok(())
}
fn mission(field: &FieldSession, address: u16) -> i32 {
    field
        .events
        .memory()
        .read(address, symphonia_script::Width::S32)
        .unwrap()
}
fn skip_battle(field: &mut FieldSession) -> Result<bool> {
    field
        .events
        .skip_battle_as_victory()
        .map_err(anyhow::Error::msg)
}
#[test]
#[ignore = "requires locally cooked fields; no devices"]
fn martel_golem_battle_creates_a_pushable_block() -> Result<()> {
    let mut field = enter(MARTEL_START, 308, Some(107_000))?;
    field.advance_until(FieldSession::player_has_control)?;
    let golem = *field
        .events
        .world
        .actors
        .iter()
        .find(|(_, actor)| actor.enemy.as_ref().is_some_and(|enemy| enemy.event == 101))
        .context("golem contact event")?
        .0;
    assert!(field.events.contact_enemy(golem)?);
    field.advance_until(|field| field.events.world.battle_request.is_some())?;
    assert!(skip_battle(&mut field)?);
    field.advance_until(FieldSession::player_has_control)?;
    let block = field
        .events
        .world
        .actors
        .get(&5000)
        .context("defeated golem block")?;
    assert!(block.pushable);
    assert!(block.model_collision.is_some());
    assert!(field.events.exploration_error.is_none());
    Ok(())
}

#[test]
#[ignore = "requires locally cooked fields; no devices"]
fn guard_entrance_event_can_pause_the_guards() -> Result<()> {
    let mut field = enter(BASE_ENTRANCE, 267, Some(1_105_000))?;
    field.advance_until(FieldSession::player_has_control)?;
    // Controlled approach to the exit, then ordinary movement through its
    // opening door and transition. This does not replay the cell escape.
    let player = field.events.world.controlled_actor;
    let actor = field.actor_mut(player);
    actor.position = [2252., 1000., 0.];
    actor.face(180.);
    field.until(
        FieldInput {
            direction: [0., 1.],
            ..Default::default()
        },
        |field| Ok(field.events.world.field_transition.is_some()),
    )?;
    field.follow_transition(&assets_root()?)?;
    assert_eq!(field.field.field, native_field(268)?);
    field.advance_until(|field| {
        field
            .events
            .world
            .actors
            .get(&3004)
            .and_then(|actor| actor.enemy.as_ref())
            .is_some_and(|enemy| enemy.pause_ticks == -1)
            && field
                .events
                .world
                .billboards
                .values()
                .any(|effect| effect.recipe == 42)
    })?;
    assert_eq!(
        field.actor(3004).enemy.as_ref().unwrap().stun_effect(),
        Some(resonance_events::effect::StunEffect::Electric)
    );
    field.advance_until(|field| field.player_has_control() && mission(field, 0x40) == 1_105_100)?;
    let player = field.events.world.controlled_actor;
    let before = field.actor(player).position;
    field.ticks(
        10,
        FieldInput {
            direction: [0., -1.],
            ..Default::default()
        },
    )?;
    let after = field.actor(player).position;
    assert!(
        (after[0] - before[0]).hypot(after[1] - before[1]) > 20.,
        "player must be able to walk after the guards' scene"
    );
    field.until(FieldInput::default(), |field| {
        Ok(field.events.world.battle_request.is_some())
    })?;
    // The resumed patrol can reach Lloyd. The fixture supplies this
    // encounter as a victory, after which exploration must remain usable.
    assert!(skip_battle(&mut field)?);
    field.advance_until(FieldSession::player_has_control)?;
    assert!(field.events.exploration_error.is_none());
    Ok(())
}

#[test]
#[ignore = "requires locally cooked fields; no devices"]
fn sylvarant_electrified_drones_open_the_panel_door() -> Result<()> {
    use resonance_events::ring::{ElectricOrbKind, SorcerersRing};
    let mut field = enter(BASE_ENTRANCE, 268, Some(1_105_100))?;
    field.advance_until(FieldSession::player_has_control)?;
    field.party_mut().travel.sorcerers_ring =
        SorcerersRing::ElectricOrb(ElectricOrbKind::Sylvarant);
    assert!(!field.events.world.event_flags.contains(&154));
    assert!(field.events.world.actors.contains_key(&200));
    for (id, x) in [(8001, -1000.), (8002, 1000.)] {
        field.advance_until(FieldSession::player_has_control)?;
        let drone = field.actor_mut(id);
        drone.position = [x, 900., 0.];
        drone.face(180.);
        let ai = drone.autonomy.as_mut().unwrap();
        ai.activity = resonance_events::Activity::Walk;
        ai.initialized = true;
        ai.remaining = 500;
        let player = field.events.world.controlled_actor;
        let actor = field.actor_mut(player);
        actor.position = [x, 1300., 0.];
        actor.face(0.);
        field.step(FieldInput {
            pressed_buttons: [Button::Ring].into(),
            ..Default::default()
        })?;
        field.until(dialogue_input(), |field| {
            skip_battle(field)?;
            Ok(if id == 8001 {
                field.events.world.actors.contains_key(&401)
            } else {
                field.events.world.event_flags.contains(&154)
            })
        })?;
        let enemy = field.actor(id).enemy.as_ref().unwrap();
        assert_eq!(
            enemy.stun_effect(),
            Some(resonance_events::effect::StunEffect::Electric)
        );
        assert!(
            field
                .events
                .world
                .billboards
                .values()
                .any(|spark| spark.alpha(field.events.tick()) > 0.)
        );
        if id == 8001 {
            assert!(enemy.pause_ticks > 0);
            assert!(field.events.world.actors.contains_key(&401));
            assert!(!field.events.world.event_flags.contains(&154));
        } else {
            // Opening the door replaces both temporary stuns with a scripted pause.
            for drone in [8001, 8002] {
                assert_eq!(field.actor(drone).enemy.as_ref().unwrap().pause_ticks, -1);
            }
        }
    }
    assert!(
        field.events.world.event_flags.contains(&154),
        "both electrified panels must open the door"
    );
    let mut previous = [field.actor(8001).position, field.actor(8002).position];
    field.until(dialogue_input(), |field| {
        skip_battle(field)?;
        for (id, before) in [8001, 8002].into_iter().zip(&mut previous) {
            let actor = &field.events.world.actors[&id];
            let enemy = actor.enemy.as_ref().unwrap();
            let distance = (actor.position[0] - before[0]).hypot(actor.position[1] - before[1]);
            anyhow::ensure!(
                distance <= enemy.alert_speed.max(enemy.normal_speed) + 1.,
                "drone {id} jumped {distance} while opening the door"
            );
            *before = actor.position;
        }
        Ok(field.player_has_control() && !field.events.world.actors.contains_key(&200))
    })?;
    // Both live orbs resume applying their timed stun once the scene releases input.
    for drone in [8001, 8002] {
        assert!(field.actor(drone).enemy.as_ref().unwrap().pause_ticks > 0);
    }
    assert!(
        field
            .events
            .world
            .triggers
            .iter()
            .any(|trigger| trigger.key == 7010)
    );
    let player = field.events.world.controlled_actor;
    field.actor_mut(player).position = [-1000., 1500., 0.];
    for tick in 0..600 {
        field.step(FieldInput {
            pressed_buttons: field
                .walking([-1., 0.])
                .pressed_buttons
                .with(Button::Accept, tick % 2 == 0),
            held_buttons: field
                .walking([-1., 0.])
                .held_buttons
                .with(Button::Accept, true),
            ..field.walking([-1., 0.])
        })?;
        if field.events.world.field_transition.is_some() {
            break;
        }
    }
    assert_eq!(
        field
            .events
            .world
            .field_transition
            .as_ref()
            .context("walk through the opened panel door")?
            .map,
        native_field(269)?
    );
    assert!(field.events.exploration_error.is_none());
    Ok(())
}

#[test]
#[ignore = "requires locally cooked fields; no devices"]
fn asgard_guard_alarm_starts_battle_and_resumes_the_room() -> Result<()> {
    let mut field = configured(ASGARD_RANCH, 210, |entry| {
        entry
            .persistent
            .memory
            .write(0xe0, symphonia_script::Width::S32, 3110)?;
        Ok(())
    })?;
    assert_eq!(
        field.replay(|f| Ok(f.player_has_control() && mission(f, 0xe0) == 3200))?,
        1
    );
    assert!(!field.events.world.actors.contains_key(&300));
    assert!(!field.events.world.actors.contains_key(&200));
    Ok(())
}

#[test]
#[ignore = "requires locally cooked fields; no devices"]
fn asgard_kvar_preparation_can_restore_a_party_with_empty_slots() -> Result<()> {
    let mut field = enter(ASGARD_RANCH, 213, None)?;
    field.advance_until(FieldSession::player_has_control)?;
    assert!(field.events.trigger(6001, false)?);
    field.advance_until(|field| field.events.world.field_transition.is_some())?;
    field.follow_transition(&assets_root()?)?;
    assert_eq!(field.field.field, native_field(214)?);
    field.advance_until(FieldSession::player_has_control)?;
    assert!(field.events.trigger(6001, true)?);
    field.advance_until(|field| field.events.world.field_transition.is_some())?;
    assert_eq!(mission(&field, 0xe0), 3100);
    assert_eq!(
        field.events.world.field_transition.as_ref().unwrap().map,
        native_field(211)?
    );
    assert!(!field.party().formation.is_empty());
    Ok(())
}

#[test]
#[ignore = "requires locally cooked fields; no devices"]
fn rheaird_rider_finishes_his_seated_pose_blend_while_attached() -> Result<()> {
    let mut field = enter(BASE_GENERATOR, 278, Some(2_404_000))?;
    field.events.world.event_flags.insert(190); // The generator is ready.
    field.advance_until(|field| {
        field.events.world.actors.get(&1).is_some_and(|actor| {
            actor.animation.as_ref().is_some_and(|a| {
                a.resource == symphonia_constants::FieldAnimationId::LloydMotionE137.raw()
            })
        })
    })?;
    field.ticks(60, FieldInput::default())?;
    let lloyd = &field.actor(1);
    assert_eq!(lloyd.position, [0.; 3]); // Local to the Rheaird's seat.
    assert_eq!(lloyd.attachment.as_ref().unwrap().actor, 210);
    assert!(
        !lloyd.animation_culled,
        "the visible rider was culled at his local origin"
    );
    assert_eq!(
        lloyd
            .animation
            .as_ref()
            .unwrap()
            .blend_weight(field.events.tick()),
        1.
    );
    field.actor_mut(210).position = [0., -1_000_000., 0.];
    field.step(FieldInput::default())?;
    assert!(field.actor(1).animation_culled);
    Ok(())
}

#[test]
#[ignore = "requires locally cooked fields; no devices"]
fn rheaird_crash_runs_the_debris_effect_and_restores_control() -> Result<()> {
    // Enter at the story stage that triggers the crash landing.
    let mut field = enter(BASE_GENERATOR, 416, Some(2_405_000))?;
    field.advance_until(|field| {
        field
            .events
            .world
            .billboards
            .values()
            .any(|e| e.recipe == 52)
    })?;
    field
        .advance_until(|field| field.player_has_control() && mission(field, 0x40) == 10_001_000)?;
    assert!(field.events.exploration_error.is_none());
    Ok(())
}

#[test]
#[ignore = "requires locally cooked Mana lamps and Thoda bridge; no devices"]
fn scenery_materials_animate_on_the_visible_objects() -> Result<()> {
    use resonance_content::field::{SCENERY_RESOURCE_BASE, TextureMotion, document};
    let root = assets_root()?;
    let library = resonance_content::library::Library::open(&root, &[])?;
    let mut snapshot = library.snapshot();
    for (destination, map, target, mission) in [
        (MANA_START, 362, 999998, None),
        (THODA_START, 6, 6000, Some((0xc4, 13_000))),
    ] {
        let (_, assets) = document::capture_scene(&mut snapshot, &native_field(map)?, || false)?;
        let mut field = configured(destination, map, |entry| {
            if let Some((address, value)) = mission {
                entry
                    .persistent
                    .memory
                    .write(address, symphonia_script::Width::S32, value)?;
            }
            Ok(())
        })?;
        field.advance_until(|field| {
            field.events.world.texture_animation_enabled
                && field.events.world.actors.contains_key(&target)
        })?;
        let world = &field.events.world;
        let actor = &world.actors[&target];
        assert!(actor.visible);
        let (index, track) = assets
            .texture_animations
            .iter()
            .enumerate()
            .find(|(_, track)| track.actor.resolve(&world.texture_bindings) == target)
            .context("visible object has no texture animation")?;
        let texture = track.texture.resolve(&world.texture_bindings);
        let parts = assets
            .parts
            .iter()
            .filter(|part| {
                Some(u32::from(part.resource) + SCENERY_RESOURCE_BASE) == actor.model_resource()
            })
            .chain(
                assets
                    .actors
                    .iter()
                    .filter(|model| Some(model.resource) == actor.model_resource())
                    .flat_map(|model| &model.parts),
            );
        assert!(
            parts
                .flat_map(|part| &part.materials)
                .flat_map(|material| [&material.color, &material.multiply])
                .flatten()
                .any(|binding| binding.texture as i32 == texture),
            "animation misses its material"
        );
        let offset =
            |field: &FieldSession| field.events.world.texture_animation_states[index].offset;
        let first = offset(&field);
        let period = match track.motion {
            TextureMotion::Atlas {
                frames, interval, ..
            } => Some(frames * interval),
            _ => None,
        };
        let mut changed = false;
        for _ in 0..period.unwrap_or(60) {
            field.step(FieldInput::default())?;
            changed |= offset(&field) != first;
        }
        assert!(changed, "visible material did not animate in map {map}");
        if period.is_some() {
            assert_eq!(offset(&field), first, "atlas did not repeat");
        }
    }
    Ok(())
}

fn mana_intro() -> Result<Scene> {
    let mut field = enter(MANA_START, 362, None)?;
    field.advance_until(|field| field.events.world.field_transition.is_some())?;
    assert_eq!(mission(&field, 0xcc), 11_000);
    field.follow_transition(&assets_root()?)?;
    assert_eq!(field.field.field, native_field(364)?);
    field.replay_to_control(&assets_root()?)?;
    Ok(field)
}

#[test]
#[ignore = "requires locally cooked fields; no devices"]
fn mana_reunion_restores_both_groups_with_empty_slots() -> Result<()> {
    // Preserve the real intro's split-party flags, then grant solved puzzles
    // to isolate the reported reunion event rather than replay every block.
    let intro = mana_intro()?;
    let mut persistent = intro.events.persistent_state()?;
    persistent
        .memory
        .write(0xcc, symphonia_script::Width::S32, 13_500)?;
    let package = Scene::prepare(&assets_root()?, 366)?;
    let mut field = Scene::enter(
        &package,
        resonance_game::field::FieldEntry {
            persistent,
            available_fields: package.files.catalogue()?.clone(),
            position: [-400., 2600., 913.],
            ..Default::default()
        },
    )?;
    field.advance_until(FieldSession::player_has_control)?;
    assert!(field.events.trigger(1101, false)?);
    field.advance_until(|field| field.player_has_control() && mission(field, 0xcc) == 13_600)?;
    let party = field.party();
    for id in [1, 2, 3, 4, 9] {
        assert!(
            party
                .formation
                .contains(&package.files.library().unwrap().native_key(id)?),
            "missing reunited member {id}"
        );
    }
    assert!(field.events.exploration_error.is_none());
    Ok(())
}

#[test]
#[ignore = "requires locally cooked fields; no devices"]
fn palmacosta_teleport_lands_before_the_arrival_fade_reveals_the_player() -> Result<()> {
    let mut field = configured(PALMACOSTA_RANCH, 206, |entry| {
        // The south teleporter places Lloyd 82 units above the room floor.
        entry.position = [0., -722., 82.];
        entry.heading = 180.;
        entry
            .persistent
            .memory
            .write(0x12c, symphonia_script::Width::S32, 1)?;

        Ok(())
    })?;
    let mut visible = false;
    for _ in 0..300 {
        field.step(FieldInput::default())?;
        let world = &field.events.world;
        if world
            .fade
            .as_ref()
            .is_some_and(|fade| fade.alpha(world.tick) < 255.)
        {
            visible = true;
            assert!(
                world.actors[&world.controlled_actor].position[2].abs() < 0.01,
                "teleport arrival is still airborne when visible: {:?}",
                world.actors[&world.controlled_actor].position
            );
        }
    }
    assert!(visible && field.player_has_control());
    Ok(())
}

#[test]
#[ignore = "requires locally cooked fields; no devices"]
fn palmacosta_post_boss_exit_runs_the_ranch_destruction() -> Result<()> {
    let mut field = configured(PALMACOSTA_RANCH, 198, |entry| {
        // The defeated Magnius scene writes 6100 before its ChangeField to 198.
        // Keep the fixture's story stage so this catches its skipped cutscene.
        entry
            .persistent
            .memory
            .write(0xb8, symphonia_script::Width::S32, 6100)?;
        entry.position = [-751., -5721., -51.];

        Ok(())
    })?;
    let mut visited = vec![field.field.field.clone()];
    let root = assets_root()?;
    field.replay(|scene| {
        if scene.events.world.field_transition.is_some() {
            scene.follow_transition(&root)?;
            visited.push(scene.field.field.clone());
        }
        Ok(scene.events.world.world_transition.is_some())
    })?;
    assert_eq!(
        visited,
        [native_field(198)?, native_field(207)?, native_field(198)?]
    );
    assert_eq!(mission(&field, 0xb8), 8000);
    assert!(field.events.exploration_error.is_none());
    Ok(())
}

#[test]
#[ignore = "requires locally cooked fields; no devices"]
fn iselia_enemies_cannot_enter_the_doorway_floor_region() -> Result<()> {
    use resonance_events::{Autonomy, Behavior};
    for (map, start_y, target_y, boundary) in
        [(194, 625., 900., 675.5), (196, 1950., 2280., 2099.74)]
    {
        let mut field = enter(ISELIA_RANCH, map, None)?;
        field.advance_until(FieldSession::player_has_control)?;
        let id = *field
            .events
            .world
            .actors
            .iter()
            .find(|(_, actor)| actor.enemy.is_some())
            .context("Iselia field enemy")?
            .0;
        let start = [224., start_y, 0.];
        let target = [224., target_y, 0.];
        let configure = |actor: &mut resonance_events::Actor| {
            // Probe floor access independently of body contact. Another guard
            // occupies this path in map 196 and now correctly blocks the probe.
            actor.collidable = false;
            actor.position = start;
            actor.face(180.);
            actor.motion = None;
            actor.autonomy = Some(Autonomy::new(Behavior::FollowPath, 4., start));
            actor.path.count = 1;
            actor.path.next = 0;
            actor.path.points[0] = target;
        };
        configure(field.actor_mut(id));
        field.ticks(150, FieldInput::default())?;
        let stopped = field.actor(id).position;
        assert!(
            stopped[1] > start[1] && stopped[1] < boundary,
            "map {map}: enemy crossed the authored doorway boundary: {stopped:?}"
        );
        let actor = field.actor_mut(id);
        actor.enemy = None;
        configure(actor);
        field.ticks(150, FieldInput::default())?;
        assert!(
            field.actor(id).position[1] > target_y - 10.,
            "ordinary actors must retain access to the doorway"
        );
    }
    Ok(())
}

#[test]
#[ignore = "requires locally cooked fields; no devices"]
fn iselia_damage_spheres_keep_moving() -> Result<()> {
    for (map, first, count) in [(194, 3021, 8), (196, 3301, 13)] {
        let mut field = enter(ISELIA_RANCH, map, None)?;
        field.advance_until(FieldSession::player_has_control)?;
        // Let reverse clips cross zero before measuring: they previously moved
        // once, then froze together at the first sample for the rest of play.
        for _ in 0..1200 {
            skip_battle(&mut field)?;
            field.step(FieldInput::default())?;
        }
        let mut bounds = vec![([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]); count];
        for _ in 0..1200 {
            skip_battle(&mut field)?;
            field.step(FieldInput::default())?;
            for (i, (min, max)) in bounds.iter_mut().enumerate() {
                let actor = field.actor(first + i as i32);
                for axis in 0..2 {
                    min[axis] = min[axis].min(actor.position[axis]);
                    max[axis] = max[axis].max(actor.position[axis]);
                }
            }
        }
        for (i, (min, max)) in bounds.into_iter().enumerate() {
            assert!(
                (max[0] - min[0]).max(max[1] - min[1]) > 200.,
                "map {map} sphere {} stopped moving: {min:?}..{max:?}",
                first + i as i32
            );
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires locally cooked fields; no devices"]
fn iselia_chest_notice_clears_a_declined_elevator_choice() -> Result<()> {
    let mut field = enter(ISELIA_RANCH, 194, None)?;
    field.advance_until(FieldSession::player_has_control)?;
    let player = field.events.world.controlled_actor;
    // Controlled approaches isolate the native choice and treasure service without
    // claiming the intervening route through this multi-level room.
    let actor = field.actor_mut(player);
    actor.position = [1600., -500., 300.];
    actor.face(0.);
    actor.motion = None;
    assert!(field.events.trigger(6100, false)?);
    field.advance_until(|field| {
        field
            .events
            .world
            .choices
            .get(&0)
            .is_some_and(|c| c.operation.is_pending())
    })?;
    field.ticks(180, FieldInput::default())?;
    assert!(field.events.world.choices[&0].operation.is_pending());
    field.step(FieldInput {
        direction: [0., -1.],
        ..Default::default()
    })?;
    field.step(FieldInput::default())?;
    field.step(FieldInput {
        pressed_buttons: [Button::Accept].into(),
        ..Default::default()
    })?;
    field.advance_until(FieldSession::player_has_control)?;
    assert_eq!(
        field.events.world.choices[&0]
            .selection
            .lines()
            .unwrap()
            .selected_line,
        1
    );
    assert!(!field.events.world.choices[&0].operation.is_pending());

    let reward = native::<resonance_content::items::Entry>(390)?;
    let count = field.party().items.get(&reward).copied().unwrap_or(0);
    let actor = field.actor_mut(player);
    actor.position = [364., -852., 0.];
    actor.face(180.);
    actor.motion = None;
    field.step(FieldInput {
        pressed_buttons: [Button::Accept].into(),
        ..Default::default()
    })?;
    field.ticks(180, FieldInput::default())?;
    assert!(field.events.world.dialogue[&0].operation.is_pending());
    assert!(
        field.events.world.choices.is_empty(),
        "choice cursor leaked into the chest notice"
    );
    assert_eq!(field.party().items[&reward], count + 1);
    field.step(FieldInput {
        pressed_buttons: [Button::Accept].into(),
        ..Default::default()
    })?;
    field.ticks(30, FieldInput::default())?;
    assert!(field.player_has_control());
    assert!(field.party().travel.opened_treasures.contains(&157));
    Ok(())
}

#[test]
#[ignore = "requires locally cooked fields; no devices"]
fn iselia_exit_restores_the_party_and_finishes_the_scene() -> Result<()> {
    let mut field = enter(ISELIA_RANCH, 193, Some(20_307_000))?;
    field.replay(|f| Ok(f.events.world.field_transition.is_some()))?;
    assert_eq!(field.story_progress()?, 20_308_000);
    let party = field.party();
    assert_eq!(party.formation.len(), 8);
    assert!(
        party
            .formation
            .iter()
            .all(|key| party.member(key).is_some())
    );
    assert_eq!(
        party.field_leader,
        Some(native::<resonance_content::characters::Entry>(1)?)
    );
    field.follow_transition(&assets_root()?)?;
    let mut saw_movie = false;
    field.replay(|f| {
        saw_movie |= f.events.world.movie.is_some();
        Ok(saw_movie && (f.player_has_control() || f.events.world.field_transition.is_some()))
    })?;
    assert!(saw_movie);
    Ok(())
}

#[test]
#[ignore = "requires locally cooked fields; no devices"]
fn triet_ring_clears_the_boulders_blocking_the_chest() -> Result<()> {
    let mut field = enter(TRIET_START, 219, None)?;
    field.advance_until(FieldSession::player_has_control)?;
    let player = field.events.world.controlled_actor;
    field.actor_mut(player).position = [-4180., -2000., 78.];
    field.actor_mut(player).face(270.);
    field.step(FieldInput {
        pressed_buttons: [Button::Ring].into(),
        ..Default::default()
    })?;
    field.ticks(90, FieldInput::default())?;
    assert!(field.events.world.event_flags.contains(&271));
    for id in [7551, 7552] {
        assert!(!field.events.world.actors.contains_key(&id));
    }
    assert!(field.player_has_control());
    Ok(())
}

#[test]
#[ignore = "requires locally cooked fields; no devices"]
fn triet_mimic_blocks_walking_like_an_ordinary_chest() -> Result<()> {
    let mut field = enter(TRIET_START, 219, None)?;
    field.advance_until(FieldSession::player_has_control)?;
    // This chest is a scripted model actor, so its animation drives the lid.
    let chest = field.actor(8300).clone();
    // The script places it at height 15; it then settles on the floor below it.
    assert_eq!(chest.position[..2], [-4126., 1764.]);
    assert!(chest.collidable);
    let player = field.events.world.controlled_actor;
    let player_radius = field.actor(player).radius;
    let start = [
        chest.position[0] + 160.,
        chest.position[1],
        chest.position[2],
    ];
    field.events.world.field_camera = None;
    for enabled in [true, false] {
        field.actor_mut(8300).collidable = enabled;
        field.actor_mut(player).position = start;
        let approach = FieldInput {
            direction: [-1., 0.],
            ..Default::default()
        };
        field.ticks(40, approach)?;
        if enabled {
            let x = field.actor(player).position[0];
            assert!(x >= chest.position[0] + chest.radius + player_radius, "{x}");
            assert!(x < start[0], "player never approached the chest");
        }
        // After 60 blocked ticks movement can ease to half the player's radius.
        field.ticks(40, approach)?;
        let position = field.actor(player).position;
        if enabled {
            assert!(
                position[0] >= chest.position[0] + chest.radius + player_radius * 0.5,
                "{position:?}"
            );
        } else {
            assert!(position[0] < chest.position[0], "{position:?}");
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires locally cooked fields; no devices"]
fn triet_memory_circle_replaces_sealed_geometry_when_unlocked() -> Result<()> {
    let mut field = enter(TRIET_START, 220, None)?;
    field.advance_until(FieldSession::player_has_control)?;
    let point = &field.events.world.save_points[0];
    let id = point.actor;
    let flag = point.unlock_flag.context("sealed circle flag")?;
    let check = |field: &FieldSession, hidden: &str| {
        let actor = &field.events.world.actors[&id];
        let names = &field.events.resources().actor_model(actor).unwrap().names;
        for (node, name) in names.iter().enumerate() {
            assert_eq!(
                actor.appearance.hidden_nodes.contains(&(node as u16)),
                name.starts_with(hidden),
                "{name} visibility with {hidden} hidden"
            );
        }
    };
    check(&field, "LIVE_");
    assert_eq!(field.actor(id).animation.as_ref().unwrap().rate, 0.);
    field.events.world.event_flags.insert(flag);
    field.step(FieldInput::default())?;
    check(&field, "HID_");
    assert!(field.actor(id).animation.as_ref().unwrap().rate > 0.);
    Ok(())
}

#[test]
#[ignore = "requires locally cooked fields; no devices"]
fn balacruf_light_column_stops_before_remiel_descends() -> Result<()> {
    let mut field = enter(BALACRUF_START, 510, None)?;
    let light = field
        .events
        .resources()
        .resolve(
            symphonia_constants::FieldModelId::LightCylinder.raw() as i32,
            resonance_events::ResourceKind::Model,
        )
        .map_err(anyhow::Error::msg)?;
    let (mut saw_column, mut saw_remiel) = (false, false);
    field.replay(|field| {
        let world = &field.events.world;
        let column = world.model_particles.values().any(|p| p.resource == light);
        saw_column |= column;
        saw_remiel |= world
            .actors
            .get(&1000)
            .is_some_and(|actor| actor.visible && actor.position[2] < 1300.);
        if saw_remiel {
            assert!(!column, "Balacruf light column outlived its event");
        }
        Ok(saw_remiel && field.player_has_control())
    })?;
    assert!(saw_column);
    Ok(())
}

#[test]
#[ignore = "requires locally cooked fields; no devices"]
fn thoda_ring_shots_light_both_torches_and_fill_the_upper_cup() -> Result<()> {
    use resonance_events::ring::SorcerersRing;
    let mut field = enter(THODA_START, 9, None)?;
    field.advance_until(FieldSession::player_has_control)?;
    for (target, flag, ring) in [
        (102, 150, SorcerersRing::Fire),
        (103, 151, SorcerersRing::Fire),
        (100, 152, SorcerersRing::Water),
    ] {
        assert!(!field.events.world.event_flags.contains(&flag));
        let center = field.actor(target).position;
        field.party_mut().travel.sorcerers_ring = ring;
        let player = field.events.world.controlled_actor;
        let actor = field.actor_mut(player);
        if target == 100 {
            actor.position = [center[0], center[1] - 300., 0.];
            // Approach from the front, through the cup's invisible talk marker.
            // A side-only shot misses that marker and cannot catch interception.
            field.ticks(30, field.walking([0., 1.]))?;
            // Keep the shot off-centre: the assembly's visual bounds overlap
            // this path, but the cup's authored target should receive the hit.
            field.actor_mut(player).position[0] -= 24.;
        } else {
            actor.position = [center[0] + 150., center[1], 0.];
            actor.face(270.);
        }
        field.step(FieldInput {
            pressed_buttons: [Button::Ring].into(),
            ..Default::default()
        })?;
        for _ in 0..600 {
            field.step(FieldInput::default())?;
            if field.events.world.event_flags.contains(&flag) && field.player_has_control() {
                break;
            }
        }
        assert!(
            field.events.world.event_flags.contains(&flag) && field.player_has_control(),
            "ring {ring:?} did not activate Thoda target {target}"
        );
    }
    Ok(())
}

#[test]
#[ignore = "requires locally cooked Iselia fields and overworld; no devices"]
fn iselia_first_tutorial_skips_both_battles_and_enters_the_overworld() -> Result<()> {
    let mut field = enter(MARTEL_START, 332, Some(2500))?;
    field.party_mut().formation = [1, 2, 3]
        .into_iter()
        .map(native::<resonance_content::characters::Entry>)
        .collect::<Result<_>>()?;
    field.advance_until(FieldSession::player_has_control)?;
    assert!(field.events.trigger(2002, false)?);
    // The field requests two tutorial encounters. Supply victory explicitly;
    // this checks the field continuation, not an implemented combat runner.
    for formation in [1, 2] {
        field.advance_until(|field| field.events.world.battle_request.is_some())?;
        let request = field.events.world.battle_request.as_ref().unwrap();
        assert_eq!(
            request.setup.encounter,
            resonance_events::battle::Encounter::Formation(native(formation)?)
        );
        skip_battle(&mut field)?;
    }
    field.advance_until(FieldSession::player_has_control)?;
    assert!(field.events.exploration_error.is_none());

    // The north gate is the first cold world load on the New Game route.
    // Field-only checks miss stale shared dependencies in worlds/world.json.
    assert!(field.events.trigger(1006, true)?);
    field.advance_until(|field| field.events.world.world_transition.is_some())?;
    let request = field.events.world.world_transition.as_ref().unwrap();
    assert_eq!(
        request.target,
        resonance_events::WorldTarget::Landmark {
            key: native(2)?,
            direction: 6
        }
    );
    let root = assets_root()?;
    let package = crate::overworld::Package::prepare(
        &root,
        &mut Default::default(),
        || false,
        resonance_content::diagnostics::Diagnostics::new(true),
    )?
    .world;
    let progress = field.events.persistent_state()?;
    let formation = progress.party.as_ref().unwrap().formation.clone();
    let mut world = resonance_game::overworld::Session::return_from_field(
        package.assets(resonance_content::overworld::World::Sylvarant, &progress)?,
        request,
        progress,
        field.play_time,
    )?;
    for _ in 0..120 {
        world.step(Default::default())?;
        if world.player_has_control() {
            break;
        }
    }
    assert!(world.player_has_control());
    assert_eq!(
        world.events.world.party.as_ref().unwrap().formation,
        formation
    );
    assert_eq!(
        world.travel.state().world,
        resonance_content::overworld::World::Sylvarant
    );
    Ok(())
}

#[test]
#[ignore = "requires locally cooked Martel fields; no devices"]
fn martel_golem_scene_precedes_the_ring_pickup() -> Result<()> {
    let mut field = enter(MARTEL_START, 308, None)?;
    field.advance_until(FieldSession::player_has_control)?;
    assert_eq!(field.story_progress()?, 104_000);
    let party = field.party();
    assert!(
        !party
            .items
            .contains_key(&native::<resonance_content::items::Entry>(
                resonance_events::ring::ITEM.into()
            )?)
    );
    assert_eq!(
        party.travel.sorcerers_ring,
        resonance_events::ring::SorcerersRing::Disabled
    );
    let ring = field
        .events
        .world
        .actors
        .get(&106)
        .context("ring on the altar")?;
    assert!(ring.visible && !ring.appearance.model_hidden);
    assert!(field.events.trigger(1014, false)?);
    field.advance_until(|field| field.events.world.battle_request.is_some())?;
    skip_battle(&mut field)?;
    field.advance_until(FieldSession::player_has_control)?;
    assert_eq!(field.story_progress()?, 105_000);
    assert!(field.events.world.event_flags.contains(&207));
    Ok(())
}

#[test]
#[ignore = "requires locally cooked Mana bridge assets; no devices"]
fn mana_enemies_respect_closed_bridge_barriers() -> Result<()> {
    let mut field = configured(MANA_START, 366, |entry| {
        entry
            .persistent
            .memory
            .write(0xcc, symphonia_script::Width::S32, 12_000)?;
        entry.position = [40., 0., 7.];
        Ok(())
    })?;
    field.advance_until(FieldSession::player_has_control)?;
    let enemy = *field
        .events
        .world
        .actors
        .iter()
        .find(|(_, a)| a.enemy.is_some())
        .context("bridge-room enemy")?
        .0;
    let start = [650., 605., 309.2];
    let target = [350., 605., 309.2];
    for open in [false, true] {
        if open {
            field.events.world.actors.remove(&800);
        }
        let actor = field.actor_mut(enemy);
        actor.position = start;
        actor.autonomy = None;
        actor.collidable = false;
        actor.motion = Some(resonance_events::ActorMotion { target, speed: 4. });
        field.ticks(100, FieldInput::default())?;
        let x = field.actor(enemy).position[0];
        if open {
            assert!(
                (x - target[0]).abs() < 1.,
                "open bridge stopped enemy at {x}"
            );
        } else {
            assert!(
                x < start[0] && x >= 595.,
                "closed barrier let enemy through to {x}"
            );
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires locally cooked Triet town; no devices"]
fn triet_genis_returns_to_idle_after_getup() -> Result<()> {
    let mut field = configured(TRIET_START, 485, |entry| {
        entry
            .persistent
            .memory
            .write(0x40, symphonia_script::Width::S32, 1_306_000)?;
        entry.persistent.event_flags.insert(1749);
        Ok(())
    })?;
    let (mut getup, mut released) = (false, false);
    field.replay(|f| {
        if let Some(actor) = f.events.world.actors.get(&3) {
            getup |= actor.animation.as_ref().is_some_and(|a| {
                a.resource == symphonia_constants::FieldAnimationId::GenisMotionE100.raw()
            });
            released |= getup
                && !actor.scripted_animation
                && actor.animation.as_ref().is_some_and(|a| {
                    Some(a.resource) == actor.model_resource() && a.blend_ticks > 0
                });
        }
        Ok(released && f.player_has_control())
    })?;
    Ok(())
}

#[test]
#[ignore = "requires locally cooked fields; no devices"]
fn story_scenes_reach_their_next_stage() -> Result<()> {
    for (map, before, after, trigger) in [
        (347, 1_305_000, 1_402_000, Some(3003)),
        (276, 1_107_000, 1_108_000, None),
        (276, 2_401_000, 2_402_000, None),
        (535, 2_302_000, 2_303_000, None),
        (376, 10_101_000, 10_101_500, Some(1005)),
    ] {
        let mut field = configured(TRIET_START, map, |entry| {
            entry
                .persistent
                .memory
                .write(0x40, symphonia_script::Width::S32, before)?;
            entry.position = [0.; 3];
            Ok(())
        })?;
        if let Some(trigger) = trigger {
            field.advance_until(FieldSession::player_has_control)?;
            assert!(field.events.trigger(trigger, false)?);
        }
        field.until(FieldInput::default(), |f| {
            Ok(!f.player_has_control() || f.events.world.blocked_by_movie())
        })?;
        for tick in 0..SCENE_TIMEOUT {
            if field.events.battle_pending() {
                // Event skipping leaves encounters to the player. Complete them
                // explicitly in this fixture, after checking that skip preserves them.
                let event_tick = field.events.tick();
                assert!(!field.can_skip_event());
                assert!(field.skip_event_step()?);
                assert!(field.events.battle_pending());
                assert_eq!(field.events.tick(), event_tick);
                assert!(skip_battle(&mut field)?);
            }
            let choosing = field
                .events
                .world
                .choices
                .values()
                .any(|c| c.operation.is_pending());
            let done = if choosing {
                // Skipping leaves choices to the player; this route takes the first option.
                field.step(FieldInput {
                    pressed_buttons: dialogue_input()
                        .pressed_buttons
                        .with(Button::Accept, tick % 2 == 0),
                    ..dialogue_input()
                })?;
                false
            } else {
                field.skip_event_step()?
            };
            if done || field.events.world.field_transition.is_some() {
                break;
            }
            anyhow::ensure!(
                tick + 1 < SCENE_TIMEOUT,
                "scene {map}: cutscene skip timed out"
            );
        }
        assert!(
            field.story_progress()? >= after,
            "scene {map}: skipping stopped at story {:?}, choices={:?}, transition={:?}",
            field.story_progress(),
            field.events.world.choices,
            field.events.world.field_transition
        );
        if map == 276 && before == 1_107_000 {
            let party = field.events.world.party.as_ref().unwrap();
            assert_eq!(
                (
                    party.member(&native(2)?).unwrap().ex_gems[0],
                    party.member(&native(2)?).unwrap().ex_skills[0].clone()
                ),
                (1, Some(native(1)?))
            );
            assert_eq!(
                (
                    party.member(&native(9)?).unwrap().ex_gems[0],
                    party.member(&native(9)?).unwrap().ex_skills[0].clone()
                ),
                (1, Some(native(5)?))
            );
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires locally cooked fields; no devices"]
fn first_fire_bridge_returns_control() -> Result<()> {
    let mut field = enter(TRIET_START, 220, Some(1_302_000))?;
    field.advance_until(FieldSession::player_has_control)?;
    let position = field.actor(5020).position;
    field.actor_mut(1).position = [position[0], position[1] + 250., position[2] - 70.];
    field.actor_mut(1).face(0.);
    field.step(FieldInput {
        pressed_buttons: [Button::Ring].into(),
        ..Default::default()
    })?;
    field.until(dialogue_input(), |f| {
        Ok(f.events.world.event_flags.contains(&232) && f.player_has_control())
    })?;
    assert!(field.player_has_control());
    assert_eq!(
        field
            .events
            .world
            .fade
            .as_ref()
            .map_or(0., |f| f.alpha(field.events.tick())),
        0.
    );
    Ok(())
}

#[test]
#[ignore = "requires locally cooked fields; no devices"]
fn post_base_triet_scene() -> Result<()> {
    let mut field = enter(TRIET_START, 527, Some(1_202_000))?;
    field.advance_until(FieldSession::player_has_control)?;
    assert_eq!(field.story_progress()?, 1_203_000);
    Ok(())
}
