//! Battle cue adapter on the existing field mixer and audible-frame feedback.
//! Owns voice priority, replacement, and completion independently of gameplay.
use super::*;
#[path = "battle_audio/gains.rs"]
mod gains;
#[cfg(test)]
#[path = "battle_audio/named_tests.rs"]
mod named_tests;
#[path = "battle_audio/pcm.rs"]
mod pcm;
use resonance_battle::{ActionId, ActorId, ActorSet, Cue, Sound, VoicePriority, VoiceTiming};
use resonance_content::battle_audio::document::SceneMix;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct VoiceId(u64);
use resonance_content::diagnostics::Diagnostics;

#[cfg(test)]
const DEFAULT_EFFECT_SPATIAL: [f32; 5] = [320., 5., 64., 0., 127.];
#[cfg(test)]
const DEFAULT_VOICE_SPATIAL: [f32; 5] = [320., 5., 64., 24., 104.];

#[derive(Clone)]
pub(crate) struct Assets {
    diagnostics: Diagnostics,
    mixer: Arc<super::Assets>,
    sounds: resonance_content::resources::Catalogue<resonance_content::sound::Definition>,
    effect_spatial: [f32; 5],
    voice_spatial: [f32; 5],
    scene_mix: Option<SceneMix>,
}
impl Assets {
    pub(crate) fn capture_named(
        catalogue: &resonance_content::battle_audio::document::Catalogue,
        selected: &resonance_content::battle_audio::Selection,
        snapshot: &mut resonance_content::library::Snapshot,
        diagnostics: Diagnostics,
        cache: &mut Cache,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Arc<Self>> {
        ensure!(!cancelled(), "battle audio preparation cancelled");
        let resolved = catalogue.select(selected, snapshot)?;
        let mixer = cache.capture_resolved(
            &catalogue.audio,
            resolved,
            snapshot,
            diagnostics.clone(),
            cancelled,
        )?;
        ensure!(!cancelled(), "battle audio preparation cancelled");
        Ok(Arc::new(Self {
            diagnostics,
            mixer,
            sounds: catalogue.sounds.clone(),
            effect_spatial: catalogue.definition.effect_spatial,
            voice_spatial: catalogue.definition.voice_spatial,
            scene_mix: catalogue.definition.scene_mix,
        }))
    }

    /// The two dubs share an authored hold table. Use the same prepared
    /// recording that the defeated actor's contact cue will play.
    pub(crate) fn install_defeat_voice_clocks(
        &self,
        prepared: &mut resonance_game::battle::encounter::Prepared,
    ) {
        let Some(audio) = &prepared.feedback.contact_audio else {
            return;
        };
        prepared.core.extend_enemy_defeat_holds(|actor| {
            let line = audio.actors.get(actor.index())?.voices.defeat?;
            let source = self.sound(line).ok()?;
            let clip = source.clip().filter(|clip| !clip.pcm.is_empty())?;
            Some(clip.duration_ticks())
        });
    }

    pub(crate) fn recording(
        &self,
        key: &resonance_content::music::Key,
    ) -> Result<&crate::audio::Recording> {
        self.mixer
            .named_recordings
            .get(key)
            .map(Arc::as_ref)
            .with_context(|| format!("unprepared battle music {key}"))
    }

    fn sound(&self, sound: Sound) -> Result<Source> {
        match sound {
            Sound::Named(handle) => {
                let (key, _) = self.sounds.entry(handle as usize)?;
                self.mixer
                    .named_sounds
                    .get(key)
                    .cloned()
                    .with_context(|| format!("sound {key} is not prepared"))
            }
            Sound::Cue(index) => Ok(Source::Score(
                self.mixer
                    .native_sound(i16::try_from(index)?)
                    .with_context(|| format!("unprepared battle sound {index}"))?
                    .clone(),
            )),
            Sound::Stream(index) => Ok(Source::Stream(
                self.mixer
                    .native_voice(u32::from(index))
                    .with_context(|| format!("unprepared battle stream {index}"))?
                    .clone(),
            )),
        }
    }
}

use super::PreparedSound as Source;
#[derive(Clone, Copy)]
pub(crate) struct Settings {
    pub music: u8,
    pub effects: u8,
    pub battle_effects: u8,
    pub voice: u8,
    pub stereo: bool,
}
use resonance_content::menu_data::CustomizeSettings;
impl From<&CustomizeSettings> for Settings {
    fn from(settings: &CustomizeSettings) -> Self {
        Self {
            music: settings.volumes.music,
            effects: settings.volumes.effects,
            battle_effects: settings.volumes.battle_effects,
            voice: if settings.battle_voiceover {
                settings.volumes.battle_voice
            } else {
                0
            },
            stereo: settings.stereo,
        }
    }
}
impl Settings {
    fn validate(self) -> Result<()> {
        ensure!(
            [self.music, self.effects, self.battle_effects, self.voice]
                .iter()
                .all(|&v| v < 128),
            "invalid battle volume setting"
        );
        Ok(())
    }
}

/// Preview audio has the same cue handling as combat but its own source.
/// Dropping the sink cuts off just this performance, including any voice tails.
#[derive(Default)]
pub(crate) struct Preview {
    assets: Option<Arc<Assets>>,
    playing: Option<Box<(Playback, crate::audio_output::Sink)>>,
}

impl Preview {
    pub(crate) fn prepare(
        common: &resonance_game::battle::encounter::Common,
        selected: &resonance_content::battle_audio::Selection,
        cache: &mut Cache,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Self> {
        let files = &common.files;
        let mut snapshot = files
            .library()
            .context("missing preview library")?
            .snapshot_with(files)?;
        let assets = Assets::capture_named(
            &common.audio,
            selected,
            &mut snapshot,
            files.diagnostics().clone(),
            cache,
            cancelled,
        )?;
        Ok(Self {
            assets: Some(assets),
            playing: None,
        })
    }

    pub(crate) fn start(
        &mut self,
        mixer: &crate::audio_output::OutputMixer,
        settings: &CustomizeSettings,
    ) -> Result<()> {
        if self.playing.is_none()
            && let Some(assets) = &self.assets
        {
            let (source, mut control) = assets.mixer.clone().session();
            let playback = Playback::begin(&mut control, assets.clone(), settings.into(), None)?;
            let sink = mixer
                .0
                .play(false, move || Ok(Box::new(source.decoder())))?;
            self.playing = Some(Box::new((playback, crate::audio_output::Sink(sink))));
        }
        Ok(())
    }

    pub(crate) fn stop(&mut self) {
        self.playing = None;
    }

    pub(crate) fn dispatch(
        &mut self,
        frame: &resonance_battle::BattleFrame,
        transform: Mat4,
        size: Vec2,
    ) -> Result<()> {
        let Some((playback, sink)) = self.playing.as_deref_mut() else {
            return Ok(());
        };
        playback.control.acknowledge_frames(sink.0.audible_frames());
        playback.dispatch(&frame.cues, |p| {
            let x = transform.transform_point3(Vec3::from_array(p)).x;
            Some(640. * (0.5 + x / size.x).clamp(0., 1.))
        })?;
        playback.started_lines.clear();
        Ok(())
    }
}

/// Insert this resource while battle owns the shared mixer. Existing live and
/// device-free sinks both acknowledge completion through field_audio::acknowledge.
#[derive(Resource)]
pub(crate) struct Playback {
    control: Control,
    assets: Arc<Assets>,
    voices: Vec<PlayingVoice>,
    started_lines: Vec<(VoiceId, Sound)>,
    pending_voices: Vec<VoiceRequest>,
    voice_streams_paused: bool,
    scene_owners: ActorSet,
    next_voice: u64,
    handoff: Handoff,
}
#[derive(Clone, Copy)]
struct VoiceRequest {
    actor: ActorId,
    action: Option<ActionId>,
    priority: VoicePriority,
    sound: Sound,
    position: [f32; 3],
    centered: bool,
    timing: VoiceTiming,
}

impl VoiceRequest {
    fn playback_priority(self) -> VoicePriority {
        match self.priority {
            VoicePriority::AfterSpeech => VoicePriority::Announcement,
            priority => priority,
        }
    }
}

const ARTE_GRACE_FRAMES: u64 = RATE as u64 / 5; // 200 ms, about 12 battle ticks

struct ArteCall {
    action: ActionId,
    delayed: bool,
    remaining: Arc<AtomicU64>,
}

struct PlayingVoice {
    actor: ActorId,
    playback: VoiceId,
    priority: VoicePriority,
    arte: Option<ArteCall>,
    complete: Arc<AtomicBool>,
}

impl Playback {
    /// Report each admitted take once, newest first. A channel can be replaced
    /// again in the same visit, and queued calls may select a different take.
    pub(crate) fn take_started_lines(&mut self) -> impl Iterator<Item = (VoiceId, &sound::Key)> {
        let assets = &self.assets;
        self.started_lines
            .drain(..)
            .rev()
            .filter_map(move |(id, sound)| {
                let key = match sound {
                    Sound::Named(handle) => &assets.sounds.entry(handle as usize).ok()?.0,
                    Sound::Stream(index) => assets.mixer.bindings.voices.find(index.into())?,
                    Sound::Cue(index) => assets.mixer.bindings.sounds.find(index.into())?,
                };
                Some((id, key))
            })
    }

    pub(crate) fn line_playing(&self, id: VoiceId) -> bool {
        self.voices
            .iter()
            .any(|voice| voice.playback == id && !voice.complete.load(Ordering::Acquire))
    }

    pub(crate) fn native_music(&self, original: u16) -> Result<resonance_content::music::Key> {
        self.assets
            .mixer
            .bindings
            .music
            .target(u32::from(original))
            .cloned()
    }

    pub(crate) fn busy_voices(&self) -> resonance_battle::ActorSet {
        let mut busy = resonance_battle::ActorSet::default();
        for voice in &self.voices {
            if voice.priority >= VoicePriority::Announcement
                && !voice.complete.load(Ordering::Acquire)
            {
                busy.insert(voice.actor);
            }
        }
        busy
    }

    /// Idle-only cast responses also wait for reactions, chants and queued speech.
    pub(crate) fn occupied_voices(&self) -> resonance_battle::ActorSet {
        let mut occupied = resonance_battle::ActorSet::default();
        for voice in &self.voices {
            if !voice.complete.load(Ordering::Acquire) {
                occupied.insert(voice.actor);
            }
        }
        for voice in &self.pending_voices {
            occupied.insert(voice.actor);
        }
        occupied
    }
}
#[derive(Clone)]
enum Handoff {
    Beginning {
        settings: Settings,
        music: Option<resonance_content::music::Key>,
    },
    Active,
    Ending {
        resume_field: bool,
    },
}
// Diagnostic correlation only. IDs count attempts, not queue order; failed sends
// leave gaps. The mixer receive records define the actual application ordinal.
static NEXT_COMMAND_ID: AtomicU64 = AtomicU64::new(1);

impl Control {
    pub(crate) fn battle_entry(&self) -> Result<()> {
        let index = resonance_content::field_audio::ServiceCue::BattleEntry as i16;
        self.diagnostics.attempt(
            "battle entry sound",
            (|| {
                if self.in_field {
                    self.send(AudioCommand::Sound {
                        id: index,
                        pan: 64,
                        volume: 127,
                        slot: None,
                    })
                } else {
                    self.enqueue_battle(Command::Sound {
                        category: EffectCategory::Battle,
                        binding: Sound::Cue(index as u16),
                        score: self
                            .assets
                            .native_sound(index)
                            .context("battle entry sound was not prepared with the field")?
                            .clone(),
                        x: None,
                        priority: 1,
                    })
                }
            })(),
        )?;
        Ok(())
    }

    fn enqueue_battle(&self, command: Command) -> Result<()> {
        let command_id = NEXT_COMMAND_ID.fetch_add(1, Ordering::Relaxed);
        debug!(
            command_id,
            audible_frame = self.rendered_frames(),
            ?command,
            "Battle audio enqueue attempt"
        );
        let result = self.enqueue(Message::Battle(command_id, command));
        debug!(
            command_id,
            accepted = result.is_ok(),
            "Battle audio enqueue result"
        );
        result
    }
}

impl Playback {
    pub(crate) fn begin(
        control: &mut Control,
        assets: Arc<Assets>,
        settings: Settings,
        music: Option<resonance_content::music::Key>,
    ) -> Result<Self> {
        let diagnostics = &assets.diagnostics;
        let settings = diagnostics
            .attempt(
                "battle audio settings",
                settings.validate().map(|()| settings),
            )?
            .unwrap_or(Settings {
                music: 0,
                effects: 0,
                battle_effects: 0,
                voice: 0,
                stereo: true,
            });
        if let Some(key) = &music {
            assets.recording(key)?;
        }
        let mut playback = Self {
            control: control.clone(),
            assets,
            voices: vec![],
            started_lines: vec![],
            pending_voices: vec![],
            voice_streams_paused: false,
            scene_owners: ActorSet::default(),
            next_voice: 0,
            handoff: Handoff::Beginning { settings, music },
        };
        playback.retry(control)?;
        Ok(playback)
    }
    pub(crate) fn returning(&self) -> bool {
        matches!(self.handoff, Handoff::Ending { .. })
    }
    /// Retry full queues; a stopped decoder cannot accept another handoff.
    /// True means End was admitted or abandoned and the owner can retire.
    pub(crate) fn retry(&mut self, control: &mut Control) -> Result<bool> {
        let (command, in_field) = match &self.handoff {
            Handoff::Beginning { settings, music } => (
                Command::Begin(self.assets.clone(), *settings, music.clone()),
                false,
            ),
            Handoff::Active => return Ok(false),
            // End always returns mixer ownership to the field. The argument
            // controls whether its music resumes, not where later cues route.
            Handoff::Ending { resume_field } => (Command::End(*resume_field), true),
        };
        if let Err(error) = control
            .check()
            .and_then(|()| control.enqueue_battle(command))
        {
            return control.wait_for_queue(error);
        }
        control.in_field = in_field;
        if self.returning() {
            return Ok(true);
        }
        self.handoff = Handoff::Active;
        Ok(false)
    }
    fn enqueue(&self, command: Command) -> Result<()> {
        ensure!(
            matches!(self.handoff, Handoff::Active),
            "battle audio handoff is pending"
        );
        self.control.enqueue_battle(command)
    }

    /// Follow committed reservations so cancellation and overlapping scenes use
    /// the same lifetimes as gameplay. A full queue retries on the next frame.
    pub(crate) fn update_scene_mix(&mut self, owners: impl Iterator<Item = ActorId>) -> Result<()> {
        if self.assets.scene_mix.is_none() {
            return Ok(());
        }
        let mut active = ActorSet::default();
        for owner in owners {
            active.insert(owner);
        }
        if active != self.scene_owners
            && self
                .assets
                .diagnostics
                .attempt(
                    "battle scene mix",
                    self.enqueue(Command::SceneOwners(active)),
                )?
                .is_some()
        {
            self.scene_owners = active;
        }
        Ok(())
    }
    /// Authored battle dialogue uses the existing spoken-line channel and its audible completion.
    pub(crate) fn event_audio(&self, commands: Vec<AudioCommand>) -> Result<()> {
        ensure!(
            matches!(self.handoff, Handoff::Active),
            "battle audio handoff is pending"
        );
        for command in commands {
            self.control.send(command)?;
        }
        Ok(())
    }

