//! Shared file formats. The website needs only JSONC, manifests and package paths.
use anyhow::{Result, ensure};
use semver::{Version, VersionReq};
use serde::{Deserialize, Serialize};

#[cfg(feature = "flac-encode")]
pub mod flac;
#[cfg(feature = "media")]
pub mod gltf;
#[cfg(feature = "media")]
pub mod gpu;
pub mod json;
#[cfg(feature = "media")]
pub mod ktx2;
mod paths;
#[cfg(feature = "saves")]
pub mod save;
#[cfg(feature = "media")]
pub mod texture;
pub use paths::{
    PackageEntry, PackageInventory, document_patch_target, loose_path, split_language,
    validate_asset_path, validate_media_name, validate_path,
};

pub const MANIFEST: &str = "mod.jsonc";
pub const MANIFEST_LIMIT: usize = 64 * 1024;
pub const README: &str = "README.md";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub name: String,
    pub version: Version,
    pub resonance: VersionReq,
    pub title: String,
    pub description: String,
}

impl Manifest {
    pub fn new(name: &str, title: &str, description: &str) -> Self {
        Self {
            name: name.into(),
            version: Version::new(1, 0, 0),
            resonance: VersionReq::parse(env!("CARGO_PKG_VERSION")).unwrap(),
            title: title.into(),
            description: description.into(),
        }
    }

    pub fn parse(bytes: &[u8]) -> Result<Self> {
        ensure!(bytes.len() <= MANIFEST_LIMIT, "{MANIFEST} exceeds 64 KiB");
        let manifest: Self = serde_json::from_value(json::decode(bytes)?)?;
        for (field, value) in [
            ("name", &manifest.name),
            ("title", &manifest.title),
            ("description", &manifest.description),
        ] {
            ensure!(!value.trim().is_empty(), "{field} cannot be blank");
        }
        ensure!(
            manifest.name.trim() == manifest.name && !manifest.name.chars().any(char::is_control),
            "invalid mod name {:?}",
            manifest.name
        );
        Ok(manifest)
    }

    /// The catalogue can publish packages for a different engine release.
    pub fn check_compatibility(&self) -> Result<()> {
        let version = Version::parse(env!("CARGO_PKG_VERSION"))?;
        ensure!(
            self.resonance.matches(&version),
            "{} {} requires Resonance {}, running {version}",
            self.name,
            self.version,
            self.resonance
        );
        Ok(())
    }
}
