//! Correct the field model before the importer binds local and shared animations.
//! Generated shells then follow the body rig without separate clip overrides.
use crate::{battle_effects, model};
use anyhow::{Context, Result};
use resonance_content::ScenePart;
use std::path::Path;

pub(crate) fn outline(owner: &str) -> Option<bool> {
    match owner {
        // Steam uses the prop shader for the four open books, an articulated
        // prop and three copies of Volt. Give each a matching GameCube shell.
        "models/field/props/blue-book-open"
        | "models/field/props/purple-book-open"
        | "models/field/props/green-book-open"
        | "models/field/props/red-book-open"
        | "models/field/props/model-131383"
        | "models/field/characters/volt"
        | "models/field/characters/volt/field"
        | "models/field/fields/island-ranch-0080/unidentified-1" => Some(true),
        // The Latheon prop uses a character shader but only needs its body.
        "models/field/fields/latheon-gorge-0496/unidentified-6" => Some(false),
        _ => None,
    }
}

pub(crate) fn effect(
    library: &Path,
    owner: &str,
    body: &mut ScenePart,
    native: &mut model::Model,
) -> Result<()> {
    match owner {
        "models/field/props/save-point" => {
            // Moving the column's strip down one repeat keeps the light over
            // the markings as V scales around zero. Draw it after the floor.
            let last = body.materials.len() as u32;
            let (column, material) = native
                .meshes
                .iter_mut()
                .filter(|mesh| !mesh.indices.is_empty())
                .zip(&mut body.materials)
                .find(|(mesh, _)| mesh.name == "LIVE_CYLINDER01SHAPE")
                .context("save circle has no light column")?;
            material.draw_order = last;
            let [uvs] = column.texcoords.as_mut_slice() else {
                anyhow::bail!("save circle needs one light-column UV channel");
            };
            for uv in uvs {
                uv[1] -= 1.;
            }
        }
        // These effects store white as RGB128 despite using prop shaders.
        "models/field/fields/triet-ruins-0221/unidentified-11"
        | "models/field/fields/triet-ruins-0221/unidentified-12"
        | "models/field/fields/tower-of-salvation-0184/unidentified-3"
        | "models/field/fields/tower-of-salvation-0184/unidentified-13" => {}
        _ if !native.uses_half_range_color() => return Ok(()),
        _ => {}
    }
    battle_effects::normalize_model_color(library, body, native)
}
