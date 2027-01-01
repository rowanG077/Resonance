use super::*;
use crate::field::tests::timeline;
use crate::overworld::World;
use crate::overworld::{
    TileCoordinate,
    collision::tests::{SETTINGS, rectangle},
};
use resonance_content::field::CollisionGroup;
use resonance_content::overworld::TerrainSurface;

pub(crate) fn parameters() -> Arc<MovementParameters> {
    Arc::new(
        serde_json::from_str(include_str!(
            "../../../../content/tests/data/overworld-movement.json"
        ))
        .unwrap(),
    )
}
pub(crate) fn state(mount: Mount) -> State {
    State {
        mount,
        altitude: if is_airborne(mount) { 300. } else { 0. },
        ..State::standing(
            World::Sylvarant,
            Position::from_map([3200., 3200., 0.]).unwrap(),
        )
    }
}
pub(crate) fn terrain(surface: TerrainSurface) -> collision::Terrain {
    terrain_at_height(surface, 0.)
}
pub(crate) fn terrain_at_height(surface: TerrainSurface, height: f32) -> collision::Terrain {
    terrain_tiles(surface, height, true)
}

pub(in crate::overworld) fn terrain_tiles(
    surface: TerrainSurface,
    height: f32,
    neighbors: bool,
) -> collision::Terrain {
    terrain_grid(&tile(surface, height), neighbors)
}

pub(crate) fn tile(surface: TerrainSurface, height: f32) -> Vec<CollisionGroup> {
    let mut groups = Vec::new();
    for x in 0..16 {
        for z in 0..16 {
            let min = [x as f32 * 400. - 3200., z as f32 * 400. - 3200.];
            groups.push(rectangle(surface, min, min.map(|v| v + 400.), height));
        }
    }
    groups
}

pub(in crate::overworld) fn terrain_grid(
    groups: &[CollisionGroup],
    neighbors: bool,
) -> collision::Terrain {
    let center = TileCoordinate::new(0, 0).unwrap();
    collision::Terrain::new(
        (-1..=1)
            .flat_map(|x| (-1..=1).map(move |z| [x, z]))
            .filter(|&offset| neighbors || offset == [0, 0])
            .map(|offset| {
                (
                    center.neighbor(offset),
                    collision::Mesh::new(groups).unwrap(),
                )
            }),
        SETTINGS,
    )
    .unwrap()
}
/// A route owns the map and its progress. Travel can be saved, replayed or
/// replaced without rebuilding the terrain or copying the event flags.
struct Route {
    terrain: collision::Terrain,
    rules: EncounterTables,
    flags: BTreeSet<u16>,
    rheairds_owned: bool,
    landing_clear: bool,
}

impl Route {
    fn new(surface: TerrainSurface, flags: impl Into<BTreeSet<u16>>, rheairds_owned: bool) -> Self {
        Self {
            terrain: terrain(surface),
            rules: EncounterTables::try_from(crate::overworld::tests::tables()).unwrap(),
            flags: flags.into(),
            rheairds_owned,
            landing_clear: true,
        }
    }

    fn context(&self) -> Context<'_> {
        Context {
            event_flags: &self.flags,
            rheairds_owned: self.rheairds_owned,
            landing_clear: self.landing_clear,
        }
    }

    fn step(&self, travel: &mut Travel, input: Input) -> Result<Vec<Cue>> {
        travel.step(input, &self.context(), &self.terrain, &self.rules)
    }

    #[track_caller]
    fn finish(&self, travel: &mut Travel) {
        for _ in 0..240 {
            if travel.player_has_control() {
                return;
            }
            self.step(travel, Input::default()).unwrap();
        }
        panic!("mount transition did not finish");
    }
}

/// Describe one travel sample. The test only supplies non-neutral inputs.
macro_rules! controls {
    ($($name:ident : $value:expr),+ $(,)?) => {
        $crate::overworld::travel::Input { $($name: $value,)+ ..Default::default() }
    };
}
pub(in crate::overworld) use controls;

