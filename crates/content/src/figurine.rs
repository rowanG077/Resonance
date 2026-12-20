//! Named figurine records with lazily prepared preview models.
use crate::model_preview::Key as PreviewKey;
use crate::prelude::*;
pub const FIGURINE_COUNT: usize = 288;
pub const BINDINGS: &str = "bindings/figurines.jsonc";
pub type Key = crate::resources::Key<Figurine>;
impl crate::resources::Resource for Figurine {
    resource_paths!("figurine", "figurines");
    fn validate(&self) -> Result<()> {
        (!self.name.is_empty()).require("empty figurine name")
    }
}
#[symphonia_script::asset(strict)]
pub struct Labels {
    pub title: String,
}
#[derive(Debug, Clone)]
pub struct FigurineBook {
    pub labels: Arc<Labels>,
    pub records: crate::resources::Catalogue<Figurine>,
}
#[symphonia_script::asset(strict)]
pub struct Figurine<P = PreviewKey> {
    pub number: u16,
    pub name: String,
    pub preview: P,
}
impl FigurineBook {
    pub fn load(files: &crate::prepared::Files) -> Result<Self> {
        let labels = files
            .namespace()?
            .document_arc::<Labels>(crate::menu_data::FIGURINES_PATH)?;
        (!labels.title.is_empty()).require("empty figurine book title")?;
        Ok(Self {
            labels,
            records: files.catalogue::<Figurine>()?.clone(),
        })
    }
}
