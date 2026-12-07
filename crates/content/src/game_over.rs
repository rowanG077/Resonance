//! Original fatal-defeat artwork and text; behavior belongs to the game controller.
use crate::font::UiTexture;
use anyhow::Result;

pub mod document;
#[symphonia_script::asset(strict)]
pub struct Art {
    pub background: UiTexture,
    pub font: String,
    pub caption: String,
    pub choices: [String; 2],
}
impl Art {
    pub fn load(files: &crate::prepared::Files) -> Result<Self> {
        let art = files.document_arc::<Self>(document::PATH)?;
        std::sync::Arc::unwrap_or_clone(art).prepare(|path| files.read(path), files.diagnostics())
    }

    pub fn validate(&self) -> Result<()> {
        self.background.validate()?;
        crate::validate_asset_path(&self.font)?;
        requirements!("invalid game-over background size" =>
            self.background.width == 640, self.background.height == 480
        );
        for text in std::iter::once(&self.caption).chain(&self.choices) {
            requirements!("invalid game-over text" =>
                text.len() <= 1024, text.chars().all(|c| !c.is_control())
            );
        }
        Ok(())
    }
}
