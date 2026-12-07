//! Encounter-owned scenario playback. The field caller stays suspended throughout.
use anyhow::{Context, Result, ensure};
use resonance_battle::{ActorId, Battle, BattleFrame};
use resonance_content::{battle_action::EventHpHold, battle_event::Scene};
use resonance_events::{EventRuntime, GameWorld, ResourceLibrary, party::Party};
use std::sync::Arc;
use symphonia_script::Program;
use symphonia_script::vm::Memory;

/// Programs and ordinary native resources prepared before taking the battle view.
#[derive(Clone)]
pub struct Prepared {
    program: Arc<Program>,
    resources: Arc<ResourceLibrary>,
    scene: Option<Arc<Scene>>,
}

impl Prepared {
    /// Bind the already captured event script, dialogue and actor motion banks.
    pub fn load(files: &resonance_content::prepared::Files, scene: Arc<Scene>) -> Result<Self> {
        super::encounter::event_assets::load(files, scene)
    }

    pub fn new(program: Arc<Program>, resources: Arc<ResourceLibrary>) -> Self {
        Self {
            program,
            resources,
            scene: None,
        }
    }

    pub fn with_scene(mut self, scene: Arc<Scene>) -> Self {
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
        Ok(Playback::new(EventRuntime::with_state(
            self.program.clone(),
            self.resources.clone(),
            world,
            Memory::default(),
        )?))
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

resonance_events::scene_state! {
    pub struct Playback {
        pub events: EventRuntime = events => fork,
        pub dialogue: crate::dialogue::Players => fork,
    }
    fn new(events: EventRuntime) -> Self;
}

impl Playback {
    fn step(&mut self, confirm: bool) -> Result<()> {
        use resonance_events::input::{Button, Buttons};
        let buttons = Buttons::default().with(Button::Accept, confirm);
        self.events.world.input.sample(buttons, buttons);
        self.events.step()?;
        let world = &mut self.events.world;
        crate::dialogue::step_scene(world, &mut self.dialogue, confirm, confirm, true)?;
        ensure!(
            world.battle_request.is_none(),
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

/// The opening and rescue run the same playback protocol. Only a pending
/// rescue has a deadline or can change resource ownership.
#[derive(Clone)]
struct Rescue {
    program: Prepared,
    party: Arc<Party>,
    start: Trigger,
}

#[derive(Clone, Copy)]
enum Trigger {
    CombatTick(u32),
    Dissolve,
    Ready,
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

resonance_events::scene_state! {
    /// One opening, one timed interruption, then uninterrupted ordinary combat.
    pub(super) struct Sequence {
        pub(super) playback: Option<Playback> = Some(opening) => fork,
        rescue: Option<Rescue> = Some(rescue) => clone,
        boss: ActorId = boss => copy,
        hold: EventHpHold = hold => copy,
        pub(super) scenes: Vec<Arc<Scene>> = scenes => clone,
        pub(super) formation: Vec<[f32; 3]> =
            battle.actors().iter().map(|actor| actor.position).collect() => clone,
        reserve: Option<ActorId> = reserve => copy,
        audio: Vec<resonance_events::AudioCommand> => clone,
        dissolve: u8 => copy,
    }
    fn ready(
        opening: Playback,
        rescue: Rescue,
        (boss, hold): (ActorId, EventHpHold),
        scenes: Vec<Arc<Scene>>,
        reserve: Option<ActorId>,
        battle: &Battle,
    ) -> Self;
}

impl Sequence {
    // Starting a different event changes resource and operation ownership.
    pub(super) fn prediction_available(&self) -> bool {
        self.rescue
            .as_ref()
            .is_none_or(|rescue| !matches!(rescue.start, Trigger::Ready))
    }
    pub(super) fn new(
        plan: Plan,
        party: Party,
        boss: (ActorId, EventHpHold),
        battle: &Battle,
    ) -> Result<Self> {
        let scenes = [&plan.opening.scene, &plan.rescue.scene]
            .into_iter()
            .flatten()
            .cloned()
            .collect();
        // The native rescue script activates actor 9; its scene declares that actor's owner.
        let reserve = if let Some(scene) = &plan.rescue.scene {
            let owner = scene
                .party_actors
                .get(&9)
                .context("native rescue scene has no declared reserve owner")?;
            let slot = party
                .formation
                .iter()
                .take(4)
                .position(|key| key == owner)
                .context("native rescue owner is not in the prepared party")?;
            Some(ActorId::from_index(slot)?)
        } else {
            None
        };
        let opening = plan.opening.enter(&party)?;
        let rescue = Rescue {
            program: plan.rescue,
            party: Arc::new(party),
            start: Trigger::CombatTick(plan.rescue_ticks),
        };
        Ok(Self::ready(opening, rescue, boss, scenes, reserve, battle))
    }

    pub(super) fn apply_view(&self, frame: &mut BattleFrame) -> Result<()> {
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
        self.rescue.is_none() && self.playback.is_none()
    }

    pub(super) fn step(&mut self, battle: &mut Battle, confirm: bool) -> Result<Visit> {
        let ticks = battle.ledger().combat_ticks;
        let visit = self.advance(ticks, confirm)?;
        let stage = self
            .playback
            .as_mut()
            .and_then(|playback| playback.events.world.battle_event.as_mut());
        if stage.is_some_and(|stage| std::mem::take(&mut stage.activate_reserve)) {
            let reserve = self
                .reserve
                .context("battle rescue has no prepared reserve")?;
            battle.activate_event_party_member(reserve)?;
        }
        // The enemy callback and the field script each specify their own deadline.
        let hold = (ticks < self.hold.hold_ticks).then_some((self.boss, self.hold));
        battle.hold_event_boss_hp(hold)?;
        Ok(visit)
    }

    pub(super) fn take_audio(&mut self) -> Vec<resonance_events::AudioCommand> {
        if let Some(playback) = &mut self.playback {
            self.audio.append(&mut playback.events.world.audio_commands);
        }
        std::mem::take(&mut self.audio)
    }

    /// Event completion publishes an ordinary held view before combat resumes.
    fn advance(&mut self, combat_ticks: u32, confirm: bool) -> Result<Visit> {
        if let Some(playback) = &mut self.playback {
            let entering = self.rescue.is_none() && playback.events.tick() == 0;
            playback.step(confirm)?;
            if !playback.finished() {
                return Ok(Visit::Event { entering });
            }
            self.audio.append(&mut playback.events.world.audio_commands);
            self.playback = None;
            return Ok(Visit::Return);
        }
        let Some(rescue) = &mut self.rescue else {
            return Ok(Visit::Combat);
        };
        rescue.start = match rescue.start {
            Trigger::CombatTick(deadline) if combat_ticks < deadline => return Ok(Visit::Combat),
            Trigger::CombatTick(_) => Trigger::Dissolve,
            Trigger::Dissolve => Trigger::Ready,
            Trigger::Ready => {
                self.playback = Some(rescue.program.enter(&rescue.party)?);
                self.rescue = None;
                return Ok(Visit::Enter);
            }
        };
        Ok(Visit::Transition)
    }
}

/// Applied after ordinary combat publication while the event owns presentation.
fn apply_view(events: &EventRuntime, frame: &mut BattleFrame) -> Result<()> {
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
    frame.camera = Some(resonance_battle::CameraPose::looking_at(eye, focus));
    frame.camera_fov_degrees = Some(view.vertical_fov_degrees);
    frame.camera_shot = None;
    Ok(())
}
