//! One Bevy session source combines music and a persistent cue studio.
use super::{Feedback, MusicFrames, Recording, SHORT_LEAD_MS};
use anyhow::{Context as ContextExt, Result};
use bevy::prelude::*;
use resonance_audio::playback::{ChannelCount, Decodable, SampleRate, Source};
use resonance_audio::{
    BLOCK_FRAMES,
    cue::{Bank, Studio},
    effect::Prepared as LoadedProgram,
};
use resonance_content::diagnostics::Diagnostics;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU32, Ordering},
    mpsc::{self, Receiver, SyncSender},
};
#[cfg(test)]
use std::{fs, path::Path};

#[derive(Clone)]
pub(crate) struct PlaybackAssets {
    music: Option<Arc<Recording>>,
    cues: Option<Arc<Bank>>,
    diagnostics: Diagnostics,
}

#[cfg(test)]
pub(super) fn test_assets(music: Arc<Recording>, cues: Bank) -> PlaybackAssets {
    PlaybackAssets {
        music: Some(music),
        cues: Some(Arc::new(cues)),
        diagnostics: Diagnostics::new(true),
    }
}

impl PlaybackAssets {
    #[cfg(test)]
    pub(crate) fn cue_only(&self) -> Self {
        Self {
            music: None,
            ..self.clone()
        }
    }

    #[cfg(test)]
    pub fn load(root: &Path, diagnostics: Diagnostics) -> Result<Self> {
        Self::load_in(
            &resonance_content::library::Library::open(root, &[])?,
            diagnostics,
        )
    }

    pub fn load_in(
        library: &resonance_content::library::Library,
        diagnostics: Diagnostics,
    ) -> Result<Self> {
        let mut snapshot = library.snapshot();
        let definition = snapshot.document_arc::<resonance_content::startup::Definition>(
            resonance_content::startup::PATH,
        )?;
        Self::capture(&mut snapshot, &definition, diagnostics, &|| false)
    }

    pub(crate) fn capture(
        snapshot: &mut resonance_content::library::Snapshot,
        definition: &resonance_content::startup::Definition,
        diagnostics: Diagnostics,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Self> {
        use anyhow::ensure;
        use resonance_content::{sound, startup};
        ensure!(!cancelled(), "title audio preparation cancelled");
        let music = snapshot.capture_resource(&definition.music)?;
        let music = Some(Recording::capture(snapshot, &music.file, cancelled)?);
        let bank = snapshot
            .document::<startup::Cues>(&definition.cues)?
            .clone();
        ensure!(
            bank.version == startup::VERSION && !bank.cues.is_empty() && bank.cues.len() <= 1024,
            "invalid title cue bank"
        );
        for required in ["navigate", "confirm", "back", "error"] {
            ensure!(
                bank.cues.contains_key(required),
                "missing required menu cue {required}"
            );
        }
        let reverbs = match bank.reverbs {
            Some(reverbs) => reverbs,
            None => resonance_content::field_audio::mix::Mix::read(snapshot)?.field_reverbs(),
        };
        for parameters in reverbs {
            resonance_audio::reverb::validate_parameters(parameters)?;
        }
        let mut samples = resonance_audio::package::SampleCache::default();
        let mut cues = std::collections::BTreeMap::new();
        for (name, key) in bank.cues {
            ensure!(!cancelled(), "title audio preparation cancelled");
            ensure!(
                !name.is_empty() && name.len() <= 128,
                "invalid title cue name"
            );
            let definition = snapshot.capture_resource(&key)?;
            definition.require(sound::Role::Effect)?;
            let sound::Definition::Effect { file } = definition else {
                unreachable!()
            };
            let loaded = capture_program(snapshot, &file, reverbs, &mut samples, cancelled)
                .with_context(|| format!("title cue {name}: {key}"))?;
            ensure!(
                loaded.reverbs() == reverbs,
                "cue uses a different effects studio"
            );
            cues.insert(name, loaded);
        }
        ensure!(!cancelled(), "title audio preparation cancelled");
        Ok(Self {
            music,
            cues: Some(Arc::new(Bank {
                sample_rate: resonance_audio::SOURCE_RATE,
                reverbs,
                cues,
            })),
            diagnostics,
        })
    }

    pub fn is_empty(&self) -> bool {
        self.music.is_none() && self.cues.is_none()
    }

    pub fn session(self, full_intro: bool) -> (GameAudio, SoundControl) {
        let (send, receive) = mpsc::sync_channel(64);
        // Publish music/effects levels and stereo together for each synthesis block.
        let feedback = Arc::new(Feedback {
            state: AtomicU32::new(0x1_7f7f),
            ..Default::default()
        });
        let control = SoundControl {
            cues: self.cues.clone(),
            send,
            feedback: feedback.clone(),
            diagnostics: self.diagnostics.clone(),
        };
        let audio = GameAudio {
            assets: self,
            master_lead_ms: if full_intro { 1200 } else { SHORT_LEAD_MS },
            requests: Arc::new(Mutex::new(Some(receive))),
            feedback,
        };
        (audio, control)
    }
}

fn capture_program(
    snapshot: &mut resonance_content::library::Snapshot,
    path: &str,
    reverbs: [[f32; 5]; 2],
    samples: &mut resonance_audio::package::SampleCache,
    cancelled: &impl Fn() -> bool,
) -> Result<Arc<LoadedProgram>> {
    anyhow::ensure!(!cancelled(), "title audio preparation cancelled");
    let definition = resonance_audio::effect::Definition::read(path, &mut |path, limit| {
        snapshot.read(path, limit)
    })?;
    let environment = definition.reverbs().is_none().then_some(reverbs);
    let loaded = definition
        .prepare_in(
            environment,
            &mut |path, limit| {
                anyhow::ensure!(!cancelled(), "title audio preparation cancelled");
                snapshot.read(path, limit)
            },
            samples,
        )
        .with_context(|| format!("prepare title program {path}"))?;
    Ok(Arc::new(loaded))
}

#[derive(Clone)]
pub(crate) struct SoundControl {
    cues: Option<Arc<Bank>>,
    send: SyncSender<Arc<LoadedProgram>>,
    feedback: Arc<Feedback<AtomicU32>>,
    diagnostics: Diagnostics,
}

impl SoundControl {
    /// Future requests use the new cues. The decoder keeps the playing music
    /// and any cue programs already queued or sounding.
    pub(crate) fn select_cues(&mut self, assets: &PlaybackAssets) {
        self.cues.clone_from(&assets.cues);
    }

