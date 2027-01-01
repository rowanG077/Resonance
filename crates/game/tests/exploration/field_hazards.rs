//! Room scripts own hazard recovery; exercise them through ordinary field updates.
use super::*;
use resonance_events::input::Button;
use resonance_game::{
    field::{Prepared, navigation::WalkMesh},
    menu::Resources,
};

fn room(map: u32, position: [f32; 3]) -> FieldSession {
    let key = common::original(map);
    let files = common::scene_files(&key);
    let assets = files.field(&key).unwrap();
    let mesh = WalkMesh::new(&assets.ground).unwrap();
    let height = mesh.height(position, 32.).expect("walkable start");
    assert!(
        (height - position[2]).abs() <= 32.,
        "field {map}: start height"
    );
    let content = Resources::load(files).unwrap();
    let party = Party::new(&content.session, Default::default()).unwrap();
    let library = common::library();
    let maps = library.catalogue().unwrap();
    let entry = FieldEntry {
        persistent: common::progress(party, 12_203_000).unwrap(),
        position,
        available_fields: maps.select((251..=266).map(common::original)).unwrap(),
        ..Default::default()
    };
    let scene = Prepared::captured(assets, content).unwrap();
    let mut session = scene.enter(entry).unwrap();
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
        assert!(hit, "beam crossing missed the room's hit script");
        for _ in 0..400 {
            session.silent(recovery);
        }
        let reset = session.actor(block);
        let player = session.player().position;
        observe!(format_args!("laser recovery {recovery:?}, player {player:?}");
            reset.instance != instance;
            reset.visible && reset.pushable;
            reset.opacity => 255;
            (reset.position[2] - 1.).abs() < 0.01;
            reset.position[..2] => [0., 900.];
            session.world().grabbed_block => None;
            session.player_has_control();
            player[1] > 510., "hit recovery must clear the beam";
            session.checkpoint().unwrap().field => common::original(257);
        );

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
