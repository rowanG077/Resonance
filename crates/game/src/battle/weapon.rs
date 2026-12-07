//! Prepare optional carried models and their independent animation.
use super::model;
use anyhow::{Context, Result, ensure};
use resonance_battle::{
    Playback, ResourceId, WeaponDefinition, WeaponLayerDefinition, WeaponPlayback,
};
use resonance_content::{
    animation::Skeleton,
    battle_model::{AttachmentAnimation, ModelPart},
    battle_profile::WeaponAttachment,
    model_preview::PreviewPart,
    prepared::Files,
};
use std::sync::Arc;

/// Prepare a carried component without copying its owner's body motion bank.
pub(super) fn prepare(
    files: &Files,
    part: &ModelPart,
    slot: u8,
    attachment: u16,
    emit: impl FnMut(&PreviewPart, &Skeleton) -> ResourceId,
    playback: Option<WeaponPlayback>,
    animation: Option<&AttachmentAnimation>,
) -> Result<WeaponDefinition> {
    let layers = layers(files, part, emit, playback, animation)?;
    let mut weapon = WeaponDefinition::new(
        resonance_battle::WeaponSlot(slot),
        attachment,
        layers,
        if matches!(playback, Some(WeaponPlayback::Owner { .. })) {
            ensure!(
                part.rig.skeleton.bones.len() >= 10,
                "missing linked weapon string bones"
            );
            (0..9).map(|bone| [bone, bone + 1]).collect()
        } else {
            vec![]
        },
    )?;
    weapon.effect_interval = animation
        .and_then(|animation| animation.effect_every_ticks)
        .map(|interval| interval.get());
    Ok(weapon)
}

pub(super) fn secondary_body(
    files: &Files,
    source: &resonance_content::battle_model::SecondaryBody,
    emit: impl FnMut(&PreviewPart, &Skeleton) -> ResourceId,
    attachment: Option<u16>,
    initial: Playback,
    aerial_guard_motion: Option<u16>,
) -> Result<Arc<WeaponDefinition>> {
    let layers = layers(
        files,
        &source.model,
        emit,
        Some(WeaponPlayback::Body {
            offset: source.motion_offset,
            initial,
        }),
        None,
    )?;
    if let Some(guard) = aerial_guard_motion {
        let clip = guard
            .checked_add(source.motion_offset)
            .context("secondary body aerial guard motion overflow")?;
        for layer in &layers {
            super::model::validate_aerial_guard(&layer.motions, clip).context("secondary body")?;
        }
    }
    Ok(Arc::new(WeaponDefinition::body(attachment, layers)?))
}

fn layers(
    files: &Files,
    part: &ModelPart,
    mut emit: impl FnMut(&PreviewPart, &Skeleton) -> ResourceId,
    playback: Option<WeaponPlayback>,
    animation: Option<&AttachmentAnimation>,
) -> Result<Vec<WeaponLayerDefinition>> {
    let rig = &part.rig;
    rig.skeleton.validate()?;
    for skeleton in part.layer_skeletons.values() {
        skeleton.validate()?;
    }
    ensure!(!part.layers.is_empty(), "weapon layer resources differ");
    part.layers
        .iter()
        .map(|layer| {
            let scene = &layer.scene;
            let independent = part.layer_skeletons.get(&scene.resource);
            let skeleton = independent.unwrap_or(&rig.skeleton);
            let texture_animation =
                AttachmentAnimation::bind(animation, scene, independent.is_some())?;
            ensure!(
                scene.matches_skeleton(skeleton),
                "weapon layer skeleton differs from its mesh"
            );
            let playback = match playback {
                Some(binding) => binding,
                None => layer
                    .selected_clip()?
                    .map_or(WeaponPlayback::Rigid, |(_, clip)| {
                        WeaponPlayback::Local(model::looping(clip.resource_slot, 1.))
                    }),
            };
            let motions = model::read_motions(files, scene, skeleton, "weapon", None)?;
            Ok(WeaponLayerDefinition {
                resource: emit(layer, skeleton),
                skeleton: skeleton.clone(),
                motions,
                playback,
                secondary_motion: scene.secondary_motion.prepare(&scene.bone_names)?,
                texture_animation,
            })
        })
        .collect()
}

/// Shield parts always use their own slots and animations.
pub(super) fn equipment_attachment(
    attachment: WeaponAttachment,
    by_part: bool,
) -> WeaponAttachment {
    if by_part {
        WeaponAttachment::ByPart
    } else {
        attachment
    }
}

pub(super) fn slots(
    attachment: WeaponAttachment,
    parts: impl IntoIterator<Item = u8>,
) -> Vec<(u8, u8)> {
    if attachment == WeaponAttachment::PairedCards {
        (0..4).map(|slot| (slot, slot / 2)).collect()
    } else {
        parts.into_iter().map(|part| (part, part)).collect()
    }
}

