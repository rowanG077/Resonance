//! Native defeat artwork and localized captions in the common document.
use crate::prelude::*;
use crate::ui_images;
use resonance_content::{font::UiTexture, game_over};

pub(crate) fn cook(job: Import<'_>) -> Result<()> {
    let pixels = ui_images::read(job.source, "TITLE_PIC014.TOTEXB_D")?;
    let path = "ui/game-over/background.ktx2";
    let background = ui_images::write_sized(job.output, path, &pixels, (640, 480))?;
    publish(job, background)
}

pub(crate) fn localized(job: Import<'_>) -> Result<()> {
    let art: game_over::Art = job.inputs().load(game_over::document::PATH)?;
    publish(job, art.background)
}

fn publish(job: Import<'_>, background: UiTexture) -> Result<()> {
    let menu = job.source.menu()?;
    let text = |address| menu.caption(address, menu.slot);
    let definition = game_over::Art {
        background,
        font: crate::dialogue_font::PATH.into(),
        caption: text(0x8d81a0)?,
        choices: [text(0x8d8140)?, text(0x8d8170)?],
    };
    definition.validate()?;
    job.output.save(game_over::document::PATH, &definition)
}
