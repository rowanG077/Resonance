//! One editable arena entry with ordered, inline layers. Attachment names refer
//! to joints in the first layer's GLB; file boundaries are ordinary mod boundaries.
use super::*;
use crate::{diagnostics::Diagnostics, library::Snapshot, preparation::ASSET_LIMIT};
use anyhow::Context;

pub const MAPPINGS: &str = "bindings/arenas.jsonc";
pub type Key = crate::resources::Key<Definition>;
impl crate::resources::Resource for Definition {
    const FAMILY: &'static str = "arena";
    const ROOT: &'static str = "battle/arenas";
    const ENTRY: &'static str = "arena.jsonc";
}
fn neutral() -> [u8; 4] {
    [64, 64, 64, 255]
}
fn is_neutral(value: &[u8; 4]) -> bool {
    *value == neutral()
}
fn fade_step() -> u8 {
    24
}
fn is_fade_step(value: &u8) -> bool {
    *value == fade_step()
}

#[derive(
    Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema, symphonia_script::TryMap,
)]
#[serde(deny_unknown_fields)]
pub struct Definition<L = Layer> {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unsupported_reason: Option<String>,
    pub light_position: [f32; 3],
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub chain_acceleration: [f32; 3],
    #[serde(default = "neutral", skip_serializing_if = "is_neutral")]
    pub actor_color: [u8; 4],
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub translation: [f32; 3],
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub yaw_degrees: f32,
    #[serde(default = "neutral", skip_serializing_if = "is_neutral")]
    pub color: [u8; 4],
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub camera_pitch_offset: f32,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub fixed_result_view: bool,
    pub layers: Vec<L>,
    #[serde(default = "fade_step", skip_serializing_if = "is_fade_step")]
    pub fade_step: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fog: Option<Fog>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effects: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recurring_interval: Option<u16>,
}

#[derive(
    Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema, symphonia_script::TryMap,
)]
#[serde(deny_unknown_fields)]
pub struct Layer<J = String> {
    pub name: String,
    pub model: PreviewPart,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub foreground: bool,
    /// Joint in the first layer's model. Independent of GLB node order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub joint: Option<J>,
    /// Enable camera-facing fading down to this opacity (0–255).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minimum_alpha: Option<u8>,
    /// Clip frames per battle update; animated layers default to 0.5.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub animation_rate: Option<f32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub texture_animations: Vec<TextureAnimation>,
}

impl<J> Definition<Layer<J>> {
    pub(super) fn validate_layers(&self) -> Result<()> {
        let primary = self.layers.first().context("empty battle stage")?;
        ensure!(
            self.layers.len() <= usize::from(u8::MAX) + 1,
            "too many arena layers"
        );
        ensure!(
            !primary.foreground,
            "the primary arena layer must be a background"
        );
        Ok(())
    }
}

pub fn capture(
    snapshot: &mut Snapshot,
    arena: &Key,
    diagnostics: &Diagnostics,
    cancelled: &impl Fn() -> bool,
) -> Result<Stage> {
    ensure!(!cancelled(), "arena preparation cancelled");
    let path = arena.entry_path();
    let definition: Definition = snapshot.capture_resource(arena)?;
    definition.validate_layers()?;
    let mut names = BTreeSet::new();
    let mut primary_joints: Option<Vec<String>> = None;
    let stage = definition.try_map(|mut layer| -> Result<_> {
        ensure!(!cancelled(), "arena preparation cancelled");
        ensure!(
            !layer.name.trim().is_empty() && names.insert(layer.name.clone()),
            "empty or duplicate arena layer name"
        );
        let context = format!("{path} layer {}", layer.name);
        crate::battle_model::document::prepare_part(&mut layer.model, |resource| {
            ensure!(!cancelled(), "arena preparation cancelled");
            snapshot.read(resource, ASSET_LIMIT)
        })
        .with_context(|| context.clone())?;
        for texture in &layer.model.scene.textures {
            ensure!(!cancelled(), "arena preparation cancelled");
            diagnostics.attempt(&context, snapshot.read(texture, ASSET_LIMIT))?;
        }
        ensure!(
            layer.animation_rate.is_none() || layer.model.animation.is_some(),
            "{context}: animation rate without a clip"
        );
        let layer = layer.try_map(|joint| -> Result<u16> {
            let joints = primary_joints
                .as_ref()
                .context("first arena layer cannot have an attachment")?;
            let bone = joints
                .iter()
                .position(|name| name == &joint)
                .with_context(|| format!("{context}: missing primary joint {joint}"))?;
            Ok(u16::try_from(bone)?)
        })?;
        primary_joints.get_or_insert_with(|| layer.model.scene.bone_names.clone());
        Ok(layer)
    })?;
    stage
        .validate_content(crate::library::validate_path)
        .with_context(|| path.clone())?;
    if let Some(effects) = &stage.effects {
        let result =
            crate::battle_effect::document::capture(snapshot, effects, diagnostics, cancelled);
        ensure!(!cancelled(), "arena preparation cancelled");
        diagnostics.attempt(effects, result)?;
    }
    ensure!(!cancelled(), "arena preparation cancelled");
    Ok(stage)
}
