//! The world particle controller selects four CLOUDTEX package members.
use super::*;
use resonance_content::Required;

pub(super) fn cook(job: Import<'_>) -> Result<()> {
    let image = job.source.image();
    // Overworld dust draws all four frames from the CLOUDTEX package.
    // Field dust uses a separate SAND package.
    (image.matches(0x4b6ddf, &[0xe8, 0x2c, 0x65, 0xff, 0xff])?
        && image.matches(
            0x4ad3e3,
            &[0x68, 0x5c, 0xfe, 0x8d, 0, 0xb9, 0x5c, 0xfe, 0x8d, 0],
        )?
        && image.matches(0x4ad480, &[0x8d, 0x88, 0x58, 0xfe, 0x8d, 0])?)
    .require("world dust texture consumer changed")?;
    let package = job.source.package(image.text(0x8dfe5c)?)?;
    (package.len() == 4).require("world dust frame count changed")?;
    for index in 0..package.len() {
        let image = crate::ui_images::cook(
            job,
            package.name(index, "missing world dust frame")?,
            &format!("world/effects/dust-{index}.ktx2"),
            false,
        )?;
        ((image.width, image.height) == (32, 32)).require("unexpected world dust dimensions")?;
    }
    Ok(())
}
