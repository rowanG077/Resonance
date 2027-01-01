//! Steam keeps the masked pink and orange wings in alternate field models.
//! Borrow only their surfaces. The original owner still drives every pose.
use crate::prelude::*;
use resonance_content::{
    ScenePart, animation::Skeleton, battle_effect::document::Definition, field::document,
};
use std::sync::Arc;
use symphonia_constants::{FieldModelId, MonsterId};

mod feather;

const PINK: u32 = FieldModelId::PinkSparkleWings2.raw();
const ORANGE: u32 = 131440;

pub(super) fn field(job: Import<'_>) -> Result<()> {
    let output = job.output;
    let models: document::ModelMappings = output.load(document::MODELS)?;
    for (alternate, field) in [
        (PINK, FieldModelId::PinkSparkleWings1),
        (ORANGE, FieldModelId::OrangeWings),
    ] {
        let key = models.target(field.raw())?;
        let mut actor: document::Model = output.entry(key)?;
        let part = actor.parts.first_mut().context("missing field wings")?;
        replace(
            output.into(),
            output,
            models.target(alternate)?,
            part,
            false,
        )?;
        output.publish(key, &actor)?;
    }
    feather::cook(job, &models)
}

pub(crate) fn enemy(
    inputs: output::Inputs<'_>,
    output: &Path,
    id: MonsterId,
    bank: &mut Definition,
) -> Result<()> {
    let alternate = match id {
        MonsterId::Yggdrasill236 | MonsterId::Yggdrasill237 | MonsterId::Yggdrasill238 => PINK,
        MonsterId::ZelosWilder => ORANGE,
        _ => return Ok(()),
    };
    let models: document::ModelMappings = inputs.load(document::MODELS)?;
    let donor = models.target(alternate)?;
    let wing = bank
        .art
        .as_mut()
        .and_then(|art| art.models.get_mut(&0))
        .context("missing battle wings")?;
    // The masked effect replaces Yggdrasill's body and its outline.
    wing.layers
        .retain(|layer| layer.scene.outline_color.is_none());
    let [layer] = wing.layers.as_mut_slice() else {
        bail!("expected one wing body for {id}");
    };
    replace(
        inputs,
        output,
        donor,
        &mut layer.scene,
        id == MonsterId::ZelosWilder,
    )
}

fn replace(
    inputs: output::Inputs<'_>,
    output: &Path,
    donor: &document::ModelKey,
    part: &mut ScenePart,
    swap_pages: bool,
) -> Result<()> {
    // A focused enemy cook takes its field model from the installed library
    // and its original battle mesh from the newly cooked staging directory.
    let donor: document::Model = inputs.entry(donor)?;
    let body = donor.parts.first().context("missing masked wings")?;
    // The final mesh node carries the package name in both the rig and
    // the clips. All other joints and all rest transforms must match.
    let rig = Skeleton::from_glb(&inputs.bytes(&body.mesh)?)?;
    let mut original = Skeleton::from_glb(&output.bytes(&part.mesh)?)?;
    let new_name = &rig.bones.last().context("empty wing rig")?.name;
    let node = original.bones_mut().last_mut().context("empty wing rig")?;
    let old_name = std::mem::replace(&mut node.name, new_name.clone());
    (original == rig).require_with(|| format!("incompatible wing rig for {}", part.mesh))?;
    for clip in &mut part.clips {
        Arc::make_mut(&mut clip.joints).insert(new_name.clone(), Some(old_name.clone()));
    }
    part.mesh = body.mesh.clone();
    part.textures = body.textures.clone();
    part.materials = body.materials.clone();
    (part.textures.len() == 2).require("expected two wing textures")?;
    // Zelos scrolls the pattern on page 0 in the field and page 1 in
    // battle. Keep each sample on its own UV set when renumbering pages.
    if swap_pages {
        part.textures.swap(0, 1);
    }
    for material in &mut part.materials {
        let color = material.color.as_mut().context("missing wing color")?;
        let multiply = material
            .multiply
            .as_mut()
            .context("missing wing multiply")?;
        ((color.texture, multiply.texture) == (0, 1)).require("unexpected wing texture order")?;
        if swap_pages {
            std::mem::swap(&mut color.texture, &mut multiply.texture);
        }
        // As on disc, the wing controller decides when to suppress depth writes.
        material.depth_write = true;
    }
    Ok(())
}
