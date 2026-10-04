//! Steam stores wrapping but drops the sampling choice. Each scenery layer
//! and each actor body numbers its textures independently.
use Filter::*;
use anyhow::Result;
use resonance_content::{
    ScenePart,
    field::document::{Model, Scene},
};
use resonance_importer::{authoring::read_json, output};
use std::path::Path;

enum Filter {
    Nearest(&'static [usize]),
    Mipmaps(&'static [usize]),
}

fn apply(part: &mut ScenePart, filter: Filter) {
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
            (17, 2) => Nearest(&[0, 1, 2]),
            (130, 2) => Nearest(&[0, 1]),
            (131, 0) => Nearest(&[2]),
            (131, 2) => Nearest(&[0]),
            (132, 0) => Nearest(&[2]),
            (132, 2) => Nearest(&[0]),
            (188, 2) => Mipmaps(&[0]),
            (192, 0) => Nearest(&[0, 1]),
            (193, 0) => Nearest(&[2]),
            (197, 0) => Nearest(&[0]),
            (209, 0) => Nearest(&[0, 1, 4]),
            (218, 0) => Nearest(&[0]),
            (220, 2) => Nearest(&[2, 3, 4]),
            (221, 2) => Nearest(&[0]),
            (224, 0) => Mipmaps(&[0, 1, 2, 3]),
            (233, 0) => Nearest(&[3]),
            (238, 0) => Nearest(&[0, 1, 4]),
            (239, 0) => Nearest(&[0, 2, 4]),
            (240, 0) => Nearest(&[0, 1, 2]),
            (241, 0) => Nearest(&[0, 1, 3]),
            (242, 0) => Mipmaps(&[0, 1, 2, 3]),
            (244, 0) => Mipmaps(&[0, 1, 2, 3]),
            (352, 0) => Mipmaps(&[0, 1]),
            (359, 0) => Nearest(&[2, 15]),
            (361, 0) => Nearest(&[0, 2]),
            (362, 2) => Nearest(&[0]),
            (369, 2) => Nearest(&[0]),
            (479, 0) => Nearest(&[11, 12, 15, 16]),
            (480, 0) => Nearest(&[0, 13]),
            (481, 0) => Nearest(&[1, 7]),
            (481, 12) => Nearest(&[0]),
            (482, 0) => Nearest(&[7, 8, 12, 14]),
            (483, 0) => Nearest(&[0, 6, 11]),
            (484, 0) => Nearest(&[0, 5, 14]),
            (511, 2) => Nearest(&[0]),
            (512, 0) => Nearest(&[2, 3, 5, 6]),
            (513, 0) => Nearest(&[2, 3, 6]),
            (513, 2) => Nearest(&[0]),
            (514, 0) => Nearest(&[2, 3, 6, 7]),
            (514, 2) => Nearest(&[0]),
            (517, 2) => Nearest(&[0]),
            (519, 0) => Nearest(&[4, 8]),
            (519, 10) => Nearest(&[1]),
            (519, 12) => Nearest(&[4, 8]),
            (520, 0) => Nearest(&[4, 5]),
            (520, 10) => Nearest(&[1]),
            (521, 0) => Nearest(&[3, 5]),
            (521, 10) => Nearest(&[0]),
            (521, 12) => Nearest(&[3, 5]),
            (522, 0) => Nearest(&[0, 1, 2]),
            _ => continue,
        };
        apply(part, filter);
    }
}

// Named selectors can share a source package. Apply the filters after all
// copies have been made so an owner's settings cannot leak into its aliases.
pub(super) fn actors(output: &Path) -> Result<()> {
    let model = |name: &str, filter| -> Result<()> {
        let path = format!("models/field/{name}/model.jsonc");
        let mut actor: Model = read_json(output, &path)?;
        apply(&mut actor.parts[0], filter);
        output::json(&output.join(path), &actor)
    };
    let prop = |field: &str, slot: u32, textures| {
        model(
            &format!("fields/{field}/unidentified-{slot}"),
            Nearest(textures),
        )
    };
    model("effects/white-energy-ring", Nearest(&[0]))?;
    model("effects/yellow-energy-ring", Nearest(&[0]))?;
    model("fields/thoda-geyser-0008/unidentified-2", Mipmaps(&[0]))?;
    model("fields/thoda-geyser-0009/unidentified-1", Mipmaps(&[0]))?;
    prop("tower-of-salvation-0180", 2, &[0])?;
    prop("triet-ruins-0221", 11, &[0])?;
    prop("triet-ruins-0221", 12, &[1, 2, 3])?;
    prop("tower-of-mana-0365", 6, &[0])?;
    prop("tower-of-mana-0366", 7, &[0])?;
    prop("tower-of-mana-0369", 11, &[0, 2, 3])?;
    prop("temple-of-lightning-0475", 6, &[0, 1])?;
    prop("temple-of-lightning-0475", 7, &[0])?;
    prop("temple-of-lightning-0475", 14, &[0])?;
    prop("temple-of-lightning-0476", 3, &[0, 1])?;
    prop("temple-of-lightning-0476", 6, &[0])?;
    prop("temple-of-lightning-0477", 10, &[0, 1])?;
    prop("ymir-forest-0519", 23, &[0])?;
    prop("ymir-forest-0520", 23, &[0])?;
    prop("ymir-forest-0521", 17, &[0])?;
    for slot in 4..=6 {
        prop("derris-kharlan-0130", slot, &[0])?;
    }
    for id in [362, 363, 365, 366] {
        prop(&format!("tower-of-mana-{id:04}"), 4, &[0, 1, 2])?;
    }
    for id in 511..=518 {
        prop(&format!("gaoracchia-forest-{id:04}"), 6, &[0])?;
    }
    for id in 519..=521 {
        let field = format!("ymir-forest-{id:04}");
        for slot in [1, 2, 3, 4, 5, 6, 20] {
            prop(&field, slot, &[0])?;
        }
        prop(&field, 9, &[2, 4])?;
    }
    Ok(())
}
