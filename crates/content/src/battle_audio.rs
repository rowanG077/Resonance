//! Native audio selections and shared battle spatial controls.
pub mod document;
use anyhow::{Result, ensure};
use std::collections::BTreeSet;

#[derive(
    Debug, Default, Clone, serde::Serialize, serde::Deserialize, symphonia_script::AssetSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub sounds: BTreeSet<crate::sound::Key>,
    pub streams: BTreeSet<crate::sound::Key>,
    #[serde(default)]
    pub voices: BTreeSet<crate::sound::Key>,
    pub music: BTreeSet<crate::music::Key>,
}

impl Selection {
    pub fn validate_links(
        &self,
        library: &crate::library::Library,
        document: &str,
        prefix: &str,
    ) -> Result<()> {
        for (field, keys, role) in [
            ("sounds", &self.sounds, crate::sound::Role::Effect),
            ("streams", &self.streams, crate::sound::Role::RecordedVoice),
        ] {
            for key in keys {
                crate::sound::require_role_at(
                    library,
                    document,
                    &format!("{prefix}[\"{field}\"]"),
                    key,
                    role,
                )?;
            }
        }
        Ok(())
    }
}

pub fn spatial_controls(controls: [f32; 5]) -> Result<[f32; 5]> {
    let [origin, divisor, center, low, high] = controls;
    ensure!(
        controls.iter().all(|v| v.is_finite())
            && origin > 0.
            && divisor > 0.
            && low >= 0.
            && low <= center
            && center <= high
            && high <= 127.,
        "invalid battle spatial controls"
    );
    Ok(controls)
}
