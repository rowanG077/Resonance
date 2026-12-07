//! One Bevy session source combines music and a persistent cue studio.
use super::{Feedback, Recording, SHORT_LEAD_MS};
use anyhow::{Context as ContextExt, Result};
use bevy::prelude::*;
use resonance_audio::playback::{Decodable, Source};
use resonance_audio::{
    BLOCK_FRAMES, CONTROL_FRAMES, CONTROLS_PER_BLOCK, cue::Studio,
    effect::Prepared as LoadedProgram, recording::Player, volume::Startup,
};
use resonance_content::diagnostics::Diagnostics;
#[cfg(test)]
use resonance_content::observe;
use resonance_content::requirements;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU32, Ordering},
    mpsc::{self, Receiver, SyncSender},
};
#[cfg(test)]
use std::{fs, path::Path};

type Cues = std::collections::BTreeMap<String, Arc<LoadedProgram>>;
#[derive(Clone)]
pub(crate) struct PlaybackAssets {
    music: Option<Arc<Recording>>,
    cues: Arc<Cues>,
    reverbs: [[f32; 5]; 2],
    diagnostics: Diagnostics,
}

impl PlaybackAssets {
    #[cfg(test)]
    pub(super) fn test(music: Arc<Recording>, cues: Cues) -> Self {
        Self {
            music: Some(music),
            cues: Arc::new(cues),
            reverbs: super::fixtures::DRY,
            diagnostics: Diagnostics::new(true),
        }
    }

    #[cfg(test)]
    pub(crate) fn cue_count(&self) -> usize {
        self.cues.len()
    }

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
        requirements!("invalid title cue bank" =>
            bank.version == startup::VERSION, !bank.cues.is_empty(), bank.cues.len() <= 1024
        );
        for required in ["navigate", "confirm", "back", "error"] {
            ensure!(
                bank.cues.contains_key(required),
                "missing required menu cue {required}"
            );
        }
        let reverbs = match bank.reverbs {
            Some(reverbs) => reverbs.into(),
            None => resonance_content::field_audio::mix::Mix::read(snapshot)?.field_reverbs(),
        };
        for parameters in reverbs {
            resonance_audio::reverb::validate_parameters(parameters)?;
        }
        let mut samples = resonance_audio::package::SampleCache::default();
        let mut cues = std::collections::BTreeMap::new();
        for (name, key) in bank.cues {
            requirements! {
                "title audio preparation cancelled" => !cancelled();
                "invalid title cue name" => !name.is_empty(), name.len() <= 128;
            }
            let definition = snapshot.capture_resource(&key)?;
            sound::Role::Effect.require(&definition)?;
            let environment = definition.reverbs().is_none().then_some(reverbs);
            let loaded = definition
                .prepare_in(
                    environment,
                    &mut |path, limit| {
                        ensure!(!cancelled(), "title audio preparation cancelled");
                        snapshot.read(path, limit)
                    },
                    &mut samples,
                )
                .with_context(|| format!("title cue {name}: {key}"))?;
            requirements!("cue uses a different effects studio" => loaded.reverbs()==reverbs);
            cues.insert(name, Arc::new(loaded));
        }
        ensure!(!cancelled(), "title audio preparation cancelled");
        Ok(Self {
            music,
            cues: Arc::new(cues),
            reverbs,
            diagnostics,
        })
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

#[derive(Clone)]
pub(crate) struct SoundControl {
    cues: Arc<Cues>,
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
            let cue = self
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
    music: Option<(Player, [f32; 128])>,
    block: [[f32; 2]; BLOCK_FRAMES],
    studio: Option<Studio>,
    fade: Startup,
    requests: Option<Receiver<Arc<LoadedProgram>>>,
    feedback: Arc<Feedback<AtomicU32>>,
    stereo: bool,
    frame: u64,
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
            block: [[0.; 2]; BLOCK_FRAMES],
            fade: Startup::new(2000, 100, audio.master_lead_ms).expect("block-aligned title lead"),
            requests: None,
            feedback: audio.feedback.clone(),
            stereo: true,
            frame: 0,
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
        if let Some(music) = &audio.assets.music {
            self.music = self.diagnostics.attempt(
                "title music initialization",
                music.start().map(|player| (player, music.gains)),
            )?;
        }
        self.studio = self.diagnostics.attempt(
            "title cue initialization",
            Studio::new(audio.assets.reverbs),
        )?;
        self.requests = Some(requests);
        Ok(())
    }

    pub fn stop(&mut self) {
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
            if let Some(studio) = &mut self.studio {
                studio.set_group_volume(self.fade.master() * effects_level)?;
            }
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
            // Cues and recording share one master. Only the recording also
            // follows the sequence fade and quantizes before the final mix.
            self.block.fill([0.; 2]);
            let gains: [f32; CONTROLS_PER_BLOCK] = std::array::from_fn(|i| {
                self.fade.value_at(self.frame + (i * CONTROL_FRAMES) as u64)
            });
            if let Some((music, levels)) = &mut self.music {
                let result = music.block(&mut self.block, |mut pcm, quantum| {
                    if !self.stereo {
                        pcm = [(pcm[0] + pcm[1]) * 0.5; 2];
                    }
                    let gain = gains[quantum] * levels[music_level];
                    pcm.map(|value| f32::from((value * gain) as i16) / 32768.)
                });
                if let Err(error) = result {
                    self.block.fill([0.; 2]);
                    self.music = None;
                    self.diagnostics.report("title music playback", error)?;
                }
            }
        }
        let mut output = self.block[self.frame as usize % BLOCK_FRAMES];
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
    type Item = [f32; 2];
    fn next(&mut self) -> Option<Self::Item> {
        self.requests.as_ref()?;
        let samples = self
            .next_frame()
            .inspect_err(|error| {
                store_error(&self.feedback.error, error);
                self.stop();
            })
            .ok()?;
        self.frame += 1;
        self.feedback.rendered.store(self.frame, Ordering::Relaxed);
        Some(samples)
    }
}

