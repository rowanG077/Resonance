//! Original-asset checks are opt-in; synthetic collision tests run without a disc.
use super::{Arc, Party, Scene, common};
use anyhow::{Context, Result};
use resonance_content::{
    Required,
    library::Library,
    overworld::{TerrainSurface, document},
};
use resonance_events::{
    PersistentState,
    battle::Encounter,
    ring::{LightningColor, SorcerersRing},
};
use resonance_game::overworld::{
    Position, Prepared, Session, TileCoordinate, World,
    collision::{Mode, Terrain},
    travel::State,
};
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    std::env::var_os("RESONANCE_ASSETS")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../local/steam-assets"))
}

#[test]
#[ignore = "requires a current named library; set RESONANCE_ASSETS"]
fn original_world_script_initializes_and_routes_all_landmark_handlers() -> Result<()> {
    use resonance_events::{EventRuntime, GameWorld};
    let prepared = prepare_world(&root())?;
    let library = prepared.namespace();
    let menu = prepared.menu();
    let bytes = resonance_content::scenario::read(&menu.files, &prepared.script)?;
    let program = resonance_content::scenario::program(&menu.files, &prepared.script)?;
    let mut party = Party::new(&menu.session, Default::default())?;
    party.items.insert(library.native_key(55)?, 1);
    party.travel.sorcerers_ring = SorcerersRing::Lightning(LightningColor::Red);
    party.travel.saved_formation = vec![library.native_key(1)?];
    let start = |story| -> Result<EventRuntime> {
        let memory = common::story_memory(story)?;
        let mut world = GameWorld::default();
        world.input_enabled = true;
        world.party = Some(party.clone());
        world.field_camera = Some(Default::default());
        world.event_flags = [150, 151, 1700, 1701, 1800, 1801, 331, 900].into();
        EventRuntime::with_state(program.clone(), prepared.resources().clone(), world, memory)
    };
    let mut first = start(900000)?;
    let party = first.world.party.as_ref().unwrap();
    observe!("first Sylvarant entry";
        party.travel.sorcerers_ring => SorcerersRing::Fire;
        party.travel.saved_formation.is_empty();
        first.world.event_flags => [900].into();
        first.enter_landmark(&library.native_key(1)?, 6)?;
        !first.enter_landmark(&library.native_key(2)?, 0)?;
    );
    first.step()?;
    let destination = first
        .world
        .field_transition
        .as_ref()
        .context("Dirk's House did not request a field")?;
    assert_eq!(destination.map, library.native_key(372)?);
    assert_eq!(destination.position, [-540., -333., 0.]);
    assert_eq!(destination.heading, 126.);
    assert!(destination.camera.is_some());
    let records = symphonia_script::scenario::analyze(&bytes)?.records;
    assert_eq!(records.len(), 160);
    let at_boundary = |r: &EventRuntime| {
        r.world.field_transition.is_some()
            || r.world.skit_request.is_some()
            || r.player_has_control()
    };
    for story in [0, 900000, 903000, 10405000, 12204000, 20801001, 99999999] {
        for record in &records {
            let landmark = library.native_key(record.key)?;
            for direction in [0, 2, 4, 6] {
                let mut runtime = start(story)?;
                let case = || format!("landmark {landmark} direction {direction} story {story}");
                runtime
                    .enter_landmark(&landmark, direction)?
                    .require_with(|| format!("{} unavailable", case()))?;
                for _ in 0..8 {
                    runtime.step().with_context(case)?;
                    if at_boundary(&runtime) {
                        break;
                    }
                }
                at_boundary(&runtime)
                    .require_with(|| format!("{} missed scene boundary", case()))?;
            }
        }
    }
    Ok(())
}

