use super::*;

const NORTH: [f32; 2] = [0., 1.];
const SOUTH: [f32; 2] = [0., -1.];
const EAST: [f32; 2] = [1., 0.];
const WEST: [f32; 2] = [-1., 0.];

impl Scene {
    fn grip(&mut self, block: i32) -> Result<()> {
        self.press(Button::Accept)?;
        assert_eq!(
            self.world().grabbed_block,
            Some(block),
            "block {block} at {:?}",
            self.actor(block).position
        );
        Ok(())
    }

    fn grab(&mut self, block: i32, [dx, dy]: [f32; 2]) -> Result<()> {
        let [x, y, z] = self.actor(block).position;
        self.place_player(
            [x - dx * 125., y - dy * 125., z],
            dx.atan2(-dy).to_degrees(),
        );
        self.grip(block)
    }

    fn push(&mut self, direction: [f32; 2], ticks: usize) -> Result<()> {
        for _ in 0..ticks {
            self.step(block_input(self, direction))?;
        }
        Ok(())
    }

    /// Check every grid stop. Triet holds one camera-relative input throughout
    /// the row. The Martel approach follows the turning camera on each frame.
    fn slide(
        &mut self,
        block: i32,
        direction: [f32; 2],
        cells: usize,
        regrab: bool,
        path: Slide,
    ) -> Result<()> {
        let [x, y, _] = self.actor(block).position;
        self.grab(block, direction)?;
        let held = block_input(self, direction);
        for cell in 1..=cells {
            let distance = 150. * cell as f32;
            match path {
                Slide::Triet => {
                    self.ticks(50, held)?;
                    let expected = [x + direction[0] * distance, y + direction[1] * distance];
                    let actual = self.actor(block).position;
                    assert!(
                        (actual[0] - expected[0]).abs() < 1.
                            && (actual[1] - expected[1]).abs() < 1.,
                        "block {block}, regrab={regrab}: expected {expected:?}, got {actual:?}"
                    );
                }
                Slide::Martel(gap) => {
                    self.push(direction, 50)?;
                    let expected = -1375. + distance;
                    let actual = self.actor(block).position;
                    assert!(
                        (actual[1] - expected).abs() < 1.,
                        "gap {gap}, regrab={regrab}: stopped before {expected}: {actual:?}"
                    );
                }
            }
            if regrab && cell < cells {
                self.idle(1)?;
                self.grip(block)?;
            }
        }
        Ok(())
    }

    fn walk(&mut self, direction: [f32; 2], ticks: usize) -> Result<()> {
        for _ in 0..ticks {
            self.step(self.walking(direction))?;
        }
        Ok(())
    }
}

enum Slide {
    Martel(u16),
    Triet,
}

