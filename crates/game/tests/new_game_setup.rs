//! Original setup scenario; all retail dependencies remain in ignored cooked assets.
mod common;
use resonance_content::session::SessionData;
use resonance_events::{
    Actor, EventRuntime, GameWorld, camera::CameraRig, dialogue::ChoiceExit, party::Party,
};
use std::sync::Arc;
use symphonia_script::vm::Memory;

#[test]
#[ignore = "requires locally cooked fields; no devices"]
fn field_entry_has_a_pose_before_the_first_update() {
    use resonance_events::animation::slot;
    use resonance_game::field::{FieldEntry, FieldSession, PreparedProgram};
    for map in [7, 332, 481] {
        let key = common::original(map);
        let files = common::scene_files(&key);
        let assets = files.field(&key).unwrap();
        let data = Arc::new(SessionData::load(&files).unwrap());
        let party = Party::new(&data, Default::default()).unwrap();
        let leader = party.member(party.field_leader.as_ref().unwrap()).unwrap();
        let costume = files
            .catalogue::<resonance_content::costumes::Entry>()
            .unwrap()
            .get(&leader.costume)
            .unwrap();
        let model = files
            .catalogue::<resonance_content::field::document::Model>()
            .unwrap()
            .resolve(costume.field.as_ref().unwrap())
            .unwrap() as u32;
        let walk = assets
            .actors
            .iter()
            .find(|actor| actor.resource == model)
            .unwrap()
            .parts[0]
            .clips
            .iter()
            .find(|clip| clip.resource_slot == slot::WALK && clip.animation_resource.is_none())
            .unwrap();
        let selected = resonance_content::field::ServiceMotionBinding {
            motion: walk.motion.clone(),
            slot: walk.resource_slot,
        };
        let program = PreparedProgram::new(
            (*resonance_content::scenario::program(&files, &assets.script).unwrap()).clone(),
        );
        for idle_animation in [None, Some(selected)] {
            let expected = idle_animation
                .as_ref()
                .map_or(slot::IDLE, |binding| binding.slot);
            let session = FieldSession::enter_prepared(
                &program,
                &assets,
                FieldEntry {
                    idle_animation,
                    data: Some(data.clone()),
                    menu_files: files.clone(),
                    persistent: resonance_events::PersistentState {
                        party: Some(party.clone()),
                        ..Default::default()
                    },
                    ..Default::default()
                },
            )
            .unwrap();
            let world = &session.events.world;
            let actor = &world.actors[&world.controlled_actor];
            let animation = actor.animation.as_ref().expect("entry pose is missing");
            assert_eq!(Some(animation.resource), actor.resource);
            assert_eq!(animation.slot, expected);
            assert_eq!(animation.blend_weight(world.tick), 1.);
        }
    }
}

#[test]
#[ignore = "requires locally cooked field and session data; no devices"]
fn field_entry_binds_only_the_implicit_camera_to_the_restored_player() {
    use resonance_events::{PersistentState, camera::EntryCamera};
    use resonance_game::field::{FieldEntry, FieldSession};

    let files = common::scene_files(&common::original(332));
    let assets = files.field(&common::original(332)).unwrap();
    let data = Arc::new(common::session());
    let mut party = Party::new(&data, Default::default()).unwrap();
    party.formation = [1, 0, 2]
        .map(|i: usize| party.members[i].character.clone())
        .to_vec();
    party.field_leader = Some(party.formation[0].clone());
    let script = [4u16, 0, 0, 0, 0x20ff]
        .into_iter()
        .flat_map(u16::to_be_bytes)
        .collect::<Vec<_>>();
    for target in [resonance_events::CONTROLLED_ACTOR, 1, 20, 2] {
        let field = FieldSession::enter(
            &script,
            &assets,
            FieldEntry {
                persistent: PersistentState {
                    party: Some(party.clone()),
                    ..Default::default()
                },
                data: Some(data.clone()),
                camera: Some(resonance_game::field::CameraEntry::Entrance(
                    EntryCamera::following(target),
                )),
                menu_files: files.clone(),
                position: [100., 200., 300.],
                ..Default::default()
            },
        )
        .unwrap();
        let world = &field.events.world;
        assert_eq!(world.controlled_actor, 2);
        assert!(!world.actors.contains_key(&1));
        let expected = if target == resonance_events::CONTROLLED_ACTOR {
            2
        } else {
            target
        };
        assert_eq!(
            world.field_camera.as_ref().unwrap().current().actor,
            expected
        );
    }
}

