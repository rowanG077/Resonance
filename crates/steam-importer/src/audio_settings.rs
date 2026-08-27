//! Steam's stream volume conversions and shared menu cues.
use crate::pe;
use anyhow::{Result, ensure};
use resonance_content::{
    field_audio::mix::{Mix, PATH},
    resources::NativeBindings,
    sound, startup,
};
use std::path::Path;
use symphonia_constants::EffectId;

pub(crate) fn menu(library: &Path, effects: &NativeBindings<sound::Definition>) -> Result<()> {
    let cues = [
        ("back", EffectId::Cancel),
        ("confirm", EffectId::Confirm),
        ("error", EffectId::Error),
        ("navigate", EffectId::Navigate),
    ]
    .into_iter()
    .map(|(action, id)| Ok((action.to_owned(), effects.target(id.raw().into())?.clone())))
    .collect::<Result<_>>()?;
    let document = startup::Cues {
        version: startup::VERSION,
        reverbs: None,
        cues,
    };
    crate::output::json(&library.join("audio/menu.jsonc"), &document)
}

// The volume setter (0x582710) takes a signed integer offset from full
// volume. The callers convert to that integer at different points. In
// particular, truncating a negative offset rounds the final gain up.
fn stream_mix(image: &pe::Image) -> Result<Mix> {
    let constant = |address, opcode: [u8; 2]| -> Result<f64> {
        let op = image.slice(address, 6)?;
        ensure!(
            op[..2] == opcode,
            "unexpected volume instruction at {address:#x}"
        );
        Ok(f64::from_le_bytes(
            image.slice(pe::word(op, 2)?, 8)?.try_into()?,
        ))
    };
    let full = constant(0x58272b, [0xdd, 0x05])?;
    let dialogue = constant(0x5710f9, [0xdc, 0x0d])?;
    let music = constant(0x570910, [0xdc, 0x0d])?;
    let battle = -constant(0x428ae2, [0xdc, 0x0d])?;
    // Both actor-bank and BTLSTR speech use the battle conversion.
    ensure!(
        battle == -constant(0x428bac, [0xdc, 0x0d])?,
        "battle voice scales differ"
    );
    let voices = (0..128)
        .map(|level| (((f64::from(level) * dialogue - full).trunc() + full) / full) as f32)
        .collect();
    // Music and battle speech reserve zero for mute and add one step
    // before scaling. Both store the product as a float before truncation.
    let shifted = |scale: f64| {
        std::iter::once(0.)
            .chain((1..128).map(|level| {
                let value = (f64::from(level + 1) * scale) as f32;
                (f64::from(value.trunc()) / full) as f32
            }))
            .collect()
    };
    // Steam sends the gain straight to the CRI player. The unused
    // auxiliary buses have no room presets to extract.
    let dry = [0., 0., 0.01, 0., 0.];
    Mix::from_native(
        voices,
        shifted(music),
        Some(shifted(battle)),
        [dry; 2],
        [dry; 2],
    )
}

pub(crate) fn cook(image: &pe::Image, library: &Path) -> Result<()> {
    crate::output::json(&library.join(PATH), &stream_mix(image)?)
}
