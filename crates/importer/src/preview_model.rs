//! Catalogue bodies and selected idle clips use the shared model writer.
use crate::{
    actor_model,
    animation::{ActorRig, Clips},
    model,
    source::Source,
};
use anyhow::Result;
use resonance_content::{
    ScenePart,
    animation::Skeleton,
    model_preview::{ModelPreview, PreviewPart},
};
use std::path::Path;

/// Keep the source slot even when other entries in the directory are empty.
pub(crate) fn motions<'a>(
    count: usize,
    mut reference: impl FnMut(usize) -> Result<Option<&'a str>>,
) -> Result<Vec<(u16, &'a str)>> {
    let mut motions = Vec::new();
    for slot in 0..count {
        if let Some(name) = reference(slot)? {
            motions.push((slot.try_into()?, name));
        }
    }
    Ok(motions)
}

pub(crate) fn part(
    source: &Source,
    library: &Path,
    descriptor: &str,
    owner: &str,
    label: &str,
    motions: &[(u16, &str)],
) -> Result<(ScenePart, model::Model)> {
    part_on_rig(source, library, descriptor, owner, label, motions, None)
}

pub(crate) fn part_on_rig(
    source: &Source,
    library: &Path,
    descriptor: &str,
    owner: &str,
    label: &str,
    motions: &[(u16, &str)],
    rig: Option<&Skeleton>,
) -> Result<(ScenePart, model::Model)> {
    let (mut scene, native, skeleton) =
        model::cook_on_rig(source, library, descriptor, owner, label, rig)?;
    if motions.is_empty() {
        return Ok((scene, native));
    }
    let rig = ActorRig {
        rig: &native.rig,
        skeleton: &skeleton,
        dynamics: &scene.secondary_motion,
    };
    let mut clips = Clips::new(format!("{owner}/motions/{label}"));
    for &(slot, name) in motions {
        scene.clips.push(rig.member(
            &mut clips,
            &slot.to_string(),
            slot,
            name.to_ascii_lowercase().ends_with(".toanmb"),
            &source.require(name)?,
        )?);
    }
    clips.write(library)?;
    Ok((scene, native))
}

pub(crate) fn cook(
    source: &Source,
    library: &Path,
    bodies: [&str; 2],
    owner: &str,
    motions: &[(u16, &str)],
) -> Result<(ModelPreview, model::Model)> {
    cook_with_outline(source, library, bodies, owner, motions, |_, _| Ok(true))
}

/// An explicit outline always wins. Only synthesize a missing shell when
/// the caller needs one for this body and its bound motions.
pub(crate) fn cook_with_outline(
    source: &Source,
    library: &Path,
    bodies: [&str; 2],
    owner: &str,
    motions: &[(u16, &str)],
    synthesize: impl FnOnce(&model::Model, &ScenePart) -> Result<bool>,
) -> Result<(ModelPreview, model::Model)> {
    let (mut body, native) = part(source, library, bodies[0], owner, "body", motions)?;
    let mut outline = if !bodies[1].is_empty() {
        Some(part(source, library, bodies[1], owner, "outline", motions)?.0)
    } else if synthesize(&native, &body)? {
        actor_model::synthesize_outline(library, owner, &body, &native)?
    } else {
        None
    };
    if let Some(outline) = &mut outline {
        actor_model::style_outline(outline, resonance_content::CullFace::Front);
    }
    actor_model::style_body(&mut body, &native)?;
    let hidden_geometry = native.rig.hidden_geometry(None);
    let parts = std::iter::once(body)
        .chain(outline)
        .map(|mut scene| {
            scene.autoplay = !scene.clips.is_empty();
            PreviewPart {
                animation: scene.clips.first().map(|clip| clip.resource_slot),
                scene,
                attached_to: None,
                additive: false,
                uv_offsets: Vec::new(),
            }
        })
        .collect();
    let preview = ModelPreview {
        scale: 1.,
        elevation: 0.,
        parts,
        hidden_geometry,
        behavior: None,
    };
    preview.validate_definition()?;
    Ok((preview, native))
}
