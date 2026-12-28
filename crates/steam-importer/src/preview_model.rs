//! Catalogue bodies and selected idle clips use the shared model writer.
use crate::{actor_model, animation::Clips, model, source::Source};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    ScenePart,
    animation::Skeleton,
    model_preview::{ModelPreview, PreviewPart},
};
use std::path::Path;

pub(crate) fn part(
    source: &Source,
    library: &Path,
    descriptor: &str,
    owner: &str,
    label: &str,
    motions: &[(u16, String)],
) -> Result<(ScenePart, model::Model)> {
    part_on_rig(source, library, descriptor, owner, label, motions, None)
}

pub(crate) fn part_on_rig(
    source: &Source,
    library: &Path,
    descriptor: &str,
    owner: &str,
    label: &str,
    motions: &[(u16, String)],
    rig: Option<&Skeleton>,
) -> Result<(ScenePart, model::Model)> {
    let (mut scene, native) = model::cook_on_rig(source, library, descriptor, owner, label, rig)?;
    if motions.is_empty() {
        return Ok((scene, native));
    }
    let bytes = resonance_importer::output::read(&library.join(&scene.mesh))?;
    let skeleton = Skeleton::from_glb(&bytes)?;
    let mut clips = Clips::new(format!("{owner}/motions/{label}"));
    for (slot, name) in motions {
        let source_bytes = source.require(name)?;
        let (path, pose_chains) = actor_model::push_motion(
            &mut clips,
            &slot.to_string(),
            name.to_ascii_lowercase().ends_with(".toanmb"),
            &source_bytes,
            &native.rig,
            &skeleton,
            &scene,
        )?;
        let mut clip = resonance_importer::output::clip(path, *slot, None);
        clip.pose_chains = pose_chains;
        scene.clips.push(clip);
    }
    clips.write(library)?;
    Ok((scene, native))
}

pub(crate) fn cook(
    source: &Source,
    library: &Path,
    bodies: [&str; 2],
    owner: &str,
    motions: &[(u16, String)],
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
    motions: &[(u16, String)],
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

/// Enemy package resources use absolute little-endian offsets to filenames.
pub(crate) fn reference(bytes: &[u8], at: usize) -> Result<Option<String>> {
    let offset = crate::pe::word(bytes, at)? as usize;
    if offset == 0 {
        return Ok(None);
    }
    let name = bytes
        .get(offset..)
        .context("enemy resource exceeds package")?;
    let end = name
        .iter()
        .take(260)
        .position(|&b| b == 0)
        .context("unterminated enemy filename")?;
    let name = std::str::from_utf8(&name[..end])?;
    crate::source::validate_name(name)?;
    ensure!(!name.is_empty(), "empty enemy filename");
    Ok(Some(name.to_owned()))
}

pub(crate) fn member(bytes: &[u8], at: usize) -> Result<Option<&[u8]>> {
    let start = crate::pe::word(bytes, at)? as usize;
    if start == 0 {
        return Ok(None);
    }
    ensure!(
        start >= 0x1f8 && start < bytes.len(),
        "enemy member exceeds package"
    );
    let mut end = bytes.len();
    for at in (0x18..0x1f8).step_by(4) {
        let offset = crate::pe::word(bytes, at)? as usize;
        if offset > start && offset < end {
            end = offset;
        }
    }
    for at in [4, 6] {
        let offset = usize::from(crate::pe::half(bytes, at)?);
        if offset > start && offset < end {
            end = offset;
        }
    }
    Ok(Some(&bytes[start..end]))
}
