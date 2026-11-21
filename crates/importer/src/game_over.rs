//! Native defeat artwork and localized captions in the common document.
use crate::prelude::*;
use crate::ui_images;
use resonance_content::{font::UiTexture, game_over};

pub(crate) fn cook(source: &Source, output: &Path) -> Result<()> {
    let pixels = ui_images::read(source, "TITLE_PIC014.TOTEXB_D")?;
    let path = "ui/game-over/background.ktx2";
    let background = ui_images::write_sized(output, path, &pixels, (640, 480))?;
    publish(source, output, background)
}

pub(crate) fn localized(source: &Source, english: &Path, stage: &Path) -> Result<()> {
    let art: game_over::Art = english.load(game_over::document::PATH)?;
    publish(source, stage, art.background)
}

fn publish(source: &Source, output: &Path, background: UiTexture) -> Result<()> {
    let menu = source.menu()?;
    let text = |address| menu.caption(address, menu.slot);
    let definition = game_over::Art {
        background,
        font: crate::dialogue_font::PATH.into(),
        caption: text(0x8d81a0)?,
        choices: [text(0x8d8140)?, text(0x8d8170)?],
    };
    definition.validate()?;
    output.save(game_over::document::PATH, &definition)
}
