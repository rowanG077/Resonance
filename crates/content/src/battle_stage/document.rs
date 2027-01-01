//! One editable arena entry with ordered, inline layers. Attachment names refer
//! to joints in the first layer's GLB; file boundaries are ordinary mod boundaries.
use super::*;

pub const MAPPINGS: &str = "bindings/arenas.jsonc";
const NEUTRAL: [u8; 4] = [64, 64, 64, 255];
resource_paths!(Definition as Key; "arena", "battle/arenas");

#[symphonia_script::asset(sparse, strict, symphonia_script::TryMap)]
pub struct Definition<L = Layer> {
    pub unsupported_reason: Option<String>,
    #[required]
    pub light_position: [f32; 3],
    pub chain_acceleration: [f32; 3],
    #[initial(NEUTRAL)]
    pub actor_color: [u8; 4],
    pub translation: [f32; 3],
    pub yaw_degrees: f32,
    #[initial(NEUTRAL)]
    pub color: [u8; 4],
    pub camera_pitch_offset: f32,
    pub fixed_result_view: bool,
    #[required]
    pub layers: Vec<L>,
    #[initial(24)]
    pub fade_step: u8,
    pub fog: Option<Fog>,
    pub effects: Option<String>,
    pub recurring_interval: Option<u16>,
}

#[symphonia_script::asset(omit_none, strict, symphonia_script::TryMap)]
pub struct Layer<J = String> {
    pub name: String,
    pub model: PreviewPart,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub foreground: bool,
    /// Joint in the first layer's model. Independent of GLB node order.
    pub joint: Option<J>,
    /// Enable camera-facing fading down to this opacity (0–255).
    pub minimum_alpha: Option<u8>,
    /// Clip frames per battle update; animated layers default to 0.5.
    pub animation_rate: Option<f32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub texture_animations: Vec<TextureAnimation>,
}

impl<J> Definition<Layer<J>> {
    pub(super) fn validate_layers(&self) -> Result<()> {
        let primary = self.layers.first().context("empty battle stage")?;
        (self.layers.len() <= usize::from(u8::MAX) + 1).require("too many arena layers")?;
        (!primary.foreground).require("the primary arena layer must be a background")
    }
}

pub fn capture(snapshot: &mut Snapshot, arena: &Key) -> Result<Stage> {
    let path = arena.entry_path();
    let definition: Definition = snapshot.capture_resource(arena)?;
    definition.validate_layers()?;
    let mut names = BTreeSet::new();
    let mut primary_joints: Option<Vec<String>> = None;
    let stage = definition.try_map(|mut layer| -> Result<_> {
        (!layer.name.trim().is_empty() && names.insert(layer.name.clone()))
            .require("empty or duplicate arena layer name")?;
        let context = format!("{path} layer {}", layer.name);
        crate::battle_model::document::prepare_part(&mut layer.model, &mut *snapshot)
            .with_context(|| context.clone())?;
        for texture in &layer.model.scene.textures {
            snapshot.preload(&context, |input| input.read(texture, ASSET_LIMIT))?;
        }
        (layer.animation_rate.is_none() || layer.model.animation.is_some())
            .require_with(|| format!("{context}: animation rate without a clip"))?;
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
    stage.validate().with_context(|| path.clone())?;
    if let Some(effects) = &stage.effects {
        snapshot.preload(effects, |input| {
            crate::battle_effect::document::capture(input, effects)
        })?;
    }
    snapshot.check()?;
    Ok(stage)
}
