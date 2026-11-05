//! Assign one editable material to several meshes. Order defaults to mesh index.
use super::{Draw, MaterialRecipe, Texture};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema)]
struct Material {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    node: Option<String>,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    recipe: MaterialRecipe,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    textures: Vec<Texture>,
}

crate::scene_materials::material_binding!(Option<usize>, material: Material);

pub fn serialize<S: Serializer>(draws: &[Draw], serializer: S) -> Result<S::Ok, S::Error> {
    let draws = draws.iter().map(|draw| {
        let material = Material {
            node: draw.node.clone(),
            recipe: draw.recipe.clone(),
            textures: draw.textures.clone(),
        };
        (draw.mesh, draw.draw_order, material)
    });
    Binding::group(draws, |order| Some(order as usize)).serialize(serializer)
}

pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<Draw>, D::Error> {
    let bindings = Vec::<Binding>::deserialize(deserializer)?;
    let mut draws = Vec::new();
    let mut assigned = std::collections::BTreeSet::new();
    for binding in bindings {
        for (mesh, order, material) in binding.assignments::<D::Error>("assignment")? {
            if mesh.is_some_and(|mesh| !assigned.insert(mesh)) {
                return Err(D::Error::custom(
                    "mesh has more than one material assignment",
                ));
            }
            let order = if let Some(order) = order {
                order
            } else {
                u32::try_from(
                    mesh.ok_or_else(|| D::Error::custom("an empty draw needs explicit order"))?,
                )
                .map_err(D::Error::custom)?
            };
            draws.push(Draw {
                mesh,
                node: material.node.clone(),
                model_node: None,
                draw_order: order,
                preview_blend: false,
                recipe: material.recipe.clone(),
                textures: material.textures.clone(),
            });
        }
    }
    draws.sort_by_key(|draw| (draw.mesh, draw.draw_order));
    Ok(draws)
}
