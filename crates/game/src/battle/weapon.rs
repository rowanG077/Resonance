//! Prepare optional carried models and their independent animation.
use anyhow::{Context, Result, ensure};
use resonance_battle::{
    Playback, ResourceId, WeaponDefinition, WeaponLayerDefinition, WeaponPlayback,
    WeaponTextureAnimation,
};
use resonance_content::{
    ScenePart,
    battle_model::{AttachmentAnimation, AttachmentTextureAnimation, ModelPart},
    battle_profile::WeaponAttachment,
    prepared::Files,
};
use std::{collections::BTreeMap, sync::Arc};

/// Prepare a carried component without copying its owner's body motion bank.
pub(super) fn prepare(
    files: &Files,
    part: &ModelPart,
    slot: u8,
    attachment: u16,
    resources: &[ResourceId],
    playback: Option<WeaponPlayback>,
    animation: Option<&AttachmentAnimation>,
) -> Result<Arc<WeaponDefinition>> {
    let layers = layers(files, part, resources, playback, animation)?;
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
    Ok(Arc::new(weapon))
}

pub(super) fn secondary_body(
    files: &Files,
    source: &resonance_content::battle_model::SecondaryBody,
    resources: &[ResourceId],
    attachment: Option<u16>,
    initial: Playback,
    aerial_guard_motion: Option<u16>,
) -> Result<Arc<WeaponDefinition>> {
    let layers = layers(
        files,
        &source.model,
        resources,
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
        ensure!(
            layers.iter().all(|layer| layer.motions.contains_key(&clip)),
            "missing secondary body aerial guard motion {clip}"
        );
    }
    Ok(Arc::new(WeaponDefinition::body(attachment, layers)?))
}

fn layers(
    files: &Files,
    part: &ModelPart,
    resources: &[ResourceId],
    playback: Option<WeaponPlayback>,
    animation: Option<&AttachmentAnimation>,
) -> Result<Vec<WeaponLayerDefinition>> {
    let rig = &part.rig;
    rig.skeleton.validate()?;
    for skeleton in part.layer_skeletons.values() {
        skeleton.validate()?;
    }
    ensure!(
        resources.len() == part.layers.len() && !resources.is_empty(),
        "weapon layer resources differ"
    );
    part.layers
        .iter()
        .zip(resources)
        .map(|(layer, &resource)| {
            let skeleton = part
                .layer_skeletons
                .get(&layer.scene.resource)
                .unwrap_or(&rig.skeleton);
            let texture_animation = animation
                .map(|animation| {
                    layer_texture_animation(
                        animation,
                        part.layer_skeletons.contains_key(&layer.scene.resource),
                        &layer.scene,
                    )
                })
                .transpose()?
                .flatten();
            ensure!(
                skeleton
                    .bones
                    .iter()
                    .map(|bone| &bone.name)
                    .eq(layer.scene.bone_names.iter()),
                "weapon layer skeleton differs from its mesh"
            );
            let playback = if let Some(playback) = playback {
                playback
            } else if let Some((_, clip)) = layer.selected_clip()? {
                WeaponPlayback::Local(Playback {
                    clip: clip.resource_slot,
                    frame: 0.,
                    rate: 1.,
                    repeat: true,
                })
            } else {
                WeaponPlayback::Rigid
            };
            let mut motions = BTreeMap::new();
            for (index, clip) in layer.scene.clips.iter().enumerate() {
                let motion = layer.scene.motion_for_skeleton(index, files, skeleton)?;
                ensure!(
                    motions.insert(clip.resource_slot, motion).is_none(),
                    "duplicate weapon motion slot"
                );
            }
            Ok(WeaponLayerDefinition {
                resource,
                skeleton: skeleton.clone(),
                motions,
                playback,
                secondary_motion: layer
                    .scene
                    .secondary_motion
                    .prepare(&layer.scene.bone_names)?,
                texture_animation,
            })
        })
        .collect()
}

fn layer_texture_animation(
    animation: &AttachmentAnimation,
    independent: bool,
    scene: &ScenePart,
) -> Result<Option<WeaponTextureAnimation>> {
    let Some(channel) = animation.texture_for_layer(scene, independent) else {
        return Ok(None);
    };
    let (texture, prepared) = match channel {
        AttachmentTextureAnimation::Scroll {
            texture,
            step_milli_uv,
            offset_milli_uv,
        } => {
            let texture = usize::from(*texture);
            (
                texture,
                WeaponTextureAnimation::Scroll {
                    texture,
                    initial: *offset_milli_uv,
                    step: *step_milli_uv,
                },
            )
        }
        AttachmentTextureAnimation::Atlas {
            texture,
            rows,
            ticks_per_frame,
            frames,
        } => {
            let texture = usize::from(*texture);
            let order = if frames.is_empty() {
                (0..*rows).collect()
            } else {
                frames.clone()
            };
            (
                texture,
                WeaponTextureAnimation::Atlas {
                    texture,
                    rows: *rows,
                    ticks_per_frame: ticks_per_frame.get(),
                    order,
                },
            )
        }
    };
    ensure!(
        texture < scene.textures.len(),
        "weapon texture animation binding is missing"
    );
    Ok(Some(prepared))
}

