//! Original media selectors are resolved before a scene-scoped request is published.
use super::{DONE, NativeHost, NativeValue, Reply, require};
use crate::{AudioCommand, MusicCommand, MusicMode, NamedAudioCommand};
use resonance_content::{
    movie, music,
    resources::{Key, Resource},
    sound,
};
use symphonia_constants::{
    AmbientSoundControl, MusicId, SoundBinding, SoundControl, SoundSlotOperation, SoundVolume,
    SpatialSoundVolume, VoiceControl,
};
use symphonia_script::NativeCall;

impl NativeHost<'_> {
    fn media_key<T: Resource>(&self, value: &NativeValue, domain: &str) -> Result<Key<T>, String> {
        match value {
            NativeValue::Scalar(id) if *id < 0 => {
                self.resources.namespace()?;
                Err("invalid media selector".into())
            }
            NativeValue::Scalar(id) => self.resources.native_key(domain, *id as u32),
            NativeValue::Asset(_) => self.resources.key(value),
        }
    }

    pub(super) fn play_movie(&mut self, value: &NativeValue) -> Result<crate::Operation, String> {
        let mut key = self.media_key::<movie::Definition>(value, "movie")?;
        let mut original = match value {
            NativeValue::Scalar(id) => Some(*id as u32),
            NativeValue::Asset(_) => None,
        };
        // Named movies and other selectors always play their requested recording.
        if original == Some(0)
            && let Some(party) = &mut self.world.party
            && let Some(alternate) = movie::alternate_opening(self.resources.namespace()?)
                .map_err(|error| error.to_string())?
        {
            if party.use_second_opening {
                key = self.resources.native_key("movie", alternate)?;
                original = Some(alternate);
            }
            party.use_second_opening = !party.use_second_opening;
        }
        self.world.request_movie(key, original, self.resources)
    }

    pub(crate) fn check_audio(&self) -> Result<(), String> {
        require(
            self.world.audio_commands.len() < 512,
            "audio command queue is not being consumed",
        )
    }

    pub(crate) fn require_sound(&self, key: &sound::Key, role: sound::Role) -> Result<(), String> {
        sound::require_role(self.resources.namespace()?, key, role).map_err(|e| format!("{e:#}"))
    }

    fn effect_sound(&self, value: &NativeValue) -> Result<sound::Key, String> {
        let key = self.media_key(value, "sound")?;
        self.require_sound(&key, sound::Role::Effect)?;
        Ok(key)
    }

    pub(crate) fn audio(&mut self, command: NamedAudioCommand) -> Reply {
        self.world.audio_commands.push(AudioCommand::Named(command));
        DONE
    }

    commands! { register_media: typed;
        PlayMovieBlocking(h, a) => {
            h.check_audio()?;
            let operation = h.play_movie(&a[0])?;
            h.suspend(crate::wait::Wait::Complete(operation))
        };
        PlayVoice(h, a) => {
            if h.world.skit.is_some() {
                return h.skit_voice(&a[0]);
            }
            h.check_audio()?;
            if a[0] == NativeValue::Scalar(VoiceControl::Stop.raw()) {
                h.world.voice = None;
                h.world.audio_commands.push(AudioCommand::StopVoice);
                return DONE;
            }
            if matches!(a[0], NativeValue::Scalar(id) if (id as u32 >> 16) == 0) {
                return DONE;
            }
            let sound = h.media_key(&a[0], "voice")?;
            h.require_sound(&sound, sound::Role::RecordedVoice)?;
            let duration = match a[0] {
                NativeValue::Scalar(id) => h.world.voice_durations.get(&(id as u32)),
                NativeValue::Asset(_) => h.world.voice_key_durations.get(&sound),
            };
            h.world.voice = Some(crate::VoicePlayback {
                resource: a[0].clone(),
                completion: None,
                end_tick: duration.map(|&ticks| h.world.tick.saturating_add(ticks)),
            });
            h.audio(NamedAudioCommand::Voice { sound, sample_rate: None, completion: None })?;
            h.yield_update()
        };
        PlayActorSound | SetActorAmbientSound(h, a, op) {
            h.check_audio()?;
            let actor = h.actor_value(&a[0])?;
            let order = a[1].as_scalar().ok().map(|id| i32::from(id as i16));
            let sound = if order == Some(AmbientSoundControl::Disable.raw()) {
                None
            } else {
                let sound = h.effect_sound(&a[1])?;
                let volume = a[2].as_scalar()? as u8;
                Some(crate::AmbientSound {
                    sound,
                    order: order.unwrap_or(0),
                    volume: if volume == SpatialSoundVolume::Default.raw() { 127 } else { volume },
                    radius: a[3].as_scalar()? as f32,
                })
            };
            if op == NativeCall::PlayActorSound {
                if let Some(sound) = sound {
                    h.world.actor_sound(actor, sound);
                }
            } else if let Some(actor) = h.world.actors.get_mut(&actor) {
                actor.ambient_sound = sound;
            }
        }
        AudioCommand(h, a) => {
            h.check_audio()?;
            if let NativeValue::Scalar(value) = a[0] && value < 0 {
                let control = MusicCommand::try_from(value as i16)?;
                h.world.audio_commands.push(AudioCommand::Music(control));
                return DONE;
            }
            let music = h.media_key::<music::Definition>(&a[0], "music")?;
            // A background selector can share the jingle's recording.
            let jingle = MusicId::HaveASweatDream;
            let is_jingle = match a[0] {
                NativeValue::Scalar(id) => id == i32::from(jingle),
                NativeValue::Asset(_) => h.resources.namespace()?
                    .native_asset_if_bound("music", jingle.into())
                    .map_err(|e| e.to_string())?
                    .is_some_and(|theme| theme.key == music.as_str()),
            };
            let mode = if is_jingle { MusicMode::Jingle } else { MusicMode::Background };
            h.audio(NamedAudioCommand::Music { music, mode })
        };
        ConfigureSound(h, a) {
            h.check_audio()?;
            let slot = a[0].as_scalar()? as u16;
            let command = match SoundSlotOperation::try_from(a[1].as_scalar()?) {
                Ok(SoundSlotOperation::Volume) => AudioCommand::SoundVolume {
                    slot,
                    volume: crate::ambient::sound_volume(a[2].as_scalar()? as u8),
                },
                Ok(SoundSlotOperation::Pan) => AudioCommand::SoundPan {
                    slot,
                    pan: super::field::sound_pan(a[2].as_scalar()?),
                },
                Ok(SoundSlotOperation::Stop) => AudioCommand::StopSound(slot),
                _ => return DONE,
            };
            h.world.audio_commands.push(command);
        }
        SelectAudioBank(h, a) {
            h.check_audio()?;
            let bank = (a[0].as_scalar()? & 7) as u8;
            h.world.audio_commands.push(AudioCommand::SelectBank(bank));
        }
        SetAudioFade(h, a) {
            if a[0].as_scalar()? == 1 && h.world.party.as_ref().is_some_and(|p| !p.event_voiceover()) {
                return DONE;
            }
            h.check_audio()?;
            h.world.audio_commands.push(AudioCommand::MusicVolume {
                volume: a[1].as_scalar()?.clamp(0, 127) as u8,
                duration_ticks: a[2].as_scalar()?.max(0) as u32,
            });
        }
        PlaySound | PlaySoundSimple(h, a, op) => {
            h.check_audio()?;
            let full = op == NativeCall::PlaySound;
            let binding = || {
                let slot = if full { a[3].as_scalar()? } else { SoundBinding::Unbound.into() };
                Ok::<_, String>((slot != i32::from(SoundBinding::Unbound)).then_some(slot))
            };
            if a[0] == NativeValue::Scalar(SoundControl::StopSlot.raw()) {
                if let Some(slot) = binding()? {
                    let slot = u16::try_from(slot).map_err(|_| "invalid sound slot")?;
                    h.world.audio_commands.push(AudioCommand::StopSound(slot));
                }
                return DONE;
            }
            let sound = h.effect_sound(&a[0])?;
            let pan = super::field::sound_pan(a[1].as_scalar()?);
            let default = i32::from(SoundVolume::FieldDefault);
            let raw = if full { a[2].as_scalar()? } else { default };
            let volume = if raw == default { 127 } else { crate::ambient::sound_volume(raw as u8) };
            let slot = binding()?.map(u8::try_from).transpose().map_err(|_| "invalid sound slot")?;
            h.audio(NamedAudioCommand::Sound { sound, pan, volume, slot, repeat: false })
        };
    }
}