/// A linked weapon starts at its idle clip, independently of the body entry phase.
pub(super) fn playback(attachment: WeaponAttachment) -> Option<WeaponPlayback> {
    let WeaponAttachment::LinkedString { motion_offset } = attachment else {
        return None;
    };
    Some(WeaponPlayback::Owner {
        offset: motion_offset,
        fallback: motion_offset,
        initial: model::looping(motion_offset, 1.),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use resonance_battle::WeaponTextureAnimation as Channel;
    use resonance_content::ScenePart;

    #[test]
    fn paired_cards_duplicate_parts_only_for_weapons_and_linked_strings_follow_the_owner() {
        use WeaponAttachment::{ByPart, LinkedString, PairedCards};
        observe!("paired weapon slots";
            slots(PairedCards, [0, 1]) => [(0, 0), (1, 0), (2, 1), (3, 1)];
            slots(equipment_attachment(PairedCards, true), [0]) => [(0, 0)];
            slots(ByPart, [0, 2]) => [(0, 0), (2, 2)];
            playback(PairedCards).is_none();
            playback(ByPart).is_none();
        );
        let linked = LinkedString { motion_offset: 37 };
        assert!(playback(equipment_attachment(linked, true)).is_none());
        assert_eq!(slots(linked, [0]), [(0, 0)]);
        let Some(WeaponPlayback::Owner {
            offset,
            fallback,
            initial,
        }) = playback(linked)
        else {
            panic!("missing owner-linked playback");
        };
        observe!("idle owner playback";
            (offset, fallback, initial.clip) => (37, 37, 37);
            (initial.frame, initial.rate, initial.repeat) => (0., 1., true);
        );
    }

    #[test]
    #[ignore = "requires current stored battle scenes; metadata only"]
    fn stored_scene_weapon_controls_preserve_disabled_and_signed_scroll_channels() -> Result<()> {
        use resonance_content::battle_scene::document;
        let mut snapshot = crate::battle::fixtures::installed_assets()?.snapshot();
        // Equipment and enemy controls are compared with both native sources
        // in import. These four scene-owned weapons complete that corpus.
        for (mapping, id) in [
            (document::TECHNIQUES, 301),
            (document::TECHNIQUES, 312),
            (document::TECHNIQUES, 314),
            (document::SKILLS, 228),
        ] {
            let key = snapshot
                .document::<resonance_content::resources::NativeBindings<document::Definition>>(
                    mapping,
                )?
                .target(id)?
                .clone();
            let path = key.entry_path();
            let scene = snapshot.capture_resource(&key)?;
            let weapon = scene.weapon.context("missing scene weapon")?;
            assert!(weapon.parts.keys().copied().eq([0]));
            let expected = if mapping == document::SKILLS {
                serde_json::json!({"0":{
                    "primary":{"kind":"scroll","step_milli_uv":[0,80]},
                    "independent":{"kind":"scroll","step_milli_uv":[0,-12]}
                }})
            } else {
                serde_json::json!({})
            };
            assert_eq!(
                serde_json::to_value(weapon.uv_animation)?,
                expected,
                "{path}"
            );
        }
        Ok(())
    }

    /// The two layer types share the same scene textures but have independent controls.
    fn check_channels(
        source: serde_json::Value,
        textures: usize,
        expected: [Channel; 2],
    ) -> Result<()> {
        let mut animation: AttachmentAnimation = serde_json::from_value(source)?;
        let mut scene: ScenePart =
            serde_json::from_value(serde_json::json!({"mesh":"weapon.glb"}))?;
        for (independent, channel) in [false, true].into_iter().zip(expected) {
            scene.textures.resize(textures, String::new());
            let texture = channel.validate()?;
            assert_eq!(
                AttachmentAnimation::bind(Some(&animation), &scene, independent)?,
                Some(channel)
            );
            scene.textures.truncate(texture);
            assert!(AttachmentAnimation::bind(Some(&animation), &scene, independent).is_err());
        }
        scene.textures.resize(textures, String::new());
        animation.primary = None;
        let bind = |independent| AttachmentAnimation::bind(Some(&animation), &scene, independent);
        assert!(bind(false)?.is_none() && bind(true)?.is_some());
        assert!(
            AttachmentAnimation::bind(Some(&AttachmentAnimation::default()), &scene, true)?
                .is_none()
        );
        Ok(())
    }

    #[test]
    fn scroll_preparation_keeps_signed_axes_offsets_and_independent_selection() -> Result<()> {
        check_channels(
            serde_json::json!({
                "primary":{"kind":"scroll","texture":1,"step_milli_uv":[80,0],"offset_milli_uv":[-128,4]},
                "independent":{"kind":"scroll","texture":2,"step_milli_uv":[0,-12],"offset_milli_uv":[7,-9]}
            }),
            3,
            [
                Channel::scroll(1, [-128, 4], [80, 0]),
                Channel::scroll(2, [7, -9], [0, -12]),
            ],
        )
    }

    #[test]
    fn atlas_preparation_keeps_authored_order_and_direct_timing() -> Result<()> {
        check_channels(
            serde_json::json!({
                "primary":{"kind":"atlas", "rows":4, "ticks_per_frame":9, "frames":[0,1,2,3,2,1]},
                "independent":{"kind":"atlas", "rows":4, "ticks_per_frame":6}
            }),
            1,
            [
                Channel::atlas(0, 4, 9, [0, 1, 2, 3, 2, 1]),
                Channel::atlas(0, 4, 6, 0..4),
            ],
        )?;
        assert!(
            serde_json::from_value::<AttachmentAnimation>(serde_json::json!({
                "primary":{"kind":"atlas", "rows":4, "ticks_per_frame":0}
            }))
            .is_err()
        );
        Ok(())
    }
}