/// Shield parts always use their own slots and animations.
pub(super) fn equipment_attachment(attachment: WeaponAttachment, shield: bool) -> WeaponAttachment {
    if shield {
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
        initial: Playback {
            clip: motion_offset,
            frame: 0.,
            rate: 1.,
            repeat: true,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paired_cards_duplicate_parts_only_for_weapons_and_linked_strings_follow_the_owner() {
        use WeaponAttachment::{ByPart, LinkedString, PairedCards};
        assert_eq!(slots(PairedCards, [0, 1]), [(0, 0), (1, 0), (2, 1), (3, 1)]);
        assert_eq!(
            slots(equipment_attachment(PairedCards, true), [0]),
            [(0, 0)]
        );
        assert_eq!(slots(ByPart, [0, 2]), [(0, 0), (2, 2)]);
        assert!(playback(PairedCards).is_none());
        assert!(playback(ByPart).is_none());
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
        assert_eq!((offset, fallback, initial.clip), (37, 37, 37));
        assert_eq!(
            (initial.frame, initial.rate, initial.repeat),
            (0., 1., true)
        );
    }

    #[test]
    #[ignore = "requires current stored battle scenes; metadata only"]
    fn stored_scene_weapon_controls_preserve_disabled_and_signed_scroll_channels() -> Result<()> {
        use resonance_content::{battle_scene::document, library::Library};
        let root =
            std::env::var_os("RESONANCE_TEST_ASSETS").context("set RESONANCE_TEST_ASSETS")?;
        let mut snapshot = Library::open(std::path::Path::new(&root), &[])?.snapshot();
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

    #[test]
    fn scroll_preparation_keeps_signed_axes_offsets_and_independent_selection() -> Result<()> {
        let mut animation: AttachmentAnimation = serde_json::from_value(serde_json::json!({
            "primary":{"kind":"scroll","texture":1,"step_milli_uv":[80,0],"offset_milli_uv":[-128,4]},
            "independent":{"kind":"scroll","texture":2,"step_milli_uv":[0,-12],"offset_milli_uv":[7,-9]}
        }))?;
        let mut scene: ScenePart = serde_json::from_value(serde_json::json!({
            "mesh":"weapon.glb", "textures":["a.ktx2", "b.ktx2", "c.ktx2"]
        }))?;
        for (independent, expected) in [
            (false, (1, [-128, 4], [80, 0])),
            (true, (2, [7, -9], [0, -12])),
        ] {
            let Some(WeaponTextureAnimation::Scroll {
                texture,
                initial,
                step,
            }) = layer_texture_animation(&animation, independent, &scene)?
            else {
                panic!("missing scroll channel")
            };
            assert_eq!((texture, initial, step), expected);
            scene.textures.truncate(expected.0);
            assert!(layer_texture_animation(&animation, independent, &scene).is_err());
            scene.textures.resize(3, String::new());
        }
        animation.primary = None;
        assert!(layer_texture_animation(&animation, false, &scene)?.is_none());
        assert!(layer_texture_animation(&animation, true, &scene)?.is_some());
        assert!(layer_texture_animation(&AttachmentAnimation::default(), true, &scene)?.is_none());
        Ok(())
    }

    #[test]
    fn atlas_preparation_keeps_authored_order_and_direct_timing() -> Result<()> {
        let animation: AttachmentAnimation = serde_json::from_value(serde_json::json!({
            "primary":{"kind":"atlas", "rows":4, "ticks_per_frame":9, "frames":[0,1,2,3,2,1]},
            "independent":{"kind":"atlas", "rows":4, "ticks_per_frame":6}
        }))?;
        let mut scene: ScenePart = serde_json::from_value(serde_json::json!({
            "mesh":"weapon.glb", "textures":["atlas.ktx2"]
        }))?;
        for (independent, expected_ticks, expected_order) in [
            (false, 9, vec![0, 1, 2, 3, 2, 1]),
            (true, 6, vec![0, 1, 2, 3]),
        ] {
            let Some(WeaponTextureAnimation::Atlas {
                texture,
                rows,
                ticks_per_frame,
                order,
            }) = layer_texture_animation(&animation, independent, &scene)?
            else {
                panic!("missing weapon atlas");
            };
            assert_eq!(
                (texture, rows, ticks_per_frame, order),
                (0, 4, expected_ticks, expected_order)
            );
        }
        scene.textures.clear();
        assert!(layer_texture_animation(&animation, false, &scene).is_err());
        assert!(
            serde_json::from_value::<AttachmentAnimation>(serde_json::json!({
                "primary":{"kind":"atlas", "rows":4, "ticks_per_frame":0}
            }))
            .is_err()
        );
        Ok(())
    }
}
