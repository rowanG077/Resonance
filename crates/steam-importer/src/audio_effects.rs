//! PHD/PBD banks and streamed effects share named recordings and playback recipes.
use crate::{audio_streams, package::Package, pe, source::Source};
use anyhow::{Context, Result, ensure};
use resonance_audio::effect::{Alternative, Definition, Loop, Wave};
use resonance_content::{
    field_audio::{FOOTSTEP_EFFECTS, ServiceCue, document::EFFECTS},
    resources::NativeBindings,
    sound,
};
use resonance_importer::{authoring::read_json, output};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
use symphonia_constants::EffectId;

pub(crate) fn id(native: u16) -> Result<u16> {
    match native {
        0..=0x43ff => Ok(native + 512),
        0x8000..=0x80ff => Ok(0x7000 + (native & 255)),
        _ => anyhow::bail!("unsupported native effect ID {native:#x}"),
    }
}

/// Projectile hit feedback uses zero for silence. In a playback command the
/// same value selects SYS row zero, a looping field effect.
pub(crate) fn map_projectile_feedback(
    feedback: &mut Option<resonance_content::battle_martial::ProjectileFeedback>,
) -> Result<()> {
    if let Some(feedback) = feedback
        && feedback.sound != 0
    {
        feedback.sound = id(feedback.sound)?;
    }
    Ok(())
}

#[derive(Default)]
pub(crate) struct Effects {
    mappings: audio_streams::SoundBindings,
    files: BTreeMap<[u8; 32], String>,
    media: audio_streams::Recordings,
}

impl Effects {
    pub(crate) fn stream(
        &mut self,
        library: &Path,
        owner: &str,
        index: u16,
        bytes: &[u8],
    ) -> Result<()> {
        ensure!(index < 256, "stream effect ID exceeds selector");
        let key = sound::Key::new(format!(
            "audio/sounds/effects/streams/{owner}/stream-{index:04}"
        ))?;
        let cue = id(0x8000 | index)?;
        ensure!(
            self.mappings.insert(u32::from(cue), key.clone()).is_none(),
            "duplicate streamed effect"
        );
        let wave = self.encode(library, &key, bytes, 1., false)?;
        publish(library, &key, wave)
    }

    fn encode(
        &mut self,
        library: &Path,
        key: &sound::Key,
        bytes: &[u8],
        gain: f32,
        bank_loop: bool,
    ) -> Result<Wave> {
        let (flac, repeat) = audio_streams::wave(bytes, bank_loop)?;
        // Equal recordings share storage. Each original take still has its own
        // public name, even when other cues use it as an alternative.
        let index = self.files.len();
        let source = output::shared_path(&mut self.files, Sha256::digest(&flac).into(), |_| {
            let path = format!("_packed/audio/effects/take-{index:04}.flac");
            output::write(&library.join(&path), &flac)?;
            Ok(path)
        })?;
        let audio = self
            .media
            .insert(key, resonance_content::media::Binding::file(source))?;
        Ok(Wave {
            repeat: repeat.map(|range| Loop {
                start_frame: range.start,
                end_frame: range.end,
            }),
            gain,
            ..Wave::new(audio)
        })
    }
}

/// Only a one-shot with default controls can reference the FLAC directly.
fn publish(library: &Path, key: &sound::Key, wave: Wave) -> Result<()> {
    if wave.repeat.is_none()
        && wave.gain == 1.
        && !wave.start_centered
        && wave.alternatives.is_empty()
    {
        return output::resource(
            library,
            key,
            &sound::Definition::Effect { file: wave.audio },
        );
    }
    recipe(library, key, &Definition::Wave(wave))
}

