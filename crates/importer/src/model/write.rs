//! Direct model/image writers. Rendering uses the common GameCube material pass.
use super::*;
use crate::output::Stage;
use crate::texture;
use resonance_content::animation::{Skeleton, Transform};
use resonance_content::{CullFace, Required, SceneMaterial, ScenePart, TextureBinding};

/// Every layer of a model publishes its textures, meshes, clips and optional
/// outline under one owner. Equipment can bind the shell to the primary pose.
#[derive(Clone, Copy)]
pub(crate) struct Writer<'a> {
    pub job: crate::source::Import<'a>,
    pub owner: &'a str,
    rig: Option<&'a Skeleton>,
}

impl<'a> crate::source::Import<'a> {
    pub fn model(self, owner: &'a str) -> Writer<'a> {
        Writer {
            job: self,
            owner,
            rig: None,
        }
    }
}
impl<'a> Writer<'a> {
    pub fn on_rig(self, rig: Option<&'a Skeleton>) -> Self {
        Self { rig, ..self }
    }

    pub fn cook(self, name: &str, label: &str) -> Result<(ScenePart, Model, Skeleton)> {
        let owner = self.owner;
        self.with_textures(name, label, |index, bytes| {
            let path = format!("{owner}/textures/{label}-texture-{index}.ktx2");
            self.job.output.save_bytes(&path, &bytes)?;
            Ok(path)
        })
    }

