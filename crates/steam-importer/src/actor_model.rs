//! One actor package writes its ordinary model, clips, textures and collision.
use crate::{
    animation::{Animation, Clips},
    corrections::actors,
    field_core, model, output,
    package::Package,
    source::Source,
};
use anyhow::{Context, Result};
use resonance_content::{
    CullFace, ScenePart,
    animation::Skeleton,
    field::{ModelCollision, collision_mesh, document::Model},
};
use resonance_importer::output::clip;
use std::{
    collections::{BTreeMap, btree_map::Entry},
    path::Path,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Origin {
    Field,
    Shared,
    Party,
}

// The shipped tile packages name two collision files that are absent from
// the archives. Their meshes, textures and both motion slots are independent.
pub(super) fn tile_collision(package: &str, slot: usize, member: &str) -> bool {
    let Some(stem) = package.strip_suffix(".pac") else {
        return false;
    };
    matches!(slot, 29 | 30)
        && stem.strip_prefix("d_b").is_some_and(|number| {
            number.len() == 3 && number.parse::<u16>().is_ok_and(|index| index < 229)
        })
        && member == format!("{stem}_bin000{}.bin", slot - 29)
}

pub(crate) fn cook(
    source: &Source,
    library: &Path,
    name: &str,
    owner: &str,
    origin: Origin,
) -> Result<(Model, model::Model)> {
    let native_name = name.to_ascii_lowercase();
    let bytes = (!native_name.ends_with(".tomdlb_d"))
        .then(|| source.require(name))
        .transpose()?;
    let package = bytes.as_deref().map(Package::parse).transpose()?;
    let descriptor = match &package {
        Some(package) => package.reference(0)?.context("actor package has no body")?,
        None => name,
    };
    let layer = |descriptor: &str, label: &str| -> Result<_> {
        let (mut part, native) = model::cook(source, library, descriptor, owner, label)?;
        if let Some(package) = &package {
            cook_clips(source, library, owner, label, &mut part, &native, package)?;
        }
        Ok((part, native))
    };
    let (mut body, mut native) = layer(descriptor, "body")?;
    body.appearance = if origin == Origin::Party {
        Some(model::party_appearance(&native.materials)?)
    } else {
        model::npc_appearance(source, &native_name, &native.materials)?
    };
    actors::effect(library, owner, &mut body, &mut native)?;
    let mut collision = ModelCollision::default();
    let mut outline = None;
    if let Some(package) = &package {
        for (slot, groups) in [(29, &mut collision.floors), (30, &mut collision.solids)] {
            if slot < package.len()
                && let Some(name) = package.reference(slot)?
                && name.to_ascii_lowercase().ends_with(".bin")
                && (!tile_collision(&native_name, slot, name) || source.contains(name)?)
            {
                *groups = field_core::collision_groups(&source.require(name)?, true)?;
            }
        }
        outline = if let Some(descriptor) = package.reference(1)? {
            Some(layer(descriptor, "outline")?.0)
        } else if actors::outline(owner)
            .unwrap_or_else(|| !single_pass_actor(&native, origin, &collision))
        {
            synthesize_outline(library, owner, &body, &native)?
        } else {
            None
        };
    }
    if let Some(outline) = &mut outline {
        style_outline(outline, CullFace::Front);
        style_body(&mut body, &native)?;
    }
    let collision = if collision
        .floors
        .iter()
        .chain(&collision.solids)
        .any(|g| !g.triangles.is_empty())
    {
        let path = format!("{owner}/collision.glb");
        output::write(
            &library.join(&path),
            &collision_mesh::encode_model(&collision)?,
        )?;
        Some(path)
    } else {
        None
    };
    // Local NPCs use the same script-selected accessories as the shared
    // characters, even when a field reuses the selector under another key.
    let accessory_prefix = if origin == Origin::Shared && native_name.starts_with("npc_all_b") {
        Some("kk")
    } else {
        (origin == Origin::Field || owner.starts_with("models/field/characters/")).then_some("kk_")
    };
    let document = Model {
        character: None,
        native_resource: None,
        service_motions: Default::default(),
        parts: std::iter::once(body).chain(outline).collect(),
        collision,
        hidden_geometry: native.rig.hidden_geometry(accessory_prefix),
    };
    document.validate()?;
    Ok((document, native))
}

/// Keep the same subset of meshes in the shell geometry and its materials.
/// A solid backface shell would fill transparent lenses and feather gaps.
pub(crate) fn synthesize_outline(
    library: &Path,
    owner: &str,
    body: &ScenePart,
    native: &model::Model,
) -> Result<Option<ScenePart>> {
    let outlined =
        |index: usize| native.materials.records[usize::from(native.meshes[index].material)].outline;
    let mut part = body.clone();
    part.materials = native
        .meshes
        .iter()
        .enumerate()
        .filter(|(_, mesh)| !mesh.indices.is_empty())
        .zip(part.materials)
        .filter_map(|((index, _), material)| outlined(index).then_some(material))
        .collect();
    if part.materials.is_empty() {
        return Ok(None);
    }
    let geometry = native.outline_geometry(outlined)?;
    part.prepare_bones(&geometry)?;
    part.mesh = format!("{owner}/meshes/outline.glb");
    output::write(&library.join(&part.mesh), &geometry)?;
    Ok(Some(part))
}

fn single_pass_actor(model: &model::Model, origin: Origin, collision: &ModelCollision) -> bool {
    // Character shells occlude transparent props and select toon shading.
    // Rigid field props and walkable props with flat baked lighting use
    // one textured pass unless an explicit shell is present.
    if origin == Origin::Field && model.meshes.iter().all(|mesh| mesh.joints.is_none()) {
        return true;
    }
    if collision
        .floors
        .iter()
        .any(|floor| !floor.triangles.is_empty())
        && model.meshes.iter().all(|mesh| {
            mesh.joints.is_none() && mesh.normals.windows(2).all(|pair| pair[0] == pair[1])
        })
    {
        return true;
    }

    model
        .meshes
        .iter()
        .filter(|m| !m.indices.is_empty())
        .all(|mesh| {
            let material = &model.materials.records[usize::from(mesh.material)];
            match material.technique {
                // Rigid and skinned variants of the unlit prop/effect techniques.
                Some(technique)
                    if matches!(technique & !0x70, 0x8000_0001 | 0x8000_0003 | 0x8000_0004) =>
                {
                    true
                }
                Some(0x8000_0045) => mesh.base_texture.is_some(),
                Some(0x544f_5300) => mesh.joints.is_none(),
                Some(0x7fff_ffff) => true,
                _ => false,
            }
        })
}

fn cook_clips(
    source: &Source,
    library: &Path,
    owner: &str,
    label: &str,
    part: &mut ScenePart,
    native: &model::Model,
    package: &Package<'_>,
) -> Result<()> {
    let mesh = resonance_importer::output::read(&library.join(&part.mesh))?;
    let skeleton = Skeleton::from_glb(&mesh)?;
    let mut clips = Clips::new(format!("{owner}/motions/{label}"));
    // A PAC can give identical motions different names. Share only within
    // this rig and decoder, keeping every native slot selectable.
    let mut motions = BTreeMap::<_, (String, Vec<String>)>::new();
    for slot in 2..package.len() {
        let Some(name) = package.reference(slot)? else {
            continue;
        };
        let extension = name
            .rsplit_once('.')
            .with_context(|| format!("unknown actor member {name}"))?
            .1
            .to_ascii_lowercase();
        if matches!(slot, 29 | 30) && extension == "bin" {
            continue;
        }
        let resource_slot = u16::try_from(4 + slot * 4)?;
        let member = format!("motion-{resource_slot}");
        let (path, pose_chains) = match motions.entry((extension, source.require(name)?)) {
            Entry::Occupied(entry) => {
                let (existing, chains) = entry.get();
                (clips.share(&member, existing)?, chains.clone())
            }
            Entry::Vacant(entry) => {
                let (extension, bytes) = entry.key();
                if !matches!(extension.as_str(), "bin" | "toanmb") {
                    anyhow::bail!("unknown actor member {name}");
                }
                let clip = push_motion(
                    &mut clips,
                    &member,
                    extension == "toanmb",
                    bytes,
                    &native.rig,
                    &skeleton,
                    part,
                )?;
                entry.insert(clip).clone()
            }
        };
        let mut scene_clip = clip(path, resource_slot, None);
        scene_clip.pose_chains = pose_chains;
        part.clips.push(scene_clip);
    }
    clips.write(library)
}

/// A keyed root belongs to the selected pose for this clip. Other chains
/// continue to use the model's secondary motion.
pub(super) fn push_motion(
    clips: &mut Clips,
    name: &str,
    toanmb: bool,
    bytes: &[u8],
    rig: &model::Rig,
    skeleton: &Skeleton,
    part: &ScenePart,
) -> Result<(String, Vec<String>)> {
    if toanmb {
        let animation = Animation::read(bytes)?;
        Ok((
            clips.push(name, &animation.bind(rig, skeleton)?, skeleton)?,
            crate::character_dynamics::pose_chains(&animation, rig, &part.secondary_motion),
        ))
    } else {
        // Retained motions can extend their rig with unbound source joints.
        let mut skeleton = skeleton.clone();
        let (motion, chains) = crate::legacy_motion::convert_with_chains(
            bytes,
            &mut skeleton,
            &rig.nodes.iter().map(|n| n.name.clone()).collect::<Vec<_>>(),
            &part.secondary_motion,
        )?;
        Ok((clips.push(name, &motion, &skeleton)?, chains))
    }
}

pub(crate) fn style_body(part: &mut ScenePart, model: &model::Model) -> Result<()> {
    for (mesh, material) in model
        .meshes
        .iter()
        .filter(|mesh| !mesh.indices.is_empty())
        .zip(&mut part.materials)
    {
        // Character draws write depth even when texture alpha blends.
        // The native group order puts the face behind translucent lenses.
        material.depth_write = true;
        let native = &model.materials.records[usize::from(mesh.material)];
        // Apply actor cutouts after deriving the constant-alpha outline. Props
        // and effects use separate techniques. Fully faded actors must still
        // discard zero-alpha fragments before writing depth.
        if material.color.is_some() && matches!(native.technique, Some(0x544f_5340 | 0x544f_5342)) {
            material.alpha_cutoff = native.alpha_cutoff()?.max(1);
            // Transparent texels in a cutout are holes. Only blend the
            // surviving edge pixels when the surface requests blending.
            if material.alpha_cutoff > 1 {
                material.blend = native.blended;
            }
        }
    }
    Ok(())
}

pub(crate) fn style_outline(part: &mut ScenePart, cull: CullFace) {
    part.resource = 1;
    part.appearance = None;
    part.outline_color = Some([0, 0, 0, 127]);
    for material in &mut part.materials {
        material.color = None;
        material.multiply = None;
        material.blend = true;
        material.additive = false;
        material.vertex_color = false;
        material.cull = cull;
        material.draw_order += 65536;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires RESONANCE_TEST_STEAM pointing to an installed Steam copy"]
    fn remiel_feathers_keep_their_body_surface_and_skip_the_solid_outline() -> Result<()> {
        let source = crate::tests::english_source()?;
        let output = tempfile::tempdir()?;
        let (model, _) = cook(
            source,
            output.path(),
            "npc_all_b005.pac",
            "models/field/characters/remiel",
            Origin::Shared,
        )?;
        let [body, outline] = model.parts.as_slice() else {
            anyhow::bail!("missing Remiel outline")
        };
        assert_eq!(body.materials.len(), 5);
        assert_eq!(
            outline
                .materials
                .iter()
                .map(|m| m.draw_order)
                .collect::<Vec<_>>(),
            [0, 1, 3, 4].map(|i| 65536 + body.materials[i].draw_order)
        );
        assert_eq!(outline.material_nodes.len(), outline.materials.len());
        Ok(())
    }

    #[test]
    #[ignore = "requires RESONANCE_TEST_STEAM pointing to an installed Steam copy"]
    fn martel_walkable_block_keeps_its_single_textured_pass() -> Result<()> {
        let source = crate::tests::english_source()?;
        let output = tempfile::tempdir()?;
        let owner = "models/field/martel-temple-0308/model-0000010b";
        let (model, _) = cook(
            source,
            output.path(),
            "hol_d02_b000_b000.pac",
            owner,
            Origin::Shared,
        )?;
        assert!(model.collision.is_some());
        assert_eq!(model.parts.len(), 1);
        assert!(model.parts[0].materials[0].color.is_some());
        assert!(model.parts[0].outline_color.is_none());
        Ok(())
    }

    #[test]
    #[ignore = "requires RESONANCE_TEST_STEAM pointing to an installed Steam copy"]
    fn animated_title_scenery_keeps_its_textured_pass() -> Result<()> {
        let source = crate::tests::english_source()?;
        let output = tempfile::tempdir()?;
        for (field, archive, count) in [
            ("title-day", "tit_t00.pac", 5),
            ("title-night", "tit_t01.pac", 6),
        ] {
            let bytes = source.require(archive)?;
            let scene = Package::parse(&bytes)?;
            let mut checked = 0;
            for slot in 16..scene.len() {
                let Some(name) = scene.reference(slot)?.filter(|s| s.ends_with(".pac")) else {
                    continue;
                };
                let resource =
                    resonance_content::field::LOCAL_MODEL_RESOURCES.start + (slot - 16) as u32;
                let owner = format!("models/field/{field}/model-{resource:08x}");
                let (document, _) = cook(source, output.path(), name, &owner, Origin::Field)?;
                assert_eq!(document.parts.len(), 1, "{name}");
                assert!(document.parts[0].outline_color.is_none());
                assert!(
                    document.parts[0]
                        .materials
                        .iter()
                        .any(|m| m.color.is_some())
                );
                checked += 1;
            }
            assert_eq!(checked, count);
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires RESONANCE_TEST_STEAM pointing to an installed Steam copy"]
    fn rigid_field_scenery_preserves_authored_outline_selection() -> Result<()> {
        let source = crate::tests::english_source()?;
        let output = tempfile::tempdir()?;
        for (name, expected_outline) in [
            ("faa_d01_b001.pac", false),
            ("faa_d01_b000_b000.pac", false),
            ("hol_d03_b000.pac", true),
        ] {
            let (document, native) = cook(source, output.path(), name, name, Origin::Field)?;
            assert!(native.meshes.iter().all(|mesh| mesh.joints.is_none()));
            assert_eq!(
                document
                    .parts
                    .iter()
                    .any(|part| part.outline_color.is_some()),
                expected_outline,
                "{name}"
            );
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires RESONANCE_TEST_STEAM pointing to an installed Steam copy"]
    fn shared_props_and_effects_follow_their_draw_techniques() -> Result<()> {
        let source = crate::tests::english_source()?;
        let output = tempfile::tempdir()?;
        for (name, owner, layers) in [
            ("d_OBJ017.TOMDLB_D", "object", 1),
            ("d_b243.pac", "prop", 1),
            ("npc_all_b359.pac", "effect", 1),
            ("d_b236.pac", "models/field/props/blue-book-open", 2),
            ("npc_all_b075.pac", "models/field/characters/volt", 2),
            ("d_b241.pac", "actor", 2),
        ] {
            let (document, _) = cook(source, output.path(), name, owner, Origin::Shared)?;
            assert_eq!(document.parts.len(), layers, "{name}");
        }
        Ok(())
    }
}
