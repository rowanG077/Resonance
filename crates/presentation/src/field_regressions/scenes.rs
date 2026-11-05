use super::*;

scenarios! {
    "requires locally cooked fields; no devices";

    mana_reunion_restores_both_groups_with_empty_slots(s = MANA_START.enter(362)?) {
        { s.advance_until(|f| f.events.world.field_transition.is_some())?; } => [mission(s, 0xcc) => 11_000];
        { s.follow_transition(&assets_root()?)?; } => [s.field.field => native_field(364)?];
        {
            // Keep the intro's split-party flags, then grant the solved puzzles.
            s.replay_to_control(&assets_root()?)?;
            let mut persistent = s.events.persistent_state()?;
            persistent.memory.write(0xcc, symphonia_script::Width::S32, 13_500)?;
            let package = Scene::prepare(&assets_root()?, 366)?;
            let mut reunion = Scene::enter(&package, FieldEntry {
                persistent, available_fields: package.files.catalogue()?.clone(),
                position: [-400., 2600., 913.], ..Default::default()
            })?;
            reunion.regain_control()?;
            reunion.trigger(1101, false)?;
            reunion.advance_until(|f| f.player_has_control() && mission(f, 0xcc) == 13_600)?;
            let library = package.files.library().unwrap();
            for id in [1, 2, 3, 4, 9] {
                assert!(reunion.party().formation.contains(&library.native_key(id)?), "missing reunited member {id}");
            }
        } => [reunion.events.exploration_error.is_none()];
    }

    palmacosta_teleport_lands_before_the_arrival_fade_reveals_the_player(
        s = PALMACOSTA_RANCH.at([0., -722., 82.]).mission(206, 0x12c, 1)?
    ) {
        {
            let mut visible = false;
            for _ in 0..300 {
                s.idle(1)?;
                let world = s.world();
                if world.fade.as_ref().is_some_and(|fade| fade.alpha(world.tick) < 255.) {
                    visible = true;
                    let position = s.player().position;
                    assert!(position[2].abs() < 0.01, "teleport arrival still airborne: {position:?}");
                }
            }
        } => [visible, s.player_has_control()];
    }

    iselia_enemies_cannot_enter_the_doorway_floor_region(
        s = ISELIA_RANCH.playable(map)?;
        (map, y, target, boundary) in [(194, 625., 900., 675.5), (196, 1950., 2280., 2099.74)]
    ) {
        {
            use resonance_events::{Autonomy, Behavior};
            let id = s.enemies().next().context("Iselia field enemy")?.0;
            let configure = |actor: &mut Actor| {
                // Isolate floor access from body contact with the guard in 196.
                actor.collidable = false;
                actor.position = [224., y, 0.];
                actor.face(180.);
                actor.motion = None;
                actor.autonomy = Some(Autonomy::new(Behavior::FollowPath, 4., actor.position));
                actor.path.count = 1;
                actor.path.next = 0;
                actor.path.points[0] = [224., target, 0.];
            };
            configure(s.actor_mut(id));
            s.idle(150)?;
            let stopped = s.actor(id).position[1];
        } => [stopped > y, stopped < boundary];
        {
            s.actor_mut(id).enemy = None;
            configure(s.actor_mut(id));
            s.idle(150)?;
        } => [s.actor(id).position[1] > target - 10.];
    }

    iselia_damage_spheres_keep_moving(
        s = ISELIA_RANCH.playable(map)?; (map, first, count) in [(194, 3021, 8), (196, 3301, 13)]
    ) {
        {
            let mut bounds = vec![([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]); count];
            for tick in 0..2400 {
                skip_battle(s)?;
                s.idle(1)?;
                // Let reverse clips cross zero before measuring.
                if tick < 1200 { continue; }
                for (i, (min, max)) in bounds.iter_mut().enumerate() {
                    let actor = s.actor(first + i as i32);
                    for axis in 0..2 {
                        min[axis] = min[axis].min(actor.position[axis]);
                        max[axis] = max[axis].max(actor.position[axis]);
                    }
                }
            }
            let stopped = bounds.iter().enumerate().find(|(_, (min, max))| {
                !((max[0] - min[0]).max(max[1] - min[1]) > 200.)
            }).map(|(i, bounds)| (map, first + i as i32, bounds));
        } => [stopped => None];
    }

    triet_mimic_blocks_walking_like_an_ordinary_chest(s = TRIET_START.playable(219)?) {
        { let chest = s.actor(8300).clone(); } => [chest.position[..2] => [-4126., 1764.], chest.collidable];
        {
            let player = s.world().controlled_actor;
            let radius = s.actor(player).radius;
            let [x, y, z] = chest.position;
            let start = [x + 160., y, z];
            let approach = directional([-1., 0.]);
            s.events.world.field_camera = None;
            s.actor_mut(8300).collidable = true;
            s.actor_mut(player).position = start;
            s.ticks(40, approach)?;
            let stopped = s.actor(player).position[0];
        } => [stopped >= x + chest.radius + radius, stopped < start[0]];
        // After 60 blocked ticks movement can ease to half the player's radius.
        { s.ticks(40, approach)?; } => [s.actor(player).position[0] >= x + chest.radius + radius * 0.5];
        {
            s.actor_mut(8300).collidable = false;
            s.actor_mut(player).position = start;
            s.ticks(80, approach)?;
        } => [s.actor(player).position[0] < x];
    }

    triet_memory_circle_replaces_sealed_geometry_when_unlocked(s = TRIET_START.playable(220)?) {
        {
            let point = &s.world().save_points[0];
            let id = point.actor;
            let flag = point.unlock_flag.context("sealed circle flag")?;
            let rate = |s: &Scene, hidden: &str| {
                let actor = s.actor(id);
                let names = &s.events.resources().actor_model(actor).unwrap().names;
                for (node, name) in names.iter().enumerate() {
                    assert_eq!(actor.appearance.hidden_nodes.contains(&(node as u16)),
                        name.starts_with(hidden), "{name} visibility with {hidden} hidden");
                }
                actor.animation.as_ref().unwrap().rate
            };
        } => [rate(s, "LIVE_") => 0.];
        {
            s.events.world.event_flags.insert(flag);
            s.idle(1)?;
        } => [rate(s, "HID_") > 0.];
    }

    iselia_first_tutorial_skips_both_battles_and_enters_the_overworld(s = MARTEL_START.story(2500).enter(332)?) {
        {
            use resonance_content::overworld::World::Sylvarant;
            use resonance_events::{battle::Encounter::Formation, WorldTarget};
            s.party_mut().formation = [1, 2, 3].into_iter().map(native).collect::<Result<_>>()?;
            s.regain_control()?;
            s.trigger(2002, false)?;
            for formation in [1, 2] {
                s.advance_until(|f| f.events.world.battle_request.is_some())?;
                let request = s.world().battle_request.as_ref().unwrap();
                assert_eq!(request.setup.encounter, Formation(native(formation)?));
                skip_battle(s)?;
            }
            s.regain_control()?;
            s.check_script()?;
            // The north gate is the first cold world load on the new game route.
            s.trigger(1006, true)?;
            s.advance_until(|f| f.events.world.world_transition.is_some())?;
            let request = s.world().world_transition.as_ref().unwrap();
        } => [request.target => WorldTarget::Landmark {key: native(2)?, direction: 6}];
        {
            let package = new_game::tests::capture_world(&assets_root()?)?.world;
            let progress = s.events.persistent_state()?;
            let formation = progress.party.as_ref().unwrap().formation.clone();
            let mut world = resonance_game::overworld::Session::return_from_field(
                package.assets(Sylvarant, &progress)?, request, progress, s.play_time,
            )?;
            for _ in 0..120 {
                world.step(Default::default())?;
                if world.player_has_control() { break; }
            }
        } => [
            world.player_has_control(), world.events.world.party.as_ref().unwrap().formation => formation,
            world.travel.state().world => Sylvarant,
        ];
    }
}
