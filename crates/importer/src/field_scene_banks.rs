//! Shared script-selected banks bound directly to native scenery joints.
use crate::{field_bank_bindings, field_core, shared_animations, world_gpl, world_motion};
use anyhow::{Context, Result};
use resonance_content::{SceneClip, ScenePart};
use std::{collections::BTreeMap, path::Path};

/// Append each selected bank using native name matching when names overlap,
/// with original joint IDs as the fallback for unrelated or unnamed rigs.
pub(crate) fn append_shared_scenery_clips(
    extracted: &Path,
    library: &Path,
    exe: &[u8],
    archive: &[u8],
    parts: &mut [ScenePart],
    banks: Vec<(u32, String, String)>,
) -> Result<()> {
    let mut sources = Vec::new();
    for (bank, name, motion) in banks {
        let native = shared_animations::read_bank(extracted, Some((exe, archive)), bank)?;
        let tracks = shared_animations::track_names(extracted, library, &native, &name)
            .with_context(|| format!("shared scenery bank {bank} ({name})"))?;
        let descriptors = field_bank_bindings::source_tracks(&native)?;
        sources.push((bank, motion, tracks, descriptors));
    }
    for part in parts {
        let native = field_core::optional_section(archive, usize::from(part.resource))?
            .with_context(|| format!("field scenery model {} is missing", part.resource))?;
        let targets = world_gpl::named_animation_bindings(native)
            .with_context(|| format!("scenery model {} bindings", part.resource))?;
        for (bank, motion, tracks, descriptors) in &sources {
            let selections = field_bank_bindings::selected_tracks(&targets, descriptors);
            let joints = targets
                .iter()
                .zip(selections)
                .filter_map(|((_, target, _), selected)| {
                    let source = selected.and_then(|index| tracks.get(&descriptors[index].id));
                    if source.map(String::as_str)
                        == tracks
                            .values()
                            .any(|name| name == target)
                            .then_some(target.as_str())
                    {
                        None
                    } else {
                        Some((target.clone(), source.cloned()))
                    }
                })
                .collect::<BTreeMap<_, _>>()
                .into();
            part.clips.push(SceneClip {
                joints: joints,
                ..crate::output::clip(motion.clone(), 12, Some(*bank))
            });
        }
    }
    Ok(())
}

/// The field archive itself supplies these banks. Their member position is the
/// script resource ID, while native joint IDs connect them to scenery parts.
pub(crate) fn append_local_scenery_clips(
    archive: &[u8],
    root: &str,
    field: u32,
    parts: &mut [ScenePart],
    files: &mut Vec<(String, Vec<u8>)>,
) -> Result<()> {
    let mut motions = Vec::new();
    for (index, motion) in crate::field_local_models::local_motion_sections(archive)? {
        let decoded = world_motion::Decoded::read(motion)?;
        let names = field_bank_bindings::source_names(motion)?;
        let labels = decoded.indexed_track_names();
        let path = format!("{root}/animations/local-motion-{index}.glb");
        let encoded = decoded
            .encode_named_indexed(&labels)
            .with_context(|| format!("field {field} local animation section {}", index + 16))?;
        files.push((path.clone(), encoded));
        motions.push((index, path, names, labels));
    }
    for part in parts {
        let native = field_core::optional_section(archive, usize::from(part.resource))?
            .with_context(|| format!("field scenery model {} is missing", part.resource))?;
        let targets = world_gpl::named_animation_bindings(native)?;
        for (index, path, names, labels) in &motions {
            // The native animation chooses name binding for this model if any
            // track name occurs in its rig. Otherwise its numeric IDs apply.
            let by_name = names.as_ref().is_some_and(|names| {
                names
                    .iter()
                    .any(|(_, source)| targets.iter().any(|(_, _, target)| target == source))
            });
            let map = targets
                .iter()
                .filter_map(|(id, target, raw)| {
                    let source = if by_name {
                        names.as_ref()?.iter().find(|(_, name)| name == raw)?.0
                    } else {
                        *id
                    };
                    Some((target.clone(), Some(labels.get(&source)?.clone())))
                })
                .collect::<BTreeMap<_, _>>()
                .into();
            part.clips.push(SceneClip {
                joints: map,
                ..crate::output::clip(path.clone(), 12, Some(0xffee_0000 + *index as u32))
            });
        }
    }
    Ok(())
}