    pub(crate) fn dispatch(
        &mut self,
        cues: &[Cue],
        mut screen_x: impl FnMut([f32; 3]) -> Option<f32>,
    ) -> Result<()> {
        self.control.check()?;
        self.voices
            .retain(|voice| !voice.complete.load(Ordering::Acquire));
        let cancelled = |actor, action| {
            cues.iter().any(|cue| match *cue {
                Cue::Interrupted { action: owner } => owner == action,
                // A completed action has no live task left to interrupt on defeat.
                Cue::Defeated { actor: owner } => owner == actor,
                _ => false,
            })
        };
        self.pending_voices.retain(|voice| {
            !voice
                .action
                .is_some_and(|action| cancelled(voice.actor, action))
        });
        for (cue_ordinal, cue) in cues.iter().enumerate() {
            let _cue = debug_span!("battle_audio_cue", cue_ordinal).entered();
            let result = (|| -> Result<()> {
                let command = match *cue {
                    Cue::GlobalSound { sound, priority } => {
                        let Source::Score(score) = self.assets.sound(sound)? else {
                            anyhow::bail!("effect requires a cue program");
                        };
                        Command::Sound {
                            category: EffectCategory::Battle,
                            binding: sound,
                            score,
                            x: None,
                            priority,
                        }
                    }
                    Cue::Sound {
                        sound,
                        position,
                        priority,
                        ..
                    } => {
                        let Source::Score(score) = self.assets.sound(sound)? else {
                            anyhow::bail!("effect requires a cue program");
                        };
                        let x = screen_x(position);
                        spatial(x, self.assets.effect_spatial)?;
                        Command::Sound {
                            category: EffectCategory::Battle,
                            binding: sound,
                            score,
                            x,
                            priority,
                        }
                    }
                    Cue::Voice {
                        actor,
                        action,
                        priority,
                        sound,
                        position,
                        centered,
                        timing,
                    } => {
                        if action.is_some_and(|action| cancelled(actor, action)) {
                            return Ok(());
                        }
                        if timing == VoiceTiming::IfIdle
                            && (self.voices.iter().any(|playing| playing.actor == actor)
                                || self
                                    .pending_voices
                                    .iter()
                                    .any(|queued| queued.actor == actor))
                        {
                            return Ok(());
                        }
                        let voice = VoiceRequest {
                            actor,
                            action,
                            priority,
                            sound,
                            position,
                            centered,
                            timing,
                        };
                        let after_speech = priority == VoicePriority::AfterSpeech;
                        if !after_speech && self.try_play_voice(voice, false, &mut screen_x)? {
                            self.pending_voices.retain(|queued| queued.actor != actor);
                        } else if after_speech
                            || (priority == VoicePriority::Action && action.is_some())
                        {
                            self.assets.sound(sound)?;
                            // Keep the latest kill and the latest blocked arte in request order.
                            self.pending_voices.retain(|queued| {
                                queued.actor != actor || queued.priority != priority
                            });
                            self.pending_voices.push(voice);
                        }
                        return Ok(());
                    }
                    Cue::StopVoice {
                        actor,
                        max_priority,
                    } => {
                        self.pending_voices.retain(|voice| {
                            voice.actor != actor || voice.playback_priority() > max_priority
                        });
                        if let Some(index) = self.voices.iter().position(|voice| {
                            voice.actor == actor && voice.priority <= max_priority
                        }) {
                            self.enqueue(Command::Stop(self.voices[index].playback))?;
                            self.voices.remove(index);
                        }
                        return Ok(());
                    }
                    Cue::VoiceVolume { actor, percent } => Command::VoiceVolume { actor, percent },
                    _ => return Ok(()),
                };
                self.enqueue(command)
            })();
            self.assets
                .diagnostics
                .attempt("battle audio cue", result)?;
        }
        // Apply current cancellations and replacements before retrying callouts.
        let mut index = 0;
        while let Some(&voice) = self.pending_voices.get(index) {
            let result = self.try_play_voice(voice, true, &mut screen_x);
            let played = self
                .assets
                .diagnostics
                .attempt("battle audio cue", result)?;
            if played == Some(true) {
                // Starting a queued arte cancels an older kill. A newer kill waits for the arte.
                index -= self
                    .pending_voices
                    .extract_if(..index, |queued| queued.actor == voice.actor)
                    .count();
                self.pending_voices.remove(index);
            } else {
                index += 1;
            }
        }
        Ok(())
    }

    /// Return false while earlier speech still owns the actor's channel.
    fn try_play_voice(
        &mut self,
        voice: VoiceRequest,
        delayed: bool,
        screen_x: &mut impl FnMut([f32; 3]) -> Option<f32>,
    ) -> Result<bool> {
        let VoiceRequest {
            actor,
            priority,
            sound,
            position,
            centered,
            timing,
            ..
        } = voice;
        let sound = match timing {
            VoiceTiming::ShortIfDelayed(short) if delayed => short,
            _ => sound,
        };
        let source = self.assets.sound(sound)?;
        if self.voice_streams_paused
            && matches!(source, Source::Stream(_))
            && (voice.action.is_some() || priority == VoicePriority::AfterSpeech)
        {
            return Ok(false);
        }
        if self.voices.iter().any(|playing| {
            if playing.actor != actor {
                return false;
            }
            if playing.priority > priority {
                return true;
            }
            // A late opener needs the same protection from its own next
            // phrase as it gets from the next arte. On-time dialogue keeps
            // its authored transitions. Reactions still use normal priority.
            if priority == VoicePriority::Action
                && let Some(next) = voice.action
                && let Some(call) = &playing.arte
                && (call.action != next || call.delayed)
            {
                let remaining = call.remaining.load(Ordering::Relaxed);
                return (1..=ARTE_GRACE_FRAMES).contains(&remaining);
            }
            false
        }) || self
            .pending_voices
            .iter()
            .any(|voice| voice.actor == actor && voice.priority > priority)
        {
            return Ok(false);
        }
        let arte = match (&source, voice.action, priority, timing) {
            (
                Source::Stream(clip),
                Some(action),
                VoicePriority::Action,
                VoiceTiming::Immediate | VoiceTiming::ShortIfDelayed(_),
            ) => Some(ArteCall {
                action,
                delayed,
                remaining: Arc::new(AtomicU64::new(pcm::Sampler::duration(clip)?)),
            }),
            _ => None,
        };
        let x = if centered { None } else { screen_x(position) };
        spatial(x, self.assets.voice_spatial)?;
        let playback = VoiceId(self.next_voice);
        self.next_voice += 1;
        let complete = Arc::new(AtomicBool::new(false));
        self.enqueue(Command::Voice {
            actor,
            playback,
            binding: sound,
            source,
            timing,
            remaining: arte.as_ref().map(|call| call.remaining.clone()),
            x,
            complete: complete.clone(),
        })?;
        self.started_lines.push((playback, sound));
        self.voices.retain(|voice| voice.actor != actor);
        self.voices.push(PlayingVoice {
            actor,
            playback,
            priority: voice.playback_priority(),
            arte,
            complete,
        });
        Ok(true)
    }
    pub(crate) fn music(
        &self,
        track: Option<resonance_content::music::Key>,
        fade_ms: u16,
    ) -> Result<()> {
        if let Some(key) = &track {
            self.assets.recording(key)?;
        }
        self.enqueue(Command::Music(track, fade_ms))
    }

    /// Pause streamed voices while score effects and music continue on their existing mixer
    /// clocks.
    pub(crate) fn pause_voice_streams(&mut self, paused: bool) -> Result<()> {
        if self
            .assets
            .diagnostics
            .attempt(
                "battle voice stream pause",
                self.enqueue(Command::PauseVoiceStreams(paused)),
            )?
            .is_some()
        {
            self.voice_streams_paused = paused;
        }
        Ok(())
    }
    pub(crate) fn menu_cue(&self, index: u16) -> Result<()> {
        self.menu_sound(index, EffectCategory::Battle, 1)
    }
    /// System feedback takes precedence over combat effects in the shared voice pool.
    pub(crate) fn system_cue(&self, index: u16) -> Result<()> {
        self.menu_sound(index, EffectCategory::System, 0)
    }
    fn menu_sound(&self, index: u16, category: EffectCategory, priority: u8) -> Result<()> {
        self.assets.diagnostics.attempt(
            "battle menu sound",
            (|| {
                let binding = Sound::Cue(index);
                let Source::Score(score) = self.assets.sound(binding)? else {
                    anyhow::bail!("menu sound requires a score");
                };
                self.enqueue(Command::Sound {
                    category,
                    binding,
                    score,
                    x: None,
                    priority,
                })
            })(),
        )?;
        Ok(())
    }
    pub(crate) fn finish(&mut self, control: &mut Control, resume_field: bool) -> Result<bool> {
        self.pending_voices.clear();
        if resume_field && matches!(self.handoff, Handoff::Beginning { .. }) {
            // Begin never entered the queue, so the field can keep playing.
            return Ok(true);
        }
        self.handoff = Handoff::Ending { resume_field };
        self.retry(control)
    }
}

pub(super) enum Command {
    Begin(Arc<Assets>, Settings, Option<resonance_content::music::Key>),
    Sound {
        category: EffectCategory,
        binding: Sound,
        score: Arc<PreparedEffect>,
        x: Option<f32>,
        priority: u8,
    },
    Voice {
        actor: ActorId,
        playback: VoiceId,
        binding: Sound,
        source: Source,
        timing: VoiceTiming,
        remaining: Option<Arc<AtomicU64>>,
        x: Option<f32>,
        complete: Arc<AtomicBool>,
    },
    VoiceVolume {
        actor: ActorId,
        percent: u8,
    },
    SceneOwners(ActorSet),
    PauseVoiceStreams(bool),
    Stop(VoiceId),
    Music(Option<resonance_content::music::Key>, u16),
    End(bool),
}
impl std::fmt::Debug for Command {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Begin(_, settings, music) => f
                .debug_struct("Begin")
                .field("track", music)
                .field("music", &settings.music)
                .field("effects", &settings.effects)
                .field("battle_effects", &settings.battle_effects)
                .field("voice", &settings.voice)
                .field("stereo", &settings.stereo)
                .finish(),
            Self::Sound {
                category,
                binding,
                x,
                priority,
                ..
            } => f
                .debug_struct("Sound")
                .field("category", category)
                .field("binding", binding)
                .field("x", x)
                .field("priority", priority)
                .finish(),
            Self::Voice {
                actor,
                playback,
                binding,
                x,
                ..
            } => f
                .debug_struct("Voice")
                .field("actor", actor)
                .field("playback", playback)
                .field("binding", binding)
                .field("x", x)
                .finish(),
            Self::PauseVoiceStreams(paused) => {
                f.debug_tuple("PauseVoiceStreams").field(paused).finish()
            }
            Self::VoiceVolume { actor, percent } => f
                .debug_struct("VoiceVolume")
                .field("actor", actor)
                .field("percent", percent)
                .finish(),
            Self::SceneOwners(owners) => f.debug_tuple("SceneOwners").field(owners).finish(),
            Self::Stop(playback) => f.debug_tuple("Stop").field(playback).finish(),
            Self::Music(track, fade_ms) => {
                f.debug_tuple("Music").field(track).field(fade_ms).finish()
            }
            Self::End(resume) => f.debug_tuple("End").field(resume).finish(),
        }
    }
}

struct SuspendedField {
    sound_bindings: super::SoundBindings,
    assets: Arc<super::Assets>,
    music: Option<Music>,
    background_music: Option<MusicSource>,
    levels: [u8; 3],
    stereo: bool,
    reverb: [f32; 5],
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum EffectCategory {
    Battle,
    System,
}

#[allow(clippy::large_enum_variant)] // Keep score admission inline in the audio callback.
enum VoiceSource {
    Score(ScorePlayer),
    Stream {
        gain: [[f32; 2]; 3],
        lead_in: usize,
        sampler: pcm::Sampler,
        remaining: Option<Arc<AtomicU64>>,
        tail: Option<[[i16; 2]; 3]>,
    },
}
impl VoiceSource {
    fn frame(&mut self, buses: &mut BusFrame) -> bool {
        match self {
            VoiceSource::Score(player) => {
                if let Some(source) = player.frame() {
                    add(buses, source);
                    true
                } else {
                    false
                }
            }
            VoiceSource::Stream {
                gain,
                sampler,
                tail,
                ..
            } => {
                if let Some(source) = sampler.sample() {
                    *tail = Some(gains::add(buses, source, *gain));
                    true
                } else {
                    false
                }
            }
        }
    }

    fn break_stream(&mut self, synth: &Synthesizer, queued_frames: u64) {
        if let Self::Stream { tail, .. } = self
            && let Some(products) = tail.take()
        {
            synth.release(products.map(|bus| bus.map(i32::from)), queued_frames);
        }
    }
}
struct Voice {
    actor: ActorId,
    pan: u8,
    spatial_percent: u8,
    playback: VoiceId,
    source: VoiceSource,
    submitted_until: u64,
    complete: Arc<AtomicBool>,
}
impl Voice {
    fn set_volume(
        &mut self,
        mut percent: u8,
        owners: ActorSet,
        state: &Assets,
        settings: Settings,
    ) {
        // Conversation controls keep their own level under a scene.
        if let Some(mix) = state.scene_mix
            && owners != ActorSet::default()
            && !owners.contains(self.actor)
        {
            percent = percent.min(mix.other_voice_percent);
        }
        let level = |percent: u8| {
            usize::from(settings.voice) * usize::from(percent.min(100)) / 100
                * usize::from(self.spatial_percent)
                / 100
        };
        let gains = &state.mixer.voice_gains;
        let gain = gains[level(percent)];
        match &mut self.source {
            VoiceSource::Score(player) => {
                // Keep the score's authored velocity balance. The same attenuation
                // ratio ducks current and future notes, including pre-fader sends.
                let full = gains[level(100)];
                player.controls.source_volume = if full == 0. { 0. } else { gain / full };
            }
            VoiceSource::Stream {
                gain: stream_gain,
                sampler,
                ..
            } => {
                *stream_gain = gains::for_voice(gain, self.pan, sampler.channels());
            }
        }
    }

    fn submitted_until(&self) -> u64 {
        match &self.source {
            VoiceSource::Score(player) => player.stream.submitted_until(),
            VoiceSource::Stream { .. } => self.submitted_until,
        }
    }
}
pub(super) struct State {
    assets: Arc<Assets>,
    field: SuspendedField,
    settings: Settings,
    effects: Vec<ScorePlayer>,
    voices: Vec<Voice>,
    voice_volumes: [u8; 256],
    scene_owners: ActorSet,
    scene_fade: Fade,
    stop_music: bool,
    voice_streams_paused: bool,
    limiter: Option<gains::PeakLimiter>,
}
impl State {
    pub(super) fn scene_music(&self, level: u8) -> Option<(u8, Fade)> {
        let mix = self.assets.scene_mix?;
        let reduced = u16::from(level) * u16::from(mix.music_percent) / 100;
        Some((reduced as u8, self.scene_fade))
    }

    pub(super) fn limit_output(&mut self, output: &mut [f32; 2]) {
        if let Some(limiter) = &mut self.limiter {
            limiter.process(output);
        }
    }
    /// A retired decoder cannot consume either active or submitted speech.
    pub(super) fn cancel_voices(self) {
        for voice in self.voices {
            voice.complete.store(true, Ordering::Release);
        }
    }
    pub(super) fn event_audio_levels(&self) -> [u8; 2] {
        [
            // Scripted scene cues use SE, independently of positioned combat SE.
            self.settings.effects,
            self.field.levels[2],
        ]
    }
}
impl Frames {
    pub(super) fn battle_command(&mut self, command_id: u64, command: Command) -> Result<()> {
        let _command = debug_span!("battle_audio_apply", command_id).entered();
        debug!(
            source_frame = self.frame,
            ?command,
            "Battle audio command received"
        );
        let completion = match &command {
            Command::Voice { complete, .. } => Some(complete.clone()),
            _ => None,
        };
        let result = self.apply_battle_command(command);
        debug!(source_frame = self.frame, succeeded = result.is_ok(), error = ?result.as_ref().err(),
            "Battle audio command result");
        if let Err(error) = result {
            if let Some(complete) = completion {
                complete.store(true, Ordering::Release);
            }
            return Err(error.context("battle mixer command"));
        }
        Ok(())
    }