scenarios! {
    "requires locally cooked fields; no devices";

    martel_golem_blocks_fill_both_north_gaps(
        s = MARTEL_START.story(105_000).playable(308)?; regrab in [false, true]
    ) {
        {
            for (cells, flag, placed) in [(3, 209, 5003), (4, 210, 5004)] {
                observe!(!s.flag(flag), s.actor(placed).model_collision.is_none(), s.events.contact_enemy(101)?);
                s.win_battle()?;
                // Deliver the script-created block through the upper room's center hole.
                for (axis, target) in [(1, -1375.), (0, -890.)] {
                    let delta = target - s.actor(5000).position[axis];
                    let mut direction = [0.; 2];
                    direction[axis] = delta.signum();
                    let distance = (delta.abs() / 150.).round() as usize;
                    if distance > 0 {
                        s.grab(5000, direction)?;
                        s.push(direction, distance * 50)?;
                        s.idle(1)?;
                        assert!((s.actor(5000).position[axis] - target).abs() < 1.);
                    }
                }
                s.idle(70)?;
                assert!((s.actor(5000).position[2] + 800.).abs() < 1.);
                s.slide(5000, NORTH, cells, regrab, Slide::Martel(flag))?;
                s.idle(70)?;
                observe!(
                    s.flag(flag), !s.world().actors.contains_key(&5000),
                    s.actor(placed).model_collision.is_some(), s.player_has_control(),
                );
            }
            let player = s.world().controlled_actor;
            s.actor_mut(player).position = [-890., -1050., -800.];
            s.ticks(75, s.walking(NORTH))?;
            let [_, y, z] = s.actor(player).position;
        } => [y > -800., (z + 799.).abs() < 1.];
    }

    triet_two_blocks_fill_the_gap_and_allow_crossing(
        s = TRIET_START.playable(220)?; (order, regrab) in [
            ([5000, 5001], false), ([5000, 5001], true),
            ([5001, 5000], false), ([5001, 5000], true),
        ]
    ) {
        {
            for (index, block) in order.into_iter().enumerate() {
                let [x, y, _] = s.actor(block).position;
                let lane = 75. - y;
                let destination = if index == 0 { -1125. } else { -1275. };
                for (direction, distance) in [([0., lane.signum()], lane.abs()), (WEST, x - destination)] {
                    let cells = (distance / 150.).round() as usize;
                    s.slide(block, direction, cells, regrab, Slide::Triet)?;
                    s.idle(30)?;
                }
                let placed = match (block, index) {
                    (5000, 0) => 589, (5000, _) => 588, (5001, 0) => 590, _ => 230,
                };
                assert!(s.actor(block).position[2] < -100.);
                assert!(s.flag(placed), "block {block} at {:?} did not persist its placement", s.actor(block).position);
            }
            let player = s.world().controlled_actor;
            // Cross from the original floor as the camera turns on the bridge.
            s.walk(EAST, 38)?;
        } => [s.actor(player).position[0] > -1050.];
        { s.walk(WEST, 70)?; } => [s.actor(player).position[0] < -1250., s.actor(player).position[2].abs() < 1.];
        {
            for _ in 0..210 {
                s.walk(SOUTH, 1)?;
                if s.world().battle_request.is_some() {
                    assert!(skip_battle(s)?);
                    s.regain_control()?;
                }
            }
            let [_, y, z] = s.actor(player).position;
        } => [y < -700., z > 300.];
    }

    triet_marked_tiles_stop_blocks(
        s = TRIET_START.playable(220)?; (block, direction, stop) in [(5000, NORTH, 825.), (5001, SOUTH, -825.)]
    ) {
        {
            s.grab(block, direction)?;
            s.push(direction, 200)?;
        } => [(s.actor(block).position[1] - stop).abs() < 1.];
    }

    generator_blocks_reach_the_lift_and_drop_from_ledges(
        s = BASE_GENERATOR.playable(279)?; (block, position, expected, ticks) in [
            (300, [-250., 150., 0.], [-675., 150., 0.], 100),
            (303, [-250., -150., 150.], [-675., -150., 0.], 100),
            (301, [500., 150., 0.], [-675., 150., 0.], 350),
        ]
    ) {
        {
            if block == 301 {
                s.actor_mut(300).position = [-825., 150., 0.];
                s.actor_mut(301).position = [375., 150., 0.];
            }
            s.actor_mut(1).position = position;
            s.actor_mut(1).face(270.);
            s.press(Button::Accept)?;
            s.push(WEST, ticks)?;
            s.idle(30)?;
        } => [s.actor(block).position => expected, s.player_has_control()];
    }

    forest_cliff_jumps_reach_each_ledge(s = MARTEL_START.story(303_000).at([-480., 1250., 0.]).playable(193)?) {
        {
            s.until(s.walking(WEST), |f| Ok(!f.player_has_control()))?;
            s.regain_control()?;
        } => [s.story_progress()? => 304_000];
        {
            let mut stalled = None;
            for (jump, height) in [
                (2000, 250.), (2002, 0.), (2000, 250.), (2001, 500.),
                (2005, 250.), (2001, 500.), (2003, 750.), (2007, 500.),
            ] {
                s.trigger(jump, true)?;
                s.regain_control()?;
                let landed = s.player().position;
                assert!(s.player().attachment.is_none());
                assert!((landed[2] - height).abs() < 2., "jump {jump}: {landed:?}, expected height {height}");
                for direction in [EAST, WEST, NORTH, SOUTH] {
                    s.ticks(10, directional(direction))?;
                    if s.actor(1).position != landed { break; }
                }
                if s.actor(1).position == landed {
                    stalled = Some(jump);
                    break;
                }
            }
        } => [stalled => None];
    }
}

