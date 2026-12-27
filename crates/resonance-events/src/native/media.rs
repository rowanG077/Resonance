//! Original media selectors are resolved before a scene-scoped request is published.
use super::{NativeHost, NativeResult, NativeValue, require};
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

    pub(crate) fn media(
        &mut self,
        op: NativeCall,
        a: &[NativeValue],
        _: &mut super::Memory,
    ) -> Result<NativeResult, String> {
        if op == NativeCall::PlayVoice && self.world.skit.is_some() {
            return self.skit_voice(&a[0]);
        }
        let scalar = |index: usize| a[index].as_scalar();
        if op == NativeCall::SetAudioFade
            && scalar(0)? == 1
            && self
                .world
                .party
                .as_ref()
                .is_some_and(|party| !party.event_voiceover())
        {
            return Ok(NativeResult::Continue(None));
        }
        require(
            self.world.audio_commands.len() < 512,
            "audio command queue is not being consumed",
        )?;
        let command = match op {
            NativeCall::PlayMovieBlocking => {
                *self.wait = Some(crate::operation::Wait::Complete(self.play_movie(&a[0])?));
                return Ok(NativeResult::Suspend);
            }
            NativeCall::PlayVoice if a[0] == NativeValue::Scalar(VoiceControl::Stop.raw()) => {
                self.world.voice = None;
                AudioCommand::StopVoice
            }
            NativeCall::PlayVoice => {
                if let NativeValue::Scalar(id) = a[0]
                    && (id as u32 >> 16) == 0
                {
                    return Ok(NativeResult::Continue(None));
                }
                let key = self.media_key::<sound::Definition>(&a[0], "voice")?;
                sound::require_role(
                    self.resources.namespace()?,
                    &key,
                    sound::Role::RecordedVoice,
                )
                .map_err(|e| format!("{e:#}"))?;
                let duration = match &a[0] {
                    NativeValue::Scalar(id) => self.world.voice_durations.get(&(*id as u32)),
                    NativeValue::Asset(_) => self.world.voice_key_durations.get(&key),
                }
                .copied();
                self.world.voice = Some(crate::VoicePlayback {
                    resource: a[0].clone(),
                    completion: None,
                    end_tick: duration.map(|duration| self.world.tick.saturating_add(duration)),
                });
                self.world
                    .audio_commands
                    .push(AudioCommand::Named(NamedAudioCommand::Voice {
                        sound: key,
                        sample_rate: None,
                        completion: None,
                    }));
                return self.yield_update();
            }
            NativeCall::PlayActorSound | NativeCall::SetActorAmbientSound => {
                let actor = self.actor_value(&a[0])?;
                let sound = if a[1]
                    .as_scalar()
                    .is_ok_and(|id| i32::from(id as i16) == AmbientSoundControl::Disable.raw())
                {
                    None
                } else {
                    let key = self.media_key::<sound::Definition>(&a[1], "sound")?;
                    sound::require_role(self.resources.namespace()?, &key, sound::Role::Effect)
                        .map_err(|e| format!("{e:#}"))?;
                    Some(crate::AmbientSound {
                        sound: key,
                        order: match a[1] {
                            NativeValue::Scalar(id) => i32::from(id as i16),
                            NativeValue::Asset(_) => 0,
                        },
                        volume: if scalar(2)? as u8 == SpatialSoundVolume::Default.raw() {
                            127
                        } else {
                            scalar(2)? as u8
                        },
                        radius: scalar(3)? as f32,
                    })
                };
                if op == NativeCall::PlayActorSound {
                    if let Some(sound) = sound {
                        self.world.actor_sound(actor, sound);
                    }
                } else if let Some(actor) = self.world.actors.get_mut(&actor) {
                    actor.ambient_sound = sound;
                }
                return Ok(NativeResult::Continue(None));
            }
            NativeCall::AudioCommand => match &a[0] {
                NativeValue::Scalar(value) if *value < 0 => {
                    AudioCommand::Music(MusicCommand::try_from(*value as i16)?)
                }
                value => {
                    let key = self.media_key::<music::Definition>(value, "music")?;
                    // A background selector can share the jingle's recording.
                    let jingle = match value {
                        NativeValue::Scalar(id) => *id == i32::from(MusicId::HaveASweatDream),
                        NativeValue::Asset(_) => self
                            .resources
                            .namespace()?
                            .native_asset_if_bound("music", MusicId::HaveASweatDream.into())
                            .map_err(|e| e.to_string())?
                            .is_some_and(|theme| theme.key == key.as_str()),
                    };
                    let mode = if jingle {
                        MusicMode::Jingle
                    } else {
                        MusicMode::Background
                    };
                    AudioCommand::Named(NamedAudioCommand::Music { music: key, mode })
                }
            },
            NativeCall::ConfigureSound => {
                let slot = scalar(0)? as u16;
                match SoundSlotOperation::try_from(scalar(1)?) {
                    Ok(SoundSlotOperation::Volume) => AudioCommand::SoundVolume {
                        slot,
                        volume: crate::ambient::sound_volume(scalar(2)? as u8),
                    },
                    Ok(SoundSlotOperation::Pan) => AudioCommand::SoundPan {
                        slot,
                        pan: super::field::sound_pan(scalar(2)?),
                    },
                    Ok(SoundSlotOperation::Stop) => AudioCommand::StopSound(slot),
                    _ => return Ok(NativeResult::Continue(None)),
                }
            }
            NativeCall::SelectAudioBank => AudioCommand::SelectBank((scalar(0)? & 7) as u8),
            NativeCall::SetAudioFade => AudioCommand::MusicVolume {
                volume: scalar(1)?.clamp(0, 127) as u8,
                duration_ticks: scalar(2)?.max(0) as u32,
            },
            NativeCall::PlaySound
                if a[0] == NativeValue::Scalar(SoundControl::StopSlot.raw())
                    && scalar(3)? != i32::from(SoundBinding::Unbound) =>
            {
                AudioCommand::StopSound(
                    u16::try_from(scalar(3)?).map_err(|_| "invalid sound slot")?,
                )
            }
            NativeCall::PlaySound | NativeCall::PlaySoundSimple
                if a[0] == NativeValue::Scalar(SoundControl::StopSlot.raw()) =>
            {
                return Ok(NativeResult::Continue(None));
            }
            NativeCall::PlaySound | NativeCall::PlaySoundSimple => {
                let key = self.media_key::<sound::Definition>(&a[0], "sound")?;
                sound::require_role(self.resources.namespace()?, &key, sound::Role::Effect)
                    .map_err(|e| format!("{e:#}"))?;
                AudioCommand::Named(NamedAudioCommand::Sound {
                    sound: key,
                    pan: super::field::sound_pan(scalar(1)?),
                    repeat: false,
                    volume: if op == NativeCall::PlaySound
                        && scalar(2)? != i32::from(SoundVolume::FieldDefault)
                    {
                        crate::ambient::sound_volume(scalar(2)? as u8)
                    } else {
                        127
                    },
                    slot: if op == NativeCall::PlaySound
                        && scalar(3)? != i32::from(SoundBinding::Unbound)
                    {
                        Some(u8::try_from(scalar(3)?).map_err(|_| "invalid sound slot")?)
                    } else {
                        None
                    },
                })
            }
            _ => return Err("wrong media handler".into()),
        };
        self.world.audio_commands.push(command);
        Ok(NativeResult::Continue(None))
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