#[track_caller]
pub(in crate::overworld) fn animation_token(cues: &[Cue]) -> u64 {
    cues.iter()
        .find_map(|cue| match cue {
            Cue::Animation { token, .. } => Some(*token),
            _ => None,
        })
        .expect("expected mount animation")
}

#[test]
fn enemy_visibility_uses_ground_distance_in_both_views() -> Result<()> {
    // Foot/Noishe horizons are 700/1,000 units, with a 255-unit fade.
    // Distance truncation preserves alpha one at the visible edge.
    for perspective in [false, true] {
        for (mount, samples) in [
            (
                Mount::Foot,
                [(445.25, 255), (600.5, 100), (699.75, 1), (700., 0)],
            ),
            (
                Mount::Noishe,
                [(745.25, 255), (900.5, 100), (999.75, 1), (1000., 0)],
            ),
        ] {
            let mut state = state(mount);
            state.alternate_perspective = perspective;
            // Cross the wrapping map seam and ignore vertical separation.
            state.position = Position::from_map([76790., 100., 80.])?;
            let travel = Travel::new(state, parameters())?;
            for (distance, expected) in samples {
                let position = travel.state.position.translated([distance, 0., 900.])?;
                assert_eq!(travel.enemy_opacity(position), expected);
                assert!(!travel.within_ground_shadow_range(position));
            }
            assert!(travel.within_ground_shadow_range(travel.state.position));
            assert_eq!(travel.enemy_opacity(travel.state.position), 255);
            assert_eq!(
                travel.enemy_opacity(travel.state.position.translated([1050., 0., 0.])?),
                0,
                "newly admitted symbols stay resident beyond their draw horizon"
            );
        }
    }
    Ok(())
}

resonance_content::scenarios! {
    setup { let route = Route::new(TerrainSurface::Grassland, [903], false); }
    enemy_fade_horizon_tracks_mount_changes_during_perspective_zooms {
        let mut parameters = (*parameters()).clone();
        parameters.zoom_transition_ticks = 4.;
        let parameters = Arc::new(parameters);
        for perspective in [false, true] {
            for (mount, expected) in [
                (Mount::Foot, [25, 100, 175, 250]),
                (Mount::Noishe, [175, 100, 25, 0]),
            ] {
                // Change perspective with the mount action or one update before it.
                for perspective_change in [None, Some(0), Some(1)] {
                    let mut state = state(mount);
                    state.alternate_perspective = perspective;
                    let mut travel = Travel::new(state, parameters.clone())?;
                    let position = travel.state.position.translated([750.5, 0., 0.])?;
                    if perspective_change == Some(1) {
                        route.step(&mut travel, controls!(toggle_perspective: true))?;
                    }
                    for (tick, expected) in expected.into_iter().enumerate() {
                        let input = controls!(
                            toggle_noishe: tick == 0,
                            toggle_perspective: tick == 0 && perspective_change == Some(0),
                        );
                        let cues = route.step(&mut travel, input)?;
                        if tick == 0 {
                            let token = animation_token(&cues);
                            assert!(travel.finish_animation(token));
                        }
                        assert_eq!(travel.enemy_opacity(position), expected);
                    }
                }
            }
        }
        for mount in [Mount::Rheairds, Mount::Ship] {
            let travel = Travel::new(state(mount), parameters.clone())?;
            assert_eq!(travel.enemy_opacity(travel.state.position), 0);
        }
    }

    perspective_zoom_keeps_the_enemy_horizon_on_foot_and_noishe {
        for perspective in [false, true] {
            for mount in [Mount::Foot, Mount::Noishe] {
                let mut state = state(mount);
                state.alternate_perspective = perspective;
                let mut travel = Travel::new(state, parameters())?;
                let radius = if mount == Mount::Foot { 700. } else { 1000. };
                let fading = travel.state.position.translated([radius - 49.5, 0., 0.])?;
                let hidden = travel.state.position.translated([radius + 50.5, 0., 0.])?;
                for tick in 0..30 {
                    route.step(&mut travel, controls!(toggle_perspective: tick == 0))?;
                    assert_eq!(travel.enemy_opacity(fading), 50);
                    assert_eq!(travel.enemy_opacity(hidden), 0);
                    assert!(travel.player_has_control());
                }
                assert_eq!(travel.state.alternate_perspective, !perspective);
                assert_eq!(
                    travel.camera_distance(),
                    travel.parameters.camera_distances.for_view(!perspective)
                        [usize::from(uses_long_range(mount))]
                );
            }
        }
    }
}

