//! Keep Steam's exit fades and use the GameCube opening transitions and flash timing.
use super::{Result, pe, world};

pub(super) fn read(image: &pe::Image, id: u16) -> Result<world::CinematicFade> {
    let word = |at| pe::word(image.slice(at, 4)?, 0);
    let index = u32::from(id - 513);

    // The scene switch can replace the default black fade when the camera finishes.
    let (levels, mode) = if index <= u32::from(image.byte(0x4b0cbf)?) {
        match word(0x4b0dfc + index * 4)? {
            0x4b0ccd => (0x4b0ccd, 0x4b0d84),
            0x4b0cdc => (0x4b0ce9, 0x4b0cf3),
            0x4b0d0e => (0x4b0d1f, 0x4b0d29),
            0x4b0d44 => (0x4b0d55, 0x4b0d5f),
            0x4b0d7a => (0x4b0d7a, 0x4b0d84),
            _ => anyhow::bail!("unknown world cinematic fade for scene {id}"),
        }
    } else {
        (0x4b1109, 0x4b1113)
    };
    let end_rate = u8::try_from(word(levels + 6)? >> 16)?;
    let white = image.byte(mode + 9)? == 1;

    let intro_rate = match id {
        513 | 520 => Some(4), // Ship crossing and flying dragon explosion.
        525 => Some(16),      // Otherworldly Gate beam over Sylvarant.
        _ => None,
    };
    let mut flashes = Vec::new();
    if super::update(image, id)? == Some(0x4afe86) {
        // Start on the lightning strike and hold full white for two ticks.
        flashes.push(world::CinematicFlash {
            start: word(0x4afe9b)?,
            white: image.byte(0x4afea2)? == 1,
            alpha: vec![127, 255, 255, 127],
        });
    }
    Ok(world::CinematicFade {
        white,
        end_rate,
        intro_rate,
        flashes,
    })
}