    pub fn settings(&self, music: u8, effects: u8, stereo: bool) {
        self.feedback.state.store(
            u32::from(music.min(127))
                | (u32::from(effects.min(127)) << 8)
                | (u32::from(stereo) << 16),
            Ordering::Relaxed,
        );
    }

    pub fn play(&self, name: &str) -> Result<()> {
        let result = (|| {
            let bank = self.cues.as_ref().context("missing cooked cue package")?;
            let cue = bank
                .cues
                .get(name)
                .with_context(|| format!("unknown sound cue {name}"))?;
            self.send
                .try_send(cue.clone())
                .context("cue request queue is full or stopped")
        })();
        if let Err(error) = result {
            self.diagnostics
                .report("title cue request", error)
                .inspect_err(|error| {
                    store_error(&self.feedback.error, error);
                })?;
        }
        Ok(())
    }
    pub fn check(&self) -> Result<()> {
        if let Some(error) = self
            .feedback
            .error
            .lock()
            .map_err(|_| anyhow::anyhow!("title audio error lock poisoned"))?
            .take()
        {
            anyhow::bail!("title audio failed: {error}");
        }
        Ok(())
    }
    pub fn rendered_frames(&self) -> u64 {
        self.feedback.rendered.load(Ordering::Relaxed)
    }
}

/// A session owns one consumer. Start a fresh session when replaying assets.
#[derive(Asset, TypePath, Clone)]
pub(crate) struct GameAudio {
    assets: PlaybackAssets,
    master_lead_ms: u16,
    requests: Arc<Mutex<Option<Receiver<Arc<LoadedProgram>>>>>,
    feedback: Arc<Feedback<AtomicU32>>,
}

pub(crate) struct GameFrames {
    music: Option<MusicFrames>,
    studio: Option<Studio>,
    cue_fade: resonance_audio::volume::ControlFade,
    requests: Option<Receiver<Arc<LoadedProgram>>>,
    feedback: Arc<Feedback<AtomicU32>>,
    stereo: bool,
    frame: u64,
    channel: usize,
    samples: [f32; 2],
    active: bool,
    diagnostics: Diagnostics,
}

fn store_error(slot: &Mutex<Option<String>>, error: &anyhow::Error) {
    if let Ok(mut slot) = slot.lock() {
        slot.get_or_insert_with(|| format!("{error:#}"));
    }
}

impl GameFrames {
    fn start(audio: &GameAudio) -> Self {
        let mut frames = Self {
            music: None,
            studio: None,
            cue_fade: {
                let mut fade = resonance_audio::volume::ControlFade::new(0., 1., 2000).unwrap();
                for _ in 0..audio.master_lead_ms / 5 {
                    fade.advance_block();
                }
                fade
            },
            requests: None,
            feedback: audio.feedback.clone(),
            stereo: true,
            frame: 0,
            channel: 0,
            samples: [0.; 2],
            active: false,
            diagnostics: audio.assets.diagnostics.clone(),
        };
        if let Err(error) = frames.initialize(audio) {
            store_error(&frames.feedback.error, &error);
        }
        frames
    }

