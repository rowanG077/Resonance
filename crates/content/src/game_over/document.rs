use super::Art;
use crate::{Required, library::Snapshot, preparation};
use anyhow::{Context, Result};

pub const PATH: &str = "ui/game-over/game-over.jsonc";

impl Art {
    pub fn prepare<B: AsRef<[u8]>>(
        mut self,
        read: impl FnMut(&str) -> Result<B>,
        diagnostics: &crate::diagnostics::Diagnostics,
    ) -> Result<Self> {
        if diagnostics
            .attempt(
                "game-over background",
                crate::ui_art::prepare_image(&self.background, read),
            )?
            .is_none()
        {
            // The existing lenient policy permits an absent optional backdrop.
            self.background.width = 640;
            self.background.height = 480;
        }
        self.validate().with_context(|| PATH.to_owned())?;
        Ok(self)
    }
}

pub fn capture(snapshot: &mut Snapshot) -> Result<()> {
    let policy = snapshot.diagnostics.clone();
    let art = snapshot.document::<Art>(PATH)?.clone();
    let art = art.prepare(
        |path| snapshot.read(path, preparation::ASSET_LIMIT),
        &policy,
    )?;
    snapshot.check()?;
    let font = preparation::font(snapshot, &art.font)?;
    std::iter::once(&art.caption)
        .chain(&art.choices)
        .flat_map(|text| text.chars())
        .all(|c| font.glyphs.contains_key(&c))
        .require_with(|| format!("game-over text needs a missing glyph in {}", art.font))?;
    snapshot.check()
}
