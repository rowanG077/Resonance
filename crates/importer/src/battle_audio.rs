//! Shared battle cues select the native recordings through named sound bindings.
use crate::{audio_effects, audio_streams::SoundBindings, output, pe, source::Source};
use anyhow::{Context, Result, ensure};
use resonance_content::battle_audio::{document, spatial_controls};
use resonance_content::{
    battle_voice::Sound,
    field_audio::document::{EFFECTS, SPEECH},
    resources::NativeBindings,
    sound,
};
use std::path::Path;

pub(crate) type Audio<'a> =
    dyn Fn(resonance_content::battle_voice::Sound) -> Result<resonance_content::sound::Key> + 'a;

/// Add the common battle aliases while the effect bindings are still in memory.
pub(crate) fn bind_cues(image: &pe::Image, mappings: &mut SoundBindings) -> Result<()> {
    use symphonia_constants::BattleCue::*;
    // Backstep (motion 28) and breakfall (motion 17) share one recording.
    // The results screen also shares CookingSuccess with treasure rewards.
    for (cue, at) in [
        (CookingSuccess, 0x48119e),
        (CookingFailure, 0x481224),
        (GuardBreak, 0x46595a),
        (EnemyContact, 0x465a06),
        (KratosDuelOpening, 0x4037dd),
        (Guard, 0x465992),
        (OverLimit, 0x465948),
        (Knockdown, 0x487f85),
        (Defeat, 0x46503d),
        (ItemUse, 0x4890ff),
        (Acquisition, 0x4322f2),
        (ResultAdvancement, 0x4818e3),
        (FireBall, 0x410802),
        (GnomeOpening, 0x402db2),
        (FreezeLancer, 0x412133),
        (TargetChanged, 0x47512f),
        (CastingStart, 0x4260d4),
        (StunChirp, 0x48846c),
        (StoredSpellRelease, 0x426de4),
        (SpellRelease, 0x427822),
        (IceImpact, 0x41c778),
        (Backstep, 0x4305f4),
        (Backstep, 0x431aeb),
        (RisingFalconLanding, 0x407ce6),
    ] {
        let cue = u32::from(cue.raw());
        let id = u32::from(audio_effects::id(audio_effects::selector(image, at)?)?);
        let recording = mappings
            .get(&id)
            .with_context(|| format!("missing battle recording {id}"))?
            .clone();
        if let Some(previous) = mappings.insert(cue, recording.clone()) {
            ensure!(
                previous == recording,
                "battle cue {cue} conflicts with another service"
            );
        }
    }
    Ok(())
}

pub(crate) fn cook(source: &Source, library: &Path) -> Result<()> {
    let image = source.executable.as_ref();
    let double = |address| -> Result<f32> {
        let value = image.double_as_float(address)?;
        ensure!(value.is_finite(), "non-finite battle audio constant");
        Ok(value)
    };
    let origin = double(0x883270)?;
    let source_voice_origin = double(0x882d48)?;
    let source_voice_scale = double(0x882950)?;
    ensure!(
        source_voice_origin > 0. && source_voice_scale > 0.,
        "invalid voice projection"
    );
    let definition = document::Definition {
        speech_rates: Vec::new(),
        reverbs: None,
        scene_mix: Some(scene_mix(image)?),
        effect_spatial: spatial_controls([
            origin,
            double(0x882fb0)?,
            double(0x882db8)?,
            0.,
            double(0x8829c0)?,
        ])?,
        // Normalize the port's voice projection to the shared 640-wide space.
        voice_spatial: spatial_controls([
            origin,
            double(0x882dc0)? * origin / source_voice_origin / source_voice_scale,
            double(0x882db8)?,
            image.float(0x882db0)?,
            image.float(0x882da4)?,
        ])?,
    };
    output::json(&library.join(document::PATH), &definition).context("battle audio settings")
}

fn scene_mix(image: &pe::Image) -> Result<document::SceneMix> {
    // Martial and stored spell scenes share the same music and actor controls.
    let music_percent = image.byte(0x40c893)?;
    let fade_ms = image.word(0x40c8a7)?;
    let other_voice_percent = image.word(0x40c8b5)?;
    for call in [
        0x40c8ab, 0x40d0f6, 0x40d6c6, 0x40e13c, 0x40ec0c, 0x40f4f5, 0x4177c8, 0x41a4f8, 0x40fa01,
        0x41eb38,
    ] {
        ensure!(
            image.slice(call - 26, 3)? == [0x6b, 0xc9, music_percent]
                && image.word(call - 4)? == fade_ms
                && image.word(call + 1)? == 0x570960 - (call + 5)
                && image.word(call + 10)? == other_voice_percent
                && image.word(call + 15)? == 0x462fa0 - (call + 19),
            "battle scene mix changed at {call:#x}"
        );
    }
    // The remaining spell inlines the music fade in 60 Hz ticks.
    ensure!(
        image.slice(0x419d07, 3)? == [0x6b, 0xc9, music_percent]
            && image.float(0x883250)? == fade_ms as f32 * 60. / 1000.
            && image.word(0x419d5f)? == other_voice_percent,
        "inlined spell scene mix changed"
    );
    Ok(document::SceneMix {
        music_percent,
        fade_ms: fade_ms.try_into()?,
        other_voice_percent: other_voice_percent.try_into()?,
    })
}

pub fn sound_keys(library: &Path) -> Result<impl Fn(Sound) -> Result<sound::Key>> {
    let effects: NativeBindings<sound::Definition> = crate::authoring::read_json(library, EFFECTS)?;
    let voices: NativeBindings<sound::Definition> = crate::authoring::read_json(library, SPEECH)?;
    Ok(move |sound| match sound {
        Sound::Cue(id) => effects.target(id.into()).cloned(),
        Sound::Stream(id) => voices.target(id.into()).cloned(),
        Sound::Named(_) => anyhow::bail!("prepared sound in native battle input"),
    })
}
