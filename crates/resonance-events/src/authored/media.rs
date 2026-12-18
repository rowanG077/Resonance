//! Media services publish stable keys into the ordinary scene-scoped players.
use super::*;
use crate::{AudioCommand, MusicMode, NamedAudioCommand};
use resonance_content::{movie, music, sound};
use std::sync::{Arc, atomic::AtomicBool};

const SOUND: Type = Type::Asset("game::audio::Sound");
const VOICE: Type = Type::Asset("game::audio::Voice");
const MUSIC: Type = Type::Asset("game::audio::Music");
const MOVIE: Type = Type::Asset("game::movies::Movie");
const CINEMATIC: Type = Type::Asset("game::world::Cinematic");
const DESTINATION: Type = Type::Enum {
    name: "game::world::Destination",
    variants: &[
        variant(
            "Field",
            0,
            &[
                Type::Asset("game::field::Field"),
                Type::F32,
                Type::F32,
                Type::F32,
                Type::F32,
            ],
        ),
        variant(
            "Landmark",
            1,
            &[Type::Asset("game::world::Location"), Type::I32],
        ),
        variant("ResumeWorld", 2, &[]),
    ],
};
fn publish(host: &mut NativeHost<'_>, command: NamedAudioCommand) -> Result<NativeResult, String> {
    if host.world.audio_commands.len() >= 512 {
        return Err("audio command queue is not being consumed".into());
    }
    host.world.audio_commands.push(AudioCommand::Named(command));
    Ok(NativeResult::Continue(None))
}
pub(super) const fn register(
    bindings: NativeBindings<NativeHost<'_>>,
) -> NativeBindings<NativeHost<'_>> {
    bindings
        .function_values("game::audio::sound", &[SOUND], None, false, |h, a, _| {
            let key = h.key::<sound::Definition>(&a[0])?;
            sound::require_role(h.resources.namespace()?, &key, sound::Role::Effect)
                .map_err(|e| format!("{e:#}"))?;
            publish(
                h,
                NamedAudioCommand::Sound {
                    sound: key,
                    pan: 64,
                    volume: 127,
                    slot: None,
                    repeat: false,
                },
            )
        })
        .function_values("game::audio::voice", &[VOICE], None, true, |h, a, _| {
            let key = h.key::<sound::Definition>(&a[0])?;
            sound::require_role(h.resources.namespace()?, &key, sound::Role::ActionVoice)
                .map_err(|e| format!("{e:#}"))?;
            let sample_rate = if let Some(owner) = h
                .world
                .skit
                .as_ref()
                .and_then(|scene| scene.definition.as_ref())
            {
                let skits = h
                    .resources
                    .skits
                    .as_ref()
                    .ok_or("skit catalogue is missing")?;
                let definition = skits.definitions.get(owner).map_err(|e| format!("{e:#}"))?;
                if skits.voices.contains_key(&key) {
                    let media = skits
                        .voices
                        .get(&key)
                        .ok_or("declared skit voice is not prepared")?;
                    Some(
                        definition
                            .media
                            .playback_rate(media.sample_rate)
                            .map_err(|e| format!("{e:#}"))?,
                    )
                } else {
                    None
                }
            } else {
                None
            };
            if h.world.audio_commands.len() >= 512 {
                return Err("audio command queue is not being consumed".into());
            }
            let operation = h.operations.begin()?;
            let signal = Arc::new(AtomicBool::new(false));
            publish(
                h,
                NamedAudioCommand::Voice {
                    sound: key,
                    sample_rate,
                    completion: Some(crate::VoiceCompletion {
                        signal: signal.clone(),
                        operation: operation.clone(),
                    }),
                },
            )?;
            *h.wait = Some(Wait::Signal { operation, signal });
            Ok(NativeResult::Suspend)
        })
        .function_values("game::audio::music", &[MUSIC], None, false, |h, a, _| {
            let music = h.key::<music::Definition>(&a[0])?;
            publish(
                h,
                NamedAudioCommand::Music {
                    music,
                    mode: MusicMode::Background,
                },
            )
        })
        .function_values("game::audio::jingle", &[MUSIC], None, false, |h, a, _| {
            let music = h.key::<music::Definition>(&a[0])?;
            publish(
                h,
                NamedAudioCommand::Music {
                    music,
                    mode: MusicMode::Jingle,
                },
            )
        })
        .function_values("game::movies::play", &[MOVIE], None, true, |h, a, _| {
            let key = h.key::<movie::Definition>(&a[0])?;
            h.world.request_movie(key, None, h.resources)?;
            let operation = h.world.movie.as_ref().unwrap().operation.clone();
            h.operations.track(&operation)?;
            *h.wait = Some(Wait::Complete(operation));
            Ok(NativeResult::Suspend)
        })
        .function_values(
            "game::world::play_cinematic",
            &[CINEMATIC, DESTINATION],
            None,
            true,
            |h, a, _| {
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
                        direction: i16::try_from(a[3].as_scalar()?)
                            .map_err(|_| "invalid exit direction")?,
                    },
                    2 => crate::SceneDestination::ResumeWorld,
                    _ => return Err("invalid cinematic destination".into()),
                };
                let operation = h.world.request_world_target(
                    crate::WorldTarget::Cinematic {
                        key,
                        original: None,
                        following,
                    },
                    h.resources,
                )?;
                h.operations.track(&operation)?;
                *h.wait = Some(Wait::Complete(operation));
                Ok(NativeResult::Suspend)
            },
        )
}
