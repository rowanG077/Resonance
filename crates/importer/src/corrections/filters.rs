//! Steam stores wrapping but drops the sampling choice. Each scenery layer
//! and each actor body numbers its textures independently.
use crate::{corrections::Owner, prelude::*};
use Filter::*;
use resonance_content::{ScenePart, field::document::Scene};

pub(crate) enum Filter {
    Nearest(&'static [usize]),
    Mipmaps(&'static [usize]),
}

pub(crate) fn apply(part: &mut ScenePart, filter: Filter) {
    for material in &mut part.materials {
        // A prop may mix sharp decals and smooth textures on one mesh.
        for binding in material.color.iter_mut().chain(&mut material.multiply) {
            match filter {
                Nearest(textures) if textures.contains(&binding.texture) => {
                    binding.nearest_min = true;
                    binding.nearest_mag = true;
                }
                Mipmaps(textures) if textures.contains(&binding.texture) => {
                    binding.mipmapped = true
                }
                _ => {}
            }
        }
    }
}

pub(crate) fn scene(field: u32, scene: &mut Scene) {
    for part in &mut scene.parts {
        // Layers 0 and 10 are backgrounds, 2 translucent scenery and 12 foreground.
        // In Ymir the reflection shares the main slots but stays smooth in 520.
        let filter = match (field, part.resource) {
            (131 | 132 | 193, 0) => Nearest(&[2]),
            (192, 0) => Nearest(&[0, 1]),
            (197 | 218, 0) => Nearest(&[0]),
            (209 | 238, 0) => Nearest(&[0, 1, 4]),
            (224 | 242 | 244, 0) => Mipmaps(&[0, 1, 2, 3]),
            (233, 0) => Nearest(&[3]),
            (239, 0) => Nearest(&[0, 2, 4]),
            (240 | 522, 0) => Nearest(&[0, 1, 2]),
            (241, 0) => Nearest(&[0, 1, 3]),
            (352, 0) => Mipmaps(&[0, 1]),
            (359, 0) => Nearest(&[2, 15]),
            (361, 0) => Nearest(&[0, 2]),
            (479, 0) => Nearest(&[11, 12, 15, 16]),
            (480, 0) => Nearest(&[0, 13]),
            (481, 0) => Nearest(&[1, 7]),
            (482, 0) => Nearest(&[7, 8, 12, 14]),
            (483, 0) => Nearest(&[0, 6, 11]),
            (484, 0) => Nearest(&[0, 5, 14]),
            (512, 0) => Nearest(&[2, 3, 5, 6]),
            (513, 0) => Nearest(&[2, 3, 6]),
            (514, 0) => Nearest(&[2, 3, 6, 7]),
            (519, 0) => Nearest(&[4, 8]),
            (520, 0) => Nearest(&[4, 5]),
            (521, 0) => Nearest(&[3, 5]),
            (17, 2) => Nearest(&[0, 1, 2]),
            (130, 2) => Nearest(&[0, 1]),
            (131 | 132 | 221 | 362 | 369 | 511 | 513 | 514 | 517, 2) => Nearest(&[0]),
            (188, 2) => Mipmaps(&[0]),
            (220, 2) => Nearest(&[2, 3, 4]),
            (519 | 520, 10) => Nearest(&[1]),
            (521, 10) => Nearest(&[0]),
            (481, 12) => Nearest(&[0]),
            (519, 12) => Nearest(&[4, 8]),
            (521, 12) => Nearest(&[3, 5]),
            _ => continue,
        };
        apply(part, filter);
    }
}

// Consume each required selector as its copy is published. A texture filter
// belongs to that copy, even when several resources share the same package.
pub(crate) fn actors() -> BTreeMap<Owner, Filter> {
    use Owner::{Field, Local};
    use symphonia_constants::FieldModelId::{WhiteEnergyRing, YellowEnergyRing};
    let mut actors = BTreeMap::from([
        (Field(WhiteEnergyRing.raw()), Nearest(&[0])),
        (Field(YellowEnergyRing.raw()), Nearest(&[0])),
        (Local(8, 2), Mipmaps(&[0])),
        (Local(9, 1), Mipmaps(&[0])),
        (Local(180, 2), Nearest(&[0])),
        (Local(221, 11), Nearest(&[0])),
        (Local(221, 12), Nearest(&[1, 2, 3])),
        (Local(365, 6), Nearest(&[0])),
        (Local(366, 7), Nearest(&[0])),
        (Local(369, 11), Nearest(&[0, 2, 3])),
        (Local(475, 6), Nearest(&[0, 1])),
        (Local(475, 7), Nearest(&[0])),
        (Local(475, 14), Nearest(&[0])),
        (Local(476, 3), Nearest(&[0, 1])),
        (Local(476, 6), Nearest(&[0])),
        (Local(477, 10), Nearest(&[0, 1])),
        (Local(519, 23), Nearest(&[0])),
        (Local(520, 23), Nearest(&[0])),
        (Local(521, 17), Nearest(&[0])),
    ]);
    for slot in 4..=6 {
        actors.insert(Local(130, slot), Nearest(&[0]));
    }
    for id in [362, 363, 365, 366] {
        actors.insert(Local(id, 4), Nearest(&[0, 1, 2]));
    }
    for id in 511..=518 {
        actors.insert(Local(id, 6), Nearest(&[0]));
    }
    for id in 519..=521 {
        for slot in [1, 2, 3, 4, 5, 6, 20] {
            actors.insert(Local(id, slot), Nearest(&[0]));
        }
        actors.insert(Local(id, 9), Nearest(&[2, 4]));
    }
    actors
}
