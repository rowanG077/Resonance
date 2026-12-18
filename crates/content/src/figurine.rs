//! Named figurine records with lazily prepared preview models.
use crate::model_preview::Key as PreviewKey;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
pub const FIGURINE_COUNT: usize = 288;
pub const BINDINGS: &str = "bindings/figurines.jsonc";
pub type Key = crate::resources::Key<Figurine>;
impl crate::resources::Resource for Figurine {
    const FAMILY: &'static str = "figurine";
    const ROOT: &'static str = "figurines";
    const ENTRY: &'static str = "figurine.jsonc";
    fn validate(&self) -> Result<()> {
        ensure!(!self.name.is_empty(), "empty figurine name");
        Ok(())
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Labels {
    pub title: String,
}
#[derive(Debug, Clone)]
pub struct FigurineBook {
    pub labels: Arc<Labels>,
    pub records: crate::resources::Catalogue<Figurine>,
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Figurine<P = PreviewKey> {
    pub number: u16,
    pub name: String,
    pub preview: P,
}
impl FigurineBook {
    pub fn load(files: &crate::prepared::Files) -> Result<Self> {
        let labels = files.document_arc::<Labels>(crate::menu_data::FIGURINES_PATH)?;
        ensure!(!labels.title.is_empty(), "empty figurine book title");
        Ok(Self {
            labels,
            records: files.catalogue::<Figurine>()?.clone(),
        })
    }
}
pub fn capture(
    snapshot: &mut crate::library::Snapshot,
    cancelled: &impl Fn() -> bool,
) -> Result<()> {
    snapshot.read(
        crate::menu_data::FIGURINES_PATH,
        crate::preparation::JSON_LIMIT,
    )?;
    let entries = snapshot.catalogue::<Figurine>()?.clone();
    for (key, entry) in entries.iter() {
        ensure!(!cancelled(), "figurine catalogue capture cancelled");
        snapshot.resource(key)?;
        snapshot.resource(&entry.preview)?;
    }
    Ok(())
}