    pub fn with_textures(
        self,
        name: &str,
        label: &str,
        mut write_texture: impl FnMut(usize, Vec<u8>) -> Result<String>,
    ) -> Result<(ScenePart, Model, Skeleton)> {
        let Writer { job, owner, rig } = self;
        let source = job.source;
        let mut model = Model::read(source, name)?;
        // Asgard Ranch's switch was renamed in the port. Its field script still
        // addresses the original label. Its binding ID also drives the motion.
        if name.eq_ignore_ascii_case("fac_d07_OBJ000.TOMDLB_D")
            && !model
                .rig
                .nodes
                .iter()
                .any(|n| n.name.eq_ignore_ascii_case("switch"))
        {
            let switch = model
                .rig
                .nodes
                .iter_mut()
                .find(|n| n.name == "SWITCH1")
                .context("Asgard Ranch scenery is missing its switch")?;
            switch.name = "switch".into();
        }
        if let Some(rig) = rig {
            native!(original = model.gltf_nodes()?.skeleton()? =>
            original.bones.len() == rig.bones.len(), "outline rig node count differs");
            for ((node, bone), target) in model
                .rig
                .nodes
                .iter_mut()
                .zip(original.bones.iter())
                .zip(rig.bones.iter())
            {
                // Body and outline exporters round rest transforms independently.
                // Check indexed topology and pose before adopting the body labels.
                let components =
                    |t: Transform| t.translation.into_iter().chain(t.rotation).chain(t.scale);
                let close = components(bone.bind)
                    .zip(components(target.bind))
                    .all(|(a, b)| (a - b).abs() <= 0.0001 * a.abs().max(b.abs()).max(1.));
                (bone.parent == target.parent
                    && bone.parent_transform == target.parent_transform
                    && close)
                    .require_with(|| format!("outline rig transform differs at {}", bone.name))?;
                node.name = target.name.clone();
            }
        }
        let mut textures = Vec::new();
        for index in 0..model.materials.textures.len() {
            let native = &model.materials.textures[index];
            let descriptor =
                texture::Descriptor::read(&source.require(&format!("{}.totexb_d", native.name))?)?;
            let mut image = descriptor.decode(source)?;
            separate_channels(&model.materials, index, &mut image);
            let native = &mut model.materials.textures[index];
            native.size = descriptor.size;
            for pixel in image[0].rgba.chunks_exact(4) {
                native.alpha[usize::from(pixel[3])] = true;
            }
            textures.push(write_texture(index, texture::lossless(&image)?)?);
        }
        let scenery = owner.starts_with("fields/") && label.starts_with("part-");
        texture_stages::combine(&mut model, scenery);
        // The port triangulates the silhouettes of ethereal wings as single-sided
        // sheets. The feathered field attachments must be visible from either side.
        let wing_rig = model.rig.nodes.first().is_some_and(|node| {
            matches!(
                node.name.to_ascii_uppercase().as_str(),
                "HANE00" | "HANE00_L" | "HANE00_R"
            )
        });
        let mut materials = Vec::new();
        for (mesh, native) in model.draws() {
            let mut blend = native.blended || mesh.colors.iter().any(|c| c[3] < 1.);
            let mut partial = native.opacity < 1.;
            let mut bindings = [None, None];
            for (stage, index) in native.draw_textures(mesh).enumerate() {
                let texture = crate::prelude::lookup!(model.materials.textures[index] => "missing material image")?;
                (stage < bindings.len() && stage < mesh.texcoords.len()).require_with(|| {
                    format!("model {} requires unsupported texture stages", native.name)
                })?;
                let translucent = texture.alpha[1..255].contains(&true);
                blend |= translucent || texture.alpha[0];
                partial |= translucent;
                bindings[stage] = Some(TextureBinding {
                    texture: index,
                    wrap_u: texture.wrap[0],
                    wrap_v: texture.wrap[1],
                    nearest_min: false,
                    nearest_mag: false,
                    mipmapped: false,
                    scale: TextureBinding::unscaled(),
                });
            }
            let [color, multiply] = bindings;
            let wing = wing_rig && color.is_some() && multiply.is_none();
            materials.push(SceneMaterial {
                image: Default::default(),
                color,
                multiply,
                vertex_color: true,
                additive_light: false,
                blend,
                additive: native.additive,
                alpha_cutoff: 1,
                depth_write: native.variation_flags & 0x1000 != 0 && !partial,
                cull: if native.variation_flags & 0x4000 == 0 && !wing {
                    CullFace::Back
                } else {
                    CullFace::None
                },
                draw_order: materials.len() as u32,
            });
        }
        let path = format!("{owner}/meshes/{label}.glb");
        let geometry = model.gltf_nodes()?;
        let skeleton = geometry.skeleton()?;
        skeleton.bind_pose()?;
        let bone_names = skeleton.names().cloned().collect::<Vec<_>>();
        let secondary_motion =
            crate::character_dynamics::bind_actor(&model.rig, &geometry.nodes, &bone_names)?;
        // Steam draws attach directly to at most one indexed node. Keep
        // material slots in exactly the same nonempty draw order as the GLB.
        let material_nodes = map_rows(model.draws(), |(mesh, _)| mesh.node.into_iter().collect());
        let bytes = model.encode_glb(geometry, &model.materials.tints(), None, |_| true)?;
        job.output.save_bytes(&path, &bytes)?;
        let mut part = ScenePart {
            mesh: path,
            textures,
            materials,
            secondary_motion,
            ..Default::default()
        };
        part.bone_names = bone_names;
        part.material_nodes = material_nodes;
        if model
            .materials
            .records
            .iter()
            .any(|material| material.uses_character_technique())
        {
            model.order_by_group(&mut part);
        }
        Ok((part, model, skeleton))
    }
}

/// The shared renderer multiplies both stages. Fill only channels unused
/// by every binding with the multiplicative identity, preserving UV tracks,
/// texture indices and images shared with ordinary materials.
fn separate_channels(materials: &Materials, texture: usize, image: &mut [texture::Pixels]) {
    let mut alpha = false;
    let mut rgb = false;
    for material in &materials.records {
        for (stage, slot) in material.textures.iter().enumerate() {
            if usize::from(slot.texture) != texture {
                continue;
            }
            if !material.separate_alpha {
                return;
            }
            alpha |= stage == 0;
            rgb |= stage == 1;
        }
    }
    let unused = match (alpha, rgb) {
        (true, false) => 0..3,
        (false, true) => 3..4,
        _ => return,
    };
    for level in image {
        for pixel in level.rgba.chunks_exact_mut(4) {
            pixel[unused.clone()].fill(255);
        }
    }
}

pub(super) fn read_materials(source: &Source, name: &str) -> Result<Materials> {
    let descriptor = source.require(name)?;
    let reader = Reader(&descriptor);
    let mut materials = material::read(&reader, sections(&reader)?[7])?;
    bind_parameters(source, name, &mut materials)?;
    Ok(materials)
}

/// Enemy rules can be updated separately from the mesh and image cook.
pub(crate) fn face_textures(source: &Source, name: &str) -> Result<Option<[usize; 2]>> {
    let materials = read_materials(source, name)?;
    let [Some(eyes), Some(mouth), ..] = appearance::atlas_roles(&materials)? else {
        return Ok(None);
    };
    Ok(Some([eyes, mouth]))
}

pub(super) fn bind_parameters(
    source: &Source,
    name: &str,
    materials: &mut Materials,
) -> Result<()> {
    let stem = name.rsplit_once('.').context("model has no extension")?.0;
    let bytes = source.require(&format!("{stem}.mxd"))?;
    native!(input = Reader(&bytes) =>
        input.slice(0, 4)? == b"MXD " && input.word(4)? == 100, "unsupported material parameters");
    let [mut at, count] = input.words(8)?.map(|v| v as usize);
    (at >= 16 && count <= bytes.len().saturating_sub(at) / 16)
        .require("invalid material chunk directory")?;
    let mut entries = None;
    for _ in 0..count {
        let length = input.word(at + 4)? as usize;
        (length >= 16).require("invalid material chunk length")?;
        let chunk = Reader(input.slice(at, length)?);
        if chunk.slice(0, 4)? == b"CTAM" {
            (entries.is_none() && chunk.word(8)? == 100).require("duplicate material chunk")?;
            let [start, count] = chunk.words(16)?.map(|v| v as usize);
            (start >= 32 && count <= length.saturating_sub(start) / 16)
                .require("invalid material directory")?;
            chunk.slice(start, count * 16)?;
            let mut values = Vec::new();
            for index in 0..count {
                let row = start + index * 16;
                let size = chunk.word(row + 12)?;
                if size == 0 {
                    values.push(None);
                    continue;
                }
                (chunk.word(row)? == 3 && size == 192).require("unsupported material entry")?;
                native!(reader chunk; offset: offset @ row + 8 =>
                    offset >= start + count * 16, "material data overlaps directory");
                let data = Reader(chunk.slice(offset, 192)?);
                // Validate opacity even for unreferenced parameter entries.
                let [opacity] = data.floats(0x40)?;
                values.push(Some((data, opacity)));
            }
            entries = Some(values);
        }
        at = at.checked_add(length).context("material chunk overflow")?;
    }
    let entries = entries.context("missing material parameters")?;
    for material in &mut materials.records {
        let Some(index) = material.parameter else {
            continue;
        };
        let (data, opacity) = entries
            .get(index)
            .and_then(Option::as_ref)
            .context("missing material parameter entry")?;
        material.technique = Some(data.word(0x50)?);
        // Character surfaces can disable the outline individually.
        // Prop techniques use their package's outline selection instead.
        if material.uses_character_technique() {
            material.outline = data.word(0x58)? != 0;
        }
        // Both blend factors use the same lookup table. Source alpha
        // combined with a destination factor of one adds light.
        let [enabled, source, destination] = data.words(0)?;
        material.blended = enabled != 0 && (source, destination) != (1, 0);
        material.additive = material.blended && (source, destination) == (11, 1);
        if material.blended {
            material.opacity = opacity.clamp(0., 1.);
        }
        material.texture_pass = texture_stages::Pass::read(data)?;
        material.alpha_test = data.words(12)?;
        // Each sampler selects its UV channel independently.
        let [_, first, role, _] = data.word(0x60)?.to_le_bytes();
        material.role = role;
        material.uv_channels = Some([first, data.word(0x90)?.to_le_bytes()[1]]);
    }
    Ok(())
}

pub(super) fn alpha_cutoff(compare: u32, reference: u32) -> Result<u8> {
    // The shared pass accepts alpha values at or above the cutoff.
    // A strict Greater test against 128 first accepts byte 129.
    Ok(match compare {
        0 | 1 => 0,
        4 => u8::try_from(
            reference
                .checked_add(1)
                .context("alpha reference overflow")?,
        )
        .context("alpha comparison rejects every fragment")?,
        8 => u8::try_from(reference).context("alpha reference exceeds byte range")?,
        _ => anyhow::bail!("alpha comparison {compare} cannot lower to a minimum cutoff"),
    })
}

#[cfg(test)]
mod alpha_tests {
    use super::*;

