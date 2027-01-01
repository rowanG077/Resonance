use super::*;
use resonance_content::Required;
use resonance_content::overworld::World::Sylvarant;
use resonance_events::{AudioCommand::Named, NamedAudioCommand::Sound, WorldTarget};

fn enter(map: u32, position: [f32; 3]) -> Result<Scene> {
    enter_story(map, position, &[], 14_000_000)
}

fn enter_story(map: u32, position: [f32; 3], flags: &[u16], story: i32) -> Result<Scene> {
    let mut field = Install::new()?.field(map)?.story(story, |entry, library| {
        entry.allow_incomplete_scripts = true;
        entry.position = position;
        entry.persistent.event_flags.insert(22);
        entry.persistent.event_flags.extend(flags);
        let party = entry.persistent.party.as_mut().unwrap();
        party.formation = crate::test_support::formation(library, 1..=4)?;
        party.gald = 100_000;
        party.travel.overworld = Some(new_game::tests::on_foot(Sylvarant, [9770., 23500.])?);
        Ok(())
    })?;
    settle(&mut field)?;
    Ok(field)
}

fn settle(field: &mut Scene) -> Result<()> {
    field.advance_until(|field| {
        field.player_has_control()
            || field.events.world.world_transition.is_some()
            || field.events.world.field_transition.is_some()
    })
}

fn camera_view(field: &Scene) -> ([f32; 3], f32) {
    let camera = field.camera();
    (camera.angles, camera.distance)
}

fn walk_to(field: &mut Scene, target: [f32; 2], confirm: bool) -> Result<()> {
    for _ in 0..600 {
        let Some(mut input) = field.approach(target, 8.) else {
            return Ok(());
        };
        if field.world().world_transition.is_some() {
            return Ok(());
        }
        input.pressed_buttons = input.pressed_buttons.with(Button::Accept, confirm);
        field.step(input)?;
        field.check_script()?;
    }
    anyhow::bail!(
        "walking to {target:?} stuck at {:?}",
        field.player().position
    )
}

fn walk_path(field: &mut Scene, points: &[[f32; 2]]) -> Result<()> {
    for &point in points {
        walk_to(field, point, false)?;
    }
    Ok(())
}

fn returned_landmark(field: &Scene) -> Result<resonance_content::overworld::landmarks::Key> {
    field.check_script()?;
    let request = field
        .world()
        .world_transition
        .as_ref()
        .context("missing world transition")?;
    let WorldTarget::Landmark { key, .. } = &request.target else {
        anyhow::bail!("expected landmark, got {:?}", request.target);
    };
    Ok(key.clone())
}

fn talk(field: &mut Scene, id: i32) -> Result<()> {
    field
        .events
        .interact(id)?
        .require_with(|| format!("missing interaction {id}"))?;
    settle(field)?;
    field.check_script()
}

fn rest(field: &mut Scene) -> Result<()> {
    use resonance_game::field::FieldAction;
    field.idle(40)?;
    field.check_script()?;
    field
        .action_prompt()
        .is_some_and(|p| p.action == FieldAction::Rest)
        .require("missing rest prompt")?;
    field.press(Button::Accept)?;
    settle(field)?;
    field.check_script()
}

fn played(field: &Scene, first: usize, selector: u32) -> Result<bool> {
    let expected = field.namespace()?.native_key(selector)?;
    Ok(field.audio.commands[first..]
        .iter()
        .any(|(_, _, command)| matches!(command, Named(Sound {sound, ..}) if sound == &expected)))
}

fn cast(field: &mut Scene) -> Result<usize> {
    field.idle(50)?;
    let first = field.audio.commands.len();
    let hold = FieldInput {
        held_buttons: [Button::Ring].into(),
        ..Default::default()
    };
    field.step(FieldInput {
        pressed_buttons: [Button::Ring].into(),
        ..hold
    })?;
    field.ticks(4, hold)?;
    Ok(first)
}

const APPROACH_BED: &[[f32; 2]] = &[[0., 100.], [137., -16.]];

