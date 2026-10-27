//! Field effects opt in individually. A local property replaces a whole shared property.
//! Omission, JSON null, and SymphoniaScript None all inherit the shared property.
//! An empty effect record still opts in. Admission requires a complete, valid effective recipe.
use super::*;

#[derive(Debug, Clone, Default, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct EnvironmentDefaults {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) drifting: Option<DriftingOverrides>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) fire: Option<FireOverrides>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) snow: Option<SnowOverrides>,
    #[serde(skip_serializing_if = "Option::is_none")]
    wind: Option<WindOverrides>,
    #[serde(skip_serializing_if = "Option::is_none")]
    heat_haze: Option<HeatHazeOverrides>,
    #[serde(skip_serializing_if = "Option::is_none")]
    lights: Option<LightingOverrides>,
}

impl EnvironmentDefaults {
    pub fn is_empty(&self) -> bool {
        self.drifting.is_none()
            && self.fire.is_none()
            && self.snow.is_none()
            && self.wind.is_none()
            && self.heat_haze.is_none()
            && self.lights.is_none()
    }

    pub fn textures_mut(&mut self) -> impl Iterator<Item = (&str, &mut String)> {
        [
            (
                "drifting",
                self.drifting.as_mut().and_then(|r| r.sprite.as_mut()),
            ),
            ("fire", self.fire.as_mut().and_then(|r| r.sprite.as_mut())),
            (
                "heat_haze",
                self.heat_haze.as_mut().and_then(|r| r.sprite.as_mut()),
            ),
            ("snow", self.snow.as_mut().and_then(|r| r.sprite.as_mut())),
        ]
        .into_iter()
        .filter_map(|(key, sprite)| Some((key, &mut sprite?.texture)))
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct EnvironmentDocument {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    particles: Vec<ParticleDocument>,
    #[serde(skip_serializing_if = "Option::is_none")]
    wind: Option<WindOverrides>,
    #[serde(skip_serializing_if = "Option::is_none")]
    heat_haze: Option<HeatHazeOverrides>,
    #[serde(skip_serializing_if = "Option::is_none")]
    lights: Option<LightingOverrides>,
}

#[derive(Clone, Copy)]
pub(super) enum Overlay {
    Inherit,
    Compact,
}

impl Overlay {
    pub(super) fn property<T: Clone + PartialEq>(
        self,
        local: Option<T>,
        shared: Option<&T>,
    ) -> Option<T> {
        match self {
            Self::Inherit => local.or_else(|| shared.cloned()),
            Self::Compact => local.filter(|value| Some(value) != shared),
        }
    }
}

impl EnvironmentDocument {
    pub fn is_empty(&self) -> bool {
        self.particles.is_empty()
            && self.wind.is_none()
            && self.heat_haze.is_none()
            && self.lights.is_none()
    }

    /// Only explicit local texture overrides; inherited textures belong to defaults.
    pub fn textures_mut(&mut self) -> impl Iterator<Item = &mut String> {
        self.particles
            .iter_mut()
            .filter_map(ParticleDocument::sprite_mut)
            .chain(self.heat_haze.as_mut().and_then(|r| r.sprite.as_mut()))
            .map(|sprite| &mut sprite.texture)
    }

    fn overlay(self, shared: &EnvironmentDefaults, mode: Overlay) -> Self {
        Self {
            particles: self
                .particles
                .into_iter()
                .map(|p| p.overlay(shared, mode))
                .collect(),
            wind: self.wind.map(|r| r.overlay(shared.wind.as_ref(), mode)),
            heat_haze: self
                .heat_haze
                .map(|r| r.overlay(shared.heat_haze.as_ref(), mode)),
            lights: self.lights.map(|r| r.overlay(shared.lights.as_ref(), mode)),
        }
    }

    pub fn resolve(self, shared: &EnvironmentDefaults) -> Result<FieldEnvironment> {
        let effective = self.overlay(shared, Overlay::Inherit);
        let environment: FieldEnvironment =
            serde_json::from_value(serde_json::to_value(effective)?)?;
        environment.validate()?;
        Ok(environment)
    }

    pub fn from_environment(
        environment: &FieldEnvironment,
        shared: &EnvironmentDefaults,
    ) -> Result<Self> {
        let local: Self = serde_json::from_value(serde_json::to_value(environment)?)?;
        Ok(local.overlay(shared, Overlay::Compact))
    }
}

#[cfg(test)]
mod tests;