#[test]
fn foot_travel_runs_by_default_and_walk_modifier_limits_speed_to_a_walk() -> Result<()> {
    let route = Route::new(TerrainSurface::Grassland, [], true);
    let p = parameters();
    let maximum = p.stick_maximum / p.foot_stick_divisor;
    let limit = resonance_events::stride::MAXIMUM_WALK_SPEED;
    let walking = limit / maximum;
    assert!(walking < 0.5);
    for (magnitude, walk, fraction) in [
        (1., false, 1.),
        (1., true, walking),
        (0.5, true, walking),
        (0.5, false, 0.5),
        (0.25, false, 0.25),
        (0.25, true, 0.25),
    ] {
        let mut travel = Travel::new(state(Mount::Foot), p.clone())?;
        route.step(&mut travel, controls!(stick: [magnitude, 0.], walk: walk))?;
        assert!((travel.speed() - maximum * fraction).abs() < 0.001);
        assert!(!walk || travel.speed() <= limit);
    }
    Ok(())
}

#[test]
fn compass_steering_follows_camera_input_instead_of_accumulating() -> Result<()> {
    let route = Route::new(TerrainSurface::Grassland, [], true);
    let mut start = state(Mount::Foot);
    start.camera_yaw = PI;
    let mut travel = Travel::new(start, parameters())?;
    for (steering, secondary, expected) in [
        (0., [0., 0.], 0_f32),
        (1., [0., 0.], 63.),
        (1., [-1., 0.], 63.),
        (-1., [0., 0.], -63.),
        (-1., [0.5, 0.], 19.),
        (1., [-0.5, 0.5], -19.),
        (0., [0.25, 0.], 0.),
        (0., [1., 0.], 63.),
        (0., [0., 0.], 0.),
    ] {
        let previous = travel.state().camera_yaw;
        let input = controls!(rotate_camera: steering, secondary: secondary);
        route.step(&mut travel, input)?;
        assert_eq!(travel.camera_turn_input(), expected);
        let delta = travel.state().camera_yaw - previous;
        assert!((delta - (expected * 0.01125).to_radians()).abs() < 1e-6);
    }
    // The stock input range never hits the one-sided cap.
    Arc::make_mut(&mut travel.parameters).camera_turn_degrees = 0.02;
    for (steering, degrees) in [(1., 1_f32), (-1., -1.26)] {
        let previous = travel.state().camera_yaw;
        route.step(&mut travel, controls!(rotate_camera: steering))?;
        assert!((travel.state().camera_yaw - previous - degrees.to_radians()).abs() < 1e-6);
    }
    Ok(())
}

#[test]
fn both_shoulders_return_to_north_and_require_release_before_steering() -> Result<()> {
    let route = Route::new(TerrainSurface::Grassland, [], true);
    for side in [-1_f32, 1.] {
        let mut start = state(Mount::Foot);
        start.camera_yaw = (side * 2.5_f32.to_radians()).rem_euclid(TAU);
        let mut travel = Travel::new(start, parameters())?;
        let mut steer = |recenter_camera, rotate_camera| -> Result<f32> {
            let input = controls!(recenter_camera: recenter_camera, rotate_camera: rotate_camera);
            route.step(&mut travel, input)?;
            Ok(travel.state().camera_yaw)
        };
        let expected = (side * 1_f32.to_radians()).rem_euclid(TAU);
        assert!((steer(true, 0.)? - expected).abs() < 1e-6);
        assert_eq!(steer(false, 1.)?, 0.);
        assert_eq!(steer(false, 1.)?, 0.);
        assert_eq!(steer(false, 0.)?, 0.);
        assert!(steer(false, 1.)? > 0.);
    }
    Ok(())
}