    fn apply_battle_command(&mut self, command: Command) -> Result<()> {
        match command {
            Command::Begin(assets, settings, music) => {
                ensure!(self.battle.is_none(), "battle audio already active");
                self.initialize_studio(&assets.mixer)?;
                if let Some(music) = &mut self.music {
                    music.player.pause(true);
                }
                let field = SuspendedField {
                    sound_bindings: std::mem::take(&mut self.sound_bindings),
                    assets: self.assets.clone(),
                    music: self.music.take(),
                    background_music: self.background_music.take(),
                    levels: self.levels,
                    stereo: self.stereo,
                    reverb: self.studio.music_reverb(),
                };
                let effects = self
                    .sounds
                    .drain(..)
                    .filter_map(|mut sound| {
                        sound.battle_entry.then(|| {
                            sound.volume *= f32::from(self.levels[1]) / 127.;
                            sound
                        })
                    })
                    .collect();
                self.stop_voice()?;
                self.assets = assets.mixer.clone();
                self.levels = [settings.music, 127, 127];
                self.stereo = settings.stereo;
                self.battle = Some(State {
                    // A single recorded effect can already contain several
                    // full-level layers. Preserve the native synth-only mix.
                    limiter: assets
                        .mixer
                        .named_sounds
                        .values()
                        .filter_map(super::PreparedSound::effect)
                        .any(|sound| sound.is_recording())
                        .then(gains::PeakLimiter::default),
                    assets,
                    field,
                    settings,
                    effects,
                    voices: vec![],
                    voice_volumes: [100; 256],
                    scene_owners: ActorSet::default(),
                    scene_fade: Fade::new(0., 0., 0)?,
                    stop_music: false,
                    voice_streams_paused: false,
                });
                if let Some(music) = music {
                    self.command(AudioCommand::Named(NamedAudioCommand::Music {
                        music,
                        mode: MusicMode::Background,
                    }))?;
                }
                debug!(source_frame = self.frame, "Battle mixer ownership began");
            }
            Command::End(resume) => {
                if !resume {
                    self.background_music = None;
                    self.sound_bindings.fill(None);
                }
                if !resume && self.battle.is_none() {
                    // A cancelled pending Begin still needs to retire the field
                    // sources when its destination will not resume that field.
                    self.music = None;
                    self.sounds.clear();
                    self.stop_voice()?;
                    return Ok(());
                }
                let mut state = self.battle.take().context("battle audio is not active")?;
                self.sounds.clear();
                self.stop_voice()?;
                for voice in &mut state.voices {
                    voice.source.break_stream(
                        &self.synth,
                        voice.submitted_until.saturating_sub(self.frame),
                    );
                }
                self.initialize_studio(&state.field.assets)?;
                self.music = None;
                self.assets = state.field.assets;
                self.levels = state.field.levels;
                self.stereo = state.field.stereo;
                if resume {
                    self.music = state.field.music;
                    self.background_music = state.field.background_music;
                    self.studio.set_music_reverb(state.field.reverb)?;
                    if let Some(music) = &mut self.music {
                        music.player.pause(false);
                    }
                    self.sound_bindings = state.field.sound_bindings;
                    for (slot, binding) in self.sound_bindings.clone().into_iter().enumerate() {
                        if let Some(cue) = binding {
                            let result = self.start_sound(cue, Some(slot as u8), false);
                            self.assets
                                .diagnostics
                                .attempt("replay field sound", result)?;
                        }
                    }
                }
                debug!(
                    source_frame = self.frame,
                    resume, "Battle mixer ownership ended"
                );
            }
            Command::Music(track, fade) => {
                let state = self.battle.as_ref().context("battle audio is not active")?;
                if let Some(key) = &track {
                    state.assets.recording(key)?;
                    if self.music.as_ref().is_some_and(|music| &music.key == key)
                        && !state.stop_music
                    {
                        return Ok(());
                    }
                    self.command(AudioCommand::Named(NamedAudioCommand::Music {
                        music: key.clone(),
                        mode: MusicMode::Background,
                    }))?;
                    self.music.as_mut().unwrap().fade = Fade::new(0., 1., u64::from(fade))?;
                } else if let Some(music) = &mut self.music {
                    let current = music.fade.with_ceiling(self.levels[0]);
                    music.fade = Fade::new(current.value(), 0., u64::from(fade))?;
                }
                self.battle.as_mut().unwrap().stop_music = track.is_none();
            }
            Command::Sound {
                category,
                binding,
                score,
                x,
                priority,
            } => {
                let state = self.battle.as_mut().context("battle audio is not active")?;
                let (pan, percent) = spatial(x, state.assets.effect_spatial)?;
                let pan = score.initial_pan(pan);
                let volume = if x.is_some() {
                    state.settings.battle_effects
                } else {
                    state.settings.effects
                };
                let mut player = ScorePlayer::new(score, &self.synth)?;
                player.controls.pan = Some(pan);
                // Battle importance is lower-first; native allocation is higher-first.
                // System feedback takes precedence within the sound-effect budget.
                player.controls.priority = Some(match category {
                    EffectCategory::Battle => u16::from(u8::MAX - priority),
                    EffectCategory::System => u16::from(u8::MAX) + 1,
                });
                // Cue volume is a note input, so authored pre-fader reverb
                // follows the same level as the direct sound.
                player.controls.sound_velocity =
                    Some((u16::from(volume) * u16::from(percent) / 100) as u8);
                state.effects.push(player);
                debug!(
                    source_frame = self.frame,
                    ?binding,
                    ?category,
                    pan,
                    level = u16::from(volume) * u16::from(percent) / 100,
                    priority,
                    "Battle sound command applied"
                );
            }
            Command::Voice {
                actor,
                playback,
                binding,
                source,
                timing,
                remaining,
                x,
                complete,
            } => {
                let state = self.battle.as_mut().context("battle audio is not active")?;
                let (pan, percent) = spatial(x, state.assets.voice_spatial)?;
                let pan = match &source {
                    Source::Score(score) => score.initial_pan(pan),
                    Source::Stream(_) => pan,
                };
                let level = (u16::from(state.settings.voice) * u16::from(percent) / 100) as u8;
                let source = match source {
                    Source::Score(score) => {
                        let mut player = ScorePlayer::new(score, &self.synth)?;
                        player.controls.sound_velocity = Some(level);
                        player.controls.pan = Some(pan);
                        // Spoken cues share the synth pool with combat effects.
                        player.controls.priority = Some(u16::from(u8::MAX) + 2);
                        VoiceSource::Score(player)
                    }
                    Source::Stream(clip) => {
                        let ticks = match timing {
                            VoiceTiming::Immediate
                            | VoiceTiming::IfIdle
                            | VoiceTiming::ShortIfDelayed(_) => 0,
                            VoiceTiming::Victory => 18,
                            VoiceTiming::EnemyDefeat { final_enemy } => {
                                // A cry during combat starts sooner than the final enemy's line.
                                if final_enemy { 25 } else { 18 }
                            }
                        };
                        let lead_in = ticks * u64::from(RATE) * UPDATE_RATE_DENOMINATOR
                            / UPDATE_RATE_NUMERATOR;
                        let sampler = pcm::Sampler::new(clip)?;
                        VoiceSource::Stream {
                            gain: [[0.; 2]; 3],
                            lead_in: lead_in as usize,
                            sampler,
                            remaining,
                            tail: None,
                        }
                    }
                };
                if let Some(index) = state.voices.iter().position(|voice| voice.actor == actor) {
                    state.stop_voice(index, &self.synth, self.frame, &self.completions)?;
                }
                let mut voice = Voice {
                    actor,
                    pan,
                    spatial_percent: percent,
                    playback,
                    source,
                    submitted_until: 0,
                    complete,
                };
                voice.set_volume(
                    state.voice_volumes[actor.index()],
                    state.scene_owners,
                    &state.assets,
                    state.settings,
                );
                state.voices.push(voice);
                debug!(
                    source_frame = self.frame,
                    actor = actor.index(),
                    ?playback,
                    ?binding,
                    level,
                    pan,
                    "Battle voice command applied"
                );
            }
            Command::VoiceVolume { actor, percent } => {
                let state = self.battle.as_mut().context("battle audio is not active")?;
                state.voice_volumes[actor.index()] = percent.min(100);
                for voice in state.voices.iter_mut().filter(|voice| voice.actor == actor) {
                    voice.set_volume(percent, state.scene_owners, &state.assets, state.settings);
                }
            }
            Command::SceneOwners(owners) => {
                let state = self.battle.as_mut().context("battle audio is not active")?;
                let mix = state.assets.scene_mix.context("missing battle scene mix")?;
                let active = owners != ActorSet::default();
                if active != (state.scene_owners != ActorSet::default()) {
                    state.scene_fade = Fade::new(
                        state.scene_fade.value(),
                        if active { 1. } else { 0. },
                        u64::from(mix.fade_ms),
                    )?;
                }
                state.scene_owners = owners;
                for voice in &mut state.voices {
                    voice.set_volume(
                        state.voice_volumes[voice.actor.index()],
                        owners,
                        &state.assets,
                        state.settings,
                    );
                }
            }
            Command::PauseVoiceStreams(paused) => {
                let state = self.battle.as_mut().context("battle audio is not active")?;
                if state.voice_streams_paused != paused {
                    state.voice_streams_paused = paused;
                    debug!(source_frame = self.frame, paused, "Battle streams paused");
                }
            }
            Command::Stop(playback) => {
                let state = self.battle.as_mut().context("battle audio is not active")?;
                if let Some(index) = state.voices.iter().position(|v| v.playback == playback) {
                    state.stop_voice(index, &self.synth, self.frame, &self.completions)?;
                    debug!(
                        source_frame = self.frame,
                        ?playback,
                        "Battle voice stop applied"
                    );
                } else {
                    debug!(
                        source_frame = self.frame,
                        ?playback,
                        "Battle voice stop absent"
                    );
                }
            }
        }
        Ok(())
    }
}
impl State {
    fn stop_voice(
        &mut self,
        index: usize,
        synth: &Synthesizer,
        frame: u64,
        completions: &Completions,
    ) -> Result<()> {
        let mut voice = self.voices.remove(index);
        let submitted_until = voice.submitted_until();
        voice
            .source
            .break_stream(synth, submitted_until.saturating_sub(frame));
        complete(
            completions,
            frame.max(submitted_until),
            voice.complete,
            &self.assets.diagnostics,
        )
    }