resonance_content::scenarios! { "requires Steam assets in local/steam-assets or RESONANCE_ASSETS";
    setup {
        let library = Library::open(&root(), &[])?;
        let captured = document::capture(&mut library.snapshot())?;
    }
    original_worlds_prepare_every_base_and_alternate_tile {
        let (definition, package) = captured;
        // Every authored tile slot remains independently replaceable. Prepared
        // materials can then share a GPU texture across tiles and story variants.
        let mut names = std::collections::BTreeSet::new();
        for path in definition.continents.values() {
            for tile in &library.document::<document::Continent>(path)?.terrain {
                for path in tile.variants() {
                    let terrain = library.document::<document::Terrain>(path)?;
                    for image in terrain.parts.iter().flat_map(|part| &part.textures) {
                        names.insert(image).require_with(|| format!("terrain {path} reuses member {image}"))?;
                    }
                }
            }
        }
        let collision = &package.movement.collision;
        collision.validate()?;
        let mut variants = 0;
        for world in package.worlds.iter() {
            let mut tiles = Vec::new();
            for tile in world {
                for (variant, asset) in tile.variants().enumerate() {
                    let mesh = asset.collision.clone();
                    (!mesh.faces().is_empty()).require_with(|| format!("empty Steam terrain ({}, {}), variant {variant}", tile.column, tile.row))?;
                    if variant == 0 {
                        tiles.push((TileCoordinate::new(tile.column, tile.row)?, mesh));
                    }
                    variants += 1;
                }
            }
            let terrain = Terrain::new(tiles, *collision)?;
            // Exercise all tile centers, seams and quadrant corners, including wrap.
            for tile in world {
                for offset in [[0., 0.], [3200., 3200.], [6399., 6399.]] {
                    let position = Position::from_map([
                        f32::from(tile.column) * 6400. + offset[0],
                        f32::from(tile.row) * 6400. + offset[1],
                        0.,
                    ])?;
                    let query = terrain.query(position, 1000.)?;
                    for mode in [Mode::Ground, Mode::Ship] {
                        let location = format_args!("{position:?}, {mode:?}");
                        if let Some(surface) = query.surface(mode) {
                            let normal = surface.normal.iter().all(|v| v.is_finite());
                            (surface.height.is_finite() && normal).require_with(|| format!("invalid surface {location}"))?;
                        }
                        let motion = query.motion(20., 0., mode)?;
                        let mut values = motion.delta.iter().chain(&motion.slope);
                        values.all(|v| v.is_finite()).require_with(|| format!("invalid movement {location}"))?;
                    }
                }
            }
        }
        assert_eq!(variants, 228);
    }

    original_encounters_select_iselia_groups_and_the_later_tethealla_table {
        let encounters = captured.1.encounters;
        let grid = &encounters.definition().tethe_alla.grid;
        let region_zero = grid.iter().enumerate().find_map(|(row, cells)| {
            let column = cells.iter().position(|area| *area == 0)?;
            Some([column as f32 * 3200., row as f32 * 3200., 0.])
        }).context("missing Tethe'alla region zero")?;
        let iselia = Position::from_map([9600., 24600., 0.])?;
        use TerrainSurface::{Grassland, Wasteland, Water};
        use World::{Sylvarant, TetheAlla};
        let position = Position::from_map(region_zero)?;
        // The fallback group 500 is an actual group. The Tethe'alla story switch keeps its arena.
        for (world, point, story, surface, variant, group, arena) in [
            (Sylvarant, iselia, 0, Grassland, 0, 501, Some(1)),
            (Sylvarant, iselia, 0, Grassland, 1, 502, None),
            (Sylvarant, iselia, 0, Wasteland, 0, 500, None),
            (TetheAlla, position, 10_404_999, Grassland, 0, 631, Some(7)),
            (TetheAlla, position, 10_405_000, Grassland, 0, 646, Some(7)),
        ] {
            let row = encounters
                .lookup(world, point, Some(surface), variant, story)
                .with_context(|| format!("missing group {group} at story {story}"))?;
            let context = format_args!("{world:?} story {story} variant {variant}");
            assert_eq!(row.group, library.native_key(group)?, "{context}");
            if let Some(arena) = arena {
                assert_eq!(row.arena, library.native_key(arena)?, "group {group}");
                assert_eq!(row.area, 0, "group {group}");
            }
        }
        for (surface, variant) in [(Some(Water), 0), (None, 0), (Some(Grassland), 2)] {
            let row = encounters.lookup(Sylvarant, iselia, surface, variant, 0);
            assert_eq!(row, None, "{surface:?}, variant {variant}");
        }
    }
}

fn progress(prepared: &Prepared, story: i32) -> Result<PersistentState> {
    let data = &prepared.menu().session;
    common::progress(Party::new(data, Default::default())?, story)
}

