//! Room scripts own hazard recovery; exercise them through ordinary field updates.
use super::*;
use resonance_events::input::Button;

fn room(map: u32, position: [f32; 3]) -> FieldSession {
    let key = common::original(map);
    let files = common::scene_files(&key);
    let assets = files.field(&key).unwrap();
    assert!(
        resonance_game::field::navigation::WalkMesh::new(&assets.ground)
            .unwrap()
            .height(position, 32.)
            .is_some_and(|height| (height - position[2]).abs() <= 32.),
        "field {map}: fixture must start on walkable ground"
    );
    let data = Arc::new(SessionData::load(&files).unwrap());
    let entry = FieldEntry {
        persistent: common::progress(Party::new(&data, Default::default()).unwrap(), 12_203_000)
            .unwrap(),
        position,
        available_fields: common::library()
            .catalogue()
            .unwrap()
            .select((251..=266).map(common::original))
            .unwrap(),
        ..Default::default()
    };
    let content = resonance_game::menu::Resources::prepared(files, data, None);
    let mut session = FieldSession::enter_captured(&assets, content, entry).unwrap();
    for _ in 0..60 {
        session.silent(Idle);
    }
    assert!(session.player_has_control());
    session
}

fn walk(session: &mut FieldSession, [x, y]: [f32; 2], mut input: FieldInput) {
    let camera = session.camera();
    let angle =
        -(camera.target[0] - camera.position[0]).atan2(camera.target[1] - camera.position[1]);
    input.direction = [
        angle.cos() * x + angle.sin() * y,
        -angle.sin() * x + angle.cos() * y,
    ];
    session.silent(input);
}

#[test]
#[ignore = "requires locally cooked fields; no devices"]
fn renegade_lasers_present_both_directions_every_update() {
    for (map, position, count, reversed) in [
        (257, [0., 575., 0.], 2, false),
        (265, [-600., 2000., 1.], 5, true),
    ] {
        let mut session = room(map, position);
        for _ in 0..10 {
            session.silent(Idle);
            let world = session.world();
            let beams: Vec<_> = world
                .effects
                .billboards
                .values()
                .filter(|effect| effect.recipe == 70 && effect.born == world.tick)
                .collect();
            observe!(format_args!("field {map}, tick {}",world.tick);
                beams.len() => count, "all laser births must reach presentation";
                beams.iter().all(|effect| effect.alpha(world.tick) > 0.);
                beams.iter().any(|e| e.size.iter().any(|v| *v < 0.)) => reversed, "beam direction coverage";
            );
        }
    }
}

#[test]
#[ignore = "requires locally cooked fields; no devices"]
fn renegade_laser_hit_resets_the_grabbed_block_and_returns_control() {
    let hold = FieldInput {
        held_buttons: [Button::Accept].into(),
        ..Default::default()
    };
    let grab = FieldInput {
        pressed_buttons: hold.held_buttons,
        ..hold
    };
    for recovery in [FieldInput::default(), hold] {
        let mut session = room(257, [0., 575., 0.]);
        let block = 3102;
        let instance = session.actor(block).instance;
        session.silent(grab);
        assert_eq!(session.world().grabbed_block, Some(block));
        let hit = (0..80).any(|_| {
            walk(&mut session, [0., -1.], hold);
            session.world().mapped_input_disabled
        });
        assert!(
            hit,
            "pushing across the beam must trigger the room's hit script"
        );
        for _ in 0..400 {
            session.silent(recovery);
        }
        let world = session.world();
        let reset = &world.actors[&block];
        assert_ne!(reset.instance, instance);
        assert!(reset.visible && reset.pushable);
        assert_eq!(reset.opacity, 255);
        assert!((reset.position[2] - 1.).abs() < 0.01);
        assert_eq!(reset.position[..2], [0., 900.]);
        assert_eq!(world.grabbed_block, None);
        assert!(session.player_has_control());
        let player = session.player().position;
        assert!(
            player[1] > 510.,
            "hit recovery must clear the beam: {player:?}"
        );
        let checkpoint = session.checkpoint().expect("recovered room can be saved");
        assert_eq!(checkpoint.field, common::original(257));

        // Walk back to the replacement and move it using the same controls.
        session.poll(
            100,
            |s| s.player().position[1] >= 775.,
            |s, _| walk(s, [0., 1.], Idle.input()),
        );
        session.silent(grab);
        assert_eq!(session.world().grabbed_block, Some(block));
        for _ in 0..50 {
            walk(&mut session, [0., 1.], hold);
        }
        assert_eq!(session.actor(block).position[..2], [0., 1050.]);
        session.silent(Idle);
        assert!(session.player_has_control());
    }
}
