//! Field scenery, controllers, panorama and cameras.
mod controllers;
pub(crate) mod environment;
mod timelines;

use crate::prelude::*;
use crate::{
    animation::Animation, field_core::Field, field_directory, field_overlays, model, texture,
};
use resonance_content::{
    ScenePart,
    field::{DrawStage, LOCAL_MODEL_RESOURCES, UnboundGeometry, document::Scene, settings},
    physical_scene::{self, Draw, MaterialRecipe, TextureSource},
};
use serde_json::{Value, json};

const LAYERS: [usize; 4] = [0, 10, 12, 2];

/// Steam's draw groups order overlapping translucent surfaces such as the sky and clouds.
fn scenery_materials(part: &mut ScenePart, native: &model::Model) -> Result<()> {
    native.order_by_group(part);
    for ((mesh, record), material) in native.draws().zip(&mut part.materials) {
        material.alpha_cutoff = record.alpha_cutoff()?;
        let vertex_alpha = |value: f32| value * record.opacity;
        let vertex_blend = mesh.colors.iter().any(|color| vertex_alpha(color[3]) < 1.);
        material.blend = material.additive
            || vertex_blend
            || material.multiply.is_some()
            || native.uses_alpha(mesh, record);
    }
    Ok(())
}

/// The two caller-textured models have geometry but no texture slots in Steam.
/// Retain their native meshes and joint assignments with inherited draw state.
fn unbound_geometry(
    source: &Source,
    library: &Path,
    package: &Package<'_>,
    root: &str,
) -> Result<UnboundGeometry> {
    let member = package.name(16, "missing caller-textured geometry")?;
    let bank;
    let descriptor = if extension(member, "pac") {
        bank = source.package(member)?;
        for slot in 1..bank.len() {
            ensure!(
                bank.member(slot)?.is_none(),
                "unexpected data in {member} slot {slot}"
            );
        }
        bank.name(0, "missing caller-textured body")?
    } else {
        member
    };
    let owner = format!("{root}/models/caller-textured");
    let (part, model, _) = source.model(library, &owner).cook(descriptor, "body")?;
    ensure!(
        part.textures.is_empty(),
        "caller-textured model {descriptor} owns textures"
    );
    let draws = map_rows(model.draws().enumerate(), |(index, (mesh, _))| Draw {
        mesh: Some(index),
        node: mesh
            .node
            .map(|node| part.bone_names[usize::from(node)].clone()),
        model_node: mesh.node.map(usize::from),
        draw_order: part.materials[index].draw_order,
        preview_blend: part.materials[index].blend,
        recipe: MaterialRecipe::Inherit,
        textures: Vec::new(),
    });
    let scene = physical_scene::Scene {
        mesh: part.mesh,
        bone_names: part.bone_names,
        textures: TextureSource::Caller,
        draws,
    };
    scene.validate()?;
    let path = format!("{owner}/physical.jsonc");
    library.save(&path, &scene)?;
    Ok(UnboundGeometry {
        resource: LOCAL_MODEL_RESOURCES.start,
        scenes: vec![path],
    })
}

/// Keep the same native rig and cooked skeleton until all event motions
/// are bound. The scene document is written once, after those selections.
pub(crate) struct Scenery {
    pub scene: Scene,
    pub rigs: BTreeMap<u16, (String, model::Rig, resonance_content::animation::Skeleton)>,
}

