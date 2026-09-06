//! World scene transitions share Steam's screen fade controller.
use super::{Result, ensure, pe, world};

pub(super) fn read(image: &pe::Image, id: u16) -> Result<world::CinematicFade> {
    let word = |at| pe::word(image.slice(at, 4)?, 0);
    let index = u32::from(id - 513);

    // Camera completion starts a black fade. A scene switch can replace
    // it before the next tick. Read the target and rate together with
    // the delay, direction and color.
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

    // The world loader resets setup fades. Once the media are ready,
    // the scene range determines which fade-ins start on white.
    let first_white = word(0x4af989)?.wrapping_neg();
    let intro_white = u32::from(id).wrapping_sub(first_white) <= word(0x4af8bf)?;
    let rate = u8::try_from(word(0x4bef0c)?)?;
    let mut flashes = Vec::new();
    if intro_white != white {
        // The shorthand intro_rate shares the ending color. An explicit
        // track lets the two sides of the transition use different colors.
        ensure!(rate > 0, "zero cinematic intro rate");
        flashes.push(world::CinematicFlash {
            start: 0,
            white: intro_white,
            alpha: (1..=255).rev().step_by(usize::from(rate)).collect(),
        });
    }

    if super::update(image, id)? == Some(0x4afe86) {
        // Advance the fade before updating the scene. A threshold crossing
        // changes the rate for the following tick.
        let begin = word(0x4afe9b)?;
        let reverse = word(0x4afec7)?;
        let rise = u8::try_from(word(0x4afea4)?)?;
        let fall = u8::try_from(word(0x4afed4)?)?;
        ensure!(
            fall != 0 && begin < reverse && reverse < 36000,
            "invalid cinematic flash"
        );
        let mut alpha = Vec::new();
        let mut level = 0u8;
        for _ in begin..reverse {
            level = level.saturating_add(rise);
            alpha.push(level);
        }
        while level > fall {
            level -= fall;
            alpha.push(level);
        }
        flashes.push(world::CinematicFlash {
            start: begin + 1,
            white: image.byte(0x4afea2)? == 1,
            alpha,
        });
    }
    Ok(world::CinematicFade {
        white,
        end_rate,
        intro_rate: (intro_white == white).then_some(rate),
        flashes,
    })
}