#[test]
fn world_views_cycle_fade_and_survive_restore_for_every_mount() -> Result<()> {
    use resonance_content::overworld::MapDisplay;
    for mount in [Mount::Foot, Mount::Noishe, Mount::Rheairds, Mount::Ship] {
        let surface = if mount == Mount::Ship {
            TerrainSurface::Barrier
        } else {
            TerrainSurface::Grassland
        };
        let route = Route::new(surface, [903], true);
        let mut travel = Travel::new(state(mount), parameters())?;
        let position = travel.state.position;
        let original_distance = travel.camera_distance();
        let view = controls!(toggle_perspective: true, cycle_map: true);
        timeline! {
            1, route.step(&mut travel, view) => [
                travel.state.alternate_perspective, travel.state.map_display => MapDisplay::Full,
                travel.map_opacity() => [239, 16],
                travel.camera_distance() > original_distance,
                travel.camera_distance() < original_distance + 600.
            ];
            30, route.step(&mut travel, Input::default()) => [
                travel.map_opacity() => [0, 255], travel.camera_distance() => original_distance + 600.,
                travel.state.position => position
            ];
        }
        let checkpoint = travel.checkpoint()?;
        let encoded = serde_json::to_value(&checkpoint)?;
        let restored = Travel::new(serde_json::from_value(encoded)?, parameters())?;
        assert_eq!(restored.state(), &checkpoint);
        assert_eq!(restored.map_opacity(), [0, 255]);
        assert_eq!(restored.camera_distance(), travel.camera_distance());
        for display in [MapDisplay::Hidden, MapDisplay::Small] {
            timeline! {
                1, route.step(&mut travel, controls!(cycle_map: true));
                15, route.step(&mut travel, Input::default()) => [
                    travel.state.map_display => display, travel.map_opacity() => display.opacity()
                ];
            }
        }
    }
    Ok(())
}
#[test]
fn noishe_waits_for_both_zoom_and_its_own_animation() -> Result<()> {
    let mut travel = Travel::new(state(Mount::Foot), parameters())?;
    let mut route = Route::new(TerrainSurface::Grassland, [903], false);
    let start = travel.state.position;
    let toggle = controls!(toggle_noishe: true);
    let cues = route.step(&mut travel, toggle)?;
    let token = animation_token(&cues);
    assert_eq!(travel.displayed_mount(), Mount::Noishe);
    assert!(travel.checkpoint().is_err());
    assert!(!travel.finish_animation(token + 1));
    let moving = controls!(stick: [1., 0.]);
    let held = controls!(stick: moving.stick, toggle_noishe: true);
    timeline! {
        60, route.step(&mut travel, held) => [
            travel.state.position => start, !travel.player_has_control(), travel.camera_distance() => 2800.
        ];
    }
    observe!(
        travel.finish_animation(token),
        !travel.finish_animation(token),
        route.step(&mut travel, Input::default())? => [Cue::Finished(Mount::Noishe)],
    );
    route.step(&mut travel, moving)?;
    assert!((travel.speed() - 80. / 6.8).abs() < 0.001);
    route.flags.clear();
    let cues = route.step(&mut travel, toggle)?;
    let token2 = animation_token(&cues);
    assert_ne!(token, token2);
    assert_eq!(travel.displayed_mount(), Mount::Noishe);
    travel.finish_animation(token2);
    observe!(travel.displayed_mount() => Mount::Foot, !travel.player_has_control());
    route.finish(&mut travel);
    assert_eq!(travel.displayed_mount(), Mount::Foot);
    assert_eq!(travel.camera_distance(), 1200.);
    assert_eq!(route.step(&mut travel, toggle)?, [Cue::Denied]);
    Ok(())
}

