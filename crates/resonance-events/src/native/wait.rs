use super::{Memory, NativeCall, NativeHost, NativeResult, NativeValue, Wait, require};
use symphonia_constants::WaitCondition;

impl NativeHost<'_> {
    pub(super) fn yield_values(
        &mut self,
        _: NativeCall,
        args: &[NativeValue],
        _: &mut Memory,
    ) -> Result<NativeResult, String> {
        let code = args[0].as_scalar()?;
        let command = u8::try_from(code)
            .ok()
            .and_then(|v| WaitCondition::try_from(v).ok());
        match command {
            Some(command) => self.yield_command(command, &args[1]),
            None if matches!(args[1], NativeValue::Asset(_)) => {
                Err("this wait requires a physical scalar operand".into())
            }
            None => Err(self.unsupported_wait(code)),
        }
    }

    fn unsupported_wait(&self, code: i32) -> String {
        if self.world.skit.is_some() {
            format!("unsupported skit wait {code}")
        } else {
            format!("unsupported wait condition {code}")
        }
    }

    pub(crate) fn yield_command(
        &mut self,
        command: WaitCondition,
        operand: &NativeValue,
    ) -> Result<NativeResult, String> {
        use WaitCondition::*;
        let skit = self.world.skit.is_some();
        let condition = match (command, operand) {
            (Resource, _) if skit => {
                self.portrait_resource(operand)?;
                return Ok(NativeResult::Continue(None));
            }
            (MediaLoaded, _) if skit => {
                let (original, sound) = self.resources.resolve_skit_voice(operand)?;
                if original.is_none() {
                    require(
                        self.resources
                            .skits
                            .as_ref()
                            .is_some_and(|catalog| catalog.voices.contains_key(&sound)),
                        "wait for unprepared skit voice",
                    )?;
                }
                Wait::SkitMedia {
                    ready: false,
                    sound: Some(sound),
                    position: None,
                }
            }
            (ActorMotion | ActorExit | ActorAnimation | ActorHeading, _) => {
                let raw = match operand {
                    NativeValue::Scalar(id) => *id,
                    NativeValue::Asset(_) => {
                        let owner = self.character(operand)?;
                        self.world
                            .party_actor(&owner)?
                            .ok_or("wait character has no live party actor")?
                    }
                };
                let actor = if !skit && raw == crate::CONTROLLED_ACTOR {
                    self.world.controlled_actor
                } else {
                    raw
                };
                match command {
                    ActorExit if skit || actor != self.world.controlled_actor => {
                        Wait::DespawnAfterMotion(actor)
                    }
                    ActorMotion | ActorExit => Wait::ActorMotion(actor),
                    ActorAnimation if !skit => Wait::ActorAnimation(actor),
                    ActorHeading if !skit => Wait::ActorHeading(actor),
                    _ => return Err(self.unsupported_wait(i32::from(command.raw()))),
                }
            }
            (_, NativeValue::Asset(_)) => {
                return Err("this wait requires a physical scalar operand".into());
            }
            (command, &NativeValue::Scalar(value)) => match command {
                Ticks => {
                    require(value >= 0, "negative wait duration")?;
                    Wait::Tick(self.world.tick.checked_add(value as u32).ok_or(if skit {
                        "skit wait overflow"
                    } else {
                        "wait clock overflow"
                    })?)
                }
                Resource => {
                    require(
                        self.world.loaded_resources.contains_key(&value),
                        "wait refers to an unloaded resource",
                    )?;
                    return Ok(NativeResult::Continue(None));
                }
                DialogueClosed | DialogueReady => {
                    let slot = if value >= i32::from(super::DIALOGUE_SLOTS) {
                        0
                    } else {
                        value
                    };
                    let Some(dialogue) = u8::try_from(slot)
                        .ok()
                        .and_then(|slot| self.world.dialogue.get(&slot))
                    else {
                        return self.yield_update();
                    };
                    if command == DialogueClosed {
                        Wait::Complete(dialogue.operation.clone())
                    } else {
                        Wait::Ready(dialogue.operation.clone())
                    }
                }
                Camera if !skit => Wait::Camera {
                    after: self.world.tick,
                    live_view: self.program.authored().is_some(),
                },
                CameraPathComplete | CameraPathPosition | CameraPathOffset | CameraPathAngles
                | CameraPathFov
                    if !skit =>
                {
                    Wait::CameraPath {
                        after: self.world.tick,
                        channel: command.raw(),
                    }
                }
                MediaReady | MediaReadyAlternate | MediaComplete | MediaPosition if skit => {
                    Wait::SkitMedia {
                        ready: matches!(command, MediaReady | MediaReadyAlternate),
                        sound: None,
                        position: (command == MediaPosition && value >= 0).then_some(value as u32),
                    }
                }
                MediaReady | MediaReadyAlternate | MediaComplete if self.world.voice.is_some() => {
                    if command != MediaComplete {
                        return self.yield_update();
                    }
                    Wait::Voice
                }
                MediaReady | MediaReadyAlternate | MediaComplete | MediaPosition => {
                    let Some(movie) = &self.world.movie else {
                        return self.yield_update();
                    };
                    match command {
                        MediaReady | MediaReadyAlternate => Wait::Ready(movie.operation.clone()),
                        MediaPosition if value >= 0 => {
                            Wait::Position(movie.operation.clone(), value as u32)
                        }
                        _ => Wait::Complete(movie.operation.clone()),
                    }
                }
                _ => return Err(self.unsupported_wait(i32::from(command.raw()))),
            },
        };
        let mut wait = if matches!(condition, Wait::Tick(_)) {
            condition
        } else {
            Wait::Service {
                condition: Box::new(condition),
                ready_at: None,
            }
        };
        // Field services observe readiness immediately. Skits first observe it
        // on the next update; both resume one update after that observation.
        if !skit && wait.poll(self.world)? {
            return Ok(NativeResult::Continue(None));
        }
        *self.wait = Some(wait);
        Ok(NativeResult::Suspend)
    }
}
