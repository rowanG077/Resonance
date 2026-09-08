use super::*;
use world::encounters::{Dock, Endpoint};

pub(super) fn read(image: &pe::Image) -> Result<world::EncounterTables> {
    // 0x460380 selects one of three area directories, then indexes the ten
    // terrain/symbol pairs. The late Tethe'alla desert pair is 698/699 in Steam.
    let mut worlds = Vec::new();
    for index in 0..3 {
        let directory = pe::word(image.slice(0x8e5a3c + index as u32 * 4, 4)?, 0)?;
        let mut areas = Vec::new();
        for pointer in image.slice(directory, 21 * 4)?.chunks_exact(4) {
            let address = pe::word(pointer, 0)?;
            areas.push(if address == 0 {
                None
            } else {
                let mut groups = [[0; 2]; world::TERRAINS];
                for (group, pair) in groups
                    .iter_mut()
                    .zip(image.slice(address, world::TERRAINS * 4)?.chunks_exact(4))
                {
                    *group = [pe::half(pair, 0)?, pe::half(pair, 2)?];
                }
                Some(groups)
            });
        }
        worlds.push(areas);
    }
    let surfaces = stack_array(image, -0x24, &[(0x4b18f1, 8, 7)])?;
    // 0x4b1950 initializes two row-major 24x18 grids. Interleaved FPU
    // instructions calculate the query position but do not change the arrays.
    let grids = stack_array(
        image,
        -0x364,
        &[
            (0x4b1968, 158, 10),
            (0x4b1f97, 1, 10),
            (0x4b1fa7, 1, 10),
            (0x4b1fb3, 1, 10),
            (0x4b1fbf, 2, 10),
            (0x4b1fd9, 22, 10),
            (0x4b20b5, 31, 7),
        ],
    )?;
    let endpoint = |row: &[u8]| -> Result<Endpoint> {
        Ok(Endpoint {
            position: [pe::word(row, 0)? as i32, pe::word(row, 4)? as i32],
            height: f32::from_bits(pe::word(row, 8)?),
        })
    };
    let docks = image
        .slice(0x7a35b8, 8 * 32)?
        .chunks_exact(32)
        .map(|row| {
            Ok(Dock {
                land: endpoint(&row[..16])?,
                sea: endpoint(&row[16..])?,
            })
        })
        .collect::<Result<_>>()?;
    // 0x4b234c selects an arena per continent and terrain for both story phases.
    resonance_importer::world_encounters::from_native(
        &worlds,
        &surfaces,
        &grids,
        image.slice(0x9190fc, 2 * world::TERRAINS)?,
        docks,
        pe::word(image.slice(0x460397, 4)?, 0)? as i32,
    )?
    .try_into()
}