#[test]
fn noishe_dismounts_after_crossing_only_when_the_destination_region_is_locked() -> Result<()> {
    let mut route = Route::new(TerrainSurface::Grassland, [], false);
    for world in [World::Sylvarant, World::TetheAlla] {
        let mut tables = crate::overworld::tests::tables();
        match world {
            World::Sylvarant => &mut tables.sylvarant,
            World::TetheAlla => &mut tables.tethe_alla,
        }
        .grid[1][1] = 3;
        route.rules = EncounterTables::try_from(tables)?;
        let mut state = state(Mount::Noishe);
        state.world = world;
        state.position = Position::from_map([6395., 3200., 0.])?;
        let travel = Travel::new(state, parameters())?;
        let base = 900 + world.index() as u16 * 11;
        for unlocked in [false, true] {
            // The other world's region-zero flag cannot unlock this boundary.
            route.flags = [base + 3, 900 + (1 - world.index() as u16) * 11].into();
            if unlocked {
                route.flags.insert(base);
            }
            let running = controls!(walk: true, stick: [1., 0.]);
            let mut travel = travel.clone();
            assert!(route.step(&mut travel, running)?.is_empty());
            assert_eq!(route.rules.area(world, travel.state.position), 0);
            assert_eq!(travel.state.mount, Mount::Noishe);
            let crossed = travel.state.position;
            let expected_mount = if unlocked { Mount::Noishe } else { Mount::Foot };
            let mut released = travel.clone();
            route.step(&mut released, Input::default())?;
            observe!(released.state.mount => expected_mount, released.state.position => crossed);

            let cues = route.step(&mut travel, running)?;
            assert_eq!(travel.state.mount, expected_mount);
            assert_eq!(travel.player_has_control(), unlocked);
            assert!((crossed.distance_to(travel.state.position) - 80. / 6.8).abs() < 0.05);
            if unlocked {
                assert!(cues.is_empty());
            } else {
                assert!(matches!(
                    cues.as_slice(),
                    [
                        Cue::Animation {
                            mounting: false,
                            ..
                        },
                        Cue::Started {
                            from: Mount::Noishe,
                            to: Mount::Foot
                        }
                    ]
                ));
            }
        }
    }
    Ok(())
}

#[test]
fn forced_noishe_dismount_matches_manual_camera_and_enemy_visibility() -> Result<()> {
    let mut route = Route::new(TerrainSurface::Grassland, [903], false);
    for alternate in [false, true] {
        for view_ticks in [0, 1] {
            let mut state = state(Mount::Noishe);
            state.alternate_perspective = alternate;
            let mut forced = Travel::new(state, parameters())?;
            let turn = controls!(toggle_perspective: true);
            route.flags.insert(903);
            timeline! { view_ticks, route.step(&mut forced, turn); }
            route.flags.clear();
            let mut manual = forced.clone();
            let distance = forced.camera_distance();
            let enemy = forced.state.position.translated([750.5, 0., 0.])?;
            let input = controls!(toggle_perspective: view_ticks == 0);
            route.step(&mut forced, input)?;
            route.step(
                &mut manual,
                controls!(toggle_noishe: true, toggle_perspective: view_ticks == 0),
            )?;
            assert_eq!(forced.state.mount, Mount::Foot);
            assert!(forced.camera_distance() < distance);
            assert_eq!(forced.camera_distance(), manual.camera_distance());
            assert_eq!(forced.enemy_opacity(enemy), manual.enemy_opacity(enemy));
        }
    }
    Ok(())
}

