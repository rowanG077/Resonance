//! Record a spoken line through the field mixer, without an audio device.
use anyhow::{Context as ContextExt, Result};
use resonance_content::Required;
use resonance_events::AudioCommand;
use std::path::Path;

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let root = args
        .next()
        .context("ASSETS OUTPUT VOICE FRAMES VOLUME required")?;
    let output = args.next().context("OUTPUT required")?;
    let voice = args.next().context("VOICE required")?.parse()?;
    let frames = args.next().context("FRAMES required")?.parse()?;
    let volume = args.next().context("VOLUME required")?.parse()?;
    args.next().is_none().require("unexpected arguments")?;
    resonance_presentation::record_field_audio(
        Path::new(&root),
        340,
        Path::new(&output),
        frames,
        &[(0, AudioCommand::voice(voice))],
        true,
        [127, 127, volume],
    )?;
    println!("Recorded {output}; no audio device");
    Ok(())
}