/// A zero threshold always selects the current recording.
/// For other thresholds, follow a link only when the roll exceeds the threshold.
/// Stereo pairs have links too, but always pass their initial test.
fn bank_wave(
    rows: &[[u8; 80]],
    recordings: &[(sound::Key, Wave)],
    mut index: usize,
) -> Result<Wave> {
    let mut wave = recordings[index].1.clone();
    while let threshold @ 1..=98 = rows[index][5] {
        let row = &rows[index];
        let remaining = pe::half(row, 10)?;
        ensure!(
            remaining != 0 && pe::half(row, 12)? == 3,
            "unsupported random effect link"
        );
        index = usize::from(pe::half(row, 8)?);
        let target = rows.get(index).context("effect link outside bank")?;
        let next = &recordings[index].1;
        ensure!(
            pe::half(target, 10)? == remaining - 1
                && next.gain == wave.gain
                && next.start_centered == wave.start_centered
                && next.repeat == wave.repeat,
            "inconsistent random effect chain"
        );
        wave.alternatives.push(Alternative {
            chance_percent: threshold + 1,
            audio: std::mem::replace(&mut wave.audio, next.audio.clone()),
        });
    }
    Ok(wave)
}

fn recipe(library: &Path, key: &sound::Key, definition: &Definition) -> Result<()> {
    let file = format!("{key}/recipe.jsonc");
    output::json(&library.join(&file), definition)?;
    output::resource(library, key, &sound::Definition::Effect { file })
}

/// Shared services select a native recording during import. Aliases reference
/// the same named resource, including when a battle action uses the same row.
/// The selector packs the sound bank and row into one value.
pub(crate) fn selector(image: &pe::Image, at: u32) -> Result<u16> {
    let code = image.slice(at, 5)?;
    match code[0] {
        0x6a => Ok(code[1].into()),
        0x68 | 0xb9..=0xbb | 0xbf => Ok(u16::try_from(pe::word(code, 1)?)?),
        0x33 if code[1] == 0xc0 => Ok(0), // Ship travel uses selector zero.
        _ => anyhow::bail!("unknown sound selector at {at:#x}"),
    }
}

fn services(image: &pe::Image) -> Result<BTreeMap<u16, u32>> {
    use ServiceCue::*;
    // Travel uses shared aliases.
    let mut services = BTreeMap::from([
        (selector(image, 0x4add1b)?, 24),
        (selector(image, 0x4adcc4)?, 25),
        (selector(image, 0x4b98a1)?, 26),
    ]);
    for (service, at) in [
        (Navigate, 0x4b9766),
        (Confirm, 0x4b983d),
        (Cancel, 0x4b9821),
        (Error, 0x4c54b8),
        (TreasureReward, 0x4d8090),
        (TreasureOpen, 0x4d7f7d),
        (TreasureBag, 0x4d7fc1),
        (Door, 0x4efc5b),
        (MenuOpen, 0x4c547f),
        (Page, 0x508c32),
        (Recovery, 0x5207be),
        (Remedy, 0x520800),
        // The 31-piece battle transition plays this when the screen breaks.
        (BattleEntry, 0x4614f0),
        (RingPrepare, 0x4cb9d1),
        (RingFire, 0x4a0085),
        (RingElectric, 0x4a17d1),
        (RingElectricTethealla, 0x4a73c1),
        (RingLightning, 0x4a6eea),
        (RingIce, 0x4a3489),
        (RingShatter, 0x4a40f5),
        (RingEarthquake, 0x4a309d),
        (RingDarkness, 0x4a69a4),
        (RingSound, 0x4a7e37),
        (RingBubble, 0x4a2cb7),
        (RingWind, 0x4a60f9),
        (RingWater, 0x4a4ea9),
        (RingBombPlace, 0x4a479f),
        (RingBombBlast, 0x4a4894),
        (RingMana, 0x4a5964),
        (RingRadar, 0x4a4205),
        (RingSplash, 0x4a580c),
        (RingShrink, 0x4cc891),
    ] {
        ensure!(
            services
                .insert(selector(image, at)?, service as u32)
                .is_none(),
            "duplicate service cue"
        );
    }
    // Each field material selects its own footstep cue.
    // The forest selector lives in the overworld terrain table instead.
    for (index, cue) in FOOTSTEP_EFFECTS.into_iter().enumerate() {
        let native = if cue == 27 {
            image.byte(0x4b652e)?.into()
        } else {
            selector(image, 0x4cfe77 + index as u32 * 7)?
        };
        ensure!(
            services.insert(native, cue).is_none(),
            "duplicate footstep cue"
        );
    }
    Ok(services)
}

