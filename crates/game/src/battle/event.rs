//! Encounter-owned scenario playback. The field caller stays suspended throughout.
use anyhow::{Context, Result, ensure};
use resonance_content::battle_action::EventHpHold;
use resonance_events::{EventRuntime, GameWorld, ResourceLibrary, party::Party};
use std::{collections::BTreeMap, sync::Arc};
use symphonia_script::Program;
use symphonia_script::vm::Memory;

/// Programs and ordinary native resources prepared before taking the battle view.
#[derive(Clone)]
pub struct Prepared {
    program: Arc<Program>,
    resources: Arc<ResourceLibrary>,
    scene: Option<Arc<resonance_content::battle_event::Scene>>,
}

impl Prepared {
    /// Bind the already captured event script, dialogue and actor motion banks.
    pub fn load(
        files: &resonance_content::prepared::Files,
        scene: Arc<resonance_content::battle_event::Scene>,
    ) -> Result<Self> {
        super::encounter::event_assets::load(files, scene)
    }

    pub fn new(program: Arc<Program>, resources: Arc<ResourceLibrary>) -> Self {
        Self {
            program,
            resources,
            scene: None,
        }
    }

    pub fn with_scene(mut self, scene: Arc<resonance_content::battle_event::Scene>) -> Self {
        self.scene = Some(scene);
        self
    }

    pub fn enter(&self, party: &Party) -> Result<Playback> {
        let mut world = GameWorld::default();
        world.party = Some(party.clone());
        world.battle_event = Some(
            resonance_events::battle_event::State::new(resonance_battle::VERTICAL_FOV_DEGREES)
                .map_err(anyhow::Error::msg)?,
        );
        Ok(Playback {
            events: EventRuntime::with_state(
                self.program.clone(),
                self.resources.clone(),
                world,
                Memory::default(),
            )?,
            dialogue: BTreeMap::new(),
        })
    }
}

#[derive(Clone)]
pub struct Plan {
    opening: Prepared,
    rescue: Prepared,
    rescue_ticks: u32,
}
impl Plan {
    pub fn vidarr(opening: Prepared, rescue: Prepared, rescue_ticks: u32) -> Self {
        Self {
            opening,
            rescue,
            rescue_ticks,
        }
    }
}

pub struct Playback {
    pub events: EventRuntime,
    pub dialogue: BTreeMap<u8, crate::dialogue::DialoguePlayer>,
}
impl Playback {
    fn fork_for_prediction(&self, fork: &mut resonance_events::OperationFork) -> Self {
        Self {
            events: self.events.fork_for_prediction(fork),
            dialogue: self
                .dialogue
                .iter()
                .map(|(&slot, player)| (slot, player.fork_for_prediction(fork)))
                .collect(),
        }
    }
    fn step(&mut self, confirm: bool, accelerate: bool) -> Result<()> {
        use resonance_events::input::{Button, Buttons};
        self.events.world.input.sample(
            Buttons::default().with(Button::Accept, accelerate),
            Buttons::default().with(Button::Accept, confirm),
        );
        self.events.step()?;
        for (&slot, request) in &self.events.world.dialogue {
            if request.operation.is_pending()
                && self
                    .dialogue
                    .get(&slot)
                    .is_none_or(|player| player.operation.id() != request.operation.id())
            {
                let speed = self.events.world.party.as_ref().map_or(3, |party| {
                    u16::from(party.settings.preferences.message_speed)
                });
                self.dialogue.insert(
                    slot,
                    crate::dialogue::DialoguePlayer::new(request, speed)?.with_voice_feedback(true),
                );
            }
        }
        crate::dialogue::step_requests(
            &mut self.events.world,
            &mut self.dialogue,
            confirm,
            accelerate,
        )?;
        ensure!(
            self.events.world.battle_request.is_none(),
            "nested battle event request"
        );
        Ok(())
    }

    fn finished(&self) -> bool {
        self.events.main_finished()
            && self
                .events
                .world
                .dialogue
                .values()
                .all(|request| !request.operation.is_pending())
    }
}

