//! Shared battle cues select the native recordings through named sound bindings.
use crate::{audio_effects, audio_streams::SoundBindings, prelude::*};
use resonance_content::{
    battle_audio::{SpatialControls, document},
    battle_voice::Sound,
    sound,
};

pub(crate) type Audio<'a> =
    dyn Fn(resonance_content::battle_voice::Sound) -> Result<resonance_content::sound::Key> + 'a;

/// Add the common battle aliases while the effect bindings are still in memory.
pub(crate) fn bind_cues(image: &PeImage, mappings: &mut SoundBindings) -> Result<()> {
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
        let recording = lookup!(mappings[&id] => "missing battle recording {id}")?.clone();
        if let Some(previous) = mappings.insert(cue, recording.clone()) {
            (previous == recording)
                .require_with(|| format!("battle cue {cue} conflicts with another service"))?;
        }
    }
    Ok(())
}

pub(crate) fn cook(job: Import<'_>) -> Result<()> {
    let image = job.source.image();
    let double = |at| image.finite_double(at, "non-finite battle audio constant");
    let origin_x = double(0x883270)?;
    let center_pan = double(0x882db8)?;
    let source_voice_origin = double(0x882d48)?;
    let source_voice_scale = double(0x882950)?;
    (source_voice_origin > 0. && source_voice_scale > 0.).require("invalid voice projection")?;
    let definition = document::Definition {
        speech_rates: Default::default(),
        reverbs: None,
        scene_mix: Some(scene_mix(image)?),
        effect_spatial: SpatialControls {
            origin_x,
            pixels_per_pan_step: double(0x882fb0)?,
            center_pan,
            min_pan: 0.,
            max_pan: double(0x8829c0)?,
        },
        // Normalize the port's voice projection to the shared 640-wide space.
        voice_spatial: SpatialControls {
            origin_x,
            pixels_per_pan_step: double(0x882dc0)? * origin_x
                / source_voice_origin
                / source_voice_scale,
            center_pan,
            min_pan: image.float(0x882db0)?,
            max_pan: image.float(0x882da4)?,
        },
    };
    definition.validate()?;
    job.output
        .save(document::PATH, &definition)
        .context("battle audio settings")
}

fn scene_mix(image: &PeImage) -> Result<document::SceneMix> {
    // Martial and stored spell scenes share the same music and actor controls.
    let music_percent = image.byte(0x40c893)?;
    let fade_ms = image.word(0x40c8a7)?;
    let other_voice_percent = image.word(0x40c8b5)?;
    for call in [
        0x40c8ab, 0x40d0f6, 0x40d6c6, 0x40e13c, 0x40ec0c, 0x40f4f5, 0x4177c8, 0x41a4f8, 0x40fa01,
        0x41eb38,
    ] {
        (image.matches(call - 26, &[0x6b, 0xc9, music_percent])?
            && image.word(call - 4)? == fade_ms
            && image.word(call + 1)? == 0x570960 - (call + 5)
            && image.word(call + 10)? == other_voice_percent
            && image.word(call + 15)? == 0x462fa0 - (call + 19))
            .require_with(|| format!("battle scene mix changed at {call:#x}"))?;
    }
    // The remaining spell inlines the music fade in 60 Hz ticks.
    (image.matches(0x419d07, &[0x6b, 0xc9, music_percent])?
        && image.float(0x883250)? == fade_ms as f32 * 60. / 1000.
        && image.word(0x419d5f)? == other_voice_percent)
        .require("inlined spell scene mix changed")?;
    Ok(document::SceneMix {
        music_percent,
        fade_ms: fade_ms.try_into()?,
        other_voice_percent: other_voice_percent.try_into()?,
    })
}

pub fn sound_keys(banks: AudioBindings) -> impl Fn(Sound) -> Result<sound::Key> {
    move |sound| banks.battle_sound(sound).map(|(key, _)| key.clone())
}
