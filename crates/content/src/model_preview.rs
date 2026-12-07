//! Converted catalogue models shared by item viewers.
use crate::ScenePart;
use anyhow::{Context, Result, ensure};

pub type Key = crate::resources::Key<ModelPreview>;
impl crate::resources::Resource for ModelPreview {
    resource_paths!("preview_model", "models/previews", "model.jsonc");
    fn validate(&self) -> Result<()> {
        self.validate_definition()
    }
}

#[symphonia_script::asset(sparse)]
pub struct ModelPreview {
    #[initial(1.0)]
    pub scale: f32,
    pub elevation: f32,
    #[required]
    pub parts: Vec<PreviewPart>,
    /// Hide geometry on attachment anchors without hiding their children.
    pub hidden_geometry: Vec<String>,
    pub behavior: Option<crate::model_behavior::ModelBehaviorBinding>,
}

pub mod document;
#[cfg(test)]
mod metadata_tests;

#[symphonia_script::asset(sparse)]
pub struct PreviewPart {
    #[serde(flatten)]
    pub scene: ScenePart,
    /// Animation resource slot to preview; None preserves the model's bind pose.
    pub animation: Option<u16>,
    /// None shares the root transform; otherwise follows this primary-model bone.
    pub attached_to: Option<String>,
    pub additive: bool,
    /// Per-material offsets for the color and multiply texture coordinates.
    #[serde(default, skip_serializing_if = "zero_uv_offsets")]
    pub uv_offsets: Vec<[f32; 4]>,
}

fn zero_uv_offsets(offsets: &[[f32; 4]]) -> bool {
    offsets.iter().flatten().all(|&value| value == 0.)
}

impl PreviewPart {
    pub fn selected_clip(&self) -> Result<Option<(usize, &crate::SceneClip)>> {
        let Some(slot) = self.animation else {
            return Ok(None);
        };
        let mut clips = self
            .scene
            .clips
            .iter()
            .enumerate()
            .filter(|(_, clip)| clip.resource_slot == slot);
        let selected = clips
            .next()
            .with_context(|| format!("preview animation slot {slot} is absent"))?;
        ensure!(
            clips.next().is_none(),
            "duplicate preview animation slot {slot}"
        );
        Ok(Some(selected))
    }
}

impl ModelPreview {
    /// Validate catalogue metadata without opening the model media.
    pub fn validate_definition(&self) -> Result<()> {
        requirements!("invalid model preview" =>
            self.scale.is_finite(), self.scale > 0., self.elevation.is_finite(),
            !self.parts.is_empty()
        );
        for part in &self.parts {
            if let Some((_, clip)) = part.selected_clip()? {
                requirements!("invalid preview animation" =>
                    clip.duration_seconds.is_finite(), clip.duration_seconds >= 0.
                );
            }
            part.scene.validate_definition(|_| true)?;
            requirements!("invalid preview part" =>
                (part.uv_offsets.is_empty() || part.uv_offsets.len() == part.scene.materials.len()),
                part.uv_offsets.iter().flatten().all(|v| v.is_finite())
            );
        }
        if let Some(behavior) = &self.behavior {
            behavior.validate()?;
        }
        Ok(())
    }

    /// Prepared models also validate bindings against their current GLB nodes.
    pub fn validate(&self) -> Result<()> {
        self.validate_definition()?;
        let bones = &self.parts[0].scene.bone_names;
        for part in &self.parts {
            part.scene.validate_bindings()?;
            ensure!(
                part.attached_to
                    .as_ref()
                    .is_none_or(|bone| bones.contains(bone)),
                "invalid preview attachment"
            );
        }
        requirements!("invalid preview bones" =>
            self.hidden_geometry.iter().all(|bone| bones.contains(bone))
        );
        Ok(())
    }
}

#[cfg(test)]
pub(crate) fn fixture(bones: &[&str], parts: serde_json::Value) -> ModelPreview {
    let mut model: ModelPreview =
        serde_json::from_value(serde_json::json!({"parts":parts})).unwrap();
    for part in &mut model.parts {
        part.scene.bone_names = bones.iter().map(|name| String::from(*name)).collect();
    }
    model
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::tests::expect_failure;
    use serde_json::json;

    #[test]
    fn preview_selects_resource_slots_without_pruning_shared_clips() {
        let bones = ["root", "cape", "tail"];
        let clips = [(4,1), (19,2), (2,3)].map(|(slot, seconds)| {
            let chain = format!("chain-{}", seconds - 1);
            json!({"resource_slot":slot, "motion":"clips/test.glb", "duration_seconds":seconds,"pose_chains":[chain]})
        });
        let chains = [0, 1, 2].map(|i| {
            let joints = [bones[i], bones[(i + 1) % 3]]
                .map(|node| json!({"node":node,"gravity":0,"damping":0}));
            json!({"name":format!("chain-{i}"),"joints":joints})
        });
        let mut model = fixture(
            &bones,
            json!([{
                "mesh":"shared/model.glb", "animation":19, "clips":clips, "secondary_motion":chains
            }]),
        );
        model.validate().unwrap();
        let (index, clip) = model.parts[0].selected_clip().unwrap().unwrap();
        assert_eq!(
            (index, clip.duration_ticks(), clip.pose_chains.as_slice()),
            (1, 120, &["chain-1".to_owned()][..])
        );

        model.parts[0].animation = None;
        model.validate().unwrap();
        assert!(model.parts[0].selected_clip().unwrap().is_none());
        assert_eq!(model.parts[0].scene.clips.len(), 3);

        model.parts[0].animation = Some(1);
        expect_failure(model.validate(), &["absent"]);
        model.parts[0].animation = Some(19);
        model.parts[0].scene.clips[0].resource_slot = 19;
        expect_failure(model.validate(), &["duplicate"]);
    }
}