/// A few out-of-bank requests have matching recordings in related events.
/// Reuse their playback recipes, including any loop and gain settings.
fn restored_cue(native: u32) -> Option<&'static str> {
    match native {
        36 => Some("streams/str-se/stream-0012"), // Colette learns Sephiroth at Martel Temple.
        37 => Some("streams/str-se/stream-0013"), // New titles in four skits.
        69 => Some("d07/effect-010"),             // Missing attack layer at Altessa's house.
        113 => Some("d26/effect-046"),            // The ancestral jewel breaks.
        222 => Some("d24/effect-000"),            // Mithos becomes Yggdrasill.
        387 => Some("d11/effect-017"),            // Field 191 entry, alongside Forgotten City.
        _ => None,
    }
}

/// Retain a separate name for each rejected selector so a mod can replace
/// one cue without changing the others.
pub(crate) fn bind_unused(
    source: &Source,
    library: &Path,
    requested: impl IntoIterator<Item = u32>,
) -> Result<NativeBindings<sound::Definition>> {
    let entries: NativeBindings<sound::Definition> = read_json(library, EFFECTS)?;
    let missing: BTreeSet<_> = requested
        .into_iter()
        .filter(|&id| entries.find(id).is_none())
        .collect();
    if missing.is_empty() {
        return Ok(entries);
    }
    let image = source.executable.as_ref();
    ensure!(
        image.slice(0x580943, 10)? == [0x66, 0x39, 0x78, 8, 0x0f, 0x82, 0x98, 0, 0, 0],
        "changed effect bank range guard"
    );
    let bytes = source.require("allphd.pak")?;
    let package = Package::parse(&bytes)?;
    let mut mappings = entries
        .iter()
        .map(|(id, key)| (id, key.clone()))
        .collect::<Vec<_>>();
    let file = "audio/sounds/effects/no-sound/recipe.jsonc";
    output::json(
        &library.join(file),
        &Definition::Silence(resonance_audio::effect::Silence {
            frames: 1,
            sample_rate: 48_000,
        }),
    )?;
    let mut silent = 0;
    for mapped in missing {
        let native = mapped
            .checked_sub(512)
            .filter(|id| *id <= 0x43ff)
            .with_context(|| format!("missing streamed effect {mapped}"))?;
        let bank = (native >> 8) as usize;
        if bank < package.len() {
            let header = package
                .member(bank)?
                .context("missing effect bank header")?;
            // The native test is strictly greater than the bank's declared count.
            ensure!(
                (native & 255) > u32::from(pe::half(header, 8)?),
                "mapped effect {mapped} is missing a valid native recording"
            );
        }
        let key = sound::Key::new(format!("audio/sounds/effects/unbound-{native:04}"))?;
        let sound = if let Some(recording) = restored_cue(native) {
            read_json(
                library,
                &format!("audio/sounds/effects/{recording}/sound.jsonc"),
            )?
        } else {
            silent += 1;
            sound::Definition::Effect { file: file.into() }
        };
        output::resource(library, &key, &sound)?;
        mappings.push((mapped, key));
    }
    eprintln!(
        "  Preserved {silent} out-of-bank sound selectors as silent Steam effects (audio/sounds/effects/unbound-*)."
    );
    let mappings = NativeBindings::new(mappings)?;
    output::json(&library.join(EFFECTS), &mappings)?;
    Ok(mappings)
}