#[cfg(test)]
mod tests {
    use crate::{AudioCommand, EventRuntime, GameWorld, party};
    use symphonia_script::{NativeCall, Program};

    #[test]
    fn field_music_fades_follow_the_event_voiceover_setting() -> anyhow::Result<()> {
        let mut words = vec![4, 0, 0, 0];
        for (selector, volume) in [(1, 35), (0, 60)] {
            for argument in [selector, volume, 8] {
                words.extend([argument, 0x3000, 0x4000]);
            }
            words.push(0x2000 | NativeCall::SetAudioFade as u16);
        }
        words.push(0x20ff);
        let bytes: Vec<_> = words.into_iter().flat_map(u16::to_be_bytes).collect();
        let program = std::sync::Arc::new(Program::decode(&bytes)?);
        for (voiceover, expected) in [(true, &[35, 60][..]), (false, &[60][..])] {
            let mut party = party::Party::new(&party::tests::data(), Default::default())?;
            party.settings.preferences.event_voiceover = voiceover;
            let world = GameWorld {
                party: Some(party),
                ..Default::default()
            };
            let events = EventRuntime::with_state(
                program.clone(),
                Default::default(),
                world,
                Default::default(),
            )?;
            let volumes: Vec<_> = events
                .world
                .audio_commands
                .iter()
                .map(|command| match command {
                    AudioCommand::MusicVolume {
                        volume,
                        duration_ticks: 8,
                    } => *volume,
                    _ => panic!("unexpected field audio command {command:?}"),
                })
                .collect();
            assert_eq!(volumes, expected);
        }
        Ok(())
    }
}
