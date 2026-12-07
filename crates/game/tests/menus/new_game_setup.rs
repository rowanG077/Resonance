//! Original setup scenario; all retail dependencies remain in ignored cooked assets.
use super::*;
use resonance_events::{Actor, GameWorld, camera::CameraRig, dialogue::ChoiceExit};
use resonance_game::field::{FieldEntry, FieldSession};
use symphonia_script::vm::Memory;

fn entry(party: &Party) -> FieldEntry {
    FieldEntry {
        persistent: resonance_events::PersistentState {
            party: Some(party.clone()),
            ..Default::default()
        },
        ..Default::default()
    }
}

#[test]
#[ignore = "requires locally cooked fields; no devices"]
fn field_entry_has_a_pose_before_the_first_update() -> Result<()> {
    use resonance_events::animation::slot;
    use resonance_game::field::PreparedProgram;
    for map in [7, 332, 481] {
        let key = common::original(map);
        let files = common::scene_files(&key);
        let assets = files.field(&key)?;
        let data = Arc::new(SessionData::load(&files)?);
        let party = Party::new(&data, Default::default())?;
        let leader = party.member(party.field_leader.as_ref().unwrap()).unwrap();
        let costume = files.catalogue()?.get(&leader.costume)?;
        let model = files
            .catalogue()?
            .resolve(costume.field.as_ref().context("missing player model")?)?
            as u32;
        let actor = assets
            .actors
            .iter()
            .find(|actor| actor.resource == model)
            .context("missing leader actor")?;
        let walk = actor.parts[0]
            .clips
            .iter()
            .find(|clip| clip.resource_slot == slot::WALK && clip.animation_resource.is_none())
            .context("no walk animation")?;
        let selected = resonance_content::field::ServiceMotionBinding {
            motion: walk.motion.clone(),
            slot: walk.resource_slot,
        };
        let program = PreparedProgram::new(
            (*resonance_content::scenario::program(&files, &assets.script)?).clone(),
        );
        let content = Resources::prepared(files, data, None);
        for idle_animation in [None, Some(selected)] {
            let expected = idle_animation
                .as_ref()
                .map_or(slot::IDLE, |binding| binding.slot);
            let session = FieldSession::enter_prepared(
                &program,
                &assets,
                content.clone(),
                FieldEntry {
                    idle_animation,
                    ..entry(&party)
                },
            )?;
            let world = &session.events.world;
            let actor = &world.actors[&world.controlled_actor];
            let animation = actor.animation.as_ref().expect("entry pose is missing");
            assert_eq!(Some(animation.resource), actor.resource);
            assert_eq!(animation.slot, expected);
            assert_eq!(animation.blend_weight(world.tick), 1.);
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires locally cooked field and session data; no devices"]
fn field_entry_binds_only_the_implicit_camera_to_the_restored_player() -> Result<()> {
    use resonance_events::camera::FieldCamera;

    let files = common::scene_files(&common::original(332));
    let assets = files.field(&common::original(332))?;
    let data = Arc::new(common::session());
    let mut party = Party::new(&data, Default::default())?;
    party.formation = [1, 0, 2]
        .map(|i: usize| party.members[i].character.clone())
        .to_vec();
    party.field_leader = Some(party.formation[0].clone());
    let script = [4u16, 0, 0, 0, 0x20ff]
        .into_iter()
        .flat_map(u16::to_be_bytes)
        .collect::<Vec<_>>();
    let content = Resources::prepared(files, data, None);
    for target in [resonance_events::CONTROLLED_ACTOR, 1, 20, 2] {
        let field = FieldSession::enter(
            &script,
            &assets,
            content.clone(),
            FieldEntry {
                camera: Some(resonance_game::field::CameraEntry::Entrance(
                    FieldCamera::following(target),
                )),
                position: [100., 200., 300.],
                ..entry(&party)
            },
        )?;
        let world = &field.events.world;
        let expected = if target == resonance_events::CONTROLLED_ACTOR {
            2
        } else {
            target
        };
        observe!(format_args!("field camera target {target}");
            world.controlled_actor => 2;
            !world.actors.contains_key(&1);
            world.field_camera.as_ref().unwrap().current().actor => expected;
        );
    }
    Ok(())
}

#[test]
#[ignore = "requires locally imported Steam setup scenario/session data; no devices"]
fn original_setup_initializes_party_and_both_settings_routes_reach_classroom() -> Result<()> {
    use resonance_content::options;
    use resonance_events::party::Settings;

    let library = common::library();
    let field = common::original(5);
    let classroom = common::original(340);
    let files = common::scene_files(&field);
    let assets = files.field(&field)?;
    assets.validate()?;
    let data = Arc::new(SessionData::load(&files)?);
    let program = resonance_content::scenario::program(&files, &assets.script)?;
    let mut resources = resonance_game::field::prepare_resource(&assets, &files)?;
    resources.session_data = Some(data.clone());
    resources.fields = library.catalogue()?.select([classroom.clone()])?;
    let resources = Arc::new(resources);
    let character = common::original::<resonance_content::characters::Entry>;
    let item = common::original::<resonance_content::items::Entry>;
    let arte = common::original::<resonance_content::arte::document::Entry>;
    let mut preferences = library
        .document::<options::Document>(options::PATH)?
        .validated_defaults()?;
    // Steam setup leaves the player's audio output setting alone.
    preferences.stereo = false;
    // Decline first. Then hide skit titles, select manual battle controls and disable rumble.
    for (change_settings, answers) in [(false, &[1][..]), (true, &[0, 0, 2, 0])] {
        let mut world = GameWorld::default();
        world.controlled_actor = 1;
        let mut actor = Actor::new(1, [0.; 3]);
        actor.character = Some(character(1));
        actor.party_member = true;
        world.actors.insert(1, actor);
        world.field_camera = Some(CameraRig::default());
        let settings = Settings {
            preferences: preferences.clone(),
            ..Default::default()
        };
        world.party = Some(Party::new(&data, settings)?);
        let mut events =
            EventRuntime::with_state(program.clone(), resources.clone(), world, Memory::default())?;
        let mut selections = answers.iter().copied();
        for _ in 0..2000 {
            if events.world.field_transition.is_some() {
                break;
            }
            for dialogue in events.world.dialogue.values() {
                if !dialogue.operation.progress().ready {
                    dialogue.operation.advance(1).unwrap();
                }
            }
            for (&slot, choice) in &mut events.world.choices {
                if choice.operation.is_pending() {
                    choice.selection.lines_mut().unwrap().selected_line =
                        selections.next().context("unexpected setup question")?;
                    choice.finish(ChoiceExit::Confirm).unwrap();
                    events.world.dialogue[&slot]
                        .operation
                        .complete(None)
                        .unwrap();
                }
            }
            events.world.audio_commands.clear();
            events.step().unwrap();
        }
        assert_eq!(selections.next(), None, "setup skipped a question");
        let transition = events
            .world
            .field_transition
            .as_ref()
            .context("setup did not request the classroom")?;
        let party = events.world.party.as_ref().unwrap();
        let member = |id| party.member(&character(id)).unwrap();
        let levels: [u8; 9] = std::array::from_fn(|i| member(i as u32 + 1).level);
        for (id, count) in [(1, 3), (3, 1), (11, 1), (121, 3)] {
            assert_eq!(party.items.get(&item(id)), Some(&count), "item {id}");
        }
        assert_eq!(member(1).equipment[0].as_ref(), Some(&item(135)));
        assert!(member(9).techniques.contains(&arte(34)));
        let mut expected = preferences.clone();
        if change_settings {
            expected.skit_notifications = false;
            expected.rumble = false;
        }
        observe!(format_args!("setup route {answers:?}");
            transition.map => classroom;
            transition.position => [-719., -371., 0.];
            transition.heading => 0.;
            party.gald => 500;
            levels => [3, 1, 2, 7, 1, 1, 1, 1, 4];
            party.settings.preferences => expected;
            party.settings.battle_controls[0] => u8::from(!change_settings);
        );
        let old = transition.operation.clone();
        events.cancel();
        assert!(old.complete(None).is_err());
        assert!(events.world.field_transition.is_none());
    }
    Ok(())
}