scenarios! {
    "requires RESONANCE_TEST_ASSETS; device-free exploration";

    yuan_keeps_his_wings_when_the_departure_script_reuses_their_id(
        s = Install::new()?.field(416)?.story(10_502_000, |entry, library| {
            entry.position = [3044., -963., 379.];
            entry.persistent.event_flags.insert(63);
            entry.persistent.party.as_mut().unwrap().formation = [1, 2, 3, 5, 6, 7, 8, 9]
                .into_iter().map(|id| library.native_key(id)).collect::<Result<_>>()?;
            Ok(())
        })?
    ) {
        {
            s.regain_control()?;
            s.trigger(2500, false)?;
            let local = resonance_content::field::LOCAL_MODEL_RESOURCES.start;
            let (mut original, mut duplicate) = (false, false);
            let battles = s.replay(|f| {
                let actors = &f.world().actors;
                if let Some(wings) = actors.get(&90025) {
                    assert_eq!(wings.native_resource, Some(local + 2));
                    original = true;
                    duplicate |= actors.iter().any(|(&id, a)| {
                        id < 0 && a.wings.is_some() && a.native_resource == Some(local)
                    });
                }
                Ok(f.player_has_control() && mission(f, 0x40) == 10_602_000)
            })?;
        } => [original, duplicate, battles => 1];
    }

    salvation_stairs_and_world_exits_are_walkable(s = enter(95, [-300., -200., 8.])?) {
        {
            walk_path(s, &[
                [-475., -210.], [-486., -100.], [-500., -20.],
                [-488., 70.], [-458., 170.], [-447., 245.],
            ])?;
            settle(s)?;
        } => [s.target_field() => Some(&s.namespace()?.native_key(96)?)];
        {
            let exits = [
                ([-110., 750., 6.], [-110., 940.]),
                ([-650., -950., 6.], [-650., -1200.]),
            ];
            let mut destinations = Vec::new();
            for (start, exit) in exits {
                let mut outside = enter(81, start)?;
                walk_to(&mut outside, exit, true)?;
                settle(&mut outside)?;
                destinations.push(returned_landmark(&outside).with_context(|| format!("exit at {exit:?}"))?);
            }
        } => [destinations => [s.namespace()?.native_key(28)?, s.namespace()?.native_key(28)?]];
    }

    linkite_conversations_restore_walking_on_the_floor(s = enter(243, [0.; 3])?) {
        {
            for id in 101..=104 {
                talk(s, id).with_context(|| format!("caravan conversation {id}"))?;
            }
            let before = s.player().position;
        } => [s.collision().ground_surface(before).is_some()];
        {
            s.ticks(30, directional([1., 0.]))?;
            let [x, y, _] = s.player().position;
        } => [(x - before[0]).hypot(y - before[1]) > 30.];
    }

    triet_hole_examination_shows_lloyds_reaction(s = enter(485, [-2701., 914., -86.])?) {
        {
            let id = s.world().controlled_actor;
            s.actor_mut(id).face(270.);
        } => [s.interaction_target() => Some(401)];
        {
            s.press(Button::Accept)?;
            let mut reaction = None;
            for _ in 0..10 {
                if let Some(e) = s.world().emotes.values().find(|e| e.id == -100) {
                    reaction = Some((e.actor, e.kind, e.duration));
                    break;
                }
                s.idle(1)?;
            }
        } => [reaction => Some((id, resonance_events::emote::Kind::Sweat, Some(30)))];
        { settle(s)?; } => [s.events.exploration_error.is_none()];
    }

    iselia_denial_preserves_the_return_to_world(s = enter(346, [0.; 3])?) {
        {} => [returned_landmark(s)? => s.namespace()?.native_key(2)?];
    }

    palmacosta_inn_rest_preserves_field_control(s = enter(59, [0.; 3])?) {
        { talk(s, 2001)?; } => [
            s.party().gald => 99_760, s.party().viewed_skits.contains(&s.namespace()?.native_key(454)?),
        ];
        {
            walk_to(s, [80., 0.], false)?;
            walk_to(s, [80., -105.], true)?;
            settle(s)?;
        } => [s.target_field() => Some(&s.namespace()?.native_key(54)?)];
    }

    salvation_beds_preserve_npcs_camera_and_downstairs_exit(
        s = enter_story(96, [137., -37., 0.], &[192], 14_000_000)?
    ) {
        { rest(s).context("first rest")?; } => [s.actor(101).collidable];
        {
            talk(s, 101).context("grandma stopped responding")?;
            walk_path(s, APPROACH_BED)?;
            rest(s).context("second rest")?;
            walk_path(s, &[
                [0., 100.], [-75., 200.], [-75., 350.], [-150., 390.], [-249., 440.],
            ])?;
            settle(s)?;
        } => [s.target_field() => Some(&s.namespace()?.native_key(95)?)];
    }

    gaoracchia_enemy_encounters_the_party_while_sunlight_is_held(
        s = Install::new()?.field(516)?.story(11_203_000, |entry, library| {
            entry.position = [308., -1650., -35.]; // In the approaching enemy's path.
            let party = entry.persistent.party.as_mut().unwrap();
            party.formation = vec![library.native_key(1)?];
            party.items.insert(library.native_key(ring::ITEM.into())?, 1);
            party.travel.sorcerers_ring = SorcerersRing::Sunlight;
            party.travel.ring_timer = 1000;
            Ok(())
        })?
    ) {
        {
            s.regain_control()?;
            let beam = FieldInput { held_buttons: [Button::Ring].into(), ..Default::default() };
            s.ticks(10, beam)?;
        } => [!s.world().effects.model_particles.is_empty(), !s.events.battle_pending(), !s.player_has_control()];
        { s.ticks(120, beam)?; } => [s.events.battle_pending()];
    }

    thoda_rocks_stay_paused_and_entrance_ambience_is_prepared(s = enter(6, [395., -213., 0.])?) {
        {
            for _ in 0..300 {
                let rock = s.actor(6010).animation.as_ref().context("missing rock animation")?;
                assert_eq!(rock.sample(s.events.tick(), 0, rock.duration_ticks as f32), 0.);
                s.idle(1)?;
            }
            s.player_mut().position = [433., 2420., 333.];
            let first = s.audio.commands.len();
            s.idle(10)?;
        } => [played(s, first, 9000)?, s.events.exploration_error.is_none()];
    }

    thoda_balance_keeps_scripted_movement_and_puzzle_audio(
        s = Install::new()?.field(9)?.story(2_100_000, |entry, library| {
            entry.position = [-870., -300., 0.];
            entry.heading = 180.;
            set_mission(entry, 0x4c, 201)?;
            entry.persistent.event_flags.insert(151);
            let party = entry.persistent.party.as_mut().unwrap();
            party.formation = vec![library.native_key(1)?];
            party.items.insert(library.native_key(55)?, 1);
            party.travel.sorcerers_ring = SorcerersRing::Fire;
            Ok(())
        })?
    ) {
        {
            settle(s)?;
            let first = cast(s)?;
            s.replay(|s| Ok(s.player_has_control() && s.flag(155)))?;
        } => [played(s, first, 8999)?, played(s, first, 8967)?]; // Mechanism and fire ambience.
        {
            s.party_mut().travel.sorcerers_ring = SorcerersRing::Water;
            let player = s.world().controlled_actor;
            s.place_player([-1108., -600., 0.], 180.);
            let first = cast(s)?;
            let rumble = s.namespace()?.native_key(9006)?;
            s.replay(|s| {
                let playing = s.audio.commands[first..].iter().any(|(_, _, command)| {
                    matches!(command, Named(Sound {sound, repeat: true, volume: 127, ..})
                        if sound == &rumble)
                });
                Ok(s.player_has_control() && playing)
            })?;
        } => [s.events.exploration_error.is_none()];
        {
            let first = s.audio.commands.len();
            s.actor_mut(player).position = [-2480., -605., -550.];
            s.idle(80)?;
        } => [played(s, first, 8978)?]; // West door opening.
        {
            let first = s.audio.commands.len();
            s.trigger(1004, true)?;
            s.replay_to_exit()?;
        } => [played(s, first, 8979)?]; // Walking through the door.
    }
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS; early-story repeated rest"]
fn early_salvation_repeated_rest_preserves_field_control() -> Result<()> {
    let mut field = enter_story(96, [137., -37., 0.], &[192], 1_101_000)?;
    let view = camera_view(&field);
    for attempt in 1..=3 {
        field.party_mut().members[0].hp = 1;
        rest(&mut field).with_context(|| format!("rest {attempt}"))?;
        observe! {format_args!("Salvation rest {attempt}");
            field.party().members[0].hp > 1,"rest did not heal";
            field.actor(101).collidable,"rest disabled grandma's collision";
            camera_view(&field)=>view,"rest reset the camera";
        }
        walk_path(&mut field, APPROACH_BED)?;
    }
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS; cooked Fire Seal enemy contact"]
fn fire_seal_skipped_battles_preserve_field_control() -> Result<()> {
    let mut field = enter_story(219, [0.; 3], &[], 1_101_000)?;
    field.check_script().context("Fire Seal entry")?;
    let enemies: Vec<_> = field.enemies().map(|(id, _)| id).collect();
    let start = field.player().position;
    for &enemy in &enemies {
        field.player_mut().position = start;
        let view = camera_view(&field);
        let battles = field.party().battles.total;
        field
            .events
            .contact_enemy(enemy)?
            .require_with(|| format!("failed contact with {enemy}"))?;
        field.until(dialogue_input(), |s| {
            Ok(s.player_has_control()
                && s.party().battles.total == battles + 1
                && !s.world().actors.contains_key(&enemy))
        })?;
        field
            .check_script()
            .with_context(|| format!("enemy {enemy}"))?;
        assert_eq!(
            camera_view(&field),
            view,
            "battle reset camera, enemy {enemy}"
        );
        let [x, y, _] = field.player().position;
        field.ticks(10, directional([1., 0.]))?;
        let after = field.player().position;
        ((after[0] - x).hypot(after[1] - y) > 1.).require_with(|| {
            format!(
                "walking frozen after {enemy}: ({x}, {y}) -> {after:?}; control={}",
                field.player_has_control()
            )
        })?;
        field.idle(60)?; // One second of grace between battles.
    }
    assert_eq!(enemies.len(), 3, "Fire Seal test missed an enemy");
    Ok(())
}