pub(crate) fn cook(source: &Source, library: &Path, mut effects: Effects) -> Result<()> {
    let image = source.executable.as_ref();
    let bytes = source.require("allphd.pak")?;
    let package = Package::parse(&bytes)?;
    let mut services = services(image)?;
    // The player normalizes both the caller's volume and the bank's
    // secondary volume (row byte 4).
    let full_volume = image.double_as_float(0x8829c0)?;
    ensure!(package.len() == 67, "unexpected effect bank count");
    for bank in 0..package.len() {
        let name = image.text(pe::word(image.slice(0x8ad5a0 + bank as u32 * 4, 4)?, 0)?)?;
        crate::source::validate_name(name)?;
        let owner = name
            .strip_suffix(".PBD")
            .context("effect bank is not PBD")?
            .to_ascii_lowercase()
            .replace('_', "-");
        let bytes = source.require(name)?;
        let header = package.member(bank)?.context("missing effect header")?;
        ensure!(
            header.get(..4) == Some(b"PHDp") && pe::half(header, 6)? == bank as u16,
            "invalid effect bank header"
        );
        let count = usize::from(pe::half(header, 8)?);
        ensure!(count <= 256, "effect bank exceeds ID range");
        let rows = header
            .get(16..16 + count * 80)
            .context("truncated effect rows")?
            .as_chunks::<80>()
            .0;
        eprintln!("  Effect bank: {name} ({count} recordings)");
        let mut recordings = Vec::with_capacity(count);
        for (index, row) in rows.iter().enumerate() {
            ensure!(pe::half(row, 0)? == index as u16, "unordered effect rows");
            let start = pe::word(row, 60)? as usize;
            let end = start
                .checked_add(pe::word(row, 56)? as usize)
                .context("effect range overflow")?;
            let bytes = bytes.get(start..end).context("effect exceeds bank")?;
            let native = (bank as u16) << 8 | index as u16;
            let key = if let Some(service) = services.remove(&native) {
                let name = EffectId::try_from(u16::try_from(service)?)
                    .ok()
                    .and_then(EffectId::resource_name)
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("cue-{service:04}"));
                let key = sound::Key::new(format!("audio/sounds/effects/{name}"))?;
                ensure!(
                    effects.mappings.insert(service, key.clone()).is_none(),
                    "service cue collision"
                );
                key
            } else {
                sound::Key::new(format!("audio/sounds/effects/{owner}/effect-{index:03}"))?
            };
            // Repeat works even for recordings without embedded ADX
            // loop points. A linked stereo companion mirrors its owner's
            // flag but does not start a second loop.
            let companion = index > 0
                && pe::half(&rows[index - 1], 8)? == index as u16
                && pe::half(&rows[index - 1], 10)? == 1
                && pe::half(&rows[index - 1], 12)? == 0;
            let bank_loop = row[2] & 1 != 0 && !companion;
            let mut wave = effects
                .encode(
                    library,
                    &key,
                    bytes,
                    f32::from(row[4]) / full_volume,
                    bank_loop,
                )
                .with_context(|| format!("decode {name}:{index}"))?;
            // Linked heads start with centered pan, even for mono recordings.
            // Companions have no links of their own.
            wave.start_centered = pe::half(row, 10)? != 0 && matches!(pe::half(row, 12)?, 0 | 2);
            ensure!(
                effects
                    .mappings
                    .insert(u32::from(id(native)?), key.clone())
                    .is_none(),
                "duplicate effect ID"
            );
            recordings.push((key, wave));
        }
        // All forward references can now reuse the bank's original recordings.
        for (index, (key, _)) in recordings.iter().enumerate() {
            let wave = bank_wave(rows, &recordings, index)
                .with_context(|| format!("bind {name}:{index}"))?;
            publish(library, key, wave)?;
        }
    }
    effects.media.write(library)?;
    let mut mappings = effects.mappings;
    ensure!(
        services.is_empty()
            && ServiceCue::ALL
                .iter()
                .all(|cue| mappings.contains_key(&(*cue as u32))),
        "unbound field service cue"
    );
    crate::battle_audio::bind_cues(image, &mut mappings)?;
    let bindings = NativeBindings::new(mappings)?;
    crate::audio_settings::menu(library, &bindings)?;
    output::json(&library.join(EFFECTS), &bindings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use resonance_content::battle_martial::ProjectileFeedback;

    #[test]
    fn silent_projectile_contact_keeps_its_effect_without_starting_sys_zero() -> Result<()> {
        for (sound, expected) in [(0, 0), (0x115, 0x315)] {
            let contact = ProjectileFeedback {
                effect: 8,
                on_guard: true,
                sound,
            };
            let mut feedback = Some(contact);
            map_projectile_feedback(&mut feedback)?;
            assert_eq!(
                feedback,
                Some(ProjectileFeedback {
                    sound: expected,
                    ..contact
                })
            );
        }
        assert_eq!(id(0)?, 512);
        Ok(())
    }
}
