//! Native Time Stop becomes an ordinary timed opponent benefit and clock artwork.
use super::*;

pub(super) fn read(image: &pe::Image) -> Result<SpellRecipe> {
    let descriptor = pe::word(image.slice(0x8e9b08 + 266 * 4, 4)?, 0)?;
    ensure!(
        pe::word(image.slice(descriptor, 4)?, 0)? == 0x417be0
            && pe::word(image.slice(descriptor + 8, 4)?, 0)? == 0x417d40,
        "Time Stop native callbacks changed"
    );
    // The side reservation during scene setup is shared with other spells.
    // Only the late callback invokes the same timed freeze as Hourglass.
    for (at, bytes) in [
        (0x417c1a, &[0xb8, 0x36, 1, 0, 0][..]),
        (0x417cbd, &[0xc7, 0x47, 0x14, 0xe0, 0x7c, 0x41, 0][..]),
        (0x417d0f, &[0xba][..]),
        (0x417d14, &[0x66, 0x39, 0x56, 0x36, 0x75][..]),
        (0x417d23, &[0xf6, 0xd1, 0x80, 0xe1, 1][..]),
        (0x417d2c, &[0xe8, 0xdf, 0xa8, 4, 0][..]),
        (0x462621, &[0xb8][..]),
        (0x462626, &[0x66, 0x89, 0x81, 0xf8, 0x90, 0, 0][..]),
    ] {
        ensure!(
            image.slice(at, bytes.len())? == bytes,
            "Time Stop side-freeze callback changed at {at:#x}"
        );
    }
    let pattern = PatternSpell {
        contacts: Vec::new(),
        opponent_stop_at: pe::word(image.slice(0x417d10, 4)?, 0)?.try_into()?,
        opponent_stop_ticks: pe::word(image.slice(0x462622, 4)?, 0)?.try_into()?,
        ..PatternSpell::new(PatternOrigin::SceneFixed { position: [0.; 3] })
    };
    Ok(SpellRecipe::FixedPattern(pattern))
}
