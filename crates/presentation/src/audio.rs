use anyhow::{Context as ContextExt, Result, ensure};
use bevy::prelude::*;
use resonance_audio::BLOCK_FRAMES;
use resonance_audio::playback::Decodable;
#[cfg(test)]
use resonance_audio::sequence;
use resonance_content::diagnostics::Diagnostics;
use std::{fs, path::Path};

#[cfg(test)]
pub(crate) mod fixtures;
mod playback;
pub(crate) mod recording;
pub(super) use playback::{GameAudio, PlaybackAssets};
pub(crate) use recording::Recording;

/// The decoder publishes its frame count and failure under one shared lifetime.
/// Each output adds its own feedback (title controls or field completion clocks).
#[derive(Default)]
pub(super) struct Feedback<T> {
    pub rendered: std::sync::atomic::AtomicU64,
    pub error: std::sync::Mutex<Option<String>>,
    pub state: T,
}

#[derive(Resource, Default)]
pub(super) struct MenuSounds {
    pub control: Option<playback::SoundControl>,
}

pub(super) fn check(sounds: Res<MenuSounds>, mut exit: crate::diagnostics::Fatal) {
    if let Some(control) = &sounds.control
        && let Err(error) = control.check()
    {
        exit.fail("menu audio", error);
    }
}

/// Capture mode must not own an audio device; silent mode cannot be overridden.
pub(super) fn validate_startup(app: &App, silent: bool, capture: bool) -> Result<()> {
    if capture {
        ensure!(
            app.world()
                .get_non_send::<super::audio_output::Device>()
                .is_none(),
            "audio device was enabled for a deterministic capture"
        );
        ensure!(
            !app.is_plugin_added::<bevy::winit::WinitPlugin>(),
            "window event loop was enabled for a headless capture"
        );
    } else if silent {
        ensure!(
            app.world()
                .get_non_send::<super::audio_output::Device>()
                .is_some_and(|device| device.silent),
            "silent mode was overridden during startup; refusing to run"
        );
    }
    Ok(())
}

const SHORT_LEAD_MS: u16 = 1185;
pub(super) const PCM_SPEC: hound::WavSpec = hound::WavSpec {
    channels: 2,
    sample_rate: resonance_audio::SOURCE_RATE,
    bits_per_sample: 16,
    sample_format: hound::SampleFormat::Int,
};

pub(super) struct MusicFrames {
    source: resonance_audio::recording::Player,
    fade: resonance_audio::volume::Startup,
    frame: u64,
    pcm: [i16; 320],
    cursor: usize,
    level: f32,
    gains: [f32; 128],
    mono: bool,
}

