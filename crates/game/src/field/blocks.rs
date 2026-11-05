//! Shared block controls; room scripts retain ownership of puzzle responses.
use super::{FieldInput, movement, navigation::WalkMesh};
use anyhow::{Context, Result};
use resonance_content::field::ServiceMotion;
use resonance_events::input::Button;
use resonance_events::{Animation, EventRuntime, GameWorld};

const GRIP_DISTANCE: f32 = 125.;
const CELL: f32 = 150.;
const STEP: f32 = CELL / MOVE_UPDATES as f32;
const MOVE_UPDATES: u8 = 50;
const STICK_THRESHOLD: f32 = 0.75;
const BLEND_UPDATES: u32 = 2;
#[cfg(test)]
const HOLD_CLIP: u16 = ServiceMotion::HoldBlock as u16;
#[cfg(test)]
const PUSH_CLIP: u16 = ServiceMotion::PushBlock as u16;

#[derive(Clone, Copy)]
enum Direction {
    North,
    East,
    South,
    West,
}
impl Direction {
    fn nearest([x, y]: [f32; 2]) -> Self {
        match (x.abs() > y.abs(), x > 0., y > 0.) {
            (true, true, _) => Self::East,
            (true, false, _) => Self::West,
            (false, _, true) => Self::South,
            (false, _, false) => Self::North,
        }
    }
    fn vector(self) -> [f32; 2] {
        match self {
            Self::North => [0., -1.],
            Self::East => [1., 0.],
            Self::South => [0., 1.],
            Self::West => [-1., 0.],
        }
    }
    fn heading(self) -> f32 {
        match self {
            Self::North => 0.,
            Self::East => 90.,
            Self::South => 180.,
            Self::West => 270.,
        }
    }
}
#[derive(Clone, Copy)]
enum Movement {
    Push,
    Pull,
}
#[derive(Clone)]
enum Phase {
    Holding,
    Moving {
        delta: [f32; 2],
        remaining: u8,
        movement: Movement,
    },
}
#[derive(Clone)]
struct Grip {
    block: i32,
    instance: u64,
    player: i32,
    player_instance: u64,
    model: u32,
    motions: [Animation; 3],
    facing: Direction,
    phase: Phase,
}
#[derive(Default, Clone)]
pub(super) struct Blocks {
    grip: Option<Grip>,
}
impl Blocks {
    pub fn settle(&mut self, world: &mut GameWorld, mesh: &WalkMesh) {
        // A push can move other blocks through the room script. Check support
        // between cells so a linked block crossing a pit finishes the same step.
        if !matches!(
            self.grip.as_ref().map(|g| &g.phase),
            Some(Phase::Moving { .. })
        ) {
            mesh.with_world_actors(world).settle_scenery(world);
        }
    }
    pub fn active(&self) -> bool {
        self.grip.is_some()
    }
    pub fn target(world: &GameWorld) -> Option<i32> {
        let player = world.actors.get(&world.controlled_actor)?;
        world.actor_order().iter().copied().find(|id| {
            world.actors.get(id).is_some_and(|block| {
                // Visibility only controls drawing; radar-hidden blocks still
                // accept the same grab controls as visible blocks.
                block.pushable && super::interaction_distance(player, block).is_some()
            })
        })
    }
    pub fn step(
        &mut self,
        events: &mut EventRuntime,
        mesh: &WalkMesh,
        input: FieldInput,
    ) -> Result<()> {
        if !self.active() && (!events.player_has_control() || !input.pressed(Button::Accept)) {
            return Ok(());
        }
        let mesh = &mesh.with_world_actors(&events.world);
        if self.grip.is_none() {
            let world = &events.world;
            if !world.input_enabled || world.mapped_input_disabled || !input.pressed(Button::Accept)
            {
                return Ok(());
            }
            let Some(id) = Self::target(world) else {
                return Ok(());
            };
            if !mesh.block_supported(&world.actors[&id]) {
                return Ok(());
            }
            let player = &world.actors[&world.controlled_actor];
            let model_id = player
                .model_resource()
                .context("block control requires a player model")?;
            let model = events
                .resources()
                .actor_model(player)
                .context("block player model is not prepared")?;
            let motion = |kind| model.service_animation(kind, 0).map_err(anyhow::Error::msg);
            let motions = [
                motion(ServiceMotion::HoldBlock)?,
                motion(ServiceMotion::PushBlock)?,
                motion(ServiceMotion::PullBlock)?,
            ];
            let world = &mut events.world;
            let block = &world.actors[&id];
            let (position, instance) = (block.position, block.instance);
            let player = world.actors.get_mut(&world.controlled_actor).unwrap();
            let facing = Direction::nearest([
                position[0] - player.position[0],
                position[1] - player.position[1],
            ]);
            let direction = facing.vector();
            for axis in 0..2 {
                player.position[axis] = position[axis] - direction[axis] * GRIP_DISTANCE;
            }
            player.face(facing.heading());
            player.interrupt_motion();
            self.grip = Some(Grip {
                block: id,
                instance,
                player: world.controlled_actor,
                player_instance: player.instance,
                model: model_id,
                motions,
                facing,
                phase: Phase::Holding,
            });
            world.grabbed_block = Some(id);
            world.input_enabled = false;
            return Ok(());
        }
        let world = &mut events.world;
        let grip = self.grip.as_mut().unwrap();
        let valid = world.controlled_actor == grip.player
            && world
                .actors
                .get(&grip.block)
                .is_some_and(|a| a.instance == grip.instance && a.pushable)
            && world.actors.get(&grip.player).is_some_and(|a| {
                a.instance == grip.player_instance && a.model_resource() == Some(grip.model)
            });
        let holding = matches!(grip.phase, Phase::Holding);
        let release = !valid
            || world.mapped_input_disabled
            || (holding && !world.input.held.contains(Button::Accept));
        let holding_mesh = (holding && !release).then(|| mesh.with_world_actors(world));
        if release
            || holding_mesh
                .as_ref()
                .is_some_and(|mesh| !mesh.block_supported(&world.actors[&grip.block]))
        {
            if let Some(player) = world
                .actors
                .get_mut(&grip.player)
                .filter(|a| a.instance == grip.player_instance)
            {
                // A room event may already own the player's hit animation and
                // retreat motion. Release only the animation supplied by grip.
                if player.animation.as_ref().is_some_and(|animation| {
                    grip.motions.iter().any(|binding| {
                        animation.resource == binding.resource
                            && animation.source == binding.source
                            && animation.slot == binding.slot
                    })
                }) {
                    player.scripted_animation = false;
                }
            }
            self.grip = None;
            world.grabbed_block = None;
            world.input_enabled = !world.mapped_input_disabled;
            return Ok(());
        }
        world.input_enabled = false;
        let mut motion = 0;
        if let Some(mesh) = holding_mesh {
            let forward = Direction::nearest(movement::camera_forward(world)).vector();
            let intent = movement::rotate_stick(forward, input.direction);
            let direction = grip.facing.vector();
            let along = intent[0] * direction[0] + intent[1] * direction[1];
            let movement = if along > STICK_THRESHOLD {
                Some(Movement::Push)
            } else if along < -STICK_THRESHOLD {
                Some(Movement::Pull)
            } else {
                None
            };
            if let Some(movement) = movement {
                let delta = direction.map(|v| {
                    v * if matches!(movement, Movement::Push) {
                        STEP
                    } else {
                        -STEP
                    }
                });
                if mesh.can_move_block(
                    &world.actors[&grip.block],
                    &world.actors[&world.controlled_actor],
                    delta.map(|v| v / STEP * CELL),
                ) {
                    grip.phase = Phase::Moving {
                        delta,
                        remaining: MOVE_UPDATES,
                        movement,
                    };
                }
            }
        }
        if let Phase::Moving {
            delta,
            remaining,
            movement,
        } = &mut grip.phase
        {
            motion = match movement {
                Movement::Push => 1,
                Movement::Pull => 2,
            };
            for id in [grip.block, grip.player] {
                let actor = world.actors.get_mut(&id).unwrap();
                for (position, distance) in actor.position.iter_mut().zip(delta.iter()) {
                    *position += distance;
                }
            }
            *remaining -= 1;
            if *remaining == 0 {
                grip.phase = Phase::Holding;
            }
        }
        let player = world.actors.get_mut(&grip.player).unwrap();
        player.interrupt_motion();
        let binding = &grip.motions[motion];
        if player.animation.as_ref().is_none_or(|animation| {
            animation.resource != binding.resource
                || animation.source != binding.source
                || animation.slot != binding.slot
        }) {
            let mut animation = binding.clone();
            animation.start_tick = world.tick + 1;
            animation.phase_tick = animation.start_tick;
            animation.blend_ticks = BLEND_UPDATES;
            player.animation = Some(animation);
            player.scripted_animation = true;
        }
        if let Some(animation) = &mut player.animation {
            animation.repeat = motion != 0;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::field::{
        FieldSession,
        tests::{empty_program, flat_floor, press, session, timeline, triangle_floor},
    };
    use resonance_content::field::{FIELD_SERVICE_MOTION_RESOURCE_BASE, ModelCollision};
    use resonance_content::test_support::{cuboid, solid_box};
    use resonance_events::{
        Actor, ActorRole, AnimationClip, ModelResource, ResourceLibrary, animation::AnimationSource,
    };
    use std::sync::Arc;

    const PUSH: [f32; 2] = [0., -1.];
    const PULL: [f32; 2] = [0., 1.];

    fn room() -> FieldSession {
        room_with_model_source(false)
    }
    fn room_with_model_source(own: bool) -> FieldSession {
        let mut resources = ResourceLibrary::default();
        let mut model = ModelResource {
            key: Some(
                resonance_content::field::document::ModelKey::new("models/field/room-player")
                    .unwrap(),
            ),
            ..Default::default()
        };
        let bank = FIELD_SERVICE_MOTION_RESOURCE_BASE + 1;
        let clips = resources.animations.entry(bank).or_default();
        for role in [
            ServiceMotion::HoldBlock,
            ServiceMotion::PushBlock,
            ServiceMotion::PullBlock,
        ] {
            let slot = role as u16;
            let clip = AnimationClip {
                duration_ticks: 60,
                attachments: None,
            };
            clips.insert(slot, clip.clone());
            model.clips.insert(slot + 100, clip);
            let mut binding = if own {
                Animation::new(0, slot + 100, 60, 0)
            } else {
                Animation::new(bank, slot, 60, 0)
            };
            binding.source = if own {
                AnimationSource::Model
            } else {
                AnimationSource::Resource
            };
            model.service_motions.insert(role, binding);
        }
        resources.models.insert(0, model);
        let mut events = EventRuntime::new(empty_program(), Arc::new(resources)).unwrap();
        events.world.controlled_actor = 1;
        events.world.input_enabled = true;
        events.world.insert_actor(1, Actor::new(0, [0., 120., 0.]));
        let mut block = Actor::new(2, [0.; 3]);
        block.pushable = true;
        block.radius = 50.;
        let cube = cuboid([-75., -75., 0.], [75., 75., CELL]);
        block.model_collision = Some(Arc::new(ModelCollision {
            floors: vec![cube.clone()],
            solids: vec![cube],
        }));
        events.world.insert_actor(2, block);
        let mut room = session(events);
        room.walkmesh = floor(1000.);
        room
    }
    fn floor(edge: f32) -> WalkMesh {
        WalkMesh::new(&[flat_floor(0, [-1000., 1000.], [-1000., edge], 0.)]).unwrap()
    }
    // A block update samples input, applies the grip, then runs the room event.
    // Settling is explicit because several cases interrupt a cell mid-move.
    impl FieldSession {
        #[track_caller]
        fn block_step(&mut self, input: FieldInput) -> Result<()> {
            self.events
                .world
                .input
                .sample(input.held_buttons, input.pressed_buttons);
            self.blocks.step(&mut self.events, &self.walkmesh, input)?;
            self.events.step()
        }

        #[track_caller]
        fn grab(&mut self) {
            self.block_step(press(Button::Accept)).unwrap();
        }

        #[track_caller]
        fn hold_cell(&mut self, direction: [f32; 2]) {
            timeline! { MOVE_UPDATES, self.block_step(held(direction)); }
        }

        #[track_caller]
        fn push(&mut self, expected: [f32; 3]) {
            self.grab();
            self.hold_cell(PUSH);
            assert_eq!(self.actor(2).position, expected);
        }

        fn neighbor(&mut self, position: [f32; 3], pushable: bool) -> &mut Actor {
            let mut other = self.actor(2).clone();
            other.position = position;
            other.pushable = pushable;
            self.events.world.insert_actor(3, other);
            self.actor_mut(3)
        }

        fn wall(&mut self, id: i32, low: [f32; 3], high: [f32; 3]) {
            let mut wall = Actor::new(id as u32, [0.; 3]);
            wall.model_collision = Some(solid_box(low, high));
            self.events.world.insert_actor(id, wall);
        }

        fn settle(&mut self) {
            self.blocks.settle(&mut self.events.world, &self.walkmesh);
        }
    }

    fn held(direction: [f32; 2]) -> FieldInput {
        FieldInput {
            held_buttons: [Button::Accept].into(),
            direction,
            ..Default::default()
        }
    }
    #[test]
    fn anchored_followers_stay_centred_while_pushing_and_releasing_blocks() {
        for direction in [PUSH, PULL] {
            let mut room = room();
            let mut follower = Actor::new(3, [50., 100., 0.]);
            follower.autonomy = Some(resonance_events::Autonomy::new(
                resonance_events::Behavior::AnchoredToPlayer,
                0.,
                follower.position,
            ));
            room.events.world.insert_actor(3, follower);
            room.grab();
            assert_eq!(room.events.world.grabbed_block, Some(2));
            assert_eq!(room.actor(3).position, room.actor(1).position);
            let start = room.actor(1).position;
            timeline! {
                MOVE_UPDATES, room.block_step(held(direction)),
                    each [room.actor(3).position => room.actor(1).position]
                    => [room.actor(1).position != start];
                1, room.block_step(FieldInput::default()) => [
                    room.events.world.grabbed_block => None,
                    room.actor(3).position => room.actor(1).position,
                ];
            }
        }
    }

    #[test]
    fn pushing_and_pulling_select_the_declared_motion_bindings() {
        for (own, direction, slot, displacement) in [
            (false, PUSH, 36, -150.),
            (false, PULL, 40, 150.),
            (true, PUSH, 136, -150.),
            (true, PULL, 140, 150.),
        ] {
            let mut room = room_with_model_source(own);
            room.grab();
            room.hold_cell(direction);
            assert_eq!(room.actor(2).position, [0., displacement, 0.]);
            let animation = room.actor(1).animation.as_ref().unwrap();
            let (resource, source) = if own {
                (0, AnimationSource::Model)
            } else {
                (
                    FIELD_SERVICE_MOTION_RESOURCE_BASE + 1,
                    AnimationSource::Resource,
                )
            };
            assert_eq!(animation.resource, resource);
            assert_eq!(animation.slot, slot);
            assert_eq!(animation.source, source);
        }
    }
    #[test]
    fn property_enabled_block_can_be_grabbed_moved_and_disabled() {
        for visible in [true, false] {
            let mut room = room();
            let block = room.actor_mut(2);
            block.role = ActorRole::Ordinary;
            block.pushable = true;
            block.visible = visible;
            room.grab();
            assert_eq!(room.events.world.grabbed_block, Some(2));
            room.hold_cell(PUSH);
            assert_eq!(room.actor(2).position, [0., -150., 0.]);
            room.actor_mut(2).pushable = false;
            room.block_step(held([0.; 2])).unwrap();
            assert_eq!(room.events.world.grabbed_block, None);
            assert!(room.events.player_has_control());
        }
    }

    #[test]
    fn gripping_uses_the_closest_face() {
        for (offset, direction) in [
            ([89., -90.], PUSH),
            ([90., -89.], [1., 0.]),
            ([-90., 89.], [-1., 0.]),
            ([89., 90.], PULL),
        ] {
            assert_eq!(Direction::nearest(offset).vector(), direction);
        }
    }
    #[test]
    fn released_button_finishes_the_cell_then_returns_control() {
        let mut room = room();
        room.grab();
        assert_eq!(room.actor(1).position, [0., 125., 0.]);
        room.block_step(held(PUSH)).unwrap();
        let started = room.actor(1).animation.as_ref().unwrap().start_tick;
        timeline! {
            49, room.block_step(FieldInput::default()) => [
                room.actor(2).position => [0., -150., 0.],
                room.actor(1).position => [0., -25., 0.],
                room.events.world.grabbed_block => Some(2),
                room.actor(1).animation.as_ref().unwrap().slot => PUSH_CLIP,
                room.actor(1).animation.as_ref().unwrap().start_tick => started,
                !room.events.player_has_control(),
            ];
            1, room.block_step(FieldInput::default()) => [
                room.events.world.grabbed_block => None,
                room.events.player_has_control(),
            ];
        }
    }
    #[test]
    fn pulling_checks_the_players_body_and_actual_retreat_position() {
        for (floor_edge, obstacle, moves) in [
            (280., None, true),
            (270., None, false),
            (1000., Some(([-50., 230., 0.], [50., 240., 50.])), false),
            (1000., Some(([-50., 230., 160.], [50., 240., 250.])), true),
        ] {
            let mut room = room();
            room.walkmesh = floor(floor_edge);
            if let Some((low, high)) = obstacle {
                room.wall(3, low, high);
            }
            room.grab();
            room.hold_cell(PULL);
            let moved = if moves { CELL } else { 0. };
            assert_eq!(room.actor(2).position, [0., moved, 0.]);
            assert_eq!(room.actor(1).position, [0., GRIP_DISTANCE + moved, 0.]);
        }
    }

    #[test]
    fn blocks_slide_past_neighbors_without_using_padded_walking_bounds() {
        for (floors, movable) in [(true, true), (false, true), (true, false)] {
            let mut room = room();
            let block = room.actor_mut(2);
            block.model_bounds = Some([[-75., -75., 0.], [75., 75., CELL]]);
            let collision = Arc::make_mut(block.model_collision.as_mut().unwrap());
            collision.solids = vec![cuboid([-115., -115., 0.], [115., 115., CELL])];
            if !floors {
                collision.floors.clear();
            }
            room.neighbor([CELL, 0., 0.], movable);
            room.push([0., -CELL, 0.]);
            room.hold_cell(PULL);
            assert_eq!(room.actor(2).position, [0.; 3]);
            assert!(
                !room
                    .collision()
                    .can_move_block(room.actor(2), room.actor(1), [CELL, 0.])
            );
        }
    }

    #[test]
    fn blocks_cannot_be_pushed_into_each_other() {
        let mut room = room();
        room.neighbor([0., -150., 0.], true);
        room.push([0., 0., 0.]);
        room.actor_mut(3).model_collision = None;
        room.hold_cell(PUSH);
        assert_eq!(room.actor(2).position, [0., -150., 0.]);
    }

    #[test]
    fn blocks_cross_a_slightly_raised_filled_pit_and_leave_it_again() {
        let mut room = room();
        let filled = room.neighbor([0., -2. * CELL, 1. - CELL], false);
        // Scenery solids already include clearance for a walking character.
        let collision = Arc::make_mut(filled.model_collision.as_mut().unwrap());
        for vertex in &mut collision.solids[0].vertices {
            vertex[0] *= 115. / 75.;
            vertex[1] *= 115. / 75.;
        }
        room.grab();
        for cell in 1..=3 {
            if cell == 2 {
                room.wall(4, [-75., -375., CELL + 0.5], [75., -225., 2. * CELL]);
                room.hold_cell(PUSH);
                assert_eq!(room.actor(2).position[1], -CELL);
                room.events.world.actors.remove(&4);
            }
            for _ in 0..MOVE_UPDATES {
                room.settle();
                room.block_step(held(PUSH)).unwrap();
            }
            room.settle();
            assert_eq!(room.actor(2).position[1], -CELL * cell as f32);
        }
        assert_eq!(room.actor(2).position[2], 0.);
    }

    #[test]
    fn a_pit_allows_a_push_and_then_a_fall_onto_the_floor_below() {
        let mut room = room();
        room.neighbor([0.; 3], true);
        for id in [1, 2] {
            room.actor_mut(id).position[2] = CELL;
        }
        room.walkmesh = WalkMesh::new(
            &[
                (resonance_content::field::CollisionQuery::Block as u32, 0.),
                ((1 << 19) | (1 << 22), CELL),
            ]
            .map(|(surface, z)| flat_floor(surface, [-1000., 1000.], [-1000., 1000.], z)),
        )
        .unwrap();
        room.push([0., -CELL, CELL]);
        for _ in 0..20 {
            room.settle();
            room.block_step(held(PUSH)).unwrap();
        }
        assert_eq!(room.actor(2).position, [0., -CELL, 0.]);
        assert!(room.events.player_has_control());
    }

    #[test]
    fn a_forbidden_surface_cannot_be_bypassed_using_the_floor_below() {
        let mut room = room();
        let floors = |height| {
            WalkMesh::new(&[
                flat_floor(0, [-1000., 1000.], [-1000., 1000.], height),
                flat_floor(
                    resonance_content::field::CollisionQuery::Block as u32,
                    [-100., 100.],
                    [-225., -75.],
                    20.,
                ),
            ])
            .unwrap()
        };
        room.walkmesh = floors(0.);
        room.push([0.; 3]);

        // An allowed platform above the tile supplies the actual supporting floor.
        room.walkmesh = floors(30.);
        for id in [1, 2] {
            room.actor_mut(id).position[2] = 30.;
        }
        room.hold_cell(PUSH);
        assert_eq!(room.actor(2).position, [0., -CELL, 30.]);
    }

    #[test]
    fn the_moving_block_cannot_supply_the_players_floor_over_a_gap() {
        let mut room = room();
        let platform = flat_floor(0, [-1000., 1000.], [0., 1000.], 0.);
        let pit = flat_floor(0, [-1000., 1000.], [-1000., 0.], -CELL);
        room.walkmesh = WalkMesh::new(&[platform, pit]).unwrap();
        room.push([0.; 3]);
        assert_eq!(room.actor(1).position, [0., GRIP_DISTANCE, 0.]);
    }

    #[test]
    fn pushing_cannot_cross_a_thin_wall() {
        let mut room = room();
        let wall = room.neighbor([0., -100., 0.], true);
        let geometry = Arc::make_mut(wall.model_collision.as_mut().unwrap());
        geometry.floors.clear();
        for vertex in &mut geometry.solids[0].vertices {
            vertex[1] *= 0.02;
        }
        room.push([0.; 3]);
    }

    #[test]
    fn model_support_overrides_pit_planes_but_disabled_collision_does_not() {
        for plane in [149., 150., 151.] {
            let mut room = room();
            room.walkmesh =
                WalkMesh::new(&[triangle_floor((1 << 19) | (1 << 22), 100., plane)]).unwrap();
            room.actor_mut(2).pushable = false;
            room.neighbor([0., 0., 149.], true);
            room.settle();
            assert_eq!(room.actor(3).position[2], 150.);
            assert!(room.collision().block_supported(room.actor(3)));
            room.actor_mut(2).model_collision = None;
            room.actor_mut(3).position[2] = plane;
            assert!(!room.collision().block_supported(room.actor(3)));
            room.settle();
            assert_eq!(room.actor(3).position[2], plane - 9.);
        }
    }

    #[test]
    fn falling_blocks_land_without_overshoot_and_ignore_model_undersides() {
        let mut room = room();
        room.actor_mut(2).position[2] = 70.;
        for tick in 0..10 {
            room.settle();
            assert!(room.actor(2).position[2] >= 0.);
            if tick == 1 {
                room.grab();
                assert_eq!(room.events.world.grabbed_block, None);
            }
        }
        assert_eq!(room.actor(2).position[2], 0.);
        room.neighbor([0., 0., 50.], false);
        room.actor_mut(2).position[2] = 5.;
        room.settle();
        assert_eq!(room.actor(2).position[2], 0.);
    }

    #[test]
    #[ignore = "requires locally cooked fields; no devices"]
    fn martel_block_stays_on_a_filled_pit_after_pushing() -> anyhow::Result<()> {
        let root = std::env::var_os("RESONANCE_TEST_ASSETS")
            .ok_or_else(|| anyhow::anyhow!("set RESONANCE_TEST_ASSETS"))?;
        let library = resonance_content::library::Library::open(std::path::Path::new(&root), &[])?;
        let field_key =
            library.native_key::<resonance_content::field::document::Definition>(308)?;
        let (_, field) = resonance_content::field::document::capture_scene(
            &mut library.snapshot(),
            &field_key,
            || false,
        )?;
        let block_model = *field
            .model_bindings
            .get(&267)
            .context("native block model is not bound")?;
        let collision = Arc::new(
            field
                .actors
                .iter()
                .find(|a| a.resource == block_model)
                .unwrap()
                .collision
                .clone(),
        );
        assert!(!collision.floors.is_empty());
        assert!(!collision.solids.is_empty());
        let mut room = room();
        room.walkmesh = WalkMesh::new(&field.ground)?;
        let z = room.walkmesh.height([-1190., -1375., -800.], 10.).unwrap();
        let block = room.actor_mut(2);
        block.position = [-1190., -1375., z];
        block.model_collision = Some(collision.clone());
        let player = room.actor_mut(1);
        player.position = [-1065., -1375., z];
        player.face(270.);
        // The west pit is filled at this progression checkpoint.
        let mut filled = Actor::new(block_model, [-1340., -1375., -949.]);
        filled.model_collision = Some(collision);
        room.events.world.insert_actor(5001, filled);
        room.grab();
        assert_eq!(room.events.world.grabbed_block, Some(2));
        for _ in 0..50 {
            room.settle();
            room.block_step(held([-1., 0.])).unwrap();
        }
        assert_eq!(room.actor(2).position[..2], [-1340., -1375.]);
        for _ in 0..60 {
            room.settle();
            let z = room.actor(2).position[2];
            assert!(
                (z + 799.).abs() < 0.01,
                "block sank into the filled pit: {z}"
            );
        }
        room.hold_cell([1., 0.]);
        assert_eq!(room.actor(2).position[..2], [-1190., -1375.]);
        Ok(())
    }
    #[test]
    fn pause_or_replaced_block_releases_the_grip() {
        for replace in [false, true] {
            let mut room = room();
            room.grab();
            room.block_step(held([0.; 2])).unwrap();
            assert_eq!(room.actor(1).animation.as_ref().unwrap().slot, HOLD_CLIP);
            if replace {
                let replacement = room.actor(2).clone();
                room.events.world.insert_actor(2, replacement);
            } else {
                room.events.world.mapped_input_disabled = true;
            }
            room.block_step(held(PUSH)).unwrap();
            assert_eq!(room.events.world.grabbed_block, None);
            assert!(!room.blocks.active());
            assert_eq!(room.events.world.input_enabled, replace);
        }
    }

    #[test]
    fn room_hit_interrupts_a_moving_grip_and_preserves_script_recovery() {
        let mut room = room();
        room.grab();
        room.block_step(held(PUSH)).unwrap();
        let block_position = room.actor(2).position;
        room.events.world.mapped_input_disabled = true;
        room.events.world.input_enabled = false;
        let tick = room.events.world.tick;
        let player = room.actor_mut(1);
        player.animation = Some(Animation::new(1, 44, 30, tick));
        player.scripted_animation = true;
        player.motion = Some(resonance_events::ActorMotion {
            target: [0., 222., 0.],
            speed: 12.,
        });
        let retreat = player.position;
        room.block_step(held(PUSH)).unwrap();
        assert!(!room.blocks.active());
        assert_eq!(room.events.world.grabbed_block, None);
        assert!(!room.events.world.input_enabled);
        assert_eq!(room.actor(2).position, block_position);
        let player = room.actor(1);
        assert!(player.position[1] > retreat[1]);
        assert!(player.motion.is_some());
        assert!(player.scripted_animation);
        assert_eq!(player.animation.as_ref().unwrap().resource, 1);
        assert_eq!(player.animation.as_ref().unwrap().slot, 44);
    }
}