impl Source for GameFrames {}

impl Decodable for GameAudio {
    type Decoder = GameFrames;
    fn decoder(&self) -> Self::Decoder {
        GameFrames::start(self)
    }
}

#[cfg(test)]
impl Recording {
    /// Exercise the title mixer with an empty cue bus.
    pub(super) fn test_playback(self: &Arc<Self>) -> GameFrames {
        PlaybackAssets::test(self.clone(), Cues::new())
            .session(false)
            .0
            .decoder()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[path = "named_tests.rs"]
    mod named;
    use crate::audio::fixtures::{DRY, Overlay, TestPcm, broken_score, program};
    use resonance_audio::SOURCE_RATE;
    use resonance_content::{
        field_audio::mix::{Mix, PATH as MIX},
        startup,
    };
    use serde_json::json;

    const MENU: &str = "audio/menu.jsonc";
    const CUE: &str = "audio/sounds/test/cue/sound.jsonc";
    const BACK: &str = "audio/sounds/test/back/sound.jsonc";

    fn disk_assets() -> Result<Overlay> {
        use resonance_audio::{
            data::Command,
            fixtures::{DIRECT, START_SAMPLE},
        };
        let root = Overlay::base()?;
        root.mono("sample.flac", &[1000; 16], SOURCE_RATE)?;
        let mut cue = program("sample.flac");
        cue.programs.insert(
            1,
            resonance_audio::effect::recipe::ProgramSource::Inline(vec![
                DIRECT,
                START_SAMPLE,
                Command::End,
            ]),
        );
        cue.reverbs = Some(DRY.into());
        root.audio_tables(DRY, DRY)?;
        for name in ["cue", "back"] {
            root.effect(&format!("audio/sounds/test/{name}"), &cue)?;
        }
        let cue = "audio/sounds/test/cue";
        root.save(
            MENU,
            &startup::Cues::<&str> {
                version: startup::VERSION,
                reverbs: Some(DRY.into()),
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

    impl Overlay {
        fn title(&self) -> Result<PlaybackAssets> {
            PlaybackAssets::load(&self.path(), Diagnostics::new(true))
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
        let mut assets = PlaybackAssets::load(&disk_assets()?.path(), diagnostics)?;
        assets.music = None;
        Ok(assets)
    }

    fn navigation_after(frames: usize) -> Result<Vec<f32>> {
        let samples = assets(Diagnostics::new(true))?.render_cue("navigate", frames, 640)?;
        assert!(samples.iter().any(|sample| *sample > 0.));
        assert!(samples[600..].iter().all(|sample| *sample == 0.));
        Ok(samples)
    }

    resonance_content::scenarios! {
        setup { let root = disk_assets()?; }
        menu_inherits_the_shared_mix_and_can_override_its_acoustics {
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
                cues.reverbs = selection.map(Into::into);
                root.save(MENU, &cues)?;
                assert_eq!(root.title()?.reverbs, expected);
            }
        }

        menu_cues_accept_stereo_wave_replacements_and_finish {
            root.stereo("replacement.flac", 480, 48000, [12000, -6000], None)?;
            root.save(CUE, &json!({"kind":"effect", "file":"replacement.flac"}))?;
            let samples = root.title()?.render_cue("navigate", 37, 1600)?;
            assert!(samples.chunks_exact(2).any(|s| s[0] > 0. && s[1] < 0.));
            assert!(samples[1400..].iter().all(|sample| *sample == 0.));
        }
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
                    Arc::make_mut(&mut assets.cues).insert("broken".into(), broken_score(2, DRY)?);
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

    resonance_content::scenarios! {
        setup { let expected = navigation_after(0)?; }
        request_and_duplicate_consumer_failures_follow_the_session_policy {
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
        }

        cue_requests_follow_source_blocks_and_stop_with_the_consumer {
            let (audio, control) = assets(Diagnostics::new(true))?.session(false);
            let mut source = audio.decoder();
            control.play("navigate")?;
            observe!(source.samples(6) => expected[..6], control.rendered_frames() => 3);
            control.play("navigate")?;
            observe!(source.samples(314) => expected[6..320], control.rendered_frames() => 160);
            let second = source.samples(320);
            assert!(
                second.iter().zip(&expected[320..]).any(|(a, b)| a > b),
                "queued cue did not start at the next source block"
            );
            observe!(control.rendered_frames() => 320, control.play("missing").is_err());
            source.stop();
            assert!(source.next().is_none());
            assert!(control.play("navigate").is_err());
        }
    }
}