#[test]
#[ignore = "requires a prepared world package; set RESONANCE_TEST_ASSETS"]
fn original_world_package_enters_towns_and_restores_travel_without_filesystem_reads() -> Result<()>
{
    use resonance_game::overworld::{Checkpoint, Input, Prompt};
    let prepared = prepare_world(&common::required_root()?)?;
    for world in [World::Sylvarant, World::TetheAlla] {
        for story in [900000, 10405000, 20201000, 22601000] {
            let persistent = progress(&prepared, story)?;
            let landmark = &prepared.landmarks.worlds[world.index()][0];
            let position = Position::from_map([
                landmark.position[0] + landmark.radius + 40.,
                landmark.position[1],
                0.,
            ])?;
            let state = State::standing(world, position);
            let mut session = prepared.start(state, persistent, Default::default())?;
            assert_eq!(session.presentation_terrain()?.0.tile_count(), 108);
            let checkpoint = session.checkpoint()?;
            let bytes = serde_json::to_vec(&checkpoint)?;
            let decoded: Checkpoint = serde_json::from_slice(&bytes)?;
            let restored = decoded.restore(&prepared)?;
            assert_eq!(restored.travel.state(), session.travel.state());
            session.step(Input::default())?;
            assert!(
                matches!(session.prompt(),Some(Prompt::Enter {location,..}) if *location == landmark.key)
            );
            session.step(Input {
                confirm: true,
                ..Default::default()
            })?;
            let destination = session
                .world()
                .field_transition
                .as_ref()
                .context("town did not request a field")?;
            assert!(destination.operation.is_pending());
            let entry = session.field_entry()?;
            let travel = &entry.persistent.story.party.unwrap().travel;
            assert_eq!(travel.overworld.as_ref(), Some(session.travel.state()));
            assert!(destination.operation.is_pending());
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires a prepared world package; set RESONANCE_TEST_ASSETS"]
fn original_world_enemy_symbols_spawn_and_publish_native_encounters() -> Result<()> {
    use resonance_events::{battle::Outcome, party::EncounterModifier};
    use resonance_game::overworld::{Input, travel};
    let prepared = prepare_world(&common::required_root()?)?;
    let story = 14_000_000;
    for world in [World::Sylvarant, World::TetheAlla] {
        let map = prepared.map_for(world, &progress(&prepared, story)?)?;
        let landmarks = &prepared.landmarks.worlds[world.index()];
        let near_town = |position: Position| {
            landmarks.iter().any(|landmark| {
                let [x, z] = landmark.position;
                position.distance_to(Position::from_map([x, z, 0.]).unwrap())
                    < landmark.radius + 250.
            })
        };
        let encounter = |point, surface, variant| {
            prepared
                .encounters
                .lookup(world, point, surface, variant, story)
        };
        let mut found = None;
        'search: for z in (1600..57600).step_by(3200) {
            for x in (1600..76800).step_by(3200) {
                let position = Position::from_map([x as f32, z as f32, 0.])?;
                if near_town(position) {
                    continue;
                }
                let query = map
                    .terrain
                    .query(position, prepared.movement.collision.radius)?;
                let Some(surface) = query.surface(Mode::Ground) else {
                    continue;
                };
                if surface.height <= 0.
                    || !query.has_clearance(Mode::Ground)
                    || encounter(position, Some(surface.kind), 0).is_none()
                {
                    continue;
                }
                let mut session = prepared.start(
                    State::standing(world, position),
                    progress(&prepared, story)?,
                    Default::default(),
                )?;
                session.advance(61, Input::default());
                if session.enemies.iter().count() == 3 && session.player_has_control() {
                    found = Some(session);
                    break 'search;
                }
            }
        }
        let mut session =
            found.context("no original terrain candidate spawned all three enemy symbols")?;
        println!(
            "{world:?} enemy probe: {:?}",
            session.travel.state().position.map()
        );
        let symbol = session.enemies.iter().next().unwrap().clone();
        let expected =
            encounter(symbol.position, session.travel.surface(), symbol.variant).unwrap();
        session.party_mut().encounter_modifier = Some(EncounterModifier {
            rate: 1,
            remaining: 100,
        });
        let remaining = |s: &Session| s.party().encounter_modifier.as_ref().unwrap().remaining;
        assert!(session.encounter_symbol(symbol.position, symbol.variant)?);
        let request = session.world_mut().battle_request.take().unwrap();
        observe!("native encounter";
            request.setup.encounter => Encounter::Pool(expected.group);
            request.setup.arena => expected.arena;
        );
        let tick = session.events.tick();
        session.advance(120, Input::default());
        observe!(session.events.tick() => tick, remaining(&session) => 100);
        request
            .complete(Outcome::Victory)
            .map_err(anyhow::Error::msg)?;
        session.idle()?;
        observe!(session.player_has_control(), session.enemies.iter().count() => 0);
        session.idle()?;
        assert_eq!(remaining(&session), 100);
        session.step(Input {
            travel: travel::Input {
                stick: [1., 0.],
                ..Default::default()
            },
            ..Default::default()
        })?;
        assert_eq!(remaining(&session), 99);
        session.checkpoint()?;
    }
    Ok(())
}

/// Semantic world checks use the current public documents and dependency discovery.
fn prepare_world(root: &Path) -> Result<Prepared> {
    use resonance_content::{diagnostics::Diagnostics, preparation, prepared::Files, skit};
    use resonance_game::{menu::Resources, overworld::scripts::Programs, screen_resources};
    let mut snapshot = Library::open(root, &[])?.prepare(Diagnostics::new(true), &|| false);
    let (_, world) = document::capture(&mut snapshot)?;
    preparation::gameplay(&mut snapshot)?;
    let skits = skit::document::capture(&mut snapshot)?;
    let script = screen_resources::capture_program(&mut snapshot, &world.script)?;
    let files = Arc::new(Files::from_snapshot(snapshot)?);
    let programs = Programs::prepare(script, &world.landmarks, &files.script_sources()?)?;
    Prepared::from_prepared(world, Resources::prepare(files)?, skits.into(), programs)
}