    fn initialize(&mut self, audio: &GameAudio) -> Result<()> {
        let requests = audio
            .requests
            .lock()
            .map_err(|_| anyhow::anyhow!("cue consumer lock poisoned"))
            .and_then(|mut requests| {
                requests
                    .take()
                    .context("audio session already has a consumer")
            });
        let Some(requests) = self.diagnostics.attempt("title audio session", requests)? else {
            return Ok(());
        };
        self.requests = Some(requests);
        if let Some(music) = &audio.assets.music {
            self.music = self.diagnostics.attempt(
                "title music initialization",
                MusicFrames::start(music, audio.master_lead_ms),
            )?;
        }
        if let Some(bank) = &audio.assets.cues {
            self.studio = self
                .diagnostics
                .attempt("title cue initialization", Studio::new(bank.reverbs))?;
        }
        self.active = true;
        Ok(())
    }

    pub fn stop(&mut self) {
        self.active = false;
        self.requests.take();
        self.music.take();
        self.studio.take();
    }

    fn next_frame(&mut self) -> Result<[f32; 2]> {
        if self.frame.is_multiple_of(BLOCK_FRAMES as u64) {
            let settings = self.feedback.state.load(Ordering::Relaxed);
            let music_level = (settings & 0xff) as usize;
            let effects_level = ((settings >> 8) & 0xff) as f32 / 127.;
            self.stereo = settings & 0x1_0000 != 0;
            if let Some(music) = &mut self.music {
                music.level = music.gains[music_level];
                music.mono = !self.stereo;
            }
            if let Some(studio) = &mut self.studio {
                studio.set_group_volume(self.cue_fade.value() * effects_level)?;
            }
            self.cue_fade.advance_block();
            for cue in self.requests.iter().flat_map(|r| r.try_iter()) {
                let result = self
                    .studio
                    .as_mut()
                    .context("cue request without a studio")
                    .and_then(|studio| studio.play(cue));
                if let Err(error) = result {
                    self.diagnostics.report("title cue playback", error)?;
                }
            }
        }
        let mut output = [0.; 2];
        if let Some(music) = &mut self.music {
            match music.next_frame() {
                Ok(frame) => output = frame,
                Err(error) => {
                    self.music = None;
                    self.diagnostics.report("title music playback", error)?;
                }
            }
        }
        if let Some(studio) = &mut self.studio {
            let frame =
                studio.next_frame(|error| self.diagnostics.report("title cue playback", error))?;
            for (output, value) in output.iter_mut().zip(frame) {
                *output += f32::from(value) / 32768.0;
            }
        }
        if !self.stereo {
            output = [(output[0] + output[1]) * 0.5; 2];
        }
        Ok(output)
    }
}

impl Iterator for GameFrames {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        if !self.active {
            return None;
        }
        if self.channel == 0 {
            self.samples = match self.next_frame() {
                Ok(samples) => samples,
                Err(error) => {
                    store_error(&self.feedback.error, &error);
                    self.stop();
                    return None;
                }
            };
        }
        let sample = self.samples[self.channel];
        self.channel = (self.channel + 1) % 2;
        if self.channel == 0 {
            self.frame += 1;
            self.feedback.rendered.store(self.frame, Ordering::Relaxed);
        }
        Some(sample)
    }
}

impl Source for GameFrames {
    fn channels(&self) -> ChannelCount {
        ChannelCount::new(2).unwrap()
    }
    fn sample_rate(&self) -> SampleRate {
        SampleRate::new(resonance_audio::SOURCE_RATE).unwrap()
    }
}