    #[test]
    #[ignore = "requires RESONANCE_TEST_STEAM pointing to an installed Steam copy"]
    fn installed_two_stage_materials_respect_the_pixel_shader_key() -> Result<()> {
        let source = crate::tests::english_source()?;
        // Both models have slot kinds [0, 3]. Only the first uses separate alpha.
        let sky = read_materials(source, "ELA_D02_OBJ000.TOMDLB_D")?;
        let product = read_materials(source, "DEL_D03_00_OBJ000.TOMDLB_D")?;
        let sample = |materials: &Materials, slot| {
            let mut image = vec![texture::Pixels {
                width: 1,
                height: 1,
                rgba: vec![10, 20, 30, 40],
            }];
            separate_channels(materials, slot, &mut image);
            image.remove(0).rgba
        };
        assert_eq!(sample(&sky, 0), [255, 255, 255, 40]);
        assert_eq!(sample(&sky, 1), [10, 20, 30, 255]);
        assert_eq!(sample(&product, 1), [10, 20, 30, 40]);
        assert_eq!(sample(&product, 4), [10, 20, 30, 40]);
        Ok(())
    }

    #[test]
    fn native_alpha_comparisons_keep_the_first_accepted_byte() -> Result<()> {
        assert_eq!(alpha_cutoff(4, 128)?, 129);
        assert_eq!(alpha_cutoff(4, 0)?, 1);
        assert_eq!(alpha_cutoff(8, 128)?, 128);
        assert_eq!(alpha_cutoff(0, 0)?, 0);
        assert!(alpha_cutoff(3, 128).is_err());
        assert!(alpha_cutoff(4, 255).is_err());
        Ok(())
    }
}
