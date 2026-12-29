//! Artwork and contact metadata for stored battle scenes.
use crate::battle_model::Weapon;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub mod document;
mod recovery;
mod spell;
pub use recovery::*;
mod summon;
pub use spell::*;
pub use summon::*;

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields, bound(deserialize = "W: Deserialize<'de>"))]
#[derive(symphonia_script::TryMap)]
pub struct Scene<W = Weapon> {
    /// Standard source bank, consumed by the shared effect preparation path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effects: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cutin: Option<Texture>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weapon: Option<W>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub projectiles: Vec<SceneProjectile>,
    /// Participant action tracks, in the scene's authored variant order.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub actions: BTreeMap<u8, SceneAction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actions_error: Option<String>,
    pub duration: u16,
    /// Scenery RGB uses 64 as neutral; actor lighting is independent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage_color: Option<[u8; 3]>,
    /// Active-scene framing constrains ordinary tracking after the caster close-up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera: Option<CameraBounds>,
    /// Applied once at scene initialization, independently of party reservations.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caster_protection: Option<CasterProtection>,
    /// Timed healing, support or status changes, independent of projectile choreography.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recovery: Vec<Recovery>,
    /// Native strategies consume these parameters after resolving all dependencies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spell_recipe: Option<SpellRecipe>,
    /// Reserve actions and grant protection when a stored spell initializes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spell_reservation: Option<SpellReservation>,
    /// Sampled scene-local emitter anchors, beginning with initialization.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effect_paths: Vec<EffectPath>,
}

impl<W> Scene<W> {
    pub fn validate(&self) -> Result<()> {
        if let Some(path) = &self.effects {
            crate::library::validate_path(path)?;
        }
        if matches!(self.spell_recipe, Some(SpellRecipe::Summon(_))) {
            for (field, present) in [
                ("recovery", !self.recovery.is_empty()),
                ("effect_paths", !self.effect_paths.is_empty()),
                ("caster_protection", self.caster_protection.is_some()),
                ("spell_reservation", self.spell_reservation.is_some()),
            ] {
                if present {
                    return crate::resources::property(
                        format!(r#"$["{field}"]"#),
                        Err(anyhow::anyhow!("summon scenes cannot use {field}")),
                    );
                }
            }
        }
        for (index, recovery) in self.recovery.iter().enumerate() {
            ensure!(
                recovery.scene_origin() == self.recovery[0].scene_origin()
                    && recovery.aid_response == self.recovery[0].aid_response,
                "recovery schedules must share an origin and aid_response"
            );
            ensure!(
                !recovery.benefits.is_empty(),
                "recovery needs at least one benefit"
            );
            for (i, benefit) in recovery.benefits.iter().enumerate() {
                benefit.validate_at(format!(r#"$["recovery"][{index}]["benefits"][{i}]"#))?;
            }
            ensure!(
                !recovery.ticks.is_empty() && recovery.duration > 0,
                "empty recovery schedule"
            );
        }
        if let Some(camera) = self.camera {
            camera.validate()?;
        }
        if let Some(recipe) = &self.spell_recipe {
            recipe.validate(self)?;
        }
        if let Some(reservation) = self.spell_reservation {
            reservation.validate(self.duration)?;
        }
        for path in &self.effect_paths {
            path.validate(self.duration)?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
#[serde(rename_all = "snake_case")]
pub enum CasterProtection {
    Armor(u16),
    Transition(u16),
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct SpellReservation {
    pub party_protection: u16,
    /// The active scene tick that releases the action reservation.
    pub release_at: u16,
}

impl SpellReservation {
    pub fn validate(self, lifetime: u16) -> Result<()> {
        ensure!(
            (1..=lifetime).contains(&self.party_protection)
                && (1..lifetime).contains(&self.release_at),
            "invalid spell protection or admission timing"
        );
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct EffectPath {
    pub member: u16,
    pub positions: Vec<[f32; 3]>,
}

impl EffectPath {
    pub fn validate(&self, duration: u16) -> Result<()> {
        ensure!(
            self.member > 0
                && !self.positions.is_empty()
                && self.positions.len() <= usize::from(duration) + 1
                && self
                    .positions
                    .iter()
                    .flatten()
                    .all(|value| value.is_finite()),
            "invalid scene effect path"
        );
        Ok(())
    }
}

/// A stored participant track. The Unison role supplies its callbacks and equipment.
#[derive(Debug, Clone, Default, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct UnisonTrack {
    pub duration: u16,
    pub recovery: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effect: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finish_pose: Option<crate::battle_action::ActionPose>,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub manual_trails: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shockwaves: Vec<crate::battle_martial::Shockwave>,
    pub events: Vec<(u16, crate::battle_normal::Event)>,
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum SceneAction {
    Prepared(Box<UnisonTrack>),
    Unsupported { reason: String },
}

impl SceneAction {
    pub fn prepared(&self) -> Result<&UnisonTrack> {
        match self {
            Self::Prepared(attack) => Ok(attack),
            Self::Unsupported { reason } => bail!("scene action is not prepared: {reason}"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct CameraBounds {
    pub minimum_distance: f32,
    pub minimum_elevation: f32,
}

impl CameraBounds {
    pub fn validate(self) -> Result<()> {
        ensure!(
            self.minimum_distance.is_finite()
                && self.minimum_distance >= 0.
                && self.minimum_elevation.is_finite()
                && (0. ..90.).contains(&self.minimum_elevation),
            "invalid scene camera bounds"
        );
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct SceneProjectile {
    pub projectile: crate::battle_projectile::Projectile,
    /// Index in `hits` for contacts that omit `hit_variant`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_hit: Option<usize>,
    /// Authored contact variants, bound to this template's damage kind and recoil.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hits: Vec<Option<crate::battle_action::ActionHit>>,
    /// Import diagnostics for empty slots. Filling a slot makes it usable.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub hit_errors: BTreeMap<usize, String>,
}

impl SceneProjectile {
    pub fn hit(&self, variant: Option<usize>) -> Result<&crate::battle_action::ActionHit> {
        let index = variant
            .or(self.default_hit)
            .context("scene projectile has no contact")?;
        if let Some(Some(hit)) = self.hits.get(index) {
            return Ok(hit);
        }
        if let Some(reason) = self.hit_errors.get(&index) {
            bail!("scene contact variant {index} is not prepared: {reason}");
        }
        bail!("scene projectile has no contact variant {index}")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct Texture {
    /// Palette pages retain their original order.
    pub images: Vec<crate::font::UiTexture>,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub sampler: crate::texture::Sampler,
}