#[test]
fn rheairds_require_ownership_and_permission_and_land_only_on_clear_ground() -> Result<()> {
    let mut travel = Travel::new(state(Mount::Foot), parameters())?;
    let mut route = Route::new(TerrainSurface::Grassland, [22], false);
    let board = controls!(vehicle: true);
    assert_eq!(route.step(&mut travel, board)?, [Cue::Denied]);
    route.rheairds_owned = true;
    route.step(&mut travel, board)?;
    assert_eq!(travel.state.mount, Mount::Rheairds);
    assert_eq!(travel.state.altitude, 2.5);
    assert!(!travel.player_has_control());
    route.finish(&mut travel);
    assert_eq!(travel.state.altitude, 300.);
    let saved = travel.checkpoint()?;
    let restored = Travel::new(
        serde_json::from_str(&serde_json::to_string(&saved)?)?,
        parameters(),
    )?;
    assert_eq!(restored.state(), &saved);
    route.landing_clear = false;
    assert_eq!(route.step(&mut travel, board)?, [Cue::Denied]);
    route.landing_clear = true;
    let ground = std::mem::replace(&mut route.terrain, terrain(TerrainSurface::Water));
    assert_eq!(route.step(&mut travel, board)?, [Cue::Denied]);
    // The center is grass but the player's footprint extends past the cliff.
    let cliff = rectangle(TerrainSurface::Grassland, [-200.; 2], [25., 200.], 0.);
    route.terrain = terrain_grid(&[cliff], false);
    let center = route
        .terrain
        .query(travel.state.position, travel.parameters.collision.radius)?;
    observe!(
        center.surface(collision::Mode::Ground).map(|s| s.kind) => Some(TerrainSurface::Grassland),
        route.step(&mut travel, board)? => [Cue::Denied],
    );
    route.terrain = ground;
    assert_eq!(travel.state.mount, Mount::Rheairds);
    route.step(&mut travel, board)?;
    assert_eq!(travel.state.mount, Mount::Foot);
    assert_eq!(travel.displayed_mount(), Mount::Rheairds);
    assert_eq!(travel.state.altitude, 280.);
    route.finish(&mut travel);
    observe!(travel.state.altitude => 0., travel.displayed_mount() => Mount::Foot);
    // A raised flight floor changes the takeoff destination without snapping
    // the vehicle upward. Landing must still finish on the underlying terrain.
    route.step(&mut travel, board)?;
    travel.clear_flight_obstacle(500.)?;
    assert_eq!(travel.state.altitude, 2.5);
    route.finish(&mut travel);
    assert_eq!(travel.state.altitude, 800.);
    route.step(&mut travel, board)?;
    assert_eq!(travel.state.position.map()[2], 0.);
    route.finish(&mut travel);
    assert_eq!(travel.state.altitude, 0.);
    Ok(())
}

#[test]
fn shoulder_controls_bank_vehicles_when_the_steering_stick_is_centered() -> Result<()> {
    let route = Route::new(TerrainSurface::Water, [], true);
    let p = parameters();
    for (mount, turn_step) in [
        (Mount::Rheairds, p.flight_turn_step),
        (Mount::Ship, p.ship_turn_step),
    ] {
        let mut start = state(mount);
        start.camera_yaw = PI; // Leave room to turn in either direction without wrapping.
        for (stick, shoulder, direction) in [
            ([0., 0.], -1., -1.),
            ([0., 0.5], 1., 1.),
            ([-0.5, 0.], 1., -1.),
        ] {
            let mut travel = Travel::new(start.clone(), p.clone())?;
            let turn = controls!(stick: stick, rotate_camera: shoulder);
            timeline! {
                2, route.step(&mut travel, turn) => [
                    travel.bank() => direction * 2. * turn_step, travel.camera_turn_input() => travel.bank().trunc(),
                    (travel.state.camera_yaw - start.camera_yaw) * direction > 0., travel.state.position => start.position
                ];
                2, route.step(&mut travel, Input::default()) => [travel.bank() => 0., travel.camera_turn_input() => 0.];
            }
        }
    }
    Ok(())
}

#[test]
fn flight_inertia_is_separate_from_direct_motion_and_turning_caps_speed() -> Result<()> {
    let mut travel = Travel::new(state(Mount::Rheairds), parameters())?;
    let route = Route::new(TerrainSurface::Water, [], true); // Flight can traverse ocean, without a landing response.
    let origin = travel.state.position;
    let maximum = 4. * 80. / 6.8;
    let strafe = controls!(secondary: [1., 0.]);
    let turn = controls!(stick: [1., -1.], throttle: true);
    let idle = Input::default();
    timeline! {
        1, route.step(&mut travel, strafe) => [travel.state.position.map()[0] > origin.map()[0] + 47.];
        1, route.step(&mut travel, idle) => [travel.speed() => 0.];
        31, route.step(&mut travel, controls!(throttle: true)) => [(travel.speed() - maximum).abs() < 0.001];
        31, route.step(&mut travel, turn) => [
            travel.bank() => 48., (travel.speed() - (maximum - 16.)).abs() < 0.001,
            travel.pitch() => -64., travel.state.altitude > 300.
        ];
        31, route.step(&mut travel, idle) => [travel.speed() => 0., travel.bank() => 0., travel.pitch() => 0.];
    }
    Ok(())
}

