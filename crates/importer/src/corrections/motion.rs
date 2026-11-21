//! Restore the missing cloth and hair settings on the rigs that retain their
//! animation bindings. Costumes share parameters, but can have different chains.
use crate::{character_models, figurines, mesh_mappings, monsters, prelude::*, world_actors};
use resonance_content::{
    SceneMaterial, ScenePart,
    battle_model::document::{PartyDefinition, WeaponDefinition},
    field::document::Model as FieldModel,
    model_preview::ModelPreview,
    overworld::document::Model as WorldModel,
    resources::Key,
    secondary_motion::{Parameter, PlaneDefinition},
};

mod presets;

struct Motion {
    names: &'static [&'static str],
    gravity: f32,
    damping: f32,
    attraction: f32,
    tapered: bool,
    lock_x: bool,
    lock_y: bool,
    plane: Option<(&'static str, f32, f32, f32)>,
}

const fn motion(
    names: &'static [&'static str],
    gravity: f32,
    damping: f32,
    attraction: f32,
) -> Motion {
    Motion {
        names,
        gravity,
        damping,
        attraction,
        tapered: false,
        lock_x: false,
        lock_y: false,
        plane: None,
    }
}

impl Motion {
    const fn lock_x(mut self) -> Self {
        self.lock_x = true;
        self
    }

    const fn lock_y(mut self) -> Self {
        self.lock_y = true;
        self
    }

    const fn tapered(mut self) -> Self {
        self.tapered = true;
        self
    }

    // Keep garments on the correct side of the animated torso or limb.
    const fn plane(mut self, anchor: &'static str, y: f32, offset: f32, strength: f32) -> Self {
        self.plane = Some((anchor, y, offset, strength));
        self
    }

    fn parameter(&self, value: f32, count: usize) -> Parameter {
        if self.tapered {
            // Long hair and cloth have heavier roots. Reduce gravity and drag towards the tip.
            Parameter::PerJoint(
                std::iter::successors(Some(value), |v| Some(v / 1.2))
                    .take(count)
                    .collect(),
            )
        } else {
            Parameter::Uniform(value)
        }
    }
}

fn restore(part: &mut ScenePart, rules: &[Motion]) {
    for chain in &mut part.secondary_motion.chains {
        let Some(rule) = rules
            .iter()
            .find(|r| r.names.contains(&chain.name.as_str()))
        else {
            continue;
        };
        chain.enabled = true;
        chain.gravity = rule.parameter(rule.gravity, chain.joints.len());
        chain.damping = rule.parameter(rule.damping, chain.joints.len());
        chain.attraction = rule.attraction;
        chain.lock_rotation_x = rule.lock_x;
        chain.lock_rotation_y = rule.lock_y;
        chain.collision_plane = rule
            .plane
            .map(|(anchor, y, offset, strength)| PlaneDefinition {
                anchor: anchor.into(),
                normal: [0., y, 0.],
                offset,
                strength,
            });
    }
}

// The jewel has one mesh and a dedicated texture. Other cutouts share their
// mask with the body. Draw the jewel's soft edges just before the outline.
fn blend_jewel(materials: &mut [SceneMaterial]) {
    for (index, surface) in materials.iter().enumerate() {
        if surface.alpha_cutoff != 129 || surface.blend {
            continue;
        }
        let Some(color) = &surface.color else {
            continue;
        };
        if materials.iter().enumerate().any(|(i, m)| {
            i != index && m.color.as_ref().is_some_and(|c| c.texture == color.texture)
        }) {
            continue;
        }
        let jewel = &mut materials[index];
        jewel.blend = true;
        jewel.alpha_cutoff = 1;
        jewel.draw_order = 65535;
        break;
    }
}

fn edit<T: Resource>(library: &Path, key: Key<T>, change: impl FnOnce(&mut T)) -> Result<()> {
    // Focused updates stage only their selected party costumes or enemies.
    if library.join(key.entry_path()).try_exists()? {
        let mut model = library.entry(&key)?;
        change(&mut model);
        library.publish(&key, &model)?;
    }
    Ok(())
}

pub(crate) fn apply(library: &Path) -> Result<()> {
    use presets::Owner::*;
    let fields = mesh_mappings::source_bindings()?;
    for &(models, rules) in presets::RIGS {
        let field = |model: &mut FieldModel| body(&mut model.parts, rules);
        let preview = |model: &mut ModelPreview| {
            // The body and outline share motion. Leave equipment attachments alone.
            for part in model.parts.iter_mut().take(2) {
                restore(&mut part.scene, rules);
            }
            blend_jewel(&mut model.parts[0].scene.materials);
        };
        for &owner in models {
            match owner {
                Party(name) => edit(
                    library,
                    Key::new(format!("battle/party/{name}"))?,
                    |model: &mut PartyDefinition| body(&mut model.parts, rules),
                )?,
                Costume((actor, slot)) => {
                    edit(library, character_models::source_key(actor, slot)?, field)?
                }
                Field(id) => {
                    let key = match fields.find(id) {
                        Some(k) => k.clone(),
                        None => Key::new(format!("models/field/unidentified/model-{id}"))?,
                    };
                    edit(library, key, field)?;
                }
                Local(name) => edit(library, Key::new(format!("models/field/{name}"))?, field)?,
                Figurine(id) => {
                    let (name, _) = figurines::identity(id)?;
                    edit(
                        library,
                        Key::new(format!("models/previews/figurines/{name}"))?,
                        preview,
                    )?;
                }
                Monster(id) => edit(library, monsters::preview_key(id)?, preview)?,
                World(id) => edit(
                    library,
                    world_actors::source_key(id)?,
                    |model: &mut WorldModel| {
                        for part in &mut model.parts {
                            restore(part, rules);
                        }
                        if model.rider.is_some() {
                            blend_jewel(&mut model.parts[0].materials);
                        }
                    },
                )?,
            }
        }
    }

    // Kusanagi's tassel is present on both weapon models.
    edit(
        library,
        Key::new("meshes/equipment/kusanagi-blade")?,
        |blade: &mut WeaponDefinition| {
            for part in blade.parts.values_mut() {
                for layer in &mut part.layers {
                    restore(&mut layer.scene, &[motion(&["tassel"], 0.766, 0.333, 0.03)]);
                }
            }
        },
    )
}

fn body(parts: &mut [ScenePart], rules: &[Motion]) {
    for part in parts.iter_mut() {
        restore(part, rules);
    }
    blend_jewel(&mut parts[0].materials);
}
