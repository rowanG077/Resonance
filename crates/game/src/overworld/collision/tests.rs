use super::*;
use resonance_content::field::CollisionGroup;

use TerrainSurface::{Barrier, DeepForest, Grassland, Road, Water};

pub(crate) const SETTINGS: CollisionSettings = CollisionSettings {
    radius: 1200.,
    ship_probe_half_extent: 120.,
    ground_probe_half_extent: 50.,
};
pub(crate) fn rectangle(
    surface: TerrainSurface,
    min: [f32; 2],
    max: [f32; 2],
    height: f32,
) -> CollisionGroup {
    crate::field::tests::flat_floor(
        surface.index() as u32,
        [min[0], max[0]],
        [min[1], max[1]],
        height,
    )
}
fn query(groups: &[CollisionGroup], x: f32) -> Query<'static> {
    Query {
        faces: Mesh::new(groups).unwrap().faces().to_vec(),
        settings: &SETTINGS,
        origin: [x, 0., 0.],
    }
}

fn square(surface: TerrainSurface, extent: f32, height: f32) -> CollisionGroup {
    rectangle(surface, [-extent; 2], [extent; 2], height)
}

#[test]
fn ship_rejects_land_overlapping_water_in_either_source_order() {
    let mut groups = [square(Water, 500., 0.), square(Grassland, 100., 40.)];
    for _ in 0..2 {
        let q = query(&groups, 0.);
        observe!("water overlapping land";
            q.surface(Mode::Ship).is_none();
            q.surface(Mode::Ground).unwrap().height => 40.;
            q.face([300., 0., 0.], Mode::Ship).is_some();
        );
        groups.reverse();
    }
}

#[test]
fn probes_require_all_four_corners_with_the_modes_own_extent() {
    for (surface, x, mode, clear) in [
        (Water, 0., Mode::Ship, false),
        (Grassland, 0., Mode::Ground, true),
        (Grassland, 51., Mode::Ground, false),
    ] {
        let q = query(&[square(surface, 100., 0.)], x);
        assert_eq!(q.has_clearance(mode), clear, "{mode:?} at {x}");
    }
}

#[test]
fn first_walkable_face_keeps_its_surface_and_barriers_keep_flight_clearance() {
    let layers = [(Barrier, 300.), (DeepForest, 25.), (Grassland, 80.)];
    let q = query(&layers.map(|(kind, z)| square(kind, 500., z)), 0.);
    let surface = q.surface(Mode::Ground).unwrap();
    observe!("first ground";
        (surface.kind, surface.height) => (DeepForest, 25.);
        q.flight_floor() => 300.;
        q.surface(Mode::Ship).is_none();
    );
}

#[test]
fn blocked_motion_tries_positive_then_negative_sixty_degrees() -> Result<()> {
    let sides = [
        rectangle(Grassland, [20., -180.], [300., 100.], 0.),
        rectangle(Road, [-300., -180.], [-20., 100.], 0.),
    ];
    for (start, expected, sign) in [(0, Grassland, 1.), (1, Road, -1.)] {
        let motion = query(&sides[start..], 0.).motion(100., 0., Mode::Ground)?;
        observe!(motion.surface => Some(expected), motion.delta[0] * sign > 85.);
        if start == 0 {
            assert!(motion.delta[1] < -49.);
        }
    }
    Ok(())
}

#[test]
fn slope_correction_projects_onto_the_plane_and_invalid_input_is_rejected() -> Result<()> {
    let mut ramp = square(Grassland, 500., 0.);
    for vertex in &mut ramp.vertices {
        vertex[2] = vertex[0] + 100.;
    }
    let q = query(&[ramp], 0.);
    let motion = q.motion(0., 0., Mode::Ground)?;
    observe!("slope projection";
        q.surface(Mode::Ground).unwrap().height => 100.;
        q.flight_floor() => 100.;
        (motion.delta[2] - 50.).abs() < 0.0001;
        (motion.slope[1] + std::f32::consts::FRAC_PI_4).abs() < 0.0001;
        q.motion(f32::NAN, 0., Mode::Ground).is_err();
        q.motion(1., f32::INFINITY, Mode::Ground).is_err();
    );
    let motion = q.motion(1000., 0., Mode::Ground)?;
    assert_eq!(motion.surface, None);
    assert_eq!(&motion.delta[..2], [0., 0.]);
    assert!((motion.delta[2] - 50.).abs() < 0.0001);
    Ok(())
}

#[test]
fn movement_crosses_the_world_seam_using_the_adjacent_tile() -> Result<()> {
    let west = TileCoordinate::new(11, 0)?;
    let east = TileCoordinate::new(0, 0)?;
    let origin = Position::from_map([76790., 3200., 0.])?;
    let bank = |x, end| Mesh::new(&[rectangle(Grassland, [x, -300.], [end, 300.], 0.)]);
    let terrain = Terrain::new(
        [(west, bank(2900., 3200.)?), (east, bank(-3200., -2900.)?)],
        SETTINGS,
    )?;
    let q = terrain.query(origin, 500.)?;
    let motion = q.motion(40., std::f32::consts::FRAC_PI_2, Mode::Ground)?;
    assert_eq!(motion.surface, Some(Grassland));
    let next = origin.translated(motion.delta)?;
    observe!(next.tile() => east, (next.map()[0] - 30.).abs() < 1.);
    let incomplete = Terrain::new([(west, Mesh::new(&[])?)], SETTINGS)?;
    assert!(incomplete.query(origin, 500.).is_err());
    Ok(())
}

#[test]
fn malformed_meshes_and_tables_fail_preparation() {
    let mut group = square(Grassland, 100., 0.);
    group.triangles[0][0] = 100;
    assert!(Mesh::new(&[group]).is_err());
    let mut invalid = square(Grassland, 100., 0.);
    invalid.surface = 16;
    assert!(Mesh::new(&[invalid]).is_err());
    let mut invalid = SETTINGS;
    invalid.ground_probe_half_extent = f32::INFINITY;
    assert!(invalid.validate().is_err());
}
