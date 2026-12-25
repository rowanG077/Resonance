//! Rebuild reflections, animated surfaces and the world portal from Steam scenery.
use crate::{model, package::Package, source::Source};
use anyhow::{Context, Result};
use glam::Mat4;
use resonance_content::{
    ScenePart,
    field::{DrawStage, FieldWater, RenderValue, document::Scene, scenery_actor},
};
use resonance_importer::output;
use std::path::Path;

pub(crate) fn apply(
    source: &Source,
    library: &Path,
    id: u32,
    package: &Package<'_>,
    scene: &mut Scene,
) -> Result<()> {
    // Both Thoda geyser animations target AWASHAPE (texture 2) in Steam.
    // Give the second one ASHAPE's own four-frame strip on texture 0.
    if id == 9 {
        scene.texture_animations[5].texture = RenderValue::Fixed(0);
    }
    if (519..=521).contains(&id) {
        let model = |slot| {
            model::Model::read(
                source,
                package.reference(slot)?.context("missing Ymir scenery")?,
            )
        };
        let (main, layers) = scene
            .parts
            .split_first_mut()
            .context("missing Ymir background")?;
        let layer = layers
            .iter_mut()
            .find(|part| part.resource == 12)
            .context("missing Ymir reflection")?;
        let mut reflection = model(12)?;
        // These maps contain no water record. Mirror the second scenery
        // layer and the scripted actors seen in the lake. Only room 520
        // adds actor 3500. Keep the reconstructed layer out of the main view.
        let mut reflected_actors = vec![scenery_actor(10), 3002, 3];
        if id == 520 {
            reflected_actors.push(3500);
        }
        let water = FieldWater {
            height: -70.,
            bounds: [[-7000., -4500.], [4100., 7000.]],
            tint: [2.0078433, 2.509804, 2.0078433, 0.2509804],
            reflected_actors,
            reflection_only_actors: vec![scenery_actor(12)],
        };
        ymir_reflection(id, water.height, main, model(0)?, layer, &mut reflection)?;
        resonance_content::library::validate_path(&layer.mesh)?;
        output::write(
            &library.join(&layer.mesh),
            &reflection.glb(&reflection.materials.tints())?,
        )?;
        scene.water = Some(water);
    }
    super::filters::scene(id, scene);
    Ok(())
}

pub(super) fn portal(library: &Path) -> Result<()> {
    // The travel ring is fully transparent. The escape cutscene retains
    // the opaque version of the same pattern, including its smaller levels.
    let ring = library.join(
        "world/models/cinematics/escape-from-sylvarant-base/portal/textures/body-texture-0.ktx2",
    );
    output::write(
        &library.join("world/models/actors/world-portal/textures/body-texture-0.ktx2"),
        &output::read(&ring)?,
    )
}

/// Steam kept Ymir's reflection rig but shipped a zero-byte geometry payload.
/// Reuse the rigid scenery and its textures on that rig. The GC reflection
/// omits the ring and rocks, the separate tree group and the outer village props.
fn ymir_reflection(
    field: u32,
    height: f32,
    scenery: &ScenePart,
    main: model::Model,
    part: &mut ScenePart,
    reflection: &mut model::Model,
) -> Result<()> {
    let root = reflection
        .rig
        .nodes
        .first()
        .context("missing Ymir reflection root")?;
    let to_root = Mat4::from_cols_array(&root.inverse_bind);
    for (mut mesh, material) in main
        .meshes
        .into_iter()
        .filter(|mesh| !mesh.indices.is_empty())
        .zip(&scenery.materials)
    {
        let node = &main.rig.nodes[usize::from(mesh.node.context("unbound Ymir scenery")?)];
        let texture = material
            .color
            .as_ref()
            .context("untextured Ymir scenery")?
            .texture;
        if matches!((field, texture), (519, 7 | 9) | (520, 8) | (521, 0 | 8))
            || node.name.starts_with("D01_KI_INO")
            || (field == 521
                && (node.name.starts_with("H_KI")
                    || node.name.starts_with("KIRIKABU")
                    || node.name.starts_with("HASU")
                    || node.name == "HA03"))
        {
            continue;
        }
        // Steam's Z points down. Keep the shoreline triangles and their UVs,
        // but prevent the lake floor from obscuring the mirrored camera.
        let world = Mat4::from_cols_array(&node.global);
        for point in &mut mesh.positions {
            *point = world.transform_point3((*point).into()).into();
        }
        mesh.indices = mesh
            .indices
            .chunks_exact(3)
            .filter(|tri| tri.iter().any(|&i| mesh.positions[i as usize][2] < -height))
            .flatten()
            .copied()
            .collect();
        if mesh.indices.is_empty() {
            continue;
        }
        for point in &mut mesh.positions {
            point[2] = point[2].min(-height);
            *point = to_root.transform_point3((*point).into()).into();
        }
        for normal in &mut mesh.normals {
            *normal = (to_root * world).transform_vector3((*normal).into()).into();
        }
        mesh.node = Some(0);
        reflection.meshes.push(mesh);
        part.materials.push(material.clone());
    }
    reflection.materials = main.materials;
    part.textures.clone_from(&scenery.textures);
    reflection.order_by_group(part);
    for material in &mut part.materials {
        material.draw_order += DrawStage::Foreground.offset();
    }
    Ok(())
}