pub(crate) fn cook(
    models: &crate::field_models::Models,
    field: &Field,
    package: &Package<'_>,
    local: &mut BTreeMap<u32, String>,
) -> Result<Scenery> {
    let (source, library) = (models.source, models.library);
    let (id, root) = (field.id, field.key.as_str());
    let mut rigs = BTreeMap::new();
    let (update, draw) = field_directory::callbacks(&source.executable, id)?;
    let mut parts = Vec::new();
    for section in LAYERS {
        let Some(descriptor) = package.reference(section)? else {
            continue;
        };
        if !source.contains(descriptor)? {
            eprintln!("    Source scenery is absent: {descriptor}");
            continue;
        }
        let label = format!("part-{}", parts.len());
        let (mut part, model, skeleton) = source
            .model(library, root)
            .cook(descriptor, &label)
            .with_context(|| format!("field {id} scenery section {section} ({descriptor})"))?;
        scenery_materials(&mut part, &model)?;
        if let Some(name) = package.reference(section + 1)? {
            let animation = Animation::read(&source.require(name)?)?;
            // Sample only the channels that match this layer's rig.
            // Empty reset clips still apply, unlike curves for a different rig.
            if animation.binding(&model.rig) != crate::animation::Binding::Unmatched {
                let bytes = animation
                    .bind(&model.rig, &skeleton)?
                    .encode(&skeleton)
                    .with_context(|| format!("field {id} scenery motion {name}"))?;
                let path = format!("{root}/animations/{label}-motion-0.glb");
                library.save_bytes(&path, &bytes)?;
                part.clips.push(output::clip(path, 0, None));
                part.autoplay = true;
            }
        }
        part.resource = section as u16;
        let stage = DrawStage::scenery(section as u16).context("unknown field layer")?;
        for material in &mut part.materials {
            material.draw_order += stage.offset();
            material.depth_write = section != 2;
        }
        rigs.insert(
            part.resource,
            (descriptor.to_ascii_lowercase(), model.rig, skeleton),
        );
        parts.push(part);
    }
    // These maps share the daytime sky that Steam keeps at Altessa's house.
    let panorama = match package.reference(15)? {
        _ if matches!(id, 29..=31 | 142 | 353 | 377 | 416 | 418 | 519..=521) => {
            Some("fields/altessas-house-0138/textures/panorama.ktx2".to_owned())
        }
        Some(name) => match source.read(name)? {
            Some(bytes) => {
                let descriptor = texture::Descriptor::read(&bytes)?;
                let image = descriptor.decode(&source.require(&descriptor.payload)?)?;
                let path = format!("{root}/textures/panorama.ktx2");
                library.save_bytes(&path, &image.ktx2()?)?;
                Some(path)
            }
            None => {
                eprintln!("    Source panorama is absent: {name}");
                None
            }
        },
        None => None,
    };
    let mut extras = field_overlays::extras(source, package)?;
    local.append(&mut extras.actors);
    let mut camera_tracks = BTreeMap::new();
    for (ordinal, &(selector, name)) in extras.cameras.iter().enumerate() {
        let Some(bytes) = source.read(name)? else {
            eprintln!("    Source camera is absent: {name}");
            continue;
        };
        let bytes = camera(&bytes).with_context(|| format!("field {id} camera {name}"))?;
        let path = if extras.cameras.len() == 1 {
            format!("{root}/camera.glb")
        } else {
            format!("{root}/camera-{}.glb", ordinal + 1)
        };
        library.save_bytes(&path, &bytes)?;
        camera_tracks.insert(selector, path);
    }
    let mut unbound = Vec::new();
    if matches!(id, 125 | 499) {
        unbound.push(unbound_geometry(source, library, package, root)?);
    }
    let mut scene = Scene {
        parts,
        panorama,
        camera_tracks,
        unbound_geometry: unbound,
        effects: settings::PATH.into(),
        environment: environment::environment(&source.executable, id, update, draw)
            .with_context(|| format!("field {id} atmosphere"))?,
        texture_animations: controllers::read(&source.executable, id, update)
            .with_context(|| format!("field {id} texture animations"))?,
        overlays: field_overlays::cook(models, field, extras)?,
        water: None,
        contact_shadow: None,
        toon_ramp: None,
        blink: None,
        particles: None,
        save_point: None,
    };
    crate::corrections::scenery::apply(source, library, id, package, &mut scene)?;
    Ok(Scenery { scene, rigs })
}

