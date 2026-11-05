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

    pub(crate) fn recording(&self, key: &music_resource::Key) -> Result<&crate::audio::Recording> {
        self.mixer
            .named_music
            .get(key)
            .map(|music| music.recording.as_ref())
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
#[derive(Debug, Clone, Copy)]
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
    position: Option<[f32; 3]>,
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

    fn active_voices(&self) -> impl Iterator<Item = &PlayingVoice> {
        self.voices
            .iter()
            .filter(|v| !v.complete.load(Ordering::Acquire))
    }

    pub(crate) fn line_playing(&self, id: VoiceId) -> bool {
        self.active_voices().any(|voice| voice.playback == id)
    }

    pub(crate) fn native_music(&self, original: u16) -> Result<music_resource::Key> {
        self.assets
            .mixer
            .bindings
            .music
            .target(u32::from(original))
            .cloned()
    }

    pub(crate) fn busy_voices(&self) -> ActorSet {
        let mut busy = ActorSet::default();
        for voice in self.active_voices() {
            if voice.priority >= VoicePriority::Announcement {
                busy.insert(voice.actor);
            }
        }
        busy
    }

    /// Idle-only cast responses also wait for reactions, chants and queued speech.
    pub(crate) fn occupied_voices(&self) -> ActorSet {
        let mut occupied = ActorSet::default();
        for voice in self.active_voices() {
            occupied.insert(voice.actor);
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
        music: Option<music_resource::Key>,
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
                    let score = self
                        .assets
                        .native_sound(index)
                        .context("battle entry sound was not prepared with the field")?;
                    self.enqueue_battle(Command::Sound {
                        category: EffectCategory::Battle,
                        cue: Positioned::centered(Sound::Cue(index as u16), score.clone()),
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
        music: Option<music_resource::Key>,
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
        let cancelled = |actor, action: Option<ActionId>| {
            action.is_some_and(|action| {
                cues.iter().any(|cue| match *cue {
                    Cue::Interrupted { action: owner } => owner == action,
                    // Defeat still cancels speech from an action whose task has ended.
                    Cue::Defeated { actor: owner } => owner == actor,
                    _ => false,
                })
            })
        };
        self.pending_voices
            .retain(|v| !cancelled(v.actor, v.action));
        for (cue_ordinal, cue) in cues.iter().enumerate() {
            let _cue = debug_span!("battle_audio_cue", cue_ordinal).entered();
            let result = match *cue {
                Cue::GlobalSound { sound, priority } => {
                    self.effect(sound, EffectCategory::Battle, priority, || None)
                }
                Cue::Sound {
                    sound,
                    priority,
                    position,
                    ..
                } => self.effect(sound, EffectCategory::Battle, priority, || {
                    screen_x(position)
                }),
                Cue::Voice {
                    actor,
                    action,
                    priority,
                    sound,
                    position,
                    centered,
                    timing,
                } if !cancelled(actor, action) => {
                    let request = VoiceRequest {
                        actor,
                        action,
                        priority,
                        sound,
                        position: (!centered).then_some(position),
                        timing,
                    };
                    self.request_voice(request, &mut screen_x)
                }
                Cue::StopVoice {
                    actor,
                    max_priority,
                } => self.stop_voice(actor, max_priority),
                Cue::VoiceVolume { actor, percent } => {
                    self.enqueue(Command::VoiceVolume { actor, percent })
                }
                _ => continue,
            };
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

    fn stop_voice(&mut self, actor: ActorId, max_priority: VoicePriority) -> Result<()> {
        self.pending_voices
            .retain(|voice| voice.actor != actor || voice.playback_priority() > max_priority);
        if let Some(index) = self
            .voices
            .iter()
            .position(|voice| voice.actor == actor && voice.priority <= max_priority)
        {
            self.enqueue(Command::Stop(self.voices[index].playback))?;
            self.voices.remove(index);
        }
        Ok(())
    }

    fn request_voice(
        &mut self,
        voice: VoiceRequest,
        screen_x: &mut impl FnMut([f32; 3]) -> Option<f32>,
    ) -> Result<()> {
        let actor = voice.actor;
        if voice.timing == VoiceTiming::IfIdle
            && (self.voices.iter().any(|playing| playing.actor == actor)
                || self
                    .pending_voices
                    .iter()
                    .any(|queued| queued.actor == actor))
        {
            return Ok(());
        }
        let after_speech = voice.priority == VoicePriority::AfterSpeech;
        if !after_speech && self.try_play_voice(voice, false, screen_x)? {
            self.pending_voices.retain(|queued| queued.actor != actor);
        } else if after_speech
            || (voice.priority == VoicePriority::Action && voice.action.is_some())
        {
            self.assets.sound(voice.sound)?;
            // Keep the latest kill and the latest blocked arte in request order.
            self.pending_voices
                .retain(|queued| queued.actor != actor || queued.priority != voice.priority);
            self.pending_voices.push(voice);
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
            timing,
            ..
        } = voice;
        let sound = match timing {
            VoiceTiming::ShortIfDelayed(short) if delayed => short,
            _ => voice.sound,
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
        let x = voice.position.and_then(screen_x);
        let cue = Positioned::new(sound, source, x, self.assets.voice_spatial)?;
        let playback = VoiceId(self.next_voice);
        self.next_voice += 1;
        let complete = Arc::new(AtomicBool::new(false));
        self.enqueue(Command::Voice {
            actor,
            playback,
            cue,
            timing,
            remaining: arte.as_ref().map(|call| call.remaining.clone()),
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
    pub(crate) fn music(&self, track: Option<music_resource::Key>, fade_ms: u16) -> Result<()> {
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
            self.effect(Sound::Cue(index), category, priority, || None),
        )?;
        Ok(())
    }

    fn effect(
        &self,
        sound: Sound,
        category: EffectCategory,
        priority: u8,
        project: impl FnOnce() -> Option<f32>,
    ) -> Result<()> {
        let Source::Score(score) = self.assets.sound(sound)? else {
            anyhow::bail!("effect requires a cue program");
        };
        let cue = Positioned::new(sound, score, project(), self.assets.effect_spatial)?;
        self.enqueue(Command::Sound {
            category,
            cue,
            priority,
        })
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

/// Resolve spatial controls once before queue admission, using the same assets
/// as the source. Keep sample buffers and prepared scores out of diagnostics.
pub(super) struct Positioned<T> {
    binding: Sound,
    source: T,
    x: Option<f32>,
    pan: u8,
    percent: u8,
}

impl<T> Positioned<T> {
    fn level(&self, volume: u8) -> u8 {
        (u16::from(volume) * u16::from(self.percent) / 100) as u8
    }

    fn centered(binding: Sound, source: T) -> Self {
        Self {
            binding,
            source,
            x: None,
            pan: 64,
            percent: 100,
        }
    }

    fn new(binding: Sound, source: T, x: Option<f32>, params: [f32; 5]) -> Result<Self> {
        let (pan, percent) = spatial(x, params)?;
        Ok(Self {
            binding,
            source,
            x,
            pan,
            percent,
        })
    }
}

impl<T> std::fmt::Debug for Positioned<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Positioned")
            .field("binding", &self.binding)
            .field("x", &self.x)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for Assets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Assets").finish_non_exhaustive()
    }
}

#[derive(Debug)]
pub(super) enum Command {
    Begin(Arc<Assets>, Settings, Option<music_resource::Key>),
    Sound {
        category: EffectCategory,
        cue: Positioned<Arc<PreparedEffect>>,
        priority: u8,
    },
    Voice {
        actor: ActorId,
        playback: VoiceId,
        cue: Positioned<Source>,
        timing: VoiceTiming,
        remaining: Option<Arc<AtomicU64>>,
        complete: Arc<AtomicBool>,
    },
    VoiceVolume {
        actor: ActorId,
        percent: u8,
    },
    SceneOwners(ActorSet),
    PauseVoiceStreams(bool),
    Stop(VoiceId),
    Music(Option<music_resource::Key>, u16),
    End(bool),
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
fn battle_score(
    score: Arc<PreparedEffect>,
    synth: &Synthesizer,
    pan: u8,
    level: u8,
    priority: u16,
) -> Result<ScorePlayer> {
    let mut player = ScorePlayer::new(score, synth)?;
    player.controls.pan = Some(pan);
    player.controls.priority = Some(priority);
    // Velocity applies to pre-fader reverb and direct sound alike.
    player.controls.sound_velocity = Some(level);
    Ok(player)
}

impl VoiceSource {
    fn prepare(
        source: Source,
        synth: &Synthesizer,
        pan: u8,
        level: u8,
        timing: VoiceTiming,
        remaining: Option<Arc<AtomicU64>>,
    ) -> Result<Self> {
        Ok(match source {
            // Spoken cues share the synth pool with combat effects.
            Source::Score(score) => Self::Score(battle_score(
                score,
                synth,
                pan,
                level,
                u16::from(u8::MAX) + 2,
            )?),
            Source::Stream(clip) => {
                let ticks = match timing {
                    VoiceTiming::Immediate
                    | VoiceTiming::IfIdle
                    | VoiceTiming::ShortIfDelayed(_) => 0,
                    // A cry during combat starts sooner than the final enemy's line.
                    VoiceTiming::Victory | VoiceTiming::EnemyDefeat { final_enemy: false } => 18,
                    VoiceTiming::EnemyDefeat { final_enemy: true } => 25,
                };
                let lead_in =
                    ticks * u64::from(RATE) * UPDATE_RATE_DENOMINATOR / UPDATE_RATE_NUMERATOR;
                Self::Stream {
                    gain: [[0.; 2]; 3],
                    lead_in: lead_in as usize,
                    sampler: pcm::Sampler::new(clip)?,
                    remaining,
                    tail: None,
                }
            }
        })
    }

    fn frame(&mut self, buses: &mut BusFrame) -> bool {
        match self {
            VoiceSource::Score(player) => player.mix(buses),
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
        let result = self.apply_battle_command(command);
        debug!(source_frame = self.frame, succeeded = result.is_ok(), error = ?result.as_ref().err(),
            "Battle audio command result");
        result.context("battle mixer command")
    }

    fn begin_battle(
        &mut self,
        assets: Arc<Assets>,
        settings: Settings,
        music: Option<music_resource::Key>,
    ) -> Result<()> {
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
            self.play_music(Some(self.assets.music_source(&music)?), true)?;
        }
        debug!(source_frame = self.frame, "Battle mixer ownership began");
        Ok(())
    }

    fn end_battle(&mut self, resume: bool) -> Result<()> {
        if !resume {
            self.background_music = None;
            self.sound_bindings.fill(None);
        }
        if !resume && self.battle.is_none() {
            // A cancelled pending Begin still needs to retire the field
            // sources when its destination will not resume that field.
            self.music = None;
            self.sounds.clear();
            return self.stop_voice();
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
        Ok(())
    }

    fn battle_music(&mut self, track: Option<music_resource::Key>, fade: u16) -> Result<()> {
        let state = self.battle.as_ref().context("battle audio is not active")?;
        let stop = track.is_none();
        if let Some(key) = track {
            state.assets.recording(&key)?;
            if self.music.as_ref().is_some_and(|music| music.key == key) && !state.stop_music {
                return Ok(());
            }
            self.play_music(Some(self.assets.music_source(&key)?), true)?;
            self.music.as_mut().unwrap().fade = Fade::new(0., 1., u64::from(fade))?;
        } else if let Some(music) = &mut self.music {
            let current = music.fade.with_ceiling(self.levels[0]);
            music.fade = Fade::new(current.value(), 0., u64::from(fade))?;
        }
        self.battle.as_mut().unwrap().stop_music = stop;
        Ok(())
    }

    fn apply_battle_command(&mut self, command: Command) -> Result<()> {
        let completions = &self.feedback.state.completions;
        match command {
            Command::Begin(assets, settings, music) => {
                self.begin_battle(assets, settings, music)?
            }
            Command::End(resume) => self.end_battle(resume)?,
            Command::Music(track, fade) => self.battle_music(track, fade)?,
            Command::Sound {
                category,
                cue,
                priority,
            } => {
                let state = self.battle.as_mut().context("battle audio is not active")?;
                let pan = cue.source.initial_pan(cue.pan);
                let volume = if cue.x.is_some() {
                    state.settings.battle_effects
                } else {
                    state.settings.effects
                };
                // Battle importance is lower-first; native allocation is higher-first.
                // System feedback takes precedence within the sound-effect budget.
                let rank = match category {
                    EffectCategory::Battle => u16::from(u8::MAX - priority),
                    EffectCategory::System => u16::from(u8::MAX) + 1,
                };
                let level = cue.level(volume);
                state
                    .effects
                    .push(battle_score(cue.source, &self.synth, pan, level, rank)?);
                debug!(
                    source_frame = self.frame,
                    binding = ?cue.binding,
                    ?category,
                    pan,
                    level,
                    priority,
                    "Battle sound command applied"
                );
            }
            Command::Voice {
                actor,
                playback,
                cue,
                timing,
                remaining,
                complete,
            } => {
                let state = self.battle.as_mut().context("battle audio is not active")?;
                let pan = cue
                    .source
                    .effect()
                    .map_or(cue.pan, |score| score.initial_pan(cue.pan));
                let level = cue.level(state.settings.voice);
                let source =
                    VoiceSource::prepare(cue.source, &self.synth, pan, level, timing, remaining)?;
                if let Some(index) = state.voices.iter().position(|voice| voice.actor == actor) {
                    state.stop_voice(index, &self.synth, self.frame, completions)?;
                }
                let mut voice = Voice {
                    actor,
                    pan,
                    spatial_percent: cue.percent,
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
                    binding = ?cue.binding,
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
                    state.stop_voice(index, &self.synth, self.frame, completions)?;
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
        let prepare = |player: &mut ScorePlayer, label| -> Result<bool> {
            let result = player.prepare_shared(self.settings.stereo, [1.; CONTROLS_PER_BLOCK]);
            Ok(diagnostics.attempt(label, result)?.is_some())
        };
        retain_active(&mut self.effects, |player| {
            prepare(player, "battle effect playback")
        })?;
        retain_active(&mut self.voices, |voice| {
            if let VoiceSource::Score(player) = &mut voice.source
                && !prepare(player, "battle voice playback")?
            {
                voice.complete.store(true, Ordering::Release);
                return Ok(false);
            }
            Ok(true)
        })
    }
    pub(super) fn frame(
        &mut self,
        buses: &mut BusFrame,
        frame: u64,
        completions: &Completions,
    ) -> Result<()> {
        self.scene_fade.advance(1);
        let diagnostics = &self.assets.diagnostics;
        self.effects.retain_mut(|player| player.mix(buses));
        for voice in self.voices.extract_if(.., |voice| match &mut voice.source {
            VoiceSource::Stream { sampler, .. } => {
                sampler.finished() && frame >= voice.submitted_until
            }
            source => !source.frame(buses),
        }) {
            debug!(source_frame = frame, actor = voice.actor.index(),
                   playback = ?voice.playback, "Battle voice source completed");
            complete(completions, frame, voice.complete, diagnostics)?;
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
    let result = queue.schedule(frame, token.clone());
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
#[cfg(test)]
#[path = "battle_audio/tests.rs"]
mod tests;