#[derive(Clone, Copy)]
enum Phase {
    Opening,
    Combat,
    RescueTransition,
    RescueReady,
    Rescue,
    Finished,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Visit {
    Combat,
    /// Retire the interrupted combat effects before the new scene is published.
    Enter,
    Event {
        entering: bool,
    },
    /// Combat owns the returned view; its clock resumes on the following visit.
    Return,
    /// Resource ownership changes while gameplay time advances and combat waits.
    Transition,
}

/// One opening, one timed interruption, then uninterrupted ordinary combat.
pub(super) struct Sequence {
    phase: Phase,
    pub(super) playback: Option<Playback>,
    rescue: Option<Prepared>,
    rescue_ticks: u32,
    party: Party,
    boss: resonance_battle::ActorId,
    hold: EventHpHold,
    pub(super) scenes: Vec<Arc<resonance_content::battle_event::Scene>>,
    pub(super) formation: Vec<[f32; 3]>,
    reserve: Option<resonance_battle::ActorId>,
    audio: Vec<resonance_events::AudioCommand>,
    dissolve: u8,
}
impl Sequence {
    // Starting a different event changes resource and operation ownership.
    pub(super) fn prediction_available(&self) -> bool {
        !matches!(self.phase, Phase::RescueReady)
    }
    pub(super) fn fork_for_prediction(&self, fork: &mut resonance_events::OperationFork) -> Self {
        Self {
            phase: self.phase,
            playback: self
                .playback
                .as_ref()
                .map(|playback| playback.fork_for_prediction(fork)),
            rescue: self.rescue.clone(),
            rescue_ticks: self.rescue_ticks,
            party: self.party.clone(),
            boss: self.boss,
            hold: self.hold,
            scenes: self.scenes.clone(),
            formation: self.formation.clone(),
            reserve: self.reserve,
            audio: self.audio.clone(),
            dissolve: self.dissolve,
        }
    }
    pub(super) fn new(
        plan: Plan,
        party: Party,
        (boss, hold): (resonance_battle::ActorId, EventHpHold),
        battle: &resonance_battle::Battle,
    ) -> Result<Self> {
        let scenes = [&plan.opening.scene, &plan.rescue.scene]
            .into_iter()
            .flatten()
            .cloned()
            .collect();
        // The native rescue script activates actor 9; its scene declares that actor's owner.
        let reserve_owner = plan
            .rescue
            .scene
            .as_ref()
            .map(|scene| {
                scene
                    .party_actors
                    .get(&9)
                    .context("native rescue scene has no declared reserve owner")
            })
            .transpose()?;
        let reserve = reserve_owner
            .map(|owner| {
                party
                    .formation
                    .iter()
                    .take(4)
                    .position(|character| character == owner)
                    .context("native rescue owner is not in the prepared party")
            })
            .transpose()?
            .map(resonance_battle::ActorId::from_index)
            .transpose()?;
        Ok(Self {
            phase: Phase::Opening,
            playback: Some(plan.opening.enter(&party)?),
            rescue: Some(plan.rescue),
            rescue_ticks: plan.rescue_ticks,
            party,
            boss,
            hold,
            scenes,
            reserve,
            formation: battle.actors().iter().map(|actor| actor.position).collect(),
            audio: Vec::new(),
            dissolve: 0,
        })
    }

    pub(super) fn apply_view(&self, frame: &mut resonance_battle::BattleFrame) -> Result<()> {
        frame.event_dissolve = self.dissolve;
        if let Some(playback) = &self.playback {
            apply_view(&playback.events, frame)?;
        }
        Ok(())
    }

    pub(super) fn advance_dissolve(&mut self, visit: Visit, paused: bool) {
        self.dissolve = match visit {
            Visit::Return | Visit::Event { entering: true } => u8::MAX,
            Visit::Event { .. } | Visit::Combat if !paused => self.dissolve.saturating_sub(8),
            _ => self.dissolve,
        };
    }

    pub(super) fn restores_formation(&self) -> bool {
        matches!(self.phase, Phase::Finished)
    }