impl MusicFrames {
    fn start(music: &Recording, master_lead_ms: u16) -> Result<Self> {
        Ok(Self {
            source: music.start()?,
            fade: resonance_audio::volume::Startup::new(2000, 100, master_lead_ms)?,
            frame: 0,
            pcm: [0; 320],
            cursor: 320,
            level: 1.,
            gains: music.gains,
            mono: false,
        })
    }
    fn next_frame(&mut self) -> Result<[f32; 2]> {
        if self.cursor == self.pcm.len() {
            self.render()?;
        }
        let frame =
            std::array::from_fn(|channel| f32::from(self.pcm[self.cursor + channel]) / 32768.);
        self.cursor += 2;
        Ok(frame)
    }
    fn render(&mut self) -> Result<()> {
        let gains: [f32; resonance_audio::CONTROLS_PER_BLOCK] = std::array::from_fn(|i| {
            self.fade
                .value_at(self.frame + i as u64 * resonance_audio::CONTROL_FRAMES as u64)
                * self.level
        });
        for (index, output) in self.pcm.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            let mut pcm = self.source.next_frame()?.unwrap_or([0.; 2]);
            if self.mono {
                pcm = [(pcm[0] + pcm[1]) * 0.5; 2];
            }
            let gain = gains[index / resonance_audio::CONTROL_FRAMES];
            output.copy_from_slice(
                &pcm.map(|v| (v * gain).clamp(i16::MIN as f32, i16::MAX as f32) as i16),
            );
        }
        self.frame += BLOCK_FRAMES as u64;
        self.cursor = 0;
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct CueEvent {
    pub frame: u32,
    pub cue: String,
}

impl std::str::FromStr for CueEvent {
    type Err = String;
    fn from_str(value: &str) -> std::result::Result<Self, Self::Err> {
        let (frame, cue) = value.split_once(':').ok_or("expected FRAME:CUE")?;
        if cue.is_empty() || cue.len() > 128 {
            return Err("invalid cue name".into());
        }
        Ok(Self {
            frame: frame.parse().map_err(|_| "invalid cue frame")?,
            cue: cue.into(),
        })
    }
}

/// Consume the player's actual native source manually. No App or audio plugin is
/// constructed, so recording never opens a window or speaker device.
pub fn record_title_music(
    root: &Path,
    mods: &[std::path::PathBuf],
    output: &Path,
    frames: u32,
    full_intro: bool,
    events: &[CueEvent],
) -> Result<()> {
    ensure!(
        (1..=resonance_audio::SOURCE_RATE * 120).contains(&frames),
        "music recording exceeds 120 seconds"
    );
    ensure!(
        events.len() <= 1024
            && events.windows(2).all(|w| w[0].frame <= w[1].frame)
            && events.iter().all(|event| event.frame < frames),
        "invalid cue recording schedule"
    );
    let library = resonance_content::library::Library::open_paths(root, mods)?;
    let assets = PlaybackAssets::load_in(&library, Diagnostics::new(true))?;
    let (audio, control) = assets.session(full_intro);
    let mut decoder = audio.decoder();
    control.check()?;
    if let Some(parent) = output.parent() {
        fs::create_dir_all(parent)?;
    }
    let temporary = output.with_extension("partial.wav");
    let mut writer = hound::WavWriter::create(&temporary, PCM_SPEC)?;
    let mut next_event = 0;
    for frame in 0..frames {
        while let Some(event) = events.get(next_event)
            && event.frame == frame
        {
            control.play(&event.cue)?;
            next_event += 1;
        }
        for _ in 0..2 {
            let sample = decoder.next();
            control.check()?;
            let sample = sample.context("audio source ended before requested window")?;
            writer.write_sample((sample * 32768.0) as i16)?;
        }
    }
    ensure!(
        control.rendered_frames() == u64::from(frames),
        "audio source frame accounting differs"
    );
    decoder.stop();
    writer.finalize()?;
    fs::rename(temporary, output)?;
    fs::write(
        output.with_extension("json"),
        serde_json::to_vec_pretty(&serde_json::json!({
            "version":2,"source":"resonance_native_audio","audio_device":false,"frames":frames,
            "sample_rate":resonance_audio::SOURCE_RATE,"channels":2,
            "cue_events":events.iter().map(|event|serde_json::json!({"frame":event.frame,"cue":event.cue})).collect::<Vec<_>>(),
        }))?,
    )?;
    println!("Recorded {frames} frames from the native music/cue source without an audio device");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use resonance_content::startup;

    #[test]
    #[ignore = "requires imported Steam menu audio; no audio device"]
    fn menu_programs_preserve_authored_gain_stereo_and_output_completion() -> Result<()> {
        use resonance_audio::{
            CONTROLS_PER_BLOCK, SOURCE_RATE,
            cue::Studio,
            effect::{Definition, Stream},
            recording::Prepared,
            sequence::{LiveControls, shared::Synthesizer},
        };
        let root = crate::test_support::installed_assets()?;
        let mut snapshot = resonance_content::library::Library::open(&root, &[])?.snapshot();
        let startup = snapshot.document_arc::<startup::Definition>(startup::PATH)?;
        let manifest: resonance_content::startup::Cues =
            snapshot.json(&startup.cues, resonance_content::preparation::JSON_LIMIT)?;
        let reverbs = match manifest.reverbs {
            Some(reverbs) => reverbs,
            None => resonance_content::field_audio::mix::Mix::read(&mut snapshot)?.field_reverbs(),
        };
        let mut samples = Default::default();
        for name in ["back", "confirm", "error", "navigate"] {
            assert!(
                manifest.cues.contains_key(name),
                "missing menu program {name}"
            );
        }
        for (name, cue) in manifest.cues {
            let resonance_content::sound::Definition::Effect { file } =
                snapshot.capture_resource(&cue)?
            else {
                anyhow::bail!("menu cue {name} must be an effect");
            };
            let mut read = |path: &str, limit| snapshot.read(path, limit);
            let loaded = Definition::read(&file, &mut read)?.prepare_in(
                Some(reverbs),
                &mut read,
                &mut samples,
            )?;
            let render = |volume, pan| -> Result<Vec<sequence::BusFrame>> {
                let synth = Synthesizer::default();
                let stream = Stream::in_synthesizer(loaded.clone(), &synth)?;
                let control = LiveControls {
                    volume,
                    pan,
                    ..Default::default()
                };
                stream.set_shared_controls([control; CONTROLS_PER_BLOCK])?;
                let mut output = Vec::new();
                loop {
                    synth.advance()?;
                    let Some(frame) = stream.shared_frame() else {
                        synth.advance()?;
                        assert!(stream.shared_frame().is_none(), "{name} restarted");
                        return Ok(output);
                    };
                    output.push(frame);
                    assert_eq!(
                        stream.submitted_until(),
                        output.len() as u64,
                        "{name} output fence"
                    );
                    ensure!(
                        output.len() <= 60 * SOURCE_RATE as usize,
                        "{name} did not finish"
                    );
                }
            };
            let energy = |pcm: &[sequence::BusFrame], channel: usize| -> f64 {
                pcm.iter()
                    .map(|frame| f64::from(frame[0][channel]).powi(2))
                    .sum()
            };
            let mut studio = Studio::new(loaded.reverbs())?;
            studio.set_group_volume(0.)?;
            studio.play(loaded.clone())?;
            for _ in 0..320 {
                assert_eq!(studio.next_frame(Err)?, [0; 2], "{name} mute");
            }
            studio.set_group_volume(1.)?;
            assert!(
                (0..3200).any(|_| studio.next_frame(Err).unwrap() != [0; 2]),
                "{name} did not resume after the group gain changed"
            );
            let baseline = render(1., None)?;
            // Compare the entire mixed cue to an independent streaming decode
            // of the mono FLAC at the mixer's rate.
            let mut reference =
                Prepared::new(fs::File::open(root.join(file))?)?.start(SOURCE_RATE)?;
            for frame in &baseline {
                let expected = reference
                    .next_frame()?
                    .context("cue outlasted its recording")?;
                assert_eq!(frame[0], expected.map(|v| v.round() as i32), "{name} PCM");
            }
            assert!(reference.next_frame()?.is_none(), "{name} ended early");
            let total = energy(&baseline, 0) + energy(&baseline, 1);
            assert!(total > 0., "{name} must be audible");
            for (volume, pan) in [(0., None), (0.5, None), (1., Some(0)), (1., Some(127))] {
                let actual = render(volume, pan)?;
                assert_eq!(
                    actual.len(),
                    baseline.len(),
                    "{name} controls changed completion"
                );
                let left = energy(&actual, 0);
                let right = energy(&actual, 1);
                match pan {
                    Some(0) => assert!(left > 8. * right, "{name} must pan left"),
                    Some(127) => assert!(right > 8. * left, "{name} must pan right"),
                    _ if volume == 0. => assert!(
                        actual.iter().all(|frame| *frame == [[0; 2]; 3]),
                        "{name} mute"
                    ),
                    _ => assert!(
                        (0.01..0.8).contains(&((left + right) / total)),
                        "{name} half volume must attenuate without muting"
                    ),
                }
            }
        }
        Ok(())
    }

    #[test]
    fn title_session_mixes_native_startup_and_overlapping_cues() -> Result<()> {
        use super::fixtures::{DRY, TestPcm, test_music, tone};
        use resonance_audio::cue;
        let music = test_music();
        // Distinct, unsaturated signals make every overlapping contribution observable.
        let names = ["early", "middle", "late"];
        let cues = names
            .into_iter()
            .zip([(2000, 1600), (-1400, 3600), (3000, 4800)])
            .enumerate()
            .map(|(id, (name, (amplitude, length)))| {
                Ok((
                    name.to_owned(),
                    tone(id as u16, amplitude, length, false, 1)?,
                ))
            })
            .collect::<Result<_>>()?;
        let assets = playback::test_assets(
            music,
            cue::Bank {
                sample_rate: resonance_audio::SOURCE_RATE,
                reverbs: DRY,
                cues,
            },
        );
        const FRAMES: usize = 6400;
        let render = |names: &[&str]| -> Result<Vec<f32>> {
            let (audio, control) = assets.clone().session(false);
            let (mixer, mut output) = resonance_audio::playback::Offline::new();
            let source = audio.decoder();
            let sink = mixer.play(false, move || Ok(Box::new(source)))?;
            for name in names {
                control.play(name)?;
            }
            let pcm = output.samples(FRAMES * 2);
            assert_eq!(sink.rendered_frames(), FRAMES as u64);
            assert_eq!(control.rendered_frames(), FRAMES as u64);
            control.check()?;
            Ok(pcm)
        };
        let music = render(&[])?;
        let isolated = names
            .map(|name| render(&[name]))
            .into_iter()
            .collect::<Result<Vec<_>>>()?;
        let mixed = render(&names)?;
        assert_eq!(&music[..2], &[0.; 2]);
        assert!(music.iter().all(|sample| sample.is_finite()));
        assert!(music[640] > 0. && music[640] < music[3200]);
        assert!(music[3200] < music[(FRAMES - 1) * 2]);
        let contributions: Vec<Vec<f32>> = isolated
            .iter()
            .map(|solo| {
                solo.iter()
                    .zip(&music)
                    .map(|(solo, music)| solo - music)
                    .collect()
            })
            .collect();
        assert!(
            contributions
                .iter()
                .all(|cue| cue.iter().any(|value| value.abs() > 0.005))
        );
        assert!(
            (0..FRAMES * 2).any(|i| contributions.iter().all(|cue| cue[i].abs() > 1. / 32768.)),
            "fixture never exercised simultaneous overlap"
        );
        for (i, actual) in mixed.iter().enumerate() {
            let expected = music[i] + contributions.iter().map(|cue| cue[i]).sum::<f32>();
            // Only floating-point addition order differs: all effects are dry and no bus clips.
            assert!(
                (actual - expected).abs() <= 4. * f32::EPSILON,
                "sample {i}: {actual} != {expected}"
            );
        }
        assert_eq!(
            &mixed[(FRAMES - 160) * 2..],
            &music[(FRAMES - 160) * 2..],
            "completed cues still contributed output"
        );
        Ok(())
    }

    #[test]
    #[ignore = "requires imported Steam title music; no audio device"]
    fn title_music_plays_to_the_end_of_the_recording() -> Result<()> {
        let root = crate::test_support::asset_root();
        let mut snapshot = resonance_content::library::Library::open(&root, &[])?.snapshot();
        let startup = snapshot.document_arc::<startup::Definition>(startup::PATH)?;
        let music = snapshot.capture_resource(&startup.music)?;
        let song = resonance_content::music::capture(&mut snapshot, &music.file, &|| false)?;
        let source = resonance_audio::recording::Prepared::from_source(song)?;
        assert!(source.repeat().is_none());
        let second = u64::from(resonance_audio::SOURCE_RATE);
        let end = (u64::from(source.frames()) * second).div_ceil(u64::from(source.sample_rate()));
        let title = Recording::capture(&mut snapshot, &music.file, &|| false)?;
        let mut music = MusicFrames::start(&title, SHORT_LEAD_MS)?;
        let mut audible_near_end = false;
        for frame in 0..end {
            let sample = music.next_frame()?;
            if frame + second >= end {
                audible_near_end |= sample != [0.; 2];
            }
        }
        assert!(audible_near_end, "title ended early");
        for _ in 0..second {
            assert_eq!(music.next_frame()?, [0.; 2], "title restarted");
        }
        Ok(())
    }

    #[test]
    fn silent_startup_requires_a_muted_output_endpoint() {
        let app = App::new();
        assert!(validate_startup(&app, true, false).is_err());
        assert!(validate_startup(&app, true, true).is_ok());
    }
}
