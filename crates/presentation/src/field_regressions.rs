//! Device-free gameplay regressions using test-only progression fixtures.
//! Runtime menus and destination shortcuts do not participate in these tests.
use resonance_events::input::Button;
mod crafting;
mod exploration;
mod fixtures;
mod fog;
mod iselia;
mod movement;
mod progression;
mod scenes;
use crate::field_test::{SCENE_TIMEOUT, Scene, dialogue_input};
use crate::new_game;
use new_game::tests::scenarios::{observe, scenarios};
use resonance_events::{
    effect::StunEffect,
    ring::{self, SorcerersRing},
};
use symphonia_constants::FieldAnimationId;

use crate::test_support::installed_assets as assets_root;
use anyhow::{Context as ContextExt, Result};
use fixtures::*;
use resonance_content::field::document::Key as FieldKey;
use resonance_events::{Actor, GameWorld};
use resonance_game::field::{FieldEntry, FieldInput, FieldSession};

#[test]
#[ignore = "requires locally cooked fields; no devices"]
fn fixed_camera_save_rebuilds_the_room_view() -> Result<()> {
    let root = assets_root()?;
    let mut field = ASGARD_RANCH
        .at([-400., -1500., -100.])
        .mission(211, 0xe0, 3200)?;
    field.regain_control()?;
    let camera = field.camera();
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

fn native<T: resonance_content::resources::Resource>(
    id: u32,
) -> Result<resonance_content::resources::Key<T>> {
    let library = resonance_content::library::Library::open(&assets_root()?, &[])?;
    library.native_key::<T>(id)
}
fn native_field(id: u32) -> Result<FieldKey> {
    native(id)
}
fn set_mission(entry: &mut FieldEntry, address: u16, value: i32) -> Result<()> {
    entry
        .persistent
        .memory
        .write(address, symphonia_script::Width::S32, value)?;
    Ok(())
}

fn alternating_accept(pressed: bool) -> FieldInput {
    let mut input = dialogue_input();
    input.pressed_buttons = input.pressed_buttons.with(Button::Accept, pressed);
    input
}

fn directional(direction: [f32; 2]) -> FieldInput {
    FieldInput {
        direction,
        ..Default::default()
    }
}

impl Scene {
    fn world(&self) -> &GameWorld {
        &self.events.world
    }
    fn player(&self) -> &Actor {
        self.actor(self.world().controlled_actor)
    }
    fn player_mut(&mut self) -> &mut Actor {
        self.actor_mut(self.world().controlled_actor)
    }
    fn place_player(&mut self, position: [f32; 3], heading: f32) {
        let actor = self.player_mut();
        actor.position = position;
        actor.face(heading);
    }
    fn target_field(&self) -> Option<&FieldKey> {
        self.world().field_transition.as_ref().map(|r| &r.map)
    }
    fn check_field(&self, map: u32) -> Result<()> {
        let target = native_field(map)?;
        anyhow::ensure!(
            self.target_field() == Some(&target),
            "field {} at {:?}: expected {target}, got {:?}",
            self.field.field,
            self.player().position,
            self.target_field()
        );
        Ok(())
    }
    fn enemies(&self) -> impl Iterator<Item = (i32, &resonance_events::Enemy)> {
        self.world()
            .actors
            .iter()
            .filter_map(|(&id, a)| Some((id, a.enemy.as_ref()?)))
    }
    fn trigger(&mut self, key: u32, confirm: bool) -> Result<()> {
        anyhow::ensure!(
            self.events.trigger(key, confirm)?,
            "trigger {key} unavailable in {}",
            self.field.field
        );
        Ok(())
    }
    fn enemy(&self, id: i32) -> &resonance_events::Enemy {
        self.actor(id).enemy.as_ref().unwrap()
    }
    fn camera(&self) -> &resonance_events::camera::CameraRig {
        self.world().field_camera.as_ref().unwrap()
    }
    fn flag(&self, flag: u16) -> bool {
        self.world().event_flags.contains(&flag)
    }
    fn idle(&mut self, ticks: usize) -> Result<()> {
        self.ticks(ticks, FieldInput::default())
    }
    fn press(&mut self, button: Button) -> Result<()> {
        self.step(FieldInput {
            pressed_buttons: [button].into(),
            ..Default::default()
        })
    }
    fn check_script(&self) -> Result<()> {
        if let Some(reason) = &self.events.exploration_error {
            anyhow::bail!(
                "field {} fell back to exploration: {reason}",
                self.field.field
            );
        }
        Ok(())
    }
    fn regain_control(&mut self) -> Result<()> {
        self.advance_until(FieldSession::player_has_control)
    }
    fn win_battle(&mut self) -> Result<()> {
        self.advance_until(|field| field.events.world.battle_request.is_some())?;
        assert!(skip_battle(self)?);
        self.regain_control()
    }
    fn exit(&mut self, key: u32, confirm: bool) -> Result<()> {
        self.trigger(key, confirm)?;
        self.advance_until(|field| field.events.world.field_transition.is_some())
    }
    fn replay_to_exit(&mut self) -> Result<()> {
        self.replay(|scene| Ok(scene.target_field().is_some()))?;
        Ok(())
    }
}
#[test]
#[ignore = "requires locally cooked fields; no devices"]
fn speculative_ticks_match_real_field_steps_and_report_cpu_cost() -> Result<()> {
    let mut field = MARTEL_START.story(107_000).playable(308)?;
    let mut baseline = MARTEL_START.story(107_000).playable(308)?;
    let mut measurements = crate::test_support::PredictionMeasurements::new()?;
    let assert_poses = |actual: &FieldSession, expected: &FieldSession| {
        let actors = &actual.events.world.actors;
        let reference = &expected.events.world.actors;
        assert_eq!(actors.len(), reference.len());
        for (id, actor) in actors {
            let other = &reference[id];
            assert_eq!(
                (actor.position, actor.heading),
                (other.position, other.heading),
                "actor {id}"
            );
        }
    };
    let random = |s: &Scene| (s.world().random_state, s.world().gameplay_random);
    let audio = |s: &Scene| format!("{:?}", s.world().audio_commands);
    let mut endpoints = 0;
    for tick in 0..240 {
        let mut input = directional([if tick % 60 < 30 { 0.25 } else { -0.25 }, 0.]);
        // Exercise real ring scripts, particles, RNG and owned operations.
        if tick == 120 {
            input.pressed_buttons = [Button::Ring].into();
        }
        let before_tick = field.events.tick();
        let before_audio = audio(&field);
        let before_random = random(&field);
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
        assert_eq!(random(&field), before_random);
        assert_eq!(audio(&field), before_audio);
        field.step(input)?;
        baseline.step(input)?;
        assert_eq!(random(&field), random(&baseline));
        assert_eq!(field.world().event_flags, baseline.world().event_flags);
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
fn sylvarant_electrified_drones_open_the_panel_door() -> Result<()> {
    use resonance_events::ring::ElectricOrbKind;
    let mut field = BASE_ENTRANCE.story(1_105_100).playable(268)?;
    field.party_mut().travel.sorcerers_ring =
        SorcerersRing::ElectricOrb(ElectricOrbKind::Sylvarant);
    assert!(!field.flag(154));
    assert!(field.world().actors.contains_key(&200));
    for (id, x) in [(8001, -1000.), (8002, 1000.)] {
        field.regain_control()?;
        let drone = field.actor_mut(id);
        drone.position = [x, 900., 0.];
        drone.face(180.);
        let ai = drone.autonomy.as_mut().unwrap();
        ai.activity = resonance_events::Activity::Walk;
        ai.initialized = true;
        ai.remaining = 500;
        field.place_player([x, 1300., 0.], 0.);
        field.press(Button::Ring)?;
        field.until(dialogue_input(), |field| {
            skip_battle(field)?;
            Ok(if id == 8001 {
                field.world().actors.contains_key(&401)
            } else {
                field.flag(154)
            })
        })?;
        let enemy = field.enemy(id);
        assert_eq!(enemy.stun_effect(), Some(StunEffect::Electric));
        let effects = &field.world().billboards;
        assert!(
            effects
                .values()
                .any(|spark| spark.alpha(field.events.tick()) > 0.)
        );
        if id == 8001 {
            assert!(enemy.pause_ticks > 0);
            assert!(field.world().actors.contains_key(&401));
            assert!(!field.flag(154));
        } else {
            // Opening the door replaces both temporary stuns with a scripted pause.
            for drone in [8001, 8002] {
                assert_eq!(field.enemy(drone).pause_ticks, -1);
            }
        }
    }
    assert!(
        field.flag(154),
        "both electrified panels must open the door"
    );
    let mut previous = [field.actor(8001).position, field.actor(8002).position];
    field.until(dialogue_input(), |field| {
        skip_battle(field)?;
        for (id, before) in [8001, 8002].into_iter().zip(&mut previous) {
            let actor = field.actor(id);
            let enemy = actor.enemy.as_ref().unwrap();
            let distance = (actor.position[0] - before[0]).hypot(actor.position[1] - before[1]);
            anyhow::ensure!(
                distance <= enemy.alert_speed.max(enemy.normal_speed) + 1.,
                "drone {id} jumped {distance} while opening the door"
            );
            *before = actor.position;
        }
        Ok(field.player_has_control() && !field.world().actors.contains_key(&200))
    })?;
    // Both live orbs resume applying their timed stun once the scene releases input.
    for drone in [8001, 8002] {
        assert!(field.enemy(drone).pause_ticks > 0);
    }
    assert!(field.world().triggers.iter().any(|t| t.key == 7010));
    field.player_mut().position = [-1000., 1500., 0.];
    for tick in 0..600 {
        field.step(FieldInput {
            direction: field.walking([-1., 0.]).direction,
            ..alternating_accept(tick % 2 == 0)
        })?;
        if field.target_field().is_some() {
            break;
        }
    }
    field
        .check_field(269)
        .context("walk through the opened panel door")?;
    field.check_script()?;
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
        let (_, assets) =
            document::capture_scene(&mut snapshot, &library.native_key(map)?, || false)?;
        let mut field = destination.configured(map, |entry| {
            if let Some((address, value)) = mission {
                set_mission(entry, address, value)?;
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

#[test]
#[ignore = "requires locally cooked fields; no devices"]
fn thoda_ring_shots_light_both_torches_and_fill_the_upper_cup() -> Result<()> {
    let mut field = THODA_START.playable(9)?;
    for (target, flag, ring) in [
        (102, 150, SorcerersRing::Fire),
        (103, 151, SorcerersRing::Fire),
        (100, 152, SorcerersRing::Water),
    ] {
        assert!(!field.flag(flag));
        let center = field.actor(target).position;
        field.party_mut().travel.sorcerers_ring = ring;
        let player = field.world().controlled_actor;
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
        field.press(Button::Ring)?;
        for _ in 0..600 {
            field.step(FieldInput::default())?;
            if field.flag(flag) && field.player_has_control() {
                break;
            }
        }
        assert!(
            field.flag(flag) && field.player_has_control(),
            "ring {ring:?} did not activate Thoda target {target}"
        );
    }
    Ok(())
}

#[test]
#[ignore = "requires locally cooked Mana bridge assets; no devices"]
fn mana_enemies_respect_closed_bridge_barriers() -> Result<()> {
    let mut field = MANA_START.at([40., 0., 7.]).mission(366, 0xcc, 12_000)?;
    field.regain_control()?;
    let enemy = field.enemies().next().context("bridge-room enemy")?.0;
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
        field.idle(100)?;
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
#[ignore = "requires locally cooked fields; no devices"]
fn story_scenes_reach_their_next_stage() -> Result<()> {
    for (map, before, after, trigger) in [
        (347, 1_305_000, 1_402_000, Some(3003)),
        (276, 1_107_000, 1_108_000, None),
        (276, 2_401_000, 2_402_000, None),
        (535, 2_302_000, 2_303_000, None),
        (376, 10_101_000, 10_101_500, Some(1005)),
    ] {
        let mut field = TRIET_START.story(before).at([0.; 3]).enter(map)?;
        if let Some(trigger) = trigger {
            field.regain_control()?;
            field.trigger(trigger, false)?;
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
                field.step(alternating_accept(tick % 2 == 0))?;
                false
            } else {
                field.skip_event_step()?
            };
            if done || field.target_field().is_some() {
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
            for (id, skill) in [(2, 1), (9, 5)] {
                let member = field.party().member(&native(id)?).unwrap();
                assert_eq!(member.ex_gems[0], 1, "member {id}");
                assert_eq!(member.ex_skills[0], Some(native(skill)?), "member {id}");
            }
        }
    }
    Ok(())
}