#[test]
#[ignore = "requires locally cooked fields; no devices"]
fn stacked_blocks_can_be_moved_in_martel_triet_and_palmacosta() -> Result<()> {
    for (fixture, map, block) in [
        (MARTEL_START.story(107_000), 308, 5003),
        (TRIET_START, 220, 5000),
        (PALMACOSTA_RANCH, 202, 1001),
    ] {
        let mut field = fixture.playable(map)?;
        let mut upper = field.actor(block).clone();
        upper.position[2] = upper.collision_bounds().1[2];
        if map == 308 {
            upper.position = [-890., -925., -700.];
        }
        upper.visible = true;
        upper.pushable = true;
        upper.interaction_label = 20;
        upper.radius = 50.;
        field.events.world.insert_actor(6000, upper);
        if map != 308 {
            let mut support = field.actor(block).clone();
            support.position[1] -= 150.;
            support.pushable = false;
            field.events.world.insert_actor(6001, support);
        }
        field.idle(30)?;
        let start = field.actor(6000).position;
        let player = field.events.world.controlled_actor;
        field.place_player([start[0], start[1] - 125., start[2]], 180.);
        field.grip(6000)?;
        // Cross the stack edge onto ordinary ground, then return over it.
        let directions: &[f32] = if map == 308 { &[1., -1.] } else { &[1.] };
        for &sign in directions {
            let before = field.actor(6000).position[1];
            field.push([0., sign], 50)?;
            assert!(
                (field.actor(6000).position[1] - before) * sign > 100.,
                "map {map}, direction {sign}, from {before}: block {:?}, player {:?}, grip {:?}",
                field.actor(6000).position,
                field.actor(player).position,
                field.events.world.grabbed_block
            );
            if map == 308 && sign > 0. {
                let at_edge = field.actor(6000).position;
                field.push([0., sign], 50)?;
                assert_eq!(
                    field.actor(6000).position,
                    at_edge,
                    "block entered the marked approach to the stairs"
                );
            }
        }
        if map != 308 {
            field.idle(30)?;
            assert!(
                field.actor(6000).position[2] < start[2] - 100.,
                "map {map}: block did not fall"
            );
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires locally cooked fields; no devices"]
fn asgard_crates_can_be_pushed_and_pulled_to_reach_the_backdoor() -> Result<()> {
    let mut field = ASGARD_RANCH.configured(208, |entry| {
        set_mission(entry, 0xe0, 3200)?;
        let party = entry.persistent.party.as_mut().unwrap();
        party.formation = [5, 2, 3]
            .into_iter()
            .map(native::<resonance_content::characters::Entry>)
            .collect::<Result<_>>()?;
        party.field_leader = Some(native(5)?);
        Ok(())
    })?;
    field.regain_control()?;
    for (block, facing, movement, cells) in [
        (211, SOUTH, SOUTH, 1),
        (212, WEST, WEST, 2),
        (213, NORTH, SOUTH, 2),
    ] {
        let start = field.actor(block).position;
        field.grab(block, facing)?;
        field.push(movement, cells * 50)?;
        field.step(FieldInput::default())?;
        let end = field.actor(block).position;
        for axis in 0..2 {
            assert!((end[axis] - start[axis] - movement[axis] * 150. * cells as f32).abs() < 1.);
        }
    }
    let player = field.events.world.controlled_actor;
    for target in [
        [1425., 750.],
        [1425., 1030.],
        [1575., 1300.],
        [1575., 1500.],
    ] {
        for _ in 0..240 {
            let position = field.actor(player).position;
            let delta = [target[0] - position[0], target[1] - position[1]];
            let distance = delta[0].hypot(delta[1]);
            if distance < 5. || field.events.world.field_transition.is_some() {
                break;
            }
            field.step(field.walking(delta.map(|v| v / distance)))?;
        }
    }
    field.check_field(215)
}

fn block_input(field: &Scene, direction: [f32; 2]) -> FieldInput {
    use resonance_events::input::{Button, Buttons};
    let camera = field.camera();
    let angle =
        -(camera.target[0] - camera.position[0]).atan2(camera.target[1] - camera.position[1]);
    let angle = (angle / std::f32::consts::FRAC_PI_2).round() * std::f32::consts::FRAC_PI_2;
    let direction = [
        angle.cos() * direction[0] + angle.sin() * direction[1],
        -angle.sin() * direction[0] + angle.cos() * direction[1],
    ];
    FieldInput {
        direction,
        held_buttons: [
            (Button::Left, direction[0] < -0.5),
            (Button::Right, direction[0] > 0.5),
            (Button::Down, direction[1] < -0.5),
            (Button::Up, direction[1] > 0.5),
        ]
        .into_iter()
        .filter_map(|(button, held)| held.then_some(button))
        .collect::<Buttons>()
        .with(Button::Accept, true),
        ..Default::default()
    }
}