#[test]
#[ignore = "requires locally imported Steam setup scenario/session data; no devices"]
fn original_setup_initializes_party_and_both_settings_routes_reach_classroom() {
    use resonance_content::options;
    use resonance_events::party::Settings;

    let library = common::library();
    let field = common::original(5);
    let classroom = common::original(340);
    let files = common::scene_files(&field);
    let assets = files.field(&field).unwrap();
    assets.validate().unwrap();
    let data = Arc::new(SessionData::load(&files).unwrap());
    let program = resonance_content::scenario::program(&files, &assets.script).unwrap();
    let mut resources = resonance_game::field::prepare_resource(&assets, &files).unwrap();
    resources.session_data = Some(data.clone());
    resources.fields = library
        .catalogue()
        .unwrap()
        .select([classroom.clone()])
        .unwrap();
    let resources = Arc::new(resources);
    let character = common::original::<resonance_content::characters::Entry>;
    let item = common::original::<resonance_content::items::Entry>;
    let arte = common::original::<resonance_content::arte::document::Entry>;
    let mut preferences = library
        .document::<options::Document>(options::PATH)
        .unwrap()
        .validated_defaults()
        .unwrap();
    // Steam setup leaves the player's audio output setting alone.
    preferences.stereo = false;
    for change_settings in [false, true] {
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
        world.party = Some(Party::new(&data, settings).unwrap());
        let mut events =
            EventRuntime::with_state(program.clone(), resources.clone(), world, Memory::default())
                .unwrap();
        let selections = if change_settings {
            // Yes, hide skit titles, manual battle controls, rumble off.
            &[0, 0, 2, 0][..]
        } else {
            &[1][..]
        };
        let mut selected = 0;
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
                    choice.selection.lines_mut().unwrap().selected_line = selections[selected];
                    selected += 1;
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
        assert_eq!(selected, selections.len());
        let transition = events
            .world
            .field_transition
            .as_ref()
            .expect("setup did not request the classroom");
        assert_eq!(transition.map, classroom);
        assert_eq!(transition.position, [-719., -371., 0.]);
        assert_eq!(transition.heading, 0.);
        let party = events.world.party.as_ref().unwrap();
        assert_eq!(party.gald, 500);
        assert_eq!(
            (1..=9)
                .map(|id| party.member(&character(id)).unwrap().level)
                .collect::<Vec<_>>(),
            [3, 1, 2, 7, 1, 1, 1, 1, 4]
        );
        assert_eq!(party.items.get(&item(1)), Some(&3));
        assert_eq!(party.items.get(&item(3)), Some(&1));
        assert_eq!(party.items.get(&item(11)), Some(&1));
        assert_eq!(party.items.get(&item(121)), Some(&3));
        assert_eq!(
            party.member(&character(1)).unwrap().equipment[0].as_ref(),
            Some(&item(135))
        );
        assert!(
            party
                .member(&character(9))
                .unwrap()
                .techniques
                .contains(&arte(34))
        );
        let mut expected = preferences.clone();
        if change_settings {
            expected.skit_notifications = false;
            expected.rumble = false;
        }
        assert_eq!(party.settings.preferences, expected);
        assert_eq!(
            party.settings.battle_controls[0],
            u8::from(!change_settings)
        );
        let old = transition.operation.clone();
        events.cancel();
        assert!(old.complete(None).is_err());
        assert!(events.world.field_transition.is_none());
    }
}
