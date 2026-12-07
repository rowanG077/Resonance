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

fn closest_face([x, y]: [f32; 2]) -> [f32; 2] {
    let sign = |v| if v > 0. { 1. } else { -1. };
    if x.abs() > y.abs() {
        [sign(x), 0.]
    } else {
        [0., sign(y)]
    }
}

fn same_clip(a: &Animation, b: &Animation) -> bool {
    a.resource == b.resource && a.source == b.source && a.slot == b.slot
}

#[derive(Clone)]
struct Grip {
    block: i32,
    instance: u64,
    player: i32,
    player_instance: u64,
    model: u32,
    motions: [Animation; 3],
    direction: [f32; 2],
    // Signed ticks to the next cell boundary. Positive pushes, negative pulls,
    // and zero holds in place. Input cannot interrupt a partial cell.
    remaining: i16,
}
#[derive(Default, Clone)]
pub(super) struct Blocks {
    grip: Option<Grip>,
}
impl Blocks {
    pub fn settle(&mut self, world: &mut GameWorld, mesh: &WalkMesh) {
        // A push can move other blocks through the room script. Check support
        // between cells so a linked block crossing a pit finishes the same step.
        if self.grip.as_ref().is_none_or(|g| g.remaining == 0) {
            mesh.with_world_actors(world).settle_scenery(world);
        }
    }
    pub fn active(&self) -> bool {
        self.grip.is_some()
    }
    pub fn target(world: &GameWorld) -> Option<i32> {
        let player = super::player(world)?;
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
        let Some(grip) = self.grip.as_mut() else {
            let world = &events.world;
            if !events.player_has_control()
                || !input.pressed(Button::Accept)
                || !world.input_enabled
                || world.mapped_input_disabled
            {
                return Ok(());
            }
            let Some(id) = Self::target(world) else {
                return Ok(());
            };
            if !mesh
                .with_world_actors(world)
                .block_supported(&world.actors[&id])
            {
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
            let direction = closest_face([
                position[0] - player.position[0],
                position[1] - player.position[1],
            ]);
            for axis in 0..2 {
                player.position[axis] = position[axis] - direction[axis] * GRIP_DISTANCE;
            }
            player.face(super::movement_heading(direction));
            player.interrupt_motion();
            self.grip = Some(Grip {
                block: id,
                instance,
                player: world.controlled_actor,
                player_instance: player.instance,
                model: model_id,
                motions,
                direction,
                remaining: 0,
            });
            world.grabbed_block = Some(id);
            world.input_enabled = false;
            return Ok(());
        };
        let world = &mut events.world;
        let valid = world.controlled_actor == grip.player
            && world
                .actors
                .get(&grip.block)
                .is_some_and(|a| a.instance == grip.instance && a.pushable)
            && world.actors.get(&grip.player).is_some_and(|a| {
                a.instance == grip.player_instance && a.model_resource() == Some(grip.model)
            });
        let holding = grip.remaining == 0;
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
                if player
                    .animation
                    .as_ref()
                    .is_some_and(|a| grip.motions.iter().any(|b| same_clip(a, b)))
                {
                    player.scripted_animation = false;
                }
            }
            self.grip = None;
            world.grabbed_block = None;
            world.input_enabled = !world.mapped_input_disabled;
            return Ok(());
        }
        world.input_enabled = false;
        let direction = grip.direction;
        if let Some(mesh) = holding_mesh {
            let forward = closest_face(movement::camera_forward(world));
            let [x, y] = movement::rotate_stick(forward, input.direction);
            let along = x * direction[0] + y * direction[1];
            if along.abs() > STICK_THRESHOLD
                && mesh.can_move_block(
                    &world.actors[&grip.block],
                    &world.actors[&grip.player],
                    direction.map(|v| v * along.signum() * CELL),
                )
            {
                grip.remaining = i16::from(MOVE_UPDATES) * along.signum() as i16;
            }
        }
        let sign = grip.remaining.signum();
        if sign != 0 {
            let delta = direction.map(|v| v * STEP * f32::from(sign));
            for id in [grip.block, grip.player] {
                let actor = world.actors.get_mut(&id).unwrap();
                for (position, distance) in actor.position.iter_mut().zip(delta) {
                    *position += distance;
                }
            }
            grip.remaining -= sign;
        }
        let player = world.actors.get_mut(&grip.player).unwrap();
        player.interrupt_motion();
        let [hold, push, pull] = &grip.motions;
        let binding = match sign {
            0 => hold,
            1 => push,
            _ => pull,
        };
        if player
            .animation
            .as_ref()
            .is_none_or(|a| !same_clip(a, binding))
        {
            let mut animation = binding.clone();
            animation.start_tick = world.tick + 1;
            animation.phase_tick = animation.start_tick;
            animation.blend_ticks = BLEND_UPDATES;
            player.animation = Some(animation);
            player.scripted_animation = true;
        }
        if let Some(animation) = &mut player.animation {
            animation.repeat = sign != 0;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::scene::Scene;
    use crate::field::{
        FieldSession,
        tests::{empty_program, flat_floor, press, session, timeline, triangle_floor},
    };
    use resonance_content::field::{
        CollisionQuery, FIELD_SERVICE_MOTION_RESOURCE_BASE, ModelCollision,
    };
    use resonance_content::test_support::{cuboid, solid_box};
    use resonance_events::{Actor, ActorRole, ResourceLibrary, animation::AnimationSource};
    use std::sync::Arc;

    const BANK: u32 = FIELD_SERVICE_MOTION_RESOURCE_BASE + 1;
    const PUSH: [f32; 2] = [0., -1.];
    const PULL: [f32; 2] = [0., 1.];

    fn room() -> FieldSession {
        room_with_model_source(false)
    }
    fn room_with_model_source(own: bool) -> FieldSession {
        let mut resources = ResourceLibrary::default();
        let model = resources.models.entry(0).or_default();
        model.key = Some(
            resonance_content::field::document::ModelKey::new("models/field/room-player").unwrap(),
        );
        for role in [
            ServiceMotion::HoldBlock,
            ServiceMotion::PushBlock,
            ServiceMotion::PullBlock,
        ] {
            let slot = role as u16;
            crate::test_model::service(&mut resources, 0, role, BANK, slot, 60);
            let model = resources.models.get_mut(&0).unwrap();
            model.clips.insert(slot + 100, 60);
            if own {
                model
                    .service_motions
                    .insert(role, Animation::new(0, slot + 100, 60, 0));
            }
        }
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
    fn slab(surface: u32, height: f32) -> resonance_content::field::CollisionGroup {
        flat_floor(surface, [-1000., 1000.], [-1000., 1000.], height)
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
            self.blocks
                .step(&mut self.live.events, &self.walkmesh, input)?;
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
        fn move_over_pit(&mut self, ticks: u8, direction: [f32; 2]) {
            for _ in 0..ticks {
                self.settle();
                self.block_step(held(direction)).unwrap();
            }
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

        fn lift(&mut self, z: f32) {
            for id in [1, 2] {
                self.actor_mut(id).position[2] = z;
            }
        }

        fn settle(&mut self) {
            self.blocks
                .settle(&mut self.live.events.world, &self.walkmesh);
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
        use AnimationSource::*;
        for (source, resource, direction, slot, displacement) in [
            (Resource, BANK, PUSH, 36, -150.),
            (Resource, BANK, PULL, 40, 150.),
            (Model, 0, PUSH, 136, -150.),
            (Model, 0, PULL, 140, 150.),
        ] {
            let mut room = room_with_model_source(source == Model);
            room.grab();
            room.hold_cell(direction);
            assert_eq!(room.actor(2).position, [0., displacement, 0.]);
            let animation = room.animation(1);
            assert_eq!(
                (animation.source, animation.resource, animation.slot),
                (source, resource, slot),
                "motion {direction:?}"
            );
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
            assert_eq!(closest_face(offset), direction);
        }
    }
    #[test]
    fn released_button_finishes_the_cell_then_returns_control() {
        let mut room = room();
        room.grab();
        assert_eq!(room.actor(1).position, [0., 125., 0.]);
        room.block_step(held(PUSH)).unwrap();
        let started = room.animation(1).start_tick;
        timeline! {
            49, room.block_step(FieldInput::default()) => [
                room.actor(2).position => [0., -150., 0.],
                room.actor(1).position => [0., -25., 0.],
                room.events.world.grabbed_block => Some(2),
                room.animation(1).slot => PUSH_CLIP,
                room.animation(1).start_tick => started,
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

    resonance_content::scenarios! {
        blocks_slide_past_neighbors_without_using_padded_walking_bounds(
            room = room(); (floors, movable) in [(true, true), (false, true), (true, false)]
        ) {
            {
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
            } => [
                room.actor(2).position => [0.; 3],
                !room.collision().can_move_block(room.actor(2), room.actor(1), [CELL, 0.]),
            ];
        }

        blocks_cannot_be_pushed_into_each_other(room = room()) {
            {
                room.neighbor([0., -150., 0.], true);
                room.push([0.; 3]);
                room.actor_mut(3).model_collision = None;
                room.hold_cell(PUSH);
            } => [room.actor(2).position => [0., -150., 0.]];
        }

        pushing_cannot_cross_a_thin_wall(room = room()) {
            {
                let wall = room.neighbor([0., -100., 0.], true);
                let geometry = Arc::make_mut(wall.model_collision.as_mut().unwrap());
                geometry.floors.clear();
                for vertex in &mut geometry.solids[0].vertices {
                    vertex[1] *= 0.02;
                }
                room.grab();
                room.hold_cell(PUSH);
            } => [room.actor(2).position => [0.; 3]];
        }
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
            room.move_over_pit(MOVE_UPDATES, PUSH);
            room.settle();
            assert_eq!(room.actor(2).position[1], -CELL * cell as f32);
        }
        assert_eq!(room.actor(2).position[2], 0.);
    }

    resonance_content::scenarios! {
        a_pit_allows_a_push_and_then_a_fall_onto_the_floor_below(room = room()) {
            {
                room.neighbor([0.; 3], true);
                room.lift(CELL);
                let layers = [(CollisionQuery::Block as u32, 0.), ((1 << 19) | (1 << 22), CELL)];
                room.walkmesh = WalkMesh::new(&layers.map(|(kind, z)| slab(kind, z)))?;
                room.push([0., -CELL, CELL]);
                room.move_over_pit(20, PUSH);
            } => [room.actor(2).position => [0., -CELL, 0.], room.events.player_has_control()];
        }

        a_forbidden_surface_cannot_be_bypassed_using_the_floor_below(room = room()) {
            {
                let forbidden = CollisionQuery::Block as u32;
                let tile = flat_floor(forbidden, [-100., 100.], [-225., -75.], 20.);
                room.walkmesh = WalkMesh::new(&[slab(0, 0.), tile.clone()])?;
                room.grab();
                room.hold_cell(PUSH);
            } => [room.actor(2).position => [0.; 3]];
            {
                // An allowed platform above the tile supplies the actual supporting floor.
                room.walkmesh = WalkMesh::new(&[slab(0, 30.), tile])?;
                room.lift(30.);
                room.hold_cell(PUSH);
            } => [room.actor(2).position => [0., -CELL, 30.]];
        }

        the_moving_block_cannot_supply_the_players_floor_over_a_gap(room = room()) {
            {
                room.walkmesh = WalkMesh::new(&[
                    flat_floor(0, [-1000., 1000.], [0., 1000.], 0.),
                    flat_floor(0, [-1000., 1000.], [-1000., 0.], -CELL),
                ])?;
                room.push([0.; 3]);
            } => [room.actor(1).position => [0., GRIP_DISTANCE, 0.]];
        }

        model_support_overrides_pit_planes_but_disabled_collision_does_not(
            room = room(); plane in [149., 150., 151.]
        ) {
            {
                let pit = triangle_floor((1 << 19) | (1 << 22), 100., plane);
                room.walkmesh = WalkMesh::new(&[pit])?;
                room.actor_mut(2).pushable = false;
                room.neighbor([0., 0., 149.], true);
                room.settle();
            } => [
                room.actor(3).position[2] => 150.,
                room.collision().block_supported(room.actor(3)),
            ];
            {
                room.actor_mut(2).model_collision = None;
                room.actor_mut(3).position[2] = plane;
            } => [!room.collision().block_supported(room.actor(3))];
            { room.settle(); } => [room.actor(3).position[2] => plane - 9.];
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
        let field = crate::common::required_field(308)?;
        let block_model = *field
            .model_bindings
            .get(&267)
            .context("native block model is not bound")?;
        let block = field
            .actors
            .iter()
            .find(|a| a.resource == block_model)
            .unwrap();
        let collision = Arc::new(block.collision.clone());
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
        room.move_over_pit(50, [-1., 0.]);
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
            assert_eq!(room.animation(1).slot, HOLD_CLIP);
            if replace {
                let replacement = room.actor(2).clone();
                room.events.world.insert_actor(2, replacement);
            } else {
                room.events.world.mapped_input_disabled = true;
            }
            room.block_step(held(PUSH)).unwrap();
            assert_eq!(room.events.world.grabbed_block, None);
            assert!(!room.blocks.active());
            assert_eq!(room.world().input_enabled, replace);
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
        let tick = room.world().tick;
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
        assert!(!room.world().input_enabled);
        assert_eq!(room.actor(2).position, block_position);
        let player = room.actor(1);
        assert!(player.position[1] > retreat[1]);
        assert!(player.motion.is_some());
        assert!(player.scripted_animation);
        assert_eq!(player.animation.as_ref().unwrap().resource, 1);
        assert_eq!(player.animation.as_ref().unwrap().slot, 44);
    }
}