    /// Prepare only the PCM that this mixer block will actually submit.
    pub(super) fn prepare_stream_block(
        &mut self,
        block: &mut [BusFrame; BLOCK_FRAMES],
        start: u64,
        synth: &Synthesizer,
    ) {
        for voice in &mut self.voices {
            if self.voice_streams_paused {
                // Decide at the queue boundary, so a cancelled pause never
                // adds a release fade on top of resumed PCM.
                voice.source.break_stream(synth, 0);
            } else if let VoiceSource::Stream { lead_in, .. } = &mut voice.source {
                let skip = (*lead_in).min(block.len());
                *lead_in -= skip;
                for (offset, buses) in block.iter_mut().enumerate().skip(skip) {
                    if !voice.source.frame(buses) {
                        break;
                    }
                    voice.submitted_until = start + offset as u64 + 1;
                }
                // Only count PCM committed to a block. Menu pauses and
                // audio-device acknowledgements do not advance the sampler.
                if let VoiceSource::Stream {
                    sampler,
                    remaining: Some(remaining),
                    ..
                } = &voice.source
                {
                    remaining.store(sampler.remaining(), Ordering::Relaxed);
                }
            }
        }
    }
    pub(super) fn stop_music(&self) -> bool {
        self.stop_music
    }
    pub(super) fn prepare_shared(&mut self) -> Result<()> {
        let diagnostics = &self.assets.diagnostics;
        let mut index = 0;
        while index < self.effects.len() {
            let player = &mut self.effects[index];
            player.controls.mono = !self.settings.stereo;
            if diagnostics
                .attempt(
                    "battle effect playback",
                    player.prepare_shared(|| [1.; CONTROLS_PER_BLOCK]),
                )?
                .is_some()
            {
                index += 1;
            } else {
                self.effects.remove(index);
            }
        }
        let mut index = 0;
        while index < self.voices.len() {
            let result = match &mut self.voices[index].source {
                VoiceSource::Score(player) => {
                    player.controls.mono = !self.settings.stereo;
                    player.prepare_shared(|| [1.; CONTROLS_PER_BLOCK])
                }
                VoiceSource::Stream { .. } => Ok(()),
            };
            if diagnostics
                .attempt("battle voice playback", result)?
                .is_some()
            {
                index += 1;
            } else {
                self.voices
                    .remove(index)
                    .complete
                    .store(true, Ordering::Release);
            }
        }
        Ok(())
    }
    pub(super) fn frame(
        &mut self,
        buses: &mut BusFrame,
        frame: u64,
        completions: &Completions,
    ) -> Result<()> {
        self.scene_fade.advance(1);
        let diagnostics = &self.assets.diagnostics;
        let mut index = 0;
        while index < self.effects.len() {
            if let Some(source) = self.effects[index].frame() {
                add(buses, source);
                index += 1;
            } else {
                self.effects.remove(index);
            }
        }
        let mut index = 0;
        while index < self.voices.len() {
            let submitted_until = self.voices[index].submitted_until;
            let active = match &mut self.voices[index].source {
                VoiceSource::Stream { sampler, .. } => {
                    !sampler.finished() || frame < submitted_until
                }
                source => source.frame(buses),
            };
            if active {
                index += 1;
            } else {
                debug!(source_frame = frame, actor = self.voices[index].actor.index(),
                        playback = ?self.voices[index].playback, "Battle voice source completed");
                complete(
                    completions,
                    frame,
                    self.voices.remove(index).complete,
                    diagnostics,
                )?;
            }
        }
        Ok(())
    }
}
fn complete(
    queue: &Completions,
    frame: u64,
    token: Arc<AtomicBool>,
    diagnostics: &Diagnostics,
) -> Result<()> {
    let result = (|| {
        let mut queue = queue
            .lock()
            .map_err(|_| anyhow::anyhow!("voice completion queue poisoned"))?;
        queue.push_back((frame, token.clone()));
        Ok(())
    })();
    if diagnostics
        .attempt("battle voice completion", result)?
        .is_none()
    {
        token.store(true, Ordering::Release);
    }
    Ok(())
}

fn spatial(x: Option<f32>, [origin, divisor, center, low, high]: [f32; 5]) -> Result<(u8, u8)> {
    let Some(x) = x else {
        // Sounds without a position use center pan; the configurable center applies only to
        // positioned sounds.
        return Ok((64, 100));
    };
    ensure!(x.is_finite(), "invalid battle audio screen position");
    let percent = (100 - (divisor * ((x - origin).abs() / origin)) as i32).max(90) as u8;
    Ok((
        ((x - origin) / divisor + center).clamp(low, high) as u8,
        percent,
    ))
}
fn add(target: &mut BusFrame, source: BusFrame) {
    for (out, value) in target
        .iter_mut()
        .flatten()
        .zip(source.into_iter().flatten())
    {
        *out += value;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const DRY_GAIN: [[f32; 2]; 3] = [[1.; 2], [0.; 2], [0.; 2]];

    fn mixer() -> super::super::Assets {
        let mut assets = super::super::Assets::silent(Diagnostics::new(true));
        assets.voice_gains = [1.; 128];
        assets.reverbs = [[0.5, 0.5, 1., 0.5, 0.]; 2];
        assets.prepared = true;
        assets
    }
    fn assets() -> Arc<Assets> {
        Arc::new(Assets {
            diagnostics: Diagnostics::new(true),
            mixer: Arc::new(mixer()),
            sounds: Default::default(),
            effect_spatial: [320., 5., 64., 0., 127.],
            voice_spatial: [320., 5., 64., 24., 104.],
            scene_mix: None,
        })
    }
    fn settings() -> Settings {
        Settings {
            music: 91,
            effects: 87,
            battle_effects: 73,
            voice: 65,
            stereo: false,
        }
    }

    fn voice_playback(clip: Clip, bindings: &[u16]) -> Result<(Playback, Frames, Control)> {
        let (source, mut control) = Arc::new(mixer()).session();
        let frames = source.decoder();
        let mut prepared = assets();
        let clip = Arc::new(clip);
        let mixer = Arc::get_mut(&mut Arc::get_mut(&mut prepared).unwrap().mixer).unwrap();
        for &id in bindings {
            test_insert_voice(mixer, u32::from(id), clip.clone());
        }
        let playback = Playback::begin(&mut control, prepared, settings(), None)?;
        Ok((playback, frames, control))
    }

    fn arte_callout() -> Result<(resonance_battle::Battle, Cue)> {
        use resonance_battle::{
            ActionDefinition, ActionExecution, ActionKey, AttackEvent, PreparedAttack,
            PreparedBattle, Side,
        };
        let mut attack = PreparedAttack::new(100);
        attack.events.push((
            0,
            AttackEvent::Voice {
                sound: Sound::Stream(1),
                priority: VoicePriority::Action,
            },
        ));
        let setup = resonance_battle::ActorSetup {
            techniques: vec![resonance_battle::PreparedTechnique {
                action: ActionKey(0),
                catalogue: resonance_battle::TechniqueId(1),
                player_range: [0., 120.],
                ai_range: [0., 120.],
                capabilities: Default::default(),
                element: None,
            }],
            ..Default::default()
        };
        let mut battle = PreparedBattle::new(
            vec![
                (crate::test_support::actor(Side::Party, 100, 20), setup),
                (
                    crate::test_support::actor(Side::Enemy, 100, 20),
                    Default::default(),
                ),
            ],
            vec![ActionDefinition {
                normal: None,
                tp_cost: 0,
                execution: ActionExecution::Attack(attack),
            }]
            .into(),
            1,
        )?
        .finish()?;
        let callout = request_callout(&mut battle)?;
        Ok((battle, callout))
    }

    fn request_callout(battle: &mut resonance_battle::Battle) -> Result<Cue> {
        use resonance_battle::{ActionKey, BattleInput};
        let frame = battle.step(BattleInput::from(resonance_battle::ActionRequest {
            actor: ActorId::from_index(0)?,
            target: ActorId::from_index(1)?,
            action: ActionKey(0),
        }))?;
        frame
            .cues
            .into_iter()
            .find(|cue| {
                matches!(
                    cue,
                    Cue::Voice {
                        action: Some(_),
                        ..
                    }
                )
            })
            .context("arte callout")
    }

    fn fill_command_queue(control: &Control) {
        while control.enqueue(Message::Stereo(true)).is_ok() {}
    }

    #[test]
    fn battle_handoffs_retry_full_queues_without_losing_mixer_ownership() -> Result<()> {
        for paranoid in [false, true] {
            let diagnostics = Diagnostics::new(paranoid);
            let mut field = mixer();
            field.diagnostics = diagnostics.clone();
            test_insert_music(&mut field, 0, test_music(), Some([0.5, 0.5, 1., 0.5, 0.]));
            let (source, mut control) = Arc::new(field).session();
            let mut frames = source.decoder();
            control.send(AudioCommand::Music(resonance_events::MusicCommand::Play(0)))?;
            frames.frame()?;
            let mut prepared = assets();
            let bank = Arc::get_mut(&mut prepared).unwrap();
            bank.diagnostics = diagnostics.clone();
            test_insert_music(
                Arc::get_mut(&mut bank.mixer).unwrap(),
                1,
                test_music(),
                Some([0.5, 0.5, 1., 0.5, 0.]),
            );
            test_insert_voice(
                Arc::get_mut(&mut bank.mixer).unwrap(),
                257,
                Arc::new(test_clip([12000; 3200], RATE, 1)),
            );

            fill_command_queue(&control);
            let beginning = Playback::begin(
                &mut control,
                prepared.clone(),
                settings(),
                Some(test_music_key(1)),
            );
            assert!(control.in_field);
            assert!(frames.battle.is_none());
            assert_eq!(
                frames.music.as_ref().map(|music| music.key.clone()),
                Some(test_music_key(0))
            );
            let mut playback = beginning?;
            assert!(matches!(playback.handoff, Handoff::Beginning { .. }));
            frames.frame()?;
            assert!(!playback.retry(&mut control)?);
            frames.frame()?;
            assert!(frames.battle.is_some());
            assert_eq!(
                frames.music.as_ref().map(|music| music.key.clone()),
                Some(test_music_key(1))
            );
            assert!(!control.in_field);

            fill_command_queue(&control);
            let ending = playback.finish(&mut control, true);
            assert!(!ending?);
            assert!(playback.returning());
            assert!(!control.in_field);
            assert!(frames.battle.is_some());
            frames.frame()?;
            assert!(playback.retry(&mut control)?);
            frames.frame()?;
            assert!(control.in_field);
            assert!(frames.battle.is_none());
            assert_eq!(
                frames.music.as_ref().map(|music| music.key.clone()),
                Some(test_music_key(0))
            );

            let mut next = Playback::begin(
                &mut control,
                prepared.clone(),
                settings(),
                Some(test_music_key(1)),
            )?;
            frames.frame()?;
            assert!(frames.battle.is_some());
            assert_eq!(
                frames.music.as_ref().map(|music| music.key.clone()),
                Some(test_music_key(1))
            );
            assert!(next.finish(&mut control, true)?);
            frames.frame()?;
            assert!(frames.battle.is_none());

            // Lose an actual decoder while End is waiting for its full queue.
            let cue = || Cue::Voice {
                action: None,
                actor: resonance_battle::ActorId::from_index(0).unwrap(),
                priority: VoicePriority::Action,
                sound: Sound::Stream(257),
                position: [0.; 3],
                centered: true,
                timing: Default::default(),
            };
            let mut lost = Playback::begin(
                &mut control,
                prepared.clone(),
                settings(),
                Some(test_music_key(1)),
            )?;
            lost.dispatch(&[cue()], |_| None)?;
            frames.frame()?;
            let token = lost.voices[0].complete.clone();
            assert!(!token.load(Ordering::Acquire));
            let mut queued = cue();
            let Cue::Voice { actor, .. } = &mut queued else {
                unreachable!()
            };
            *actor = ActorId::from_index(1)?;
            lost.dispatch(&[queued], |_| None)?;
            let queued_token = lost.voices[1].complete.clone();
            assert!(!queued_token.load(Ordering::Acquire));
            fill_command_queue(&control);
            let ending = lost.finish(&mut control, true);
            assert!(!ending?);
            drop(frames);
            assert!(control.check().is_err());
            let retired = lost.retry(&mut control);
            assert!(retired.is_err());
            assert!(lost.returning());
            assert!(
                !control.in_field,
                "failed End cannot transfer mixer ownership"
            );
            assert!(
                token.load(Ordering::Acquire),
                "retirement cancels the old voice"
            );
            assert!(
                queued_token.load(Ordering::Acquire),
                "retirement cancels queued speech that was never consumed"
            );
            assert!(lost.dispatch(&[], |_| None).is_err());
            assert!(Playback::begin(&mut control, prepared, settings(), None).is_err());
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires cooked Iselia fields; no window or audio device"]
    fn field_transition_waits_for_battle_audio_return() -> Result<()> {
        use crate::{loading::FieldPending, new_game};
        let root = std::env::var_os("RESONANCE_TEST_ASSETS").context("assets required")?;
        for stalled in [false, true] {
            let mut session = super::super::tests::handoff_session()?;
            session.audio = None;
            session.events_mut().world.audio_commands = vec![AudioCommand::StopSound(1)];
            let resources = session.events().resources().clone();
            let origin = session.field_key().cloned();
            let destination = resources
                .namespace()
                .map_err(anyhow::Error::msg)?
                .native_key(340)?;
            session
                .events_mut()
                .world
                .request_destination(
                    resonance_events::SceneDestination::Field {
                        field: destination.clone(),
                        position: [0.; 3],
                        heading: 0.,
                    },
                    &resources,
                )
                .map_err(anyhow::Error::msg)?;

            let mut field = mixer();
            field.diagnostics = Diagnostics::default();
            test_insert_sound(&mut field, 201, test_score());
            let (source, mut control) = Arc::new(field).session();
            let mut frames = source.decoder();
            control.send(AudioCommand::Sound {
                id: 201,
                slot: Some(1),
                pan: 64,
                volume: 127,
            })?;
            let mut prepared = assets();
            Arc::get_mut(&mut prepared).unwrap().diagnostics = Diagnostics::default();
            let mut playback = Playback::begin(&mut control, prepared, settings(), None)?;
            frames.frame()?;
            fill_command_queue(&control);
            assert!(!playback.finish(&mut control, true)?);

            let mut world = World::new();
            world.init_resource::<crate::loading::Resident>();
            world.init_resource::<bevy::asset::Assets<FieldSource>>();
            world.insert_resource(crate::test_support::run_options(Path::new(&root)));
            world.insert_resource(session);
            world.insert_resource(control);
            world.insert_resource(playback);
            new_game::transition(&mut world);
            let pending = world.resource::<FieldPending>();
            let start = std::time::Instant::now();
            while pending.is_running() {
                ensure!(start.elapsed().as_secs() < 30, "field preparation stalled");
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            if stalled {
                // The first failed finish already started the queue timeout.
                // Expire it before the retry, regardless of field load time.
                world.resource_mut::<Control>().stalled.as_mut().unwrap().1 -=
                    super::super::QUEUE_STALL;
            } else {
                // The destination is ready and queue space opens before battle retries.
                frames.frame()?;
            }
            new_game::transition(&mut world);
            let session = world.resource::<new_game::Session>();
            assert_eq!(session.field_key(), origin.as_ref());
            assert!(matches!(
                session.events().world.audio_commands.as_slice(),
                [AudioCommand::StopSound(1)]
            ));

            crate::battle::retry_audio(&mut world);
            assert!(!world.contains_resource::<Playback>());
            assert_eq!(world.contains_resource::<Control>(), !stalled);
            new_game::transition(&mut world);
            assert_eq!(
                world.resource::<new_game::Session>().field_key(),
                Some(&destination)
            );
            if !stalled {
                frames.frame()?;
                assert!(frames.battle.is_none());
                assert!(frames.sounds.is_empty());
                assert!(frames.sound_bindings.iter().all(Option::is_none));
            }
        }
        Ok(())
    }

    #[test]
    fn battle_begin_and_initial_music_need_only_one_queue_slot() -> Result<()> {
        let (source, mut control) = Arc::new(mixer()).session();
        let mut frames = source.decoder();
        let mut prepared = assets();
        test_insert_music(
            Arc::get_mut(&mut Arc::get_mut(&mut prepared).unwrap().mixer).unwrap(),
            1,
            test_music(),
            Some([0.5, 0.5, 1., 0.5, 0.]),
        );
        fill_command_queue(&control);
        frames.receive.as_ref().unwrap().try_recv()?;
        let mut playback =
            Playback::begin(&mut control, prepared, settings(), Some(test_music_key(1)))?;
        assert!(matches!(playback.handoff, Handoff::Active));
        frames.frame()?;
        assert_eq!(
            frames.music.as_ref().map(|music| music.key.clone()),
            Some(test_music_key(1))
        );
        assert!(playback.finish(&mut control, false)?);
        frames.frame()?;
        assert!(frames.battle.is_none());
        assert!(frames.background_music.is_none());
        Ok(())
    }

    #[test]
    fn ending_without_resuming_retires_field_audio_and_routes_the_next_entry_cue() -> Result<()> {
        let mut field = mixer();
        test_insert_sound(&mut field, 201, test_score());
        let (source, mut control) = Arc::new(field).session();
        let mut frames = source.decoder();
        control.send(AudioCommand::Sound {
            id: 201,
            slot: Some(1),
            volume: 127,
            pan: 64,
        })?;
        let mut playback = Playback::begin(&mut control, assets(), settings(), None)?;
        frames.frame()?;
        assert!(frames.battle.is_some());
        assert!(playback.finish(&mut control, false)?);
        frames.frame()?;
        assert!(frames.battle.is_none());
        assert!(frames.music.is_none());
        assert!(frames.sounds.is_empty());
        assert!(frames.sound_bindings.iter().all(Option::is_none));
        control.battle_entry()?;
        assert!(
            matches!(frames.receive.as_ref().unwrap().try_recv()?, Message::Script(AudioCommand::Sound { id, .. })
            if id == resonance_content::field_audio::ServiceCue::BattleEntry as i16)
        );
        let _next = Playback::begin(&mut control, assets(), settings(), None)?;
        frames.frame()?;
        assert!(frames.battle.is_some());
        Ok(())
    }

    #[test]
    fn cancelling_pending_begin_preserves_or_retires_the_field_for_its_destination() -> Result<()> {
        for resume in [true, false] {
            let diagnostics = Diagnostics::new(false);
            let mut field = mixer();
            field.diagnostics = diagnostics.clone();
            test_insert_music(&mut field, 0, test_music(), Some([0.5, 0.5, 1., 0.5, 0.]));
            test_insert_voice(&mut field, 7, Arc::new(test_clip([16384; 64], RATE, 1)));
            let (source, mut control) = Arc::new(field).session();
            let mut frames = source.decoder();
            control.send(AudioCommand::Music(resonance_events::MusicCommand::Play(0)))?;
            control.send(AudioCommand::voice(7))?;
            frames.frame()?;
            let mut prepared = assets();
            Arc::get_mut(&mut prepared).unwrap().diagnostics = diagnostics;
            fill_command_queue(&control);
            let mut playback = Playback::begin(&mut control, prepared, settings(), None)?;
            assert!(matches!(playback.handoff, Handoff::Beginning { .. }));
            assert_eq!(playback.finish(&mut control, resume)?, resume);
            assert!(control.in_field);
            frames.frame()?;
            if !resume {
                assert!(playback.returning());
                assert!(playback.retry(&mut control)?);
                frames.frame()?;
            }
            assert!(frames.battle.is_none());
            assert!(control.in_field);
            assert_eq!(
                frames.music.as_ref().map(|music| music.key.clone()),
                resume.then(|| test_music_key(0))
            );
            assert_eq!(
                frames
                    .background_music
                    .as_ref()
                    .map(|source| source.key.clone()),
                resume.then(|| test_music_key(0))
            );
            assert_eq!(frames.voice.is_some(), resume);
        }
        Ok(())
    }

    #[test]
    fn many_voice_completions_wait_for_each_consumed_frame() -> Result<()> {
        let (_source, control) = Arc::new(mixer()).session();
        let tokens: Vec<_> = (1..=96)
            .map(|frame| {
                let token = Arc::new(AtomicBool::new(false));
                complete(
                    &control.completions,
                    frame,
                    token.clone(),
                    &control.diagnostics,
                )?;
                Ok(token)
            })
            .collect::<Result<_>>()?;
        assert!(tokens.iter().all(|token| !token.load(Ordering::Acquire)));
        control.acknowledge_frames(48);
        for (index, token) in tokens.iter().enumerate() {
            assert_eq!(token.load(Ordering::Acquire), index < 48);
        }
        control.acknowledge_frames(96);
        assert!(tokens.iter().all(|token| token.load(Ordering::Acquire)));
        assert!(control.completions.lock().unwrap().is_empty());
        Ok(())
    }
    fn stream(rate: u32, samples: Vec<i16>, gain: [[f32; 2]; 3]) -> Result<VoiceSource> {
        Ok(VoiceSource::Stream {
            gain,
            lead_in: 0,
            sampler: pcm::Sampler::new(Arc::new(test_clip(samples, rate, 1)))?,
            remaining: None,
            tail: None,
        })
    }

    fn push_stream(frames: &mut Frames, playback: VoiceId, source: VoiceSource) -> Arc<AtomicBool> {
        let complete = Arc::new(AtomicBool::new(false));
        frames.battle.as_mut().unwrap().voices.push(Voice {
            actor: ActorId::from_index(0).unwrap(),
            pan: 64,
            spatial_percent: 100,
            playback,
            source,
            submitted_until: 0,
            complete: complete.clone(),
        });
        complete
    }

    #[test]
    fn streamed_battle_voices_use_prepared_attenuation_after_spatial_level() -> Result<()> {
        for channels in [1, 2] {
            for (level, volume) in [(0, 100), (32, 100), (127, 100), (127, 50)] {
                for x in [None, Some(0.), Some(320.)] {
                    let (source, _control) = Arc::new(mixer()).session();
                    let mut frames = source.decoder();
                    let mut prepared = assets();
                    let gains = std::array::from_fn(|i| (i as f32 / 127.).powi(2));
                    Arc::get_mut(&mut Arc::get_mut(&mut prepared).unwrap().mixer)
                        .unwrap()
                        .voice_gains = gains;
                    frames.apply_battle_command(Command::Begin(
                        prepared,
                        Settings {
                            voice: level,
                            stereo: true,
                            ..settings()
                        },
                        None,
                    ))?;
                    frames.apply_battle_command(Command::VoiceVolume {
                        actor: ActorId::from_index(0)?,
                        percent: volume,
                    })?;
                    frames.apply_battle_command(Command::Voice {
                        actor: ActorId::from_index(0)?,
                        playback: VoiceId(1),
                        binding: Sound::Stream(1),
                        timing: VoiceTiming::Immediate,
                        remaining: None,
                        source: Source::Stream(Arc::new(test_clip(
                            vec![16384; channels * 16],
                            RATE,
                            channels,
                        ))),
                        x,
                        complete: Arc::new(AtomicBool::new(false)),
                    })?;
                    let (pan, percent) = spatial(x, DEFAULT_VOICE_SPATIAL)?;
                    let spatial_level =
                        u16::from(level) * u16::from(volume) / 100 * u16::from(percent) / 100;
                    let amplitude = gains[usize::from(spatial_level)];
                    let mut expected = [[0; 2]; 3];
                    gains::add(
                        &mut expected,
                        [0.5; 2],
                        gains::for_voice(amplitude, pan, channels),
                    );
                    frames.frame()?;
                    assert_eq!(frames.stream_block[0], expected);
                    if level == 0 {
                        assert!(
                            frames
                                .stream_block
                                .iter()
                                .all(|frame| *frame == [[0; 2]; 3])
                        );
                    }
                }
            }
        }
        Ok(())
    }

    #[test]
    fn volume_cues_follow_the_curve_for_current_and_future_scores_and_streams() -> Result<()> {
        for channels in [0, 1, 2] {
            let (source, mut control) = Arc::new(mixer()).session();
            let mut frames = source.decoder();
            let mut prepared = assets();
            Arc::get_mut(&mut prepared).unwrap().scene_mix = Some(SceneMix {
                music_percent: 75,
                fade_ms: 750,
                other_voice_percent: 50,
            });
            let mixer = Arc::get_mut(&mut Arc::get_mut(&mut prepared).unwrap().mixer).unwrap();
            mixer.voice_gains = std::array::from_fn(|i| (i as f32 / 127.).powi(2));
            test_insert_sound(mixer, 1, test_score());
            test_insert_voice(
                mixer,
                1,
                Arc::new(test_clip(
                    vec![16384; RATE as usize * channels.max(1)],
                    RATE,
                    channels.max(1),
                )),
            );
            let actor = ActorId::from_index(0)?;
            let mut playback = Playback::begin(
                &mut control,
                prepared,
                Settings {
                    voice: 127,
                    stereo: true,
                    ..settings()
                },
                None,
            )?;
            let voice = Cue::Voice {
                action: None,
                actor,
                priority: VoicePriority::Action,
                sound: if channels == 0 {
                    Sound::Cue(1)
                } else {
                    Sound::Stream(1)
                },
                position: [0.; 3],
                centered: true,
                timing: Default::default(),
            };
            let sample = |frames: &mut Frames| -> Result<f32> {
                let mut sample = 0.;
                for _ in 0..BLOCK_FRAMES * 2 {
                    sample = frames.frame()?.unwrap()[0];
                }
                // PCM's dry bus excludes the reverb tail from earlier blocks;
                // the score fixture has no auxiliary sends.
                Ok(if channels == 0 {
                    sample
                } else {
                    frames.stream_block[0][0][0] as f32 / 32768.
                })
            };
            playback.dispatch(std::slice::from_ref(&voice), |_| None)?;
            let id = playback.voices[0].playback;
            let full = sample(&mut frames)?;
            assert!(full > 0.);
            for (percent, ratio) in [(50, (63_f32 / 127.).powi(2)), (0, 0.), (100, 1.)] {
                playback.dispatch(&[Cue::VoiceVolume { actor, percent }], |_| None)?;
                let actual = sample(&mut frames)? / full;
                assert!(
                    (actual - ratio).abs() < 0.001,
                    "channels {channels}: {actual} != {ratio}"
                );
                assert_eq!(frames.battle.as_ref().unwrap().voices[0].playback, id);
                assert!(!playback.voices[0].complete.load(Ordering::Acquire));
            }
            // A scene ducks current voices and the first notes of replacements.
            let other = ActorId::from_index(1)?;
            playback.update_scene_mix([other].into_iter())?;
            assert!((sample(&mut frames)? / full - (63_f32 / 127.).powi(2)).abs() < 0.001);
            playback.dispatch(&[Cue::VoiceVolume { actor, percent: 50 }, voice], |_| None)?;
            assert!((sample(&mut frames)? / full - (63_f32 / 127.).powi(2)).abs() < 0.001);
            playback.dispatch(
                &[Cue::VoiceVolume {
                    actor,
                    percent: 100,
                }],
                |_| None,
            )?;
            assert!((sample(&mut frames)? / full - (63_f32 / 127.).powi(2)).abs() < 0.001);
            playback.update_scene_mix([other, actor].into_iter())?;
            assert!((sample(&mut frames)? / full - 1.).abs() < 0.001);
            playback.update_scene_mix([other].into_iter())?;
            playback.dispatch(&[Cue::VoiceVolume { actor, percent: 0 }], |_| None)?;
            assert_eq!(sample(&mut frames)?, 0.);
            playback.update_scene_mix(std::iter::empty())?;
            assert_eq!(sample(&mut frames)?, 0.);
            playback.dispatch(
                &[Cue::VoiceVolume {
                    actor,
                    percent: 100,
                }],
                |_| None,
            )?;
            assert!((sample(&mut frames)? / full - 1.).abs() < 0.001);
        }
        Ok(())
    }

    #[test]
    fn chained_arte_only_waits_for_the_end_of_a_different_callout() -> Result<()> {
        let (mut battle, first) = arte_callout()?;
        for _ in 0..120 {
            battle.step(Default::default())?;
        }
        let second = request_callout(&mut battle)?;
        let (mut playback, mut frames, control) =
            voice_playback(test_clip([12000; 8000], RATE, 1), &[1])?;
        playback.dispatch(std::slice::from_ref(&first), |_| None)?;
        let original = playback.voices[0].playback;
        // A long outstanding line can still be replaced immediately.
        let next_voice = std::slice::from_ref(&second);
        playback.dispatch(next_voice, |_| None)?;
        assert_ne!(playback.voices[0].playback, original);
        for _ in 0..7000 {
            frames.frame()?;
        }
        // The same action can advance its own dialogue at the authored tick.
        let current = playback.voices[0].playback;
        playback.dispatch(next_voice, |_| None)?;
        assert_ne!(playback.voices[0].playback, current);
        for _ in 0..7000 {
            frames.frame()?;
        }
        let current = playback.voices[0].playback;
        playback.dispatch(&[first], |_| None)?;
        assert_eq!(playback.voices[0].playback, current);
        assert_eq!(playback.pending_voices.len(), 1);
        for _ in 0..1500 {
            frames.frame()?;
        }
        control.acknowledge_frames(frames.frame);
        playback.dispatch(&[], |_| None)?;
        assert_ne!(playback.voices[0].playback, current);
        assert!(playback.pending_voices.is_empty());
        Ok(())
    }

    #[test]
    fn paused_chain_preserves_the_tail_and_delayed_multi_part_call() -> Result<()> {
        let (mut battle, first) = arte_callout()?;
        for _ in 0..120 {
            battle.step(Default::default())?;
        }
        let mut second = request_callout(&mut battle)?;
        let (mut playback, mut frames, _control) =
            voice_playback(test_clip([12000; 8000], RATE, 1), &[1, 2])?;
        let assets = Arc::make_mut(&mut playback.assets);
        assets.sounds = resonance_content::resources::Catalogue::new([(
            assets.mixer.bindings.voices.target(1)?.clone(),
            resonance_content::sound::Definition::Voice {
                source: resonance_content::field_audio::speech::Source::Wave(
                    "audio/speech/test.flac".into(),
                ),
                sample_rate: None,
            },
        )])?;
        if let Cue::Voice { sound, .. } = &mut second {
            *sound = Sound::Named(0);
        }
        playback.dispatch(&[first], |_| None)?;
        for _ in 0..7000 {
            frames.frame()?;
        }
        // The menu remains open longer than the entire first recording.
        playback.pause_voice_streams(true)?;
        for _ in 0..9000 {
            frames.frame()?;
        }
        playback.pause_voice_streams(false)?;
        playback.dispatch(std::slice::from_ref(&second), |_| None)?;
        assert_eq!(playback.pending_voices.len(), 1);
        playback.pause_voice_streams(true)?;
        for _ in 0..2000 {
            frames.frame()?;
        }
        playback.dispatch(&[], |_| None)?;
        assert_eq!(playback.next_voice, 1);
        playback.pause_voice_streams(false)?;
        for _ in 0..1500 {
            frames.frame()?;
        }
        // Consumed-frame acknowledgements may lag behind submitted PCM.
        playback.pause_voice_streams(true)?;
        playback.dispatch(&[], |_| None)?;
        assert_eq!(playback.next_voice, 1);
        playback.pause_voice_streams(false)?;
        playback.dispatch(&[], |_| None)?;
        assert_eq!(playback.next_voice, 2);
        for _ in 0..7000 {
            frames.frame()?;
        }
        // A late opener must finish even when the name has the same action ID.
        let mut name = second;
        if let Cue::Voice { timing, .. } = &mut name {
            *timing = VoiceTiming::ShortIfDelayed(Sound::Stream(2));
        }
        playback.dispatch(&[name], |_| None)?;
        assert_eq!(playback.next_voice, 2);
        for _ in 0..1500 {
            frames.frame()?;
        }
        playback.dispatch(&[], |_| None)?;
        assert!(playback.pending_voices.is_empty());
        assert!(matches!(
            frames.receive.as_ref().unwrap().try_recv()?,
            Message::Battle(
                _,
                Command::Voice {
                    binding: Sound::Stream(2),
                    ..
                }
            )
        ));
        Ok(())
    }

    #[test]
    fn cast_voice_cancellation_preserves_announcements_until_explicit_stop() -> Result<()> {
        let (mut playback, mut frames, control) =
            voice_playback(test_clip([12000; 48000], RATE, 1), &[1])?;
        let actor = ActorId::from_index(0)?;
        let (_, callout) = arte_callout()?;
        let Cue::Voice { action, .. } = callout else {
            unreachable!()
        };
        let cue = |priority| Cue::Voice {
            action: if priority == VoicePriority::Action {
                action
            } else {
                None
            },
            actor,
            sound: Sound::Stream(1),
            priority,
            position: [0.; 3],
            centered: true,
            timing: Default::default(),
        };
        playback.dispatch(&[cue(VoicePriority::Announcement)], |_| None)?;
        frames.frame()?;
        let id = playback.voices[0].playback;
        playback.dispatch(
            &[cue(VoicePriority::Action), cue(VoicePriority::AfterSpeech)],
            |_| None,
        )?;
        assert_eq!(playback.pending_voices.len(), 2);
        playback.dispatch(
            &[Cue::StopVoice {
                actor,
                max_priority: VoicePriority::Action,
            }],
            |_| None,
        )?;
        frames.frame()?;
        assert!(matches!(
            playback.pending_voices.as_slice(),
            [VoiceRequest {
                priority: VoicePriority::AfterSpeech,
                ..
            }]
        ));
        assert!(playback.busy_voices().contains(actor));
        assert_eq!(frames.battle.as_ref().unwrap().voices[0].playback, id);
        playback.dispatch(
            &[Cue::StopVoice {
                actor,
                max_priority: VoicePriority::Announcement,
            }],
            |_| None,
        )?;
        frames.frame()?;
        assert!(!playback.busy_voices().contains(actor));
        assert!(frames.battle.as_ref().unwrap().voices.is_empty());
        assert!(playback.pending_voices.is_empty());
        playback.dispatch(&[cue(VoicePriority::Announcement)], |_| None)?;
        frames.frame()?;
        playback.dispatch(&[cue(VoicePriority::Action)], |_| None)?;
        for _ in 0..48_000 + 2 * BLOCK_FRAMES {
            frames.frame()?;
        }
        control.acknowledge_frames(frames.frame);
        playback.dispatch(
            &[Cue::StopVoice {
                actor,
                max_priority: VoicePriority::Action,
            }],
            |_| None,
        )?;
        assert!(playback.pending_voices.is_empty());
        assert!(playback.voices.is_empty());
        assert!(matches!(
            frames.receive.as_ref().unwrap().try_recv(),
            Err(mpsc::TryRecvError::Empty)
        ));
        Ok(())
    }

    #[test]
    fn a_blocked_arte_only_cancels_an_earlier_kill_voice_when_it_starts() -> Result<()> {
        use VoicePriority::{Action, AfterSpeech, Announcement};

        let (mut battle, callout) = arte_callout()?;
        let Cue::Voice {
            actor,
            action: Some(action),
            ..
        } = callout
        else {
            unreachable!()
        };
        let voice = |priority| Cue::Voice {
            actor,
            action: None,
            sound: Sound::Stream(1),
            priority,
            position: [0.; 3],
            centered: true,
            timing: Default::default(),
        };
        let mut cancelled = battle
            .step(resonance_battle::BattleInput {
                interrupt: vec![action],
                ..Default::default()
            })?
            .cues;
        assert!(cancelled.contains(&Cue::Interrupted { action }));
        // Semantic feedback can append a callout after an interruption in the same frame.
        cancelled.push(callout.clone());
        let kill = voice(AfterSpeech);
        for (requests, interrupt, expected) in [
            ([kill.clone(), callout.clone()], true, &[Announcement][..]),
            ([kill.clone(), callout.clone()], false, &[Action][..]),
            ([callout, kill], false, &[Action, Announcement][..]),
        ] {
            let (mut playback, mut frames, control) =
                voice_playback(test_clip([12000; 480], RATE, 1), &[1])?;
            playback.dispatch(&[voice(Announcement)], |_| None)?;
            frames.frame()?;
            let announcement = playback.voices[0].playback;
            playback.dispatch(&requests, |_| None)?;
            // A damage reaction has no arte action and cannot wait for the announcement.
            playback.dispatch(&[voice(Action)], |_| None)?;
            if interrupt {
                playback.dispatch(&cancelled, |_| None)?;
            }
            assert_eq!(playback.voices[0].playback, announcement);
            for next in expected.iter().copied().map(Some).chain([None]) {
                for _ in 0..1000 {
                    frames.frame()?;
                }
                control.acknowledge_frames(frames.frame);
                playback.dispatch(&[], |_| None)?;
                assert_eq!(playback.voices.first().map(|voice| voice.priority), next);
            }
            assert!(playback.pending_voices.is_empty());
        }
        Ok(())
    }

    #[test]
    fn scene_arbitrates_stereo_voices_and_replaces_only_after_queue_admission() -> Result<()> {
        let (source, mut control) = Arc::new(mixer()).session();
        let mut frames = source.decoder();
        let mut prepared = assets();
        test_insert_voice(
            Arc::get_mut(&mut Arc::get_mut(&mut prepared).unwrap().mixer).unwrap(),
            1,
            Arc::new(test_clip([12000, -12000].repeat(480), RATE, 2)),
        );
        assert!(
            prepared.mixer.named_recordings.is_empty()
                && prepared
                    .mixer
                    .named_sounds
                    .values()
                    .all(|source| source.effect().is_none())
        );
        let mut settings = settings();
        settings.stereo = true;
        let mut playback = Playback::begin(&mut control, prepared, settings, None)?;
        let cue = |priority| Cue::Voice {
            action: None,
            actor: ActorId::from_index(11).unwrap(),
            priority,
            sound: Sound::Stream(1),
            position: [0.; 3],
            centered: true,
            timing: Default::default(),
        };
        playback.dispatch(&[cue(VoicePriority::Announcement)], |_| None)?;
        let old = playback.voices[0].playback;
        let old_complete = playback.voices[0].complete.clone();
        let first = frames.frame()?.unwrap();
        assert!(first[0] > 0. && first[1] < 0.);
        playback.dispatch(&[cue(VoicePriority::Reaction)], |_| None)?;
        assert_eq!(playback.voices[0].playback, old);
        fill_command_queue(&control);
        assert!(
            playback
                .dispatch(&[cue(VoicePriority::Announcement)], |_| None)
                .is_err()
        );
        assert_eq!(playback.voices[0].playback, old);
        frames.frame()?;
        playback.dispatch(&[cue(VoicePriority::Announcement)], |_| None)?;
        let replacement = playback.voices[0].playback;
        let complete = playback.voices[0].complete.clone();
        assert_ne!(replacement, old);
        frames.frame()?;
        assert_eq!(frames.battle.as_ref().unwrap().voices.len(), 1);
        assert_eq!(
            frames.battle.as_ref().unwrap().voices[0].playback,
            replacement
        );
        for _ in 0..1000 {
            frames.frame()?;
        }
        assert!(frames.battle.as_ref().unwrap().voices.is_empty());
        assert!(!complete.load(Ordering::Acquire));
        control.acknowledge_frames(frames.frame);
        assert!(old_complete.load(Ordering::Acquire));
        assert!(complete.load(Ordering::Acquire));
        playback.dispatch(&[], |_| None)?;
        assert!(playback.voices.is_empty());
        playback.dispatch(&[cue(VoicePriority::Reaction)], |_| None)?;
        assert_eq!(playback.voices.len(), 1);
        // A shorter chant must yield even to a reaction, then expire.
        let mut fallback = cue(VoicePriority::Action);
        if let Cue::Voice { timing, .. } = &mut fallback {
            *timing = VoiceTiming::IfIdle;
        }
        playback.dispatch(std::slice::from_ref(&fallback), |_| None)?;
        assert_eq!(playback.voices[0].priority, VoicePriority::Reaction);
        assert!(playback.pending_voices.is_empty());
        playback.dispatch(
            &[Cue::StopVoice {
                actor: ActorId::from_index(11).unwrap(),
                max_priority: VoicePriority::Action,
            }],
            |_| None,
        )?;
        frames.frame()?;
        assert!(playback.voices.is_empty());
        assert!(frames.battle.as_ref().unwrap().voices.is_empty());
        playback.dispatch(&[fallback], |_| None)?;
        assert_eq!(playback.voices[0].priority, VoicePriority::Action);
        Ok(())
    }

    #[test]
    fn deferred_callouts_wait_for_consumption_and_retry_before_reactions() -> Result<()> {
        let (mut playback, mut frames, control) =
            voice_playback(test_clip([12000; 480], RATE, 1), &[1, 2])?;
        let (_, callout) = arte_callout()?;
        let Cue::Voice { actor, action, .. } = callout else {
            unreachable!()
        };
        let cue = |priority| Cue::Voice {
            actor,
            action: if priority == VoicePriority::Action {
                action
            } else {
                None
            },
            priority,
            sound: Sound::Stream(1),
            position: [0.; 3],
            centered: true,
            timing: Default::default(),
        };
        for fresh_priority in [VoicePriority::Action, VoicePriority::Reaction] {
            playback.dispatch(&[cue(VoicePriority::Announcement)], |_| None)?;
            frames.frame()?;
            let announcement = playback.voices[0].playback;
            let complete = playback.voices[0].complete.clone();
            playback.dispatch(&[cue(VoicePriority::Action)], |_| None)?;
            assert_eq!(playback.pending_voices.len(), 1);
            assert_eq!(playback.voices[0].playback, announcement);
            for _ in 0..1000 {
                frames.frame()?;
            }
            assert!(!complete.load(Ordering::Acquire));
            playback.dispatch(&[], |_| None)?;
            assert_eq!(playback.voices[0].playback, announcement);
            assert_eq!(playback.pending_voices.len(), 1);
            control.acknowledge_frames(frames.frame);
            fill_command_queue(&control);
            assert!(playback.dispatch(&[], |_| None).is_err());
            assert_eq!(playback.pending_voices.len(), 1);
            frames.frame()?;
            let mut fresh = cue(fresh_priority);
            if let Cue::Voice { sound, .. } = &mut fresh {
                *sound = Sound::Stream(2);
            }
            playback.dispatch(&[fresh], |_| None)?;
            let Message::Battle(_, command @ Command::Voice { .. }) =
                frames.receive.as_ref().unwrap().try_recv()?
            else {
                anyhow::bail!("expected one voice command");
            };
            let expected = if fresh_priority == VoicePriority::Action {
                2
            } else {
                1
            };
            assert!(
                matches!(command, Command::Voice { binding: Sound::Stream(id), .. } if id == expected)
            );
            assert!(matches!(
                frames.receive.as_ref().unwrap().try_recv(),
                Err(mpsc::TryRecvError::Empty)
            ));
            frames.apply_battle_command(command)?;
            assert!(playback.pending_voices.is_empty());
            assert_eq!(playback.voices.len(), 1);
            assert_eq!(playback.voices[0].priority, VoicePriority::Action);
            assert_ne!(playback.voices[0].playback, announcement);
            for _ in 0..1000 {
                frames.frame()?;
            }
            control.acknowledge_frames(frames.frame);
            playback.dispatch(&[], |_| None)?;
            assert!(playback.voices.is_empty());
        }
        Ok(())
    }

    #[test]
    fn streamed_defeat_cry_reserves_the_channel_before_it_becomes_audible() -> Result<()> {
        let actor = ActorId::from_index(0)?;
        for (final_enemy, ticks) in [(false, 18), (true, 25)] {
            let (mut playback, mut frames, _control) =
                voice_playback(test_clip([12000; 4800], RATE, 1), &[1])?;
            playback.dispatch(
                &[Cue::Voice {
                    actor,
                    action: None,
                    sound: Sound::Stream(1),
                    priority: VoicePriority::Announcement,
                    position: [0.; 3],
                    centered: true,
                    timing: VoiceTiming::EnemyDefeat { final_enemy },
                }],
                |_| None,
            )?;
            assert!(playback.busy_voices().contains(actor));
            let delay = ticks * u64::from(RATE) * UPDATE_RATE_DENOMINATOR / UPDATE_RATE_NUMERATOR;
            for _ in 0..delay {
                assert_eq!(frames.frame()?, Some([0.; 2]));
            }
            let mut audible = false;
            for _ in 0..BLOCK_FRAMES * 2 {
                audible |= frames.frame()?.context("battle audio ended")? != [0.; 2];
            }
            assert!(audible);
        }
        Ok(())
    }

    #[test]
    fn kill_voice_waits_for_earlier_speech_and_yields_to_later_speech() -> Result<()> {
        use VoicePriority::{AfterSpeech, Announcement, Conversation, Reaction};

        let actor = ActorId::from_index(0)?;
        let cue = |priority, id| Cue::Voice {
            actor,
            action: None,
            priority,
            sound: Sound::Stream(id),
            position: [0.; 3],
            centered: true,
            timing: Default::default(),
        };
        let ordinary = [cue(Reaction, 1)];
        let kill = [cue(AfterSpeech, 2)];
        // A projectile can defeat an enemy after its owner is knocked out.
        let knockout = [Cue::Defeated { actor }, cue(Announcement, 1)];
        let conversation = [cue(Conversation, 2)];
        let silent = &knockout[..1];
        for (first, second, playing, kill_waits) in [
            (ordinary.as_slice(), kill.as_slice(), Reaction, true),
            (&kill, &ordinary, Reaction, false),
            (&knockout, &kill, Announcement, true),
            (&kill, &knockout, Announcement, false),
            (&conversation, &knockout, Conversation, false),
            (silent, &kill, Reaction, true),
            (&kill, silent, Reaction, true),
        ] {
            for same_update in [false, true] {
                let (mut playback, mut frames, control) =
                    voice_playback(test_clip([12000; 480], RATE, 1), &[1, 2])?;
                playback.dispatch(&ordinary, |_| None)?;
                if same_update {
                    playback.dispatch(&[first, second].concat(), |_| None)?;
                } else {
                    playback.dispatch(first, |_| None)?;
                    playback.dispatch(second, |_| None)?;
                }
                assert_eq!(playback.voices[0].priority, playing);
                for _ in 0..1000 {
                    frames.frame()?;
                }
                control.acknowledge_frames(frames.frame);
                playback.dispatch(&[], |_| None)?;
                assert_eq!(
                    playback.voices.first().map(|voice| voice.priority),
                    kill_waits.then_some(Announcement),
                    "first {first:?}, second {second:?}, same update {same_update}"
                );
                assert!(playback.pending_voices.is_empty());
            }
        }
        Ok(())
    }

    #[test]
    fn silent_defeat_discards_callouts_even_after_the_action_completes() -> Result<()> {
        let (_, callout) = arte_callout()?;
        let Cue::Voice {
            actor,
            action: Some(action),
            ..
        } = callout
        else {
            unreachable!()
        };
        let (mut playback, mut frames, control) =
            voice_playback(test_clip([12000; 480], RATE, 1), &[1])?;
        playback.dispatch(
            &[Cue::Voice {
                actor,
                action: None,
                priority: VoicePriority::Announcement,
                sound: Sound::Stream(1),
                position: [0.; 3],
                centered: true,
                timing: Default::default(),
            }],
            |_| None,
        )?;
        frames.frame()?;
        let announcement = playback.voices[0].playback;
        playback.dispatch(std::slice::from_ref(&callout), |_| None)?;
        playback.dispatch(&[Cue::Completed { action }], |_| None)?;
        assert_eq!(playback.pending_voices.len(), 1);
        // Defeat has no recording and no live action left to interrupt. Semantic
        // feedback can also append an obsolete callout later in this same frame.
        playback.dispatch(&[Cue::Defeated { actor }, callout], |_| None)?;
        assert!(playback.pending_voices.is_empty());
        assert_eq!(playback.voices[0].playback, announcement);
        for _ in 0..1000 {
            frames.frame()?;
        }
        control.acknowledge_frames(frames.frame);
        playback.dispatch(&[], |_| None)?;
        assert!(playback.voices.is_empty());
        assert!(matches!(
            frames.receive.as_ref().unwrap().try_recv(),
            Err(mpsc::TryRecvError::Empty)
        ));
        Ok(())
    }

    #[test]
    fn completion_waits_for_consumed_pcm_including_short_and_muted_clips() -> Result<()> {
        let voice_id = VoiceId(1);
        for rate in [8000, 22050, 32000, 96000] {
            for samples in [32, 12000] {
                let mut ends = Vec::new();
                for gain in [DRY_GAIN, [[0.; 2]; 3]] {
                    let (source, control) = Arc::new(mixer()).session();
                    let mut frames = source.decoder();
                    frames.apply_battle_command(Command::Begin(assets(), settings(), None))?;
                    let token = push_stream(
                        &mut frames,
                        voice_id,
                        stream(rate, vec![10000; samples], gain)?,
                    );
                    let bound = (samples as u64 * u64::from(RATE)).div_ceil(u64::from(rate))
                        + u64::from(RATE / 50);
                    let mut last_audible = None;
                    while !frames.battle.as_ref().unwrap().voices.is_empty() {
                        assert!(frames.frame < bound, "voice did not finish");
                        if frames.frame()?.unwrap() != [0.; 2] {
                            last_audible = Some(frames.frame);
                        }
                        assert!(!token.load(Ordering::Acquire));
                    }
                    let end = frames.frame - 1;
                    if gain == DRY_GAIN {
                        assert!(last_audible.is_some_and(|last| last <= end));
                    } else {
                        assert_eq!(last_audible, None);
                    }
                    control.acknowledge_frames(end - 1);
                    assert!(!token.load(Ordering::Acquire));
                    control.acknowledge_frames(end);
                    assert!(token.load(Ordering::Acquire));
                    ends.push(end);
                }
                assert_eq!(ends[0], ends[1], "mute must not change completion");
            }
        }
        Ok(())
    }

    #[test]
    fn stopped_score_voice_waits_for_consumed_queued_pcm() -> Result<()> {
        let playback = VoiceId(1);
        let (source, control) = Arc::new(mixer()).session();
        let mut frames = source.decoder();
        frames.apply_battle_command(Command::Begin(assets(), settings(), None))?;
        let token = Arc::new(AtomicBool::new(false));
        frames.apply_battle_command(Command::Voice {
            actor: ActorId::from_index(0)?,
            playback,
            binding: Sound::Cue(1),
            timing: VoiceTiming::Immediate,
            remaining: None,
            source: Source::Score(test_score()),
            x: None,
            complete: token.clone(),
        })?;
        for _ in 0..73 {
            frames.frame()?;
        }
        frames.apply_battle_command(Command::Stop(playback))?;
        control.acknowledge_frames(73);
        assert!(!token.load(Ordering::Acquire));
        for _ in 73..160 {
            assert!(frames.frame()?.unwrap()[0] > 0.);
        }
        control.acknowledge_frames(159);
        assert!(!token.load(Ordering::Acquire));
        control.acknowledge_frames(160);
        assert!(token.load(Ordering::Acquire));
        Ok(())
    }

    #[test]
    fn pause_retains_cursor_and_filter_without_completing_the_voice() -> Result<()> {
        let voice_id = VoiceId(1);
        let (source, control) = Arc::new(mixer()).session();
        let mut frames = source.decoder();
        frames.apply_battle_command(Command::Begin(assets(), settings(), None))?;
        let samples: Vec<_> = (0..12000).map(|i| (i % 1000) as i16).collect();
        let mut reference = stream(22050, samples.clone(), DRY_GAIN)?;
        let token = push_stream(&mut frames, voice_id, stream(22050, samples, DRY_GAIN)?);
        let mut expected = [[[0; 2]; 3]; BLOCK_FRAMES];
        for bus in &mut expected {
            assert!(reference.frame(bus));
        }
        frames.frame()?;
        assert_eq!(frames.stream_block, expected);
        frames.apply_battle_command(Command::PauseVoiceStreams(true))?;
        frames.apply_battle_command(Command::PauseVoiceStreams(true))?;
        for _ in 1..480 {
            frames.frame()?;
        }
        assert_eq!(frames.stream_block, [[[0; 2]; 3]; BLOCK_FRAMES]);
        control.acknowledge_frames(frames.frame);
        assert!(!token.load(Ordering::Acquire));
        frames.apply_battle_command(Command::PauseVoiceStreams(false))?;
        frames.apply_battle_command(Command::PauseVoiceStreams(false))?;
        expected.fill([[0; 2]; 3]);
        for bus in &mut expected {
            assert!(reference.frame(bus));
        }
        frames.frame()?;
        assert_eq!(frames.stream_block, expected);
        Ok(())
    }

    #[test]
    fn pause_cancelled_before_queued_pcm_drains_matches_uninterrupted_playback() -> Result<()> {
        let voice_id = VoiceId(1);
        let (source, _control) = Arc::new(mixer()).session();
        let (reference, _reference_control) = Arc::new(mixer()).session();
        let mut frames = source.decoder();
        let mut reference = reference.decoder();
        for player in [&mut frames, &mut reference] {
            player.apply_battle_command(Command::Begin(assets(), settings(), None))?;
            push_stream(
                player,
                voice_id,
                stream(32000, vec![12000; 12000], DRY_GAIN)?,
            );
        }
        for _ in 0..73 {
            assert_eq!(frames.frame()?, reference.frame()?);
        }
        frames.apply_battle_command(Command::PauseVoiceStreams(true))?;
        for _ in 73..101 {
            assert_eq!(frames.frame()?, reference.frame()?);
        }
        frames.apply_battle_command(Command::PauseVoiceStreams(false))?;
        for _ in 101..640 {
            assert_eq!(frames.frame()?, reference.frame()?);
        }
        Ok(())
    }

    #[test]
    fn stop_pause_and_handoff_drain_submitted_pcm_before_releasing_the_tail() -> Result<()> {
        let voice_id = VoiceId(1);
        for command in [
            Command::Stop(voice_id),
            Command::PauseVoiceStreams(true),
            Command::End(false),
        ] {
            let (source, control) = Arc::new(mixer()).session();
            let mut frames = source.decoder();
            frames.apply_battle_command(Command::Begin(assets(), settings(), None))?;
            let token = push_stream(
                &mut frames,
                voice_id,
                stream(32000, vec![12000; 12000], DRY_GAIN)?,
            );
            for _ in 0..73 {
                frames.frame()?;
            }
            let submitted = frames.stream_block;
            let stopped = matches!(command, Command::Stop(_));
            let end_battle = matches!(command, Command::End(_));
            frames.apply_battle_command(command)?;
            if end_battle {
                assert!(frames.battle.is_none());
            } else if stopped {
                frames.apply_battle_command(Command::Stop(voice_id))?;
                assert!(frames.battle.as_ref().unwrap().voices.is_empty());
            } else {
                assert_eq!(frames.battle.as_ref().unwrap().voices.len(), 1);
            }
            for bus in submitted.iter().skip(73) {
                assert_eq!(frames.frame()?.unwrap(), bus[0].map(|v| v as f32 / 32768.));
            }
            control.acknowledge_frames(159);
            assert!(!token.load(Ordering::Acquire));
            control.acknowledge_frames(160);
            assert_eq!(token.load(Ordering::Acquire), stopped);
            let tail_start = frames.frame()?.unwrap();
            assert!(tail_start[0] > 0.);
            let mut tail_end = tail_start;
            for _ in 1..160 {
                tail_end = frames.frame()?.unwrap();
            }
            assert!(tail_end[0] < tail_start[0]);
            assert_eq!(frames.frame()?.unwrap(), [0.; 2]);
        }
        Ok(())
    }

    #[test]
    fn stale_stop_cannot_touch_a_replacement_and_handoff_drops_its_clip() -> Result<()> {
        let [old_id, new_id] = [VoiceId(1), VoiceId(2)];
        let (source, control) = Arc::new(mixer()).session();
        let mut frames = source.decoder();
        frames.apply_battle_command(Command::Begin(assets(), settings(), None))?;
        let old_done = push_stream(
            &mut frames,
            old_id,
            stream(22050, vec![1234; 18000], DRY_GAIN)?,
        );
        frames.frame()?;
        frames.apply_battle_command(Command::Stop(old_id))?;
        let clip = Arc::new(test_clip(vec![2345; 16000], RATE, 1));
        let weak = Arc::downgrade(&clip);
        let replacement = VoiceSource::Stream {
            lead_in: 0,
            sampler: pcm::Sampler::new(clip)?,
            remaining: None,
            gain: DRY_GAIN,
            tail: None,
        };
        let new_done = push_stream(&mut frames, new_id, replacement);
        frames.apply_battle_command(Command::Stop(old_id))?;
        while frames.frame <= 160 {
            frames.frame()?;
        }
        control.acknowledge_frames(160);
        assert!(old_done.load(Ordering::Acquire));
        assert!(!new_done.load(Ordering::Acquire));
        assert_eq!(frames.battle.as_ref().unwrap().voices[0].playback, new_id);
        frames.apply_battle_command(Command::End(false))?;
        assert!(weak.upgrade().is_none());
        Ok(())
    }

    #[test]
    fn beginning_battle_retires_field_voice_requests() -> Result<()> {
        let mut field = mixer();
        test_insert_voice(
            &mut field,
            1,
            Arc::new(test_clip(vec![16384; 1000], RATE, 1)),
        );
        let (source, mut control) = Arc::new(field).session();
        let mut frames = source.decoder();
        control.send(AudioCommand::voice(1))?;
        frames.frame()?;
        assert!(frames.voice.is_some());
        let pending = Arc::new(AtomicBool::new(false));
        control.send(AudioCommand::Voice {
            resource: 1,
            completion: Some(pending.clone()),
        })?;
        let _playback = Playback::begin(&mut control, assets(), settings(), None)?;
        frames.frame()?;
        assert!(frames.voice.is_none());
        control.acknowledge_frames(frames.frame);
        assert!(control.completions.lock().unwrap().is_empty());
        assert!(pending.load(Ordering::Acquire));
        assert!(frames.battle.is_some());
        assert!(!control.in_field);
        Ok(())
    }

    #[test]
    fn ownership_changes_retain_nonzero_studio_history_and_pending_returns() -> Result<()> {
        for resume in [false, true] {
            let field = mixer();
            let mut reference = Studio::new(field.reverbs)?;
            let (source, mut control) = Arc::new(field).session();
            let mut frames = source.decoder();
            for i in 0..6007 {
                let buses = [[0; 2], [1000 + i % 31, -2000], [-3000, 5000 + i % 17]];
                assert_eq!(frames.studio.process(buses), reference.process(buses));
            }
            let mut different = assets();
            Arc::get_mut(&mut Arc::get_mut(&mut different).unwrap().mixer)
                .unwrap()
                .reverbs = [[0.7, 0.7, 2.5, 0.6, 0.05]; 2];
            frames.apply_battle_command(Command::Begin(different, settings(), None))?;
            let mut nonzero = 0;
            for _ in 0..337 {
                let expected = reference.process([[0; 2]; 3]);
                nonzero += usize::from(expected != [0; 2]);
                assert_eq!(frames.studio.process([[0; 2]; 3]), expected);
            }
            frames.apply_battle_command(Command::End(resume))?;
            for _ in 0..337 {
                let expected = reference.process([[0; 2]; 3]);
                nonzero += usize::from(expected != [0; 2]);
                assert_eq!(frames.studio.process([[0; 2]; 3]), expected);
            }
            let mut destination = mixer();
            destination.reverbs = [[0.1, 0.2, 0.3, 0.4, 0.01]; 2];
            control.enter_field(destination)?;
            for _ in 0..337 {
                let expected = reference.process([[0; 2]; 3]);
                nonzero += usize::from(expected != [0; 2]);
                assert_eq!(
                    frames.frame()?.unwrap(),
                    expected.map(|v| (v as f32 / 32768.).clamp(-1., 1.))
                );
            }
            assert!(nonzero > 900, "fixture must retain an audible history");
        }
        Ok(())
    }

    #[test]
    fn battle_return_preserves_scripted_music_gain_and_unfinished_fades() -> Result<()> {
        let reverbs = [[0., 0., 1., 0., 0.]; 2];
        let track = test_music();
        let mut peaks = Vec::new();
        for (volume, duration_ticks) in [(127, 0), (0, 0), (48, 0), (0, 3)] {
            let mut field = mixer();
            field.reverbs = reverbs;
            test_insert_music(&mut field, 0, track.clone(), Some(reverbs[0]));
            let (source, _control) = Arc::new(field).session();
            let mut frames = source.decoder();
            frames.command(AudioCommand::Music(resonance_events::MusicCommand::Play(0)))?;
            frames.command(AudioCommand::MusicVolume {
                volume: 127,
                duration_ticks: 0,
            })?;
            frames.command(AudioCommand::MusicVolume {
                volume,
                duration_ticks,
            })?;
            for _ in 0..480 {
                frames.frame()?;
            }
            let saved = frames.music.as_ref().unwrap().fade;
            let saved_reverb = frames.studio.music_reverb();
            let mut battle = assets();
            Arc::get_mut(&mut battle).unwrap().scene_mix = Some(SceneMix {
                music_percent: 75,
                fade_ms: 5,
                other_voice_percent: 50,
            });
            test_insert_music(
                Arc::get_mut(&mut Arc::get_mut(&mut battle).unwrap().mixer).unwrap(),
                1,
                track.clone(),
                None,
            );
            frames.apply_battle_command(Command::Begin(
                battle,
                settings(),
                Some(test_music_key(1)),
            ))?;
            let mut owners = ActorSet::default();
            owners.insert(ActorId::from_index(0)?);
            // Preserve the track fade under both directions of the scene fade.
            let fade = Fade::new(0., 1., 90)?;
            frames.music.as_mut().unwrap().fade = fade;
            let start = frames.frame;
            for (active, level) in [(owners, 68), (ActorSet::default(), 91), (owners, 68)] {
                frames.apply_battle_command(Command::SceneOwners(active))?;
                for _ in 0..BLOCK_FRAMES * 3 {
                    frames.frame()?;
                }
                let at = frames.frame - start - BLOCK_FRAMES as u64;
                let expected = 12000. / 32768. * fade.value_at(at) * track.gains[level];
                assert!((frames.music_block[0][0] - expected).abs() < 0.0001);
            }
            // Stopping halfway through the fade-in must preserve the scene's attenuation.
            let expected = 12000. / 32768. * fade.value_at(frames.frame - start) * track.gains[68];
            frames.apply_battle_command(Command::Music(None, 50))?;
            assert!((frames.frame()?.unwrap()[0] - expected).abs() < 0.0001);
            frames.apply_battle_command(Command::End(true))?;
            frames.command(AudioCommand::Music(MusicCommand::Resume))?;
            let music = frames.music.as_ref().unwrap();
            assert_eq!(music.key, test_music_key(0));
            for offset in [0, 32, 1600] {
                assert_eq!(music.fade.value_at(offset), saved.value_at(offset));
            }
            assert_eq!(frames.studio.music_reverb(), saved_reverb);
            let mut peak = 0f32;
            let mut final_frame = [0.; 2];
            for elapsed in 0..2000 {
                assert_eq!(
                    frames.music.as_ref().unwrap().fade.value(),
                    saved.value_at(elapsed)
                );
                final_frame = frames.frame()?.unwrap();
                // Submitted battle samples and native releases have drained after two blocks.
                if elapsed >= 320 {
                    peak = peak.max(final_frame[0].abs());
                }
            }
            if volume == 0 {
                assert_eq!(final_frame, [0.; 2]);
            }
            peaks.push(peak);
        }
        assert!(peaks[0] > 0.);
        assert_eq!(peaks[1], 0., "muted field music became audible on return");
        assert!(
            peaks[2] > 0. && peaks[2] < peaks[0],
            "partial gain was overwritten"
        );
        assert!(peaks[3] > 0., "unfinished fade did not resume");
        Ok(())
    }

    #[test]
    fn battle_return_restores_the_suspended_reverb_parameters() -> Result<()> {
        let field_reverb = [0.8, 0.7, 3.6, 0.6, 0.08];
        let battle_reverb = [0.7, 0.7, 2.5, 0.6, 0.05];
        for resume in [false, true] {
            let (source, _control) = Arc::new(mixer()).session();
            let mut frames = source.decoder();
            // The actual selected effect can differ from the current catalog,
            // including when a song leaves the preceding selection unchanged.
            frames.studio.set_music_reverb(field_reverb)?;
            frames.apply_battle_command(Command::Begin(assets(), settings(), None))?;
            frames.studio.set_music_reverb(battle_reverb)?;
            frames.apply_battle_command(Command::End(resume))?;
            assert_eq!(
                frames.studio.music_reverb(),
                if resume { field_reverb } else { battle_reverb }
            );
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires cooked battle music 85/95; no window or audio device"]
    fn music_replacement_and_same_track_calls_preserve_playback() -> Result<()> {
        let root = std::env::var_os("RESONANCE_TEST_ASSETS").map_or_else(
            || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../local/cooked"),
            Into::into,
        );
        let library = resonance_content::library::Library::open(&root, &[])?;
        let song = |id| -> Result<resonance_content::music::Key> {
            library.native_key::<resonance_content::music::Definition>(id)
        };
        let mut snapshot = library.snapshot();
        let catalogue =
            resonance_content::battle_audio::document::Catalogue::capture(&mut snapshot, &|| {
                false
            })?;
        let battle_assets = Assets::capture_named(
            &catalogue,
            &resonance_content::battle_audio::Selection {
                music: [song(85)?, song(95)?].into(),
                ..Default::default()
            },
            &mut snapshot,
            Diagnostics::new(true),
            &mut Cache::default(),
            &|| false,
        )?;
        let position = |frames: &Frames| frames.music.as_ref().unwrap().player.player.position();
        let (source, _control) = Arc::new(mixer()).session();
        let mut frames = source.decoder();
        frames.apply_battle_command(Command::Begin(battle_assets, settings(), None))?;
        frames.apply_battle_command(Command::Music(Some(song(85)?), 250))?;
        for _ in 0..480 {
            frames.frame()?;
        }
        let before = position(&frames);
        let fade = frames.music.as_ref().unwrap().fade.value();
        assert!(position(&frames) > 0);
        frames.apply_battle_command(Command::Music(Some(song(85)?), 987))?;
        assert_eq!(position(&frames), before);
        assert_eq!(frames.music.as_ref().unwrap().fade.value(), fade);
        assert_eq!(
            frames.music.as_ref().map(|music| music.key.clone()),
            Some(song(85)?)
        );
        assert!(
            frames
                .apply_battle_command(Command::Music(Some(song(96)?), 0))
                .is_err()
        );
        assert_eq!(
            frames.music.as_ref().map(|music| music.key.clone()),
            Some(song(85)?)
        );
        assert_eq!(frames.music.as_ref().unwrap().fade.value(), fade);
        frames.apply_battle_command(Command::Music(Some(song(95)?), 50))?;
        assert_eq!(
            frames.music.as_ref().map(|music| music.key.clone()),
            Some(song(95)?)
        );
        for _ in 0..480 {
            frames.frame()?;
        }
        assert!(position(&frames) > 0);
        let level = |frames: &Frames| {
            let fade = frames.music.as_ref().unwrap().fade;
            fade.with_ceiling(frames.levels[0]).value()
        };
        let before = level(&frames);
        frames.apply_battle_command(Command::Music(None, 50))?;
        assert!(frames.battle.as_ref().unwrap().stop_music);
        assert_eq!(level(&frames), before);
        Ok(())
    }

    #[test]
    fn missing_music_preserves_owner_under_both_error_policies() -> Result<()> {
        for paranoid in [false, true] {
            let diagnostics = Diagnostics::new(paranoid);
            let mut assets = assets();
            Arc::get_mut(&mut assets).unwrap().diagnostics = diagnostics.clone();
            test_insert_music(
                Arc::get_mut(&mut Arc::get_mut(&mut assets).unwrap().mixer).unwrap(),
                0,
                test_music(),
                None,
            );
            let (source, mut control) = Arc::new(mixer()).session();
            let mut frames = source.decoder();
            let playback =
                Playback::begin(&mut control, assets, settings(), Some(test_music_key(0)))?;
            frames.frame()?;
            frames.command(AudioCommand::MusicVolume {
                volume: 48,
                duration_ticks: 0,
            })?;
            assert!(playback.music(Some(test_music_key(95)), 0).is_err());
            assert!(diagnostics.entries().is_empty());
            frames.frame()?;
            assert!(!frames.battle.as_ref().unwrap().stop_music);
            assert_eq!(frames.music.as_ref().unwrap().fade.value(), 48. / 127.);
            assert_eq!(
                frames.music.as_ref().map(|music| music.key.clone()),
                Some(test_music_key(0))
            );
            control.check()?;
        }
        Ok(())
    }

    #[test]
    fn battle_handoff_uses_existing_decoder_and_restores_field_settings() -> Result<()> {
        let mut field_assets = mixer();
        let entry = resonance_content::field_audio::ServiceCue::BattleEntry as i16;
        test_insert_sound(&mut field_assets, entry, test_score());
        test_insert_sound(&mut field_assets, 1, test_score());
        let entry_key = field_assets.bindings.sounds.target(entry as u32)?.clone();
        let (source, mut control) = Arc::new(field_assets).session();
        control.levels([33, 44, 55])?;
        let mut frames = source.decoder();
        frames.frame()?;
        let field = frames.assets.clone();
        control.battle_entry()?;
        control.send(AudioCommand::Sound {
            id: 1,
            pan: 64,
            volume: 127,
            slot: None,
        })?;
        control.send(AudioCommand::Named(NamedAudioCommand::Sound {
            sound: entry_key,
            pan: 64,
            volume: 127,
            slot: None,
            repeat: false,
        }))?;
        frames.frame()?;
        assert_eq!(frames.sounds.len(), 3);
        assert!(!frames.sounds[2].battle_entry);
        assert_eq!(frames.sounds[2].controls.priority, None);
        let mut playback = Playback::begin(&mut control, assets(), settings(), None)?;
        frames.frame()?;
        assert_eq!(frames.levels, [91, 127, 127]);
        assert!(!frames.stereo);
        assert!(frames.battle.is_some());
        assert!(!Arc::ptr_eq(&frames.assets, &field));
        assert!(frames.sounds.is_empty());
        let retained = &frames.battle.as_ref().unwrap().effects;
        assert_eq!(retained.len(), 1);
        assert!(retained[0].battle_entry);
        assert_eq!(retained[0].controls.priority, Some(u16::from(u8::MAX - 1)));
        assert_eq!(retained[0].volume, 44. / 127.);
        control.battle_entry()?;
        frames.frame()?;
        assert_eq!(frames.battle.as_ref().unwrap().effects.len(), 2);
        assert!(playback.finish(&mut control, true)?);
        frames.frame()?;
        assert!(frames.battle.is_none());
        assert!(Arc::ptr_eq(&frames.assets, &field));
        assert_eq!(frames.levels, [33, 44, 55]);
        assert!(frames.stereo);
        assert_eq!(control.rendered_frames(), 5);
        Ok(())
    }

    #[test]
    fn battle_return_replays_only_accepted_field_sound_bindings() -> Result<()> {
        let mut field = mixer();
        // Only the impact produces negative samples, including when slot 4 plays alongside it.
        for (id, sample) in [(201, -16000), (237, 512)] {
            let flac = super::super::named_tests::flac(&[sample; 8], RATE)?;
            let mut read = |_: &str, _: usize| Ok(Arc::from(flac.as_slice()));
            let cue = EffectDefinition::read("cue.flac", &mut read)?.prepare_in(
                Some(field.reverbs),
                &mut read,
                &mut Default::default(),
            )?;
            test_insert_sound(&mut field, id, Arc::new(cue));
        }
        let (source, mut control) = Arc::new(field).session();
        let mut frames = source.decoder();
        let cue = |id, slot| AudioCommand::Sound {
            id,
            slot,
            pan: 64,
            volume: 127,
        };
        let set_volume = |slot, volume| AudioCommand::SoundVolume { slot, volume };
        for command in [
            // Kilia's field script binds this one-shot well before the battle.
            cue(201, Some(1)),
            set_volume(1, 48),
            AudioCommand::SoundPan { slot: 1, pan: 34 },
            cue(237, Some(2)),
            AudioCommand::StopSound(2),
            cue(201, Some(4)),
            cue(237, Some(4)),
            cue(237, Some(5)),
            cue(237, None),
        ] {
            control.send(command)?;
        }
        for _ in 0..2 * BLOCK_FRAMES {
            frames.frame()?;
        }
        assert!(frames.sounds.is_empty());
        // Rejected commands leave the last accepted cue and controls intact.
        assert!(frames.command(cue(999, Some(1))).is_err());
        assert!(frames.command(set_volume(1, 220)).is_err());

        // Preparing more media in this field must keep its earlier bindings.
        control.enter_field((*frames.assets).clone())?;
        let mut playback = Playback::begin(&mut control, assets(), settings(), None)?;
        playback.event_audio(vec![AudioCommand::StopSound(1)])?;
        assert_eq!(frames.frame()?.unwrap(), [0.; 2]);

        // A single queue slot must admit the whole return, including cue replay.
        fill_command_queue(&control);
        frames.receive.as_ref().unwrap().try_recv()?;
        assert!(playback.finish(&mut control, true)?);
        frames.frame()?;
        let restored: Vec<_> = frames
            .sounds
            .iter()
            .map(|s| {
                let binding = frames.sound_bindings[usize::from(s.slot.unwrap())]
                    .as_ref()
                    .unwrap();
                let cue = [201, 237].into_iter().find(|&id| {
                    Arc::ptr_eq(&binding.prepared, frames.assets.native_sound(id).unwrap())
                });
                (s.slot, cue, s.volume, s.controls.pan)
            })
            .collect();
        let mut heard_impact = false;
        for _ in 0..BLOCK_FRAMES {
            heard_impact |= frames.frame()?.unwrap()[0] < 0.;
        }
        assert!(heard_impact, "field return must replay the finished impact");
        assert_eq!(
            restored,
            [
                (Some(1), Some(201), 48. / 127., Some(34)),
                (Some(4), Some(237), 1., Some(64)),
            ]
        );
        control.leave_field()?;
        frames.frame()?;
        assert!(frames.sound_bindings.iter().all(Option::is_none));
        Ok(())
    }

    #[test]
    fn tolerant_audio_skips_missing_playback_requests() -> Result<()> {
        let diagnostics = Diagnostics::default();
        let assets = Arc::new(Assets {
            mixer: Arc::new(super::super::Assets::silent(diagnostics.clone())),
            sounds: Default::default(),
            diagnostics: diagnostics.clone(),
            effect_spatial: DEFAULT_EFFECT_SPATIAL,
            voice_spatial: DEFAULT_VOICE_SPATIAL,
            scene_mix: None,
        });
        let (source, mut control) = assets.mixer.clone().session();
        let mut frames = source.decoder();
        let playback = Playback::begin(&mut control, assets, settings(), None)?;
        playback.menu_cue(60)?;
        playback.system_cue(61)?;
        assert!(playback.music(Some(test_music_key(85)), 0).is_err());
        playback.music(None, 0)?;
        frames.frame()?;
        assert!(frames.battle.as_ref().unwrap().stop_music());
        assert!(diagnostics.has_errors());
        control.check()?;
        Ok(())
    }

    #[test]
    fn unprepared_sounds_and_invalid_spatial_controls_are_rejected() {
        let assets = assets();
        assert!(assets.sound(Sound::Cue(60)).is_err());
        assert!(assets.sound(Sound::Stream(1)).is_err());
        assert!(spatial(Some(f32::NAN), assets.effect_spatial).is_err());
        assert_eq!(spatial(Some(0.), assets.effect_spatial).unwrap(), (0, 95));
        assert_eq!(
            spatial(Some(640.), assets.voice_spatial).unwrap(),
            (104, 95)
        );
        assert_eq!(spatial(None, assets.voice_spatial).unwrap(), (64, 100));
        assert_eq!(spatial(None, [320., 5., 17., 0., 127.]).unwrap(), (64, 100));
    }

    #[test]
    fn battle_effects_share_voice_allocation_and_keep_system_feedback_audible() -> Result<()> {
        use resonance_audio::{
            data::{Command as Macro, EventKind, ScoreOrigin, VoiceSource},
            sequence::SOUND_EFFECT_VOICE_BUDGET,
        };
        const SOURCE_FRAMES: usize = 3 * BLOCK_FRAMES;
        let release_end = SOURCE_FRAMES + resonance_audio::RELEASE_FRAMES as usize;
        let reverbs = [[0., 0., 1., 0., 0.]; 2];
        let score = |id, amplitude, finite| -> Result<Arc<PreparedEffect>> {
            let (mut resources, mut score, tables) = test_score_data(ScoreOrigin::SoundEffect);
            let sample = Arc::make_mut(resources.samples.get_mut(&1).unwrap());
            sample.pcm = vec![amplitude; SOURCE_FRAMES];
            sample.loop_pcm = if finite { vec![] } else { sample.pcm.clone() };
            sample.loop_length = if finite { 0 } else { SOURCE_FRAMES as u32 };
            if finite {
                *resources.programs.get_mut(&1).unwrap().last_mut().unwrap() = Macro::End;
            }
            let EventKind::Notes { source, voices, .. } = &mut score.first_events[0].kind else {
                unreachable!()
            };
            *source = VoiceSource::SoundEffect { id };
            voices[0].max_voices = SOUND_EFFECT_VOICE_BUDGET as u8;
            Ok(Arc::new(
                Loaded::new(resources, score, tables, reverbs)?.into(),
            ))
        };
        let quiet = score(1, 8, false)?;
        let stronger = score(1, 16, false)?;
        let system = score(2, 4096, true)?;
        let mut bank = mixer();
        bank.reverbs = reverbs;
        let (source, _control) = Arc::new(bank).session();
        let mut frames = source.decoder();
        frames.apply_battle_command(Command::Begin(assets(), settings(), None))?;
        let sound = |score: &Arc<PreparedEffect>, category, priority, x| Command::Sound {
            score: score.clone(),
            category,
            priority,
            x,
            binding: Sound::Cue(1),
        };
        // All requests arrive before the first control pass. Important system feedback
        // must still enter a full pool of not-yet-initialized combat voices.
        for index in 0..SOUND_EFFECT_VOICE_BUDGET {
            frames.apply_battle_command(sound(
                &quiet,
                EffectCategory::Battle,
                1,
                (index == 1).then_some(0.),
            ))?;
        }
        let effects = &frames.battle.as_ref().unwrap().effects;
        assert_eq!(effects[0].controls.pan, Some(64));
        assert_eq!(effects[0].controls.sound_velocity, Some(settings().effects));
        assert_eq!(effects[1].controls.pan, Some(0));
        assert_eq!(
            effects[1].controls.sound_velocity,
            Some((u16::from(settings().battle_effects) * 95 / 100) as u8)
        );
        frames.apply_battle_command(sound(&system, EffectCategory::System, 0, None))?;
        let mut pcm = Vec::new();
        for frame in 0..release_end + 2 * BLOCK_FRAMES {
            if frame == BLOCK_FRAMES {
                // Higher combat importance can replace combat voices, but not system feedback.
                for _ in 0..SOUND_EFFECT_VOICE_BUDGET {
                    frames.apply_battle_command(sound(
                        &stronger,
                        EffectCategory::Battle,
                        0,
                        None,
                    ))?;
                }
            }
            pcm.push(frames.frame()?.unwrap()[0]);
            if frame == 2 * BLOCK_FRAMES {
                assert_eq!(
                    frames.battle.as_ref().unwrap().effects.len(),
                    SOUND_EFFECT_VOICE_BUDGET
                );
            }
        }
        let combat_only_ceiling = (2 * SOUND_EFFECT_VOICE_BUDGET * 16) as f32 / 32768.;
        assert!(pcm[0] > combat_only_ceiling && pcm[2 * BLOCK_FRAMES] > combat_only_ceiling);
        assert!(
            pcm[SOURCE_FRAMES] > combat_only_ceiling,
            "system cue lost its native release"
        );
        assert!(
            pcm[SOURCE_FRAMES] > pcm[release_end - 1] && pcm[release_end - 1] > pcm[release_end]
        );
        assert!(
            pcm[release_end..]
                .iter()
                .all(|&value| value == pcm[release_end])
        );
        assert!(
            pcm[release_end] > (SOUND_EFFECT_VOICE_BUDGET * 8) as f32 / 32768.,
            "higher combat importance did not replace weaker voices"
        );
        assert_eq!(
            frames.battle.as_ref().unwrap().effects.len(),
            SOUND_EFFECT_VOICE_BUDGET - 1,
            "finished and rejected programs retained persistent players"
        );
        assert!(frames.sounds.is_empty());
        frames.apply_battle_command(Command::End(false))?;
        let drained = (0..3 * BLOCK_FRAMES)
            .map(|_| frames.frame().map(Option::unwrap))
            .collect::<Result<Vec<_>>>()?;
        assert!(
            drained[2 * BLOCK_FRAMES..]
                .iter()
                .all(|&frame| frame == [0.; 2])
        );
        frames.apply_battle_command(Command::Begin(assets(), settings(), None))?;
        for _ in 0..SOUND_EFFECT_VOICE_BUDGET {
            frames.apply_battle_command(sound(&stronger, EffectCategory::Battle, 0, None))?;
        }
        frames.apply_battle_command(Command::Voice {
            actor: ActorId::from_index(0)?,
            playback: VoiceId(1),
            binding: Sound::Cue(2),
            timing: VoiceTiming::Immediate,
            remaining: None,
            source: Source::Score(system),
            x: None,
            complete: Arc::new(AtomicBool::new(false)),
        })?;
        let mut peak = 0f32;
        for _ in 0..2 * BLOCK_FRAMES {
            peak = peak.max(frames.frame()?.unwrap()[0].abs());
        }
        assert!(
            peak > combat_only_ceiling,
            "combat effects silenced battle speech"
        );
        Ok(())
    }
}
