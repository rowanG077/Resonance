//! Shared field appearance and notices; scenes contain only local overrides.
use super::*;
use crate::{
    effect::{BlinkCycle, FieldEffects, FlutterRecipe},
    font::{SystemText, TextSpan},
};

pub const PATH: &str = "fields/settings.jsonc";

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub effects: FieldEffects,
    pub blink: BlinkCycle,
    pub contact_shadow: ContactShadow,
    #[asset_schema(as = "crate::media::links::ImageFile")]
    pub toon_ramp: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub particles: BTreeMap<i32, FlutterRecipe>,
    pub save_point: SavePointText,
    #[serde(default, skip_serializing_if = "EnvironmentDefaults::is_empty")]
    pub environment: EnvironmentDefaults,
}

#[derive(
    Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
#[serde(deny_unknown_fields)]
pub struct SavePointText {
    pub tutorial: SystemText,
    pub unlock: SystemText,
    pub no_gem: SystemText,
}

pub(super) fn validate_save_point(
    bindings: &BTreeMap<u32, u32>,
    notices: [&[TextSpan]; 3],
) -> Result<()> {
    let required = bindings.contains_key(&SAVE_POINT_RESOURCE);
    for (name, spans) in ["tutorial", "unlock", "no_gem"].into_iter().zip(notices) {
        ensure!(
            !required || !spans.is_empty(),
            "missing memory-circle {name} notice"
        );
        ensure!(
            spans.len() <= 128,
            "memory-circle {name} notice is too long"
        );
        for span in spans {
            span.validate_system()?;
        }
    }
    Ok(())
}

impl Settings {
    pub fn validate(&self) -> Result<()> {
        self.effects.validate()?;
        self.contact_shadow.validate()
    }

    pub fn resolve_particles(
        &self,
        local: Option<BTreeMap<i32, FlutterRecipe>>,
    ) -> BTreeMap<i32, FlutterRecipe> {
        let mut particles = local.unwrap_or_else(|| self.particles.clone());
        for recipe in particles.values_mut() {
            if recipe.palette.is_empty() {
                recipe.palette.clone_from(&self.effects.palette);
            }
        }
        particles
    }

    /// Local notices override the whole set. Only the native service binding
    /// requires notices and selects the shared text when there is no override.
    pub fn resolve_save_point(
        &self,
        local: Option<SavePointText>,
        bindings: &BTreeMap<u32, u32>,
    ) -> Result<SavePointText> {
        let text = match local {
            Some(local) => local,
            None if bindings.contains_key(&SAVE_POINT_RESOURCE) => self.save_point.clone(),
            None => SavePointText::default(),
        };
        validate_save_point(bindings, [&text.tutorial.0, &text.unlock.0, &text.no_gem.0])?;
        Ok(text)
    }
}

/// Minimal valid shared artwork for tests without an installed game library.
#[cfg(any(test, feature = "test-support"))]
pub fn test_fixture() -> Settings {
    use crate::effect::{self, RefractionRecipe, SpriteRecipe};
    let sprite: SpriteRecipe = SpriteRecipe {
        texture: "effects/default.ktx2".into(),
        uv: [0., 0., 1., 1.],
        frames: Vec::new(),
        repeat: false,
        additive: false,
    };
    Settings {
        effects: FieldEffects {
            emote_texture: sprite.texture.clone(),
            emote_placements: Vec::new(),
            status_texture: sprite.texture.clone(),
            flashback_mask: sprite.texture.clone(),
            sprites: effect::sprite::all()
                .map(|id| (id, sprite.clone()))
                .collect(),
            palette: vec![[255; 4]; effect::FIELD_PALETTE_COLORS],
            refraction: RefractionRecipe {
                sprite: sprite.clone(),
                displacement: [0.; 2],
            },
            air_refraction: sprite,
            mouth_cycle: vec![0],
            rising_light_destination: [0.; 3],
            single_tick_column_stacks: false,
            particle_only_actor_blend: false,
            halve_actor_tint_writes: false,
        },
        blink: BlinkCycle { frames: vec![0] },
        contact_shadow: ContactShadow {
            texture: "effects/default.ktx2".into(),
            uv_size: [1.; 2],
            half_size: 1.,
            height_offset: 0.,
            alpha: 128,
            anchor_node: 0,
        },
        toon_ramp: "effects/default.ktx2".into(),
        particles: BTreeMap::new(),
        save_point: SavePointText::default(),
        environment: EnvironmentDefaults::default(),
    }
}