impl Decodable for GameAudio {
    type Decoder = GameFrames;
    fn decoder(&self) -> Self::Decoder {
        GameFrames::start(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[path = "named_tests.rs"]
    mod named;
    use crate::audio::fixtures::{DRY, Package, TestPcm, broken_score, program};
    use resonance_audio::SOURCE_RATE;
    use resonance_content::{
        field_audio::mix::{Mix, PATH as MIX},
        startup,
    };
    use serde_json::json;

    const MENU: &str = "audio/menu.jsonc";
    const CUE: &str = "audio/sounds/test/cue/recipe.jsonc";
    const BACK: &str = "audio/sounds/test/back/recipe.jsonc";

    fn disk_assets() -> Result<Package> {
        use resonance_audio::data::{Command, Interpolation};
        let root = Package::base()?;
        root.mono("sample.flac", &[1000; 16], SOURCE_RATE)?;
        let mut cue = program("sample.flac");
        cue.programs.insert(
            1,
            vec![
                Command::Interpolation {
                    mode: Interpolation::Direct,
                    coefficients: 0,
                },
                Command::StartSample { sample: 1 },
                Command::End,
            ],
        );
        cue.reverbs = Some(DRY);
        let linear = cue.tables.mix.volume[..128].to_vec();
        root.save(
            MIX,
            &Mix::from_native(linear.clone(), linear, None, DRY, DRY)?,
        )?;
        root.save(resonance_audio::effect::recipe::TABLES, &cue.tables)?;
        for name in ["cue", "back"] {
            root.effect(&format!("audio/sounds/test/{name}"), &cue)?;
        }
        let cue = "audio/sounds/test/cue";
        root.save(
            MENU,
            &startup::Cues::<&str> {
                version: startup::VERSION,
                reverbs: Some(DRY),
                cues: [
                    ("navigate", cue),
                    ("confirm", cue),
                    ("back", "audio/sounds/test/back"),
                    ("error", cue),
                ]
                .into_iter()
                .map(|(name, key)| (name.to_owned(), key))
                .collect(),
            },
        )?;
        root.stereo("music.flac", 16, SOURCE_RATE, [4000, -2000], Some(0..16))?;
        root.save(
            "audio/music/test/title/music.jsonc",
            &json!({"file":"music.flac"}),
        )?;
        // Valid field owners need no scene bytes during audio-only preparation.
        for name in ["day", "night"] {
            let field = format!("fields/test/{name}");
            root.save(
                &format!("{field}/field.jsonc"),
                &json!({
                    "script":format!("{field}/scenario.sym"), "scene":format!("{field}/scene.glb"),
                    "actors":format!("{field}/actors.jsonc")
                }),
            )?;
        }
        root.save(
            startup::PATH,
            &startup::Definition {
                day_field: resonance_content::field::document::Key::new("fields/test/day")?,
                night_field: resonance_content::field::document::Key::new("fields/test/night")?,
                artwork: Vec::new(),
                music: resonance_content::music::Key::new("audio/music/test/title")?,
                cues: MENU.into(),
                alternate_opening: None,
            },
        )?;
        Ok(root)
    }

    impl Package {
        fn title(&self) -> Result<PlaybackAssets> {
            PlaybackAssets::load(self.path(), Diagnostics::new(true))
        }

        fn stereo(
            &self,
            name: &str,
            frames: usize,
            rate: u32,
            pcm: [i16; 2],
            repeat: Option<std::ops::Range<u32>>,
        ) -> Result<()> {
            let bytes = resonance_formats::flac::encode(2, rate, &pcm.repeat(frames), repeat)?;
            self.write(name, &bytes)
        }
    }

    impl PlaybackAssets {
        fn render_cue(&self, name: &str, delay: usize, count: usize) -> Result<Vec<f32>> {
            let (audio, control) = self.cue_only().session(false);
            control.settings(127, 127, true);
            let mut source = audio.decoder();
            source.expect_output(delay, [0.; 2]);
            control.play(name)?;
            let samples = source.samples(count);
            control.check()?;
            Ok(samples)
        }
        fn navigate(&self) -> Result<Vec<f32>> {
            self.render_cue("navigate", 0, 640)
        }
    }

    fn assets(diagnostics: Diagnostics) -> Result<PlaybackAssets> {
        let mut assets = PlaybackAssets::load(disk_assets()?.path(), diagnostics)?;
        assets.music = None;
        Ok(assets)
    }

    fn navigation_after(frames: usize) -> Result<Vec<f32>> {
        let samples = assets(Diagnostics::new(true))?.render_cue("navigate", frames, 640)?;
        assert!(samples.iter().any(|sample| *sample > 0.));
        assert!(samples[600..].iter().all(|sample| *sample == 0.));
        Ok(samples)
    }

    #[test]
    fn menu_inherits_the_shared_mix_and_can_override_its_acoustics() -> Result<()> {
        let root = disk_assets()?;
        let reverbs = [[0.5, 0.5, 3., 0.5, 0.]; 2];
        let linear: Vec<_> = (0..128).map(|v| v as f32 / 127.).collect();
        let mix = Mix::from_native(
            linear.clone(),
            linear,
            None,
            reverbs,
            [[0.5, 0.5, 2., 0.5, 0.]; 2],
        )?;
        root.save(MIX, &mix)?;
        for path in [CUE, BACK] {
            let mut program: serde_json::Value = root.read(path)?;
            program.as_object_mut().unwrap().remove("reverbs");
            root.save(path, &program)?;
        }
        let mut cues: startup::Cues = root.read(MENU)?;
        for (selection, expected) in [
            (None, reverbs),
            (Some(mix.battle_reverbs()), mix.battle_reverbs()),
        ] {
            cues.reverbs = selection;
            root.save(MENU, &cues)?;
            assert_eq!(root.title()?.cues.unwrap().reverbs, expected);
        }
        Ok(())
    }

    #[test]
    fn menu_cues_accept_stereo_wave_replacements_and_finish() -> Result<()> {
        let root = disk_assets()?;
        root.stereo("replacement.flac", 480, 48000, [12000, -6000], None)?;
        root.save(CUE, &json!({"kind":"wave", "audio":"replacement.flac"}))?;
        let samples = root.title()?.render_cue("navigate", 37, 1600)?;
        assert!(samples.chunks_exact(2).any(|s| s[0] > 0. && s[1] < 0.));
        assert!(samples[1400..].iter().all(|sample| *sample == 0.));
        Ok(())
    }

    #[test]
    fn broken_music_or_cue_keeps_healthy_cues_unless_paranoid() -> Result<()> {
        // The retained page of truncated music fails after 4000 frames.
        for (delay, message) in [(0, "instruction budget"), (4000, "music PCM page")] {
            let expected = navigation_after(delay)?;
            for paranoid in [false, true] {
                let diagnostics = Diagnostics::new(paranoid);
                let mut assets = assets(diagnostics.clone())?;
                if delay == 0 {
                    let bank = Arc::get_mut(assets.cues.as_mut().unwrap()).unwrap();
                    bank.cues.insert("broken".into(), broken_score(2, DRY)?);
                } else {
                    let (music, file) = Recording::test(&vec![[0; 2]; 8000], None)?;
                    file.set_len(0)?;
                    assets.music = Some(music);
                }
                let (audio, control) = assets.session(false);
                let mut source = audio.decoder();
                source.expect_output(delay, [0.; 2]);
                if delay == 0 {
                    control.play("broken")?;
                }
                control.play("navigate")?;
                if paranoid {
                    assert_eq!(source.next(), None);
                    assert!(control.check().unwrap_err().to_string().contains(message));
                } else {
                    assert_eq!(source.samples(expected.len()), expected, "{message}");
                }
                control
                    .check()
                    .context("unexpected or repeated playback failure")?;
                assert_eq!(diagnostics.entries().len(), 1);
                assert_eq!(diagnostics.entries()[0].occurrences, 1);
            }
        }
        Ok(())
    }

    #[test]
    fn request_and_duplicate_consumer_failures_follow_the_session_policy() -> Result<()> {
        let expected = navigation_after(0)?;
        for paranoid in [false, true] {
            let diagnostics = Diagnostics::new(paranoid);
            let (audio, control) = assets(diagnostics.clone())?.session(false);
            let mut source = audio.decoder();
            assert_eq!(control.play("missing").is_err(), paranoid);
            assert_eq!(control.check().is_err(), paranoid);
            control.play("navigate")?;
            assert_eq!(source.samples(expected.len()), expected);
            control.check()?;
            assert!(diagnostics.has_errors());
            assert_eq!(audio.decoder().next(), None);
            assert_eq!(control.check().is_err(), paranoid);
        }
        Ok(())
    }

    #[test]
    fn cue_requests_follow_source_blocks_and_stop_with_the_consumer() -> Result<()> {
        let expected = navigation_after(0)?;
        let (audio, control) = assets(Diagnostics::new(true))?.session(false);
        let mut source = audio.decoder();
        control.play("navigate")?;
        assert_eq!(source.samples(6), expected[..6]);
        assert_eq!(control.rendered_frames(), 3);
        control.play("navigate")?;
        assert_eq!(source.samples(314), expected[6..320]);
        assert_eq!(control.rendered_frames(), 160);
        let second = source.samples(320);
        assert!(
            second.iter().zip(&expected[320..]).any(|(a, b)| a > b),
            "queued cue did not start at the next source block"
        );
        assert_eq!(control.rendered_frames(), 320);
        assert!(control.play("missing").is_err());
        source.stop();
        assert!(source.next().is_none());
        assert!(control.play("navigate").is_err());
        Ok(())
    }
}