#[test]
fn ship_transfers_at_boarding_completion_and_disembarks_only_at_paired_docks() -> Result<()> {
    let mut data = crate::overworld::tests::tables();
    for dock in &mut data.docks {
        dock.land.position = [3200, 3200];
        dock.land.height = 120.;
        dock.sea.position = [3800, 3200];
    }
    let mut travel = Travel::new(state(Mount::Foot), parameters())?;
    let mut route = Route {
        rules: EncounterTables::try_from(data)?,
        terrain: terrain_at_height(TerrainSurface::Pier, 120.),
        flags: [23].into(),
        rheairds_owned: false,
        landing_clear: true,
    };
    let board = controls!(vehicle: true);
    route.step(&mut travel, Input::default())?;
    let action = |travel: &Travel, route: &Route| {
        travel
            .ship_action(&route.context(), &route.rules)
            .map(|(action, _)| action)
    };
    assert_eq!(action(&travel, &route), Some(ShipAction::Embark));
    route.flags.clear();
    assert!(action(&travel, &route).is_none());
    route.flags = [22, 23].into();
    route.rheairds_owned = true;
    assert!(action(&travel, &route).is_none());
    route.flags.remove(&22);
    route.rheairds_owned = false;
    route.step(&mut travel, board)?;
    assert!(action(&travel, &route).is_none());
    for _ in 1..29 {
        assert_eq!(travel.ship_pose().unwrap().0.map()[0], 3800.);
        route.step(&mut travel, Input::default())?;
    }
    assert_eq!(travel.state.position.map()[0], 3200.);
    route.step(&mut travel, Input::default())?;
    assert_eq!(travel.state.position.map()[0], 3800.);
    let dock = std::mem::replace(&mut route.terrain, terrain(TerrainSurface::Water));
    route.finish(&mut travel);
    assert_eq!(travel.state.mount, Mount::Ship);
    assert_eq!(action(&travel, &route), Some(ShipAction::Disembark));
    route.step(&mut travel, board)?;
    let water = std::mem::replace(&mut route.terrain, dock);
    assert_eq!(travel.state.position.map()[0], 3200.);
    assert_eq!(travel.displayed_mount(), Mount::Ship);
    assert_eq!(travel.ship_pose().unwrap().0.map()[0], 3800.);
    for _ in 1..30 {
        observe!(travel.state.position.map()[2] => 120., travel.state.altitude => 120.);
        route.step(&mut travel, Input::default())?;
    }
    route.finish(&mut travel);
    observe!(travel.displayed_mount() => Mount::Foot, travel.state.altitude => 120.);
    let mut away = state(Mount::Ship);
    away.position = Position::from_map([4000., 3200., 0.])?;
    let mut travel = Travel::new(away, parameters())?;
    assert!(action(&travel, &route).is_none());
    route.terrain = water;
    assert_eq!(route.step(&mut travel, board)?, [Cue::Denied]);
    Ok(())
}

#[test]
fn invalid_input_or_missing_tiles_cannot_partly_commit_an_update() -> Result<()> {
    let mut travel = Travel::new(state(Mount::Foot), parameters())?;
    let mut route = Route::new(TerrainSurface::Grassland, [903], false);
    let before = travel.checkpoint()?;
    let invalid = controls!(stick: [f32::NAN, 0.], toggle_noishe: true);
    observe!(route.step(&mut travel, invalid).is_err(), travel.checkpoint()? => before);
    let incomplete = collision::Terrain::new(
        [(TileCoordinate::new(5, 5)?, collision::Mesh::new(&[])?)],
        SETTINGS,
    )?;
    route.terrain = incomplete;
    observe!("rejected Noishe toggle";
        route.step(&mut travel, controls!(toggle_noishe: true)).is_err();
        travel.checkpoint()? => before;
    );
    Ok(())
}
