//! Editable dialogue drawing roles with authored image coordinate sizes.
use super::*;

#[cfg(test)]
mod tests;

impl DialogueArt {
    pub const PATH: &str = "ui/dialogue.jsonc";

    /// Script and battle snapshots may run headless without any UI assets.
    /// When present, use the same dialogue font the scene renderer selects.
    pub fn active_font(library: &crate::library::Library) -> Option<&BitmapFont> {
        Self::select(library, |_| Ok(())).ok().map(|(_, font)| font)
    }

    /// Select the same admitted metadata for CPU preparation and scene owners.
    pub fn select<B>(
        library: &crate::library::Library,
        mut read: impl FnMut(&str) -> Result<B>,
    ) -> Result<(std::sync::Arc<Self>, &BitmapFont)> {
        read(Self::PATH)?;
        let art = library.document_arc::<Self>(Self::PATH)?;
        read(&art.font)?;
        let font = library.entry(&Key::from_entry_path(&art.font)?)?;
        Ok((art, font))
    }

    /// Capture required pixels while preserving this document's coordinates.
    pub fn prepare_images<B: AsRef<[u8]>>(
        &self,
        mut read: impl FnMut(&str) -> Result<B>,
    ) -> Result<()> {
        self.validate()?;
        for image in self.textures.iter().chain([&self.cursor]) {
            crate::ui_art::prepare_image(image, &mut read)?;
        }
        Ok(())
    }
}
