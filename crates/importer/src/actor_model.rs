//! One actor package writes its ordinary model, clips, textures and collision.
use crate::prelude::*;
use crate::{
    animation::{ActorRig, Clips},
    corrections::actors,
    field_core, model,
};
use resonance_content::{
    CullFace, ScenePart,
    animation::Skeleton,
    field::{ModelCollision, collision_mesh, document::Model},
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

pub(crate) type Layer = (String, model::Rig, Skeleton);

/// Geometry is needed while composing the model, then only its rig is retained
/// for scene, travel and event motion binding.
pub(crate) struct Actor {
    pub document: Model,
    pub body: Layer,
    pub outline: Option<Layer>,
}

impl Actor {
    pub fn parts(&self) -> impl Iterator<Item = (usize, &ScenePart, &Layer)> {
        self.document.parts.iter().enumerate().map(|(index, part)| {
            let layer = match (index, &self.outline) {
                (1, Some(outline)) => outline,
                _ => &self.body,
            };
            (index, part, layer)
        })
    }
}

impl model::Writer<'_> {
    pub fn actor(self, name: &str, origin: Origin) -> Result<Actor> {
        let (source, library, owner) = (self.job.source, self.job.output, self.owner);
        let native_name = name.to_ascii_lowercase();
        let package = source.actor_package(name)?;
        let descriptor = match &package {
            Some(package) => package.name(0, "actor package has no body")?,
            None => name,
        };
        let layer = |descriptor: &str, label: &str| -> Result<_> {
            let (mut part, native, skeleton) = self.cook(descriptor, label)?;
            if let Some(package) = &package {
                let rig = ActorRig::new(&native.rig, &skeleton, &part.secondary_motion);
                let mut clips = Clips::new(format!("{owner}/motions/{label}"));
                let mut cache = BTreeMap::new();
                for entry in package.references(2) {
                    let (slot, name) = entry?;
                    let retained = extension(name, "bin");
                    if retained && matches!(slot, 29 | 30) {
                        continue;
                    }
                    (retained || extension(name, "toanmb"))
                        .require_with(|| format!("unknown actor member {name}"))?;
                    let slot = u16::try_from(4 + slot * 4)?;
                    let member = format!("motion-{slot}");
                    let payload = (!retained, source.require(name)?);
                    let clip = clips.bind(
                        &mut cache,
                        payload,
                        &member,
                        slot,
                        |bank, (toanmb, bytes)| rig.member(bank, &member, slot, *toanmb, bytes),
                    )?;
                    part.clips.push(clip);
                }
                clips.write(library)?;
            }
            Ok((part, native, skeleton))
        };
        let (mut body, mut native, skeleton) = layer(descriptor, "body")?;
        body.appearance = if origin == Origin::Party {
            Some(model::party_appearance(&native.materials)?)
        } else {
            model::npc_appearance(source, &native_name, &native.materials)?
        };
        actors::effect(library, owner, &mut body, &mut native)?;
        let mut collision = ModelCollision::default();
        let mut outline = None;
        let mut shell = None;
        if let Some(package) = &package {
            for (slot, groups) in [(29, &mut collision.floors), (30, &mut collision.solids)] {
                if slot < package.len()
                    && let Some(name) = package.reference(slot)?
                    && extension(name, "bin")
                    && (!tile_collision(&native_name, slot, name) || source.contains(name)?)
                {
                    *groups = field_core::collision_groups(&source.require(name)?, true)?;
                }
            }
            outline = if let Some(descriptor) = package.reference(1)? {
                let (part, native, skeleton) = layer(descriptor, "outline")?;
                shell = Some((descriptor.to_owned(), native.rig, skeleton));
                Some(part)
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
            library.save_bytes(&path, &collision_mesh::encode_model(&collision)?)?;
            Some(path)
        } else {
            None
        };
        // Local NPCs use the same script-selected accessories as the shared
        // characters, even when a field reuses the selector under another key.
        let accessory_prefix = if origin == Origin::Shared && native_name.starts_with("npc_all_b") {
            Some("kk")
        } else {
            (origin == Origin::Field || owner.starts_with("models/field/characters/"))
                .then_some("kk_")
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
        Ok(Actor {
            document,
            body: (descriptor.to_owned(), native.rig, skeleton),
            outline: shell,
        })
    }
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
    let materials = std::mem::take(&mut part.materials);
    let nodes = std::mem::take(&mut part.material_nodes);
    (part.materials, part.material_nodes) = native
        .draws()
        .zip(materials.into_iter().zip(nodes))
        .filter_map(|((_, record), draw)| record.outline.then_some(draw))
        .unzip();
    if part.materials.is_empty() {
        return Ok(None);
    }
    let geometry = native.outline_geometry(outlined)?;
    part.mesh = format!("{owner}/meshes/outline.glb");
    library.save_bytes(&part.mesh, &geometry)?;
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

    model.draws().all(|(mesh, material)| {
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

pub(crate) fn style_body(part: &mut ScenePart, model: &model::Model) -> Result<()> {
    for ((_, native), material) in model.draws().zip(&mut part.materials) {
        // Character draws write depth even when texture alpha blends.
        // The native group order puts the face behind translucent lenses.
        material.depth_write = true;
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

    fn actor(origin: Origin) -> Result<impl Fn(&str, &str) -> Result<Model>> {
        let output = tempfile::tempdir()?;
        let source = crate::tests::english_source()?;
        Ok(move |name: &str, owner: &str| {
            Ok(source
                .stage(output.path())
                .model(owner)
                .actor(name, origin)?
                .document)
        })
    }

    scenarios! {
        "requires RESONANCE_TEST_STEAM pointing to an installed Steam copy";

        remiel_feathers_keep_their_body_surface_and_skip_the_solid_outline(
            cook = actor(Origin::Shared)?
        ) {
            {
                let model = cook("npc_all_b005.pac", "models/field/characters/remiel")?;
                let [body, outline] = model.parts.as_slice() else {
                    bail!("missing Remiel outline")
                };
                let order = map_rows(&outline.materials, |m| m.draw_order);
            } => [
                body.materials.len() => 5,
                order => [0, 1, 3, 4].map(|i| 65536 + body.materials[i].draw_order),
                outline.material_nodes.len() => outline.materials.len(),
            ];
        }

        martel_walkable_block_keeps_its_single_textured_pass(cook = actor(Origin::Shared)?) {
            {
                let owner = "models/field/martel-temple-0308/model-0000010b";
                let model = cook("hol_d02_b000_b000.pac", owner)?;
            } => [
                model.collision.is_some(), model.parts.len() => 1,
                model.parts[0].materials[0].color.is_some(), model.parts[0].outline_color.is_none(),
            ];
        }

        animated_title_scenery_keeps_its_textured_pass(
            cook = actor(Origin::Field)?;
            (field, archive, count) in [
                ("title-day", "tit_t00.pac", 5),
                ("title-night", "tit_t01.pac", 6),
            ]
        ) {
            {
                let scene = crate::tests::english_source()?.package(archive)?;
                let mut checked = 0;
                for member in scene.references(16) {
                    let (slot, name) = member?;
                    if !name.ends_with(".pac") { continue; }
                    let base = resonance_content::field::LOCAL_MODEL_RESOURCES.start;
                    let resource = base + (slot - 16) as u32;
                    let owner = format!("models/field/{field}/model-{resource:08x}");
                    let document = cook(name, &owner)?;
                    let [part] = document.parts.as_slice() else {
                        bail!("expected a single part in {name}")
                    };
                    observe!(name;
                        part.outline_color.is_none();
                        part.materials.iter().any(|m| m.color.is_some());
                    );
                    checked += 1;
                }
            } => [checked => count];
        }

        rigid_field_scenery_preserves_authored_outline_selection(
            cook = actor(Origin::Field)?;
            (name, outlined) in [
                ("faa_d01_b001.pac", false),
                ("faa_d01_b000_b000.pac", false),
                ("hol_d03_b000.pac", true),
            ]
        ) {
            {
                // The archive extension is not part of the published motion bank.
                let doc = cook(name, name.strip_suffix(".pac").unwrap())?;
                let source = crate::tests::english_source()?;
                let package = source.package(name)?;
                let native = model::Model::read(source, package.name(0, "missing rigid body")?)?;
            } => [
                native.meshes.iter().all(|mesh| mesh.joints.is_none()),
                doc.parts.iter().any(|part| part.outline_color.is_some()) => outlined,
            ];
        }

        shared_props_and_effects_follow_their_draw_techniques(
            cook = actor(Origin::Shared)?;
            (name, owner, layers) in [
                ("d_OBJ017.TOMDLB_D", "object", 1),
                ("d_b243.pac", "prop", 1),
                ("npc_all_b359.pac", "effect", 1),
                ("d_b236.pac", "models/field/props/blue-book-open", 2),
                ("npc_all_b075.pac", "models/field/characters/volt", 2),
                ("d_b241.pac", "actor", 2),
            ]
        ) {
            { let document = cook(name, owner)?; } => [document.parts.len() => layers];
        }
    }
}
