//! Media services publish stable keys into the ordinary scene-scoped players.
use super::*;
use crate::{MusicMode, NamedAudioCommand};
use resonance_content::{movie, music, sound};
use std::sync::{Arc, atomic::AtomicBool};

const SOUND: Type = Type::Asset("game::audio::Sound");
const VOICE: Type = Type::Asset("game::audio::Voice");
const MUSIC: Type = Type::Asset("game::audio::Music");
const MOVIE: Type = Type::Asset("game::movies::Movie");
const CINEMATIC: Type = Type::Asset("game::world::Cinematic");
field_types! {
    DESTINATION: world::Destination = enum {
        Field(Type::Asset("game::field::Field"), Type::F32, Type::F32, Type::F32, Type::F32) = 0,
        Landmark(Type::Asset("game::world::Location"), I32) = 1,
        ResumeWorld = 2,
    }
}

fn music(h: &mut NativeHost<'_>, value: &NativeValue, mode: MusicMode) -> Reply {
    let music = h.key::<music::Definition>(value)?;
    h.check_audio()?;
    h.audio(NamedAudioCommand::Music { music, mode })
}

field_api! {
    #[values]
    audio::sound(SOUND) => |h, a, _| {
        let key = h.key::<sound::Definition>(&a[0])?;
        h.require_sound(&key, sound::Role::Effect)?;
        h.check_audio()?;
        h.audio(NamedAudioCommand::Sound {
            sound: key, pan: 64, volume: 127, slot: None, repeat: false,
        })
    };
    #[values, suspends]
    audio::voice(VOICE) => |h, a, _| {
        let key = h.key::<sound::Definition>(&a[0])?;
        h.require_sound(&key, sound::Role::ActionVoice)?;
        let owner = h.world.skit.as_ref().and_then(|scene| scene.definition.as_ref());
        let sample_rate = if let Some(owner) = owner {
            let skits = h.resources.skits.as_ref().ok_or("skit catalogue is missing")?;
            let definition = skits.definitions.get(owner).map_err(|e| format!("{e:#}"))?;
            skits.voices.get(&key)
                .map(|media| definition.media.playback_rate(media.sample_rate))
                .transpose().map_err(|e| format!("{e:#}"))?
        } else {
            None
        };
        h.check_audio()?;
        let operation = h.world.operations.begin()?;
        let signal = Arc::new(AtomicBool::new(false));
        h.audio(NamedAudioCommand::Voice {
            sound: key,
            sample_rate,
            completion: Some(crate::VoiceCompletion {
                signal: signal.clone(),
                operation: operation.clone(),
            }),
        })?;
        h.suspend(Wait::Signal { operation, signal })
    };
    #[values]
    audio::music(MUSIC) => |h, a, _| music(h, &a[0], MusicMode::Background);
    #[values]
    audio::jingle(MUSIC) => |h, a, _| music(h, &a[0], MusicMode::Jingle);
    #[values, suspends]
    movies::play(MOVIE) => |h, a, _| {
        let key = h.key::<movie::Definition>(&a[0])?;
        let operation = h.world.request_movie(key, None, h.resources)?;
        h.suspend(Wait::Complete(operation))
    };
    #[values, suspends]
    world::play_cinematic(CINEMATIC, DESTINATION) => |h, a, _| {
        let key = h
            .key::<resonance_content::overworld::document::cinematics::Presentation>(
                &a[0],
            )?;
        let following = match a[1].as_scalar()? {
            0 => crate::SceneDestination::Field {
                field: h.key::<resonance_content::field::document::Definition>(&a[2])?,
                position: [
                    f32::from_bits(a[3].as_scalar()? as u32),
                    f32::from_bits(a[4].as_scalar()? as u32),
                    f32::from_bits(a[5].as_scalar()? as u32),
                ],
                heading: f32::from_bits(a[6].as_scalar()? as u32),
            },
            1 => crate::SceneDestination::Landmark {
                key: h.key::<resonance_content::overworld::Landmark>(&a[2])?,
                direction: world::exit_direction(a[3].as_scalar()?)?,
            },
            2 => crate::SceneDestination::ResumeWorld,
            _ => return Err("invalid cinematic destination".into()),
        };
        h.transfer(crate::field_exit::Transfer::World(
            crate::WorldTarget::Cinematic {
                key,
                original: None,
                following,
            },
        ))
    };
}