    // The enemy callback and the field script each specify their own deadline.
    pub(super) fn boss_hold(
        &self,
        combat_ticks: u32,
    ) -> Option<(resonance_battle::ActorId, EventHpHold)> {
        (combat_ticks < self.hold.hold_ticks).then_some((self.boss, self.hold))
    }

    pub(super) fn take_reserve_activation(&mut self) -> Result<Option<resonance_battle::ActorId>> {
        let requested = self
            .playback
            .as_mut()
            .and_then(|playback| playback.events.world.battle_event.as_mut())
            .is_some_and(|stage| std::mem::take(&mut stage.activate_reserve));
        if requested {
            Ok(Some(
                self.reserve
                    .context("battle rescue has no prepared reserve")?,
            ))
        } else {
            Ok(None)
        }
    }

    pub(super) fn take_audio(&mut self) -> Vec<resonance_events::AudioCommand> {
        if let Some(playback) = &mut self.playback {
            self.audio.append(&mut playback.events.world.audio_commands);
        }
        std::mem::take(&mut self.audio)
    }

    /// Event completion publishes an ordinary held view before combat resumes.
    pub(super) fn step(
        &mut self,
        combat_ticks: u32,
        confirm: bool,
        accelerate: bool,
    ) -> Result<Visit> {
        if matches!(self.phase, Phase::Combat) && combat_ticks >= self.rescue_ticks {
            self.phase = Phase::RescueTransition;
            return Ok(Visit::Transition);
        }
        if matches!(self.phase, Phase::RescueTransition) {
            self.phase = Phase::RescueReady;
            return Ok(Visit::Transition);
        }
        if matches!(self.phase, Phase::RescueReady) {
            let prepared = self
                .rescue
                .take()
                .context("battle rescue was already consumed")?;
            self.playback = Some(prepared.enter(&self.party)?);
            self.phase = Phase::Rescue;
            return Ok(Visit::Enter);
        }
        if let Some(playback) = &mut self.playback {
            let entering = matches!(self.phase, Phase::Rescue) && playback.events.tick() == 0;
            playback.step(confirm, accelerate)?;
            if playback.finished() {
                self.audio.append(&mut playback.events.world.audio_commands);
                self.playback = None;
                self.phase = match self.phase {
                    Phase::Opening => Phase::Combat,
                    Phase::Rescue => Phase::Finished,
                    _ => unreachable!(),
                };
                return Ok(Visit::Return);
            }
            Ok(Visit::Event { entering })
        } else {
            Ok(Visit::Combat)
        }
    }
}

/// Applied after ordinary combat publication while the event owns presentation.
fn apply_view(events: &EventRuntime, frame: &mut resonance_battle::BattleFrame) -> Result<()> {
    let stage = events
        .world
        .battle_event
        .as_ref()
        .context("battle event is not active")?;
    // The initial held frame must retain its cover before camera commands publish.
    frame.event_fade = Some(resonance_battle::TransitionFrame {
        wipe: None,
        color: stage.fade.color,
        alpha: stage.fade.opacity,
    });
    // Camera commands publish on the first event update. Construction only queues
    // their channels, so retain the battle view for the initial held frame.
    if events.tick() == 0 {
        return Ok(());
    }
    let view = stage.camera.frame();
    let eye = resonance_events::battle_event::battle_position(view.eye);
    let focus = resonance_events::battle_event::battle_position(view.target);
    let direction: [f32; 3] = std::array::from_fn(|axis| eye[axis] - focus[axis]);
    let horizontal = direction[0].hypot(direction[2]);
    frame.camera = Some(resonance_battle::CameraPose {
        eye,
        focus,
        pitch: direction[1].atan2(horizontal).to_degrees(),
        yaw: direction[2].atan2(direction[0]).to_degrees(),
        radius: horizontal.hypot(direction[1]),
    });
    frame.camera_fov_degrees = Some(view.vertical_fov_degrees);
    frame.camera_shot = None;
    Ok(())
}
