//! Bounded evidence recording through the actual field audio adapter.
use super::{Assets, AudioCommand, RATE};
use crate::prelude::*;
use anyhow::Result;
use resonance_audio::playback::Decodable;

/// Schedule ordinary audio requests at PCM frame boundaries, without an audio
/// device, window, script clock, or a second implementation of the mixer.
/// This diagnostic cannot establish that the game's scripts issue the requests
/// at the right time; the complete New Game recording covers that separately.
pub fn record_field_audio(
    root: &Path,
    map: u32,
    output: &Path,
    frames: u64,
    events: &[(u64, AudioCommand)],
    stereo: bool,
    levels: [u8; 3],
) -> Result<()> {
    (1..=u64::from(RATE) * 300)
        .contains(&frames)
        .require("audio recording exceeds 300 seconds")?;
    events
        .windows(2)
        .all(|pair| pair[0].0 <= pair[1].0)
        .require("audio requests are out of order")?;
    events
        .iter()
        .all(|(frame, _)| *frame < frames)
        .require("audio request is outside the recording")?;
    (!output.exists()).require("audio recording already exists")?;
    let library = resonance_content::library::Library::open(root, &[])?;
    let (source, mut control) = Assets::for_native_field(&library, map)?.session();
    control.commit(
        None,
        super::Settings {
            stereo,
            levels,
            movie: false,
        },
        &[],
        false,
    )?;
    let mut stream = source.decoder();
    if let Some(parent) = output.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    let mut wave = hound::WavWriter::create(output, super::PCM_SPEC)?;
    let mut events = events.iter().peekable();
    for frame in 0..frames {
        while let Some((_, command)) = events.next_if(|(at, _)| *at == frame) {
            control.send(command.clone())?;
        }
        for sample in stream.pcm()? {
            wave.write_sample((sample * 32768.).round().clamp(-32768., 32767.) as i16)?;
        }
    }
    control.check()?;
    wave.finalize()?;
    Ok(())
}