pub(crate) fn camera(bytes: &[u8]) -> Result<Vec<u8>> {
    requirements!("unsupported field camera" =>
        bytes.starts_with(b"CAMM"), bytes.len().is_multiple_of(4)
    );
    use resonance_content::{CameraKey, camera_motion::CameraMotion};
    // Both scene types use the same pairs of position and target key arrays.
    let scalar = |at| {
        le::chunk(bytes, at)
            .copied()
            .map(u32::from_le_bytes)
            .context("truncated executable word")
    };
    let count = scalar(8)? as usize;
    let target = scalar(4)? as usize + 12;
    ensure!(
        (2..=10_000).contains(&count),
        "invalid cinematic camera key count"
    );
    let value = |at| scalar(at).map(f32::from_bits);
    let keys = read_rows(0..count, |index| {
        let position = 12 + index * 36;
        let aim = target + index * 20;
        native!(time = value(position)? => time == value(aim)?,
            "camera position and target times differ");
        Ok(CameraKey {
            time,
            position: read_array(|i| value(position + 4 + 4 * i))?,
            target: read_array(|i| value(aim + 4 + 4 * i))?,
            orientation: read_array(|i| value(position + 16 + 4 * i))?,
        })
    })?;
    CameraMotion::from_keys(&keys)?.encode()
}

/// Attach the shared exit approach and swing to an indexed scenery hinge.
pub fn annotate_door(node: &mut Value) -> Result<()> {
    if node.get("mesh").is_some() || node["extras"]["resonance_bone"].is_null() {
        return Ok(());
    }
    let Some(name) = node["name"].as_str() else {
        return Ok(());
    };
    if !name.starts_with("DOOR") || !name.contains("_AUTO") {
        return Ok(());
    }
    let (name, suffix) = name.rsplit_once('-').unwrap_or((name, ""));
    let name = if suffix.parse::<u16>().is_ok_and(|n| n >= 2)
        && name
            .split_once("_W")
            .is_some_and(|(_, width)| !width.is_empty())
    {
        name
    } else {
        node["name"].as_str().unwrap()
    };
    let width = name.split_once("_W").map_or(Ok(200.), |(_, value)| {
        value
            .split('_')
            .next()
            .unwrap()
            .replace('e', ".")
            .parse::<f32>()
    })?;
    requirements!("invalid door width" => width.is_finite(), width.abs() <= 2000.);
    native!(pull = name.contains("_PULL") =>
        pull != name.contains("_PUSH"), "door lacks push/pull direction");
    let distance = if pull && width < 0. {
        -45.287_f32
    } else {
        -55.287_f32
    };
    let angle = if name.contains("_AUTO_L") { 45. } else { 30. }
        * if pull { 1. } else { -1. }
        * if width < 0. { -1. } else { 1. };
    node["extras"]["door_approach"] = json!([-0.7 * width, distance, 0.]);
    node["extras"]["door_action"] = json!(if pull { "pull" } else { "push" });
    node["extras"]["door_angle_degrees"] = json!(angle);
    Ok(())
}

pub fn global_overlay_path(id: u32) -> Option<&'static str> {
    match id {
        38 => Some("ui/location-titles/iselia-japanese.jsonc"),
        49 => Some("ui/ending/party-with-kratos.jsonc"),
        50 => Some("ui/ending/party-with-zelos.jsonc"),
        51 => Some("ui/ending/fin.jsonc"),
        68611 => Some("effects/overlays/radial-burst.jsonc"),
        68614 => Some("effects/overlays/ornate-ring.jsonc"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn little_endian_camera_loads_with_shared_camera_reader() -> Result<()> {
        let mut bytes = b"CAMM".to_vec();
        bytes.extend([72u32, 2].into_iter().flat_map(u32::to_le_bytes));
        for time in [0f32, 10.] {
            bytes.extend(
                [time, time, 2., 3., 0., 0., 0., 1., 0.]
                    .into_iter()
                    .flat_map(f32::to_le_bytes),
            );
        }
        for time in [0f32, 10.] {
            bytes.extend(
                [time, 0., 0., 0., 0.]
                    .into_iter()
                    .flat_map(f32::to_le_bytes),
            );
        }
        let bytes = camera(&bytes)?;
        let motion = resonance_content::camera_motion::CameraMotion::decode(&bytes)?;
        assert_eq!(motion.duration_frames(), 10.);
        let key = motion.sample(5.)?;
        for (actual, expected) in key.position.into_iter().zip([5., 2., 3.]) {
            assert!((actual - expected).abs() < 0.00001);
        }
        Ok(())
    }
}
