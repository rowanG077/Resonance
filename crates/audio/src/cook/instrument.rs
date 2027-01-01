//! Expand keymaps and instrument layers into playable voices.
//! This resolves resources and initial controls; voice allocation is separate.
use crate::cook::{
    bank::{Bank, ObjectKind, Page},
    read,
};
pub use crate::data::Note as Voice;
use anyhow::{Result, bail, ensure};

read::records! {
    struct Key {
        object: u16 = 0, transpose: i8 = 2,
        /// Values 0..127 offset the incoming pan by -64..63; bit 7 selects surround.
        pan: u8 = 3, priority_delta: i16 = 4,
    }

    struct LayerEntry {
        object: u16 = 0, minimum_key: u8 = 2, maximum_key: u8 = 3, transpose: i8 = 4,
        /// Multiplies incoming velocity and divides by 127.
        velocity_scale: u8 = 5,
        /// Accumulates across matching layers, in their authored order.
        priority_delta: i16 = 6, pan: u8 = 8,
    }
}

pub fn resolve(bank: &Bank<'_>, page: Page, key: u8, velocity: u8, pan: u8) -> Result<Vec<Voice>> {
    ensure!(
        key < 128 && velocity < 128 && pan <= 128,
        "invalid instrument input"
    );
    let voice = Voice {
        macro_id: page.object,
        key,
        velocity,
        pan,
        priority: page.priority,
        max_voices: page.max_voices,
    };
    let mut voices = Vec::new();
    expand(bank, voice, &mut Vec::new(), &mut voices)?;
    Ok(voices)
}

fn panning(original: u8, offset: u8) -> u8 {
    if offset & 128 != 0 {
        128
    } else {
        (i16::from(original) + i16::from(offset) - 64).clamp(0, 127) as u8
    }
}

fn expand(
    bank: &Bank<'_>,
    voice: Voice,
    path: &mut Vec<u16>,
    output: &mut Vec<Voice>,
) -> Result<()> {
    let id = voice.macro_id;
    if id == u16::MAX {
        return Ok(());
    }
    ensure!(
        path.len() < 32 && !path.contains(&id),
        "cyclic or excessive instrument nesting"
    );
    ensure!(output.len() < 256, "instrument expands to too many voices");
    path.push(id);
    // A keymap is one unconditional layer at unit velocity. Priority
    // adjustments accumulate across matching layers; the other controls restart.
    let mut priority = voice.priority;
    let mut descend = |object, transpose, pan, delta: i16, scale: u8| {
        priority = (i32::from(priority) + i32::from(delta)).clamp(0, 255) as u8;
        let child = Voice {
            macro_id: object,
            key: crate::control::transpose(voice.key, transpose),
            velocity: (u16::from(voice.velocity) * u16::from(scale) / 127).min(127) as u8,
            pan: panning(voice.pan, pan),
            priority,
            ..voice
        };
        expand(bank, child, path, output)
    };
    match id & 0xc000 {
        0 => {
            bank.object(ObjectKind::Macro, id)?;
            output.push(voice);
        }
        0x4000 => {
            let bytes = bank.object(ObjectKind::Keymap, id)?;
            ensure!(bytes.len() == 128 * 8, "invalid keymap length");
            let k = Key::read(read::slice(bytes, usize::from(voice.key) * 8, 8)?)?;
            descend(k.object, k.transpose, k.pan, k.priority_delta, 127)?;
        }
        0x8000 => {
            let bytes = bank.object(ObjectKind::Layer, id)?;
            let count = usize::from(read::u16(bytes, 2)?);
            ensure!(bytes.len() == 4 + count * 12, "invalid layer length");
            for entry in bytes[4..].as_chunks::<12>().0 {
                let layer = LayerEntry::read(entry)?;
                if layer.object != u16::MAX
                    && (layer.minimum_key..=layer.maximum_key).contains(&voice.key)
                {
                    descend(
                        layer.object,
                        layer.transpose,
                        layer.pan,
                        layer.priority_delta,
                        layer.velocity_scale,
                    )?;
                }
            }
        }
        _ => bail!("unsupported instrument object class {id:#06x}"),
    }
    path.pop();
    Ok(())
}
