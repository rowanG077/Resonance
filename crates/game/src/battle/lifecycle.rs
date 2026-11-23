//! The encounter owns combat, results, and the final handoff to the field.
//! Each update advances the world once and applies result mutations directly.
pub mod victory_selection;
use super::{
    command,
    event::{self, Visit},
    results::{Candidate, Presentation, ResultNotice},
};
use anyhow::{Result, ensure};
use resonance_battle::{
    Battle, BattleFrame, BattleInput, BattlePhase, BattleResult, Cue, DepartureReason,
    TransitionKind::{FadeIn, FadeOut, WipeOut},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    VictoryBanner,
    SynchronizeResults,
    NextResultPage,
    DefeatNotice,
    EscapeNotice,
    PlayMusic { track: u16, fade_ms: u16 },
    StopMusic { fade_ms: u16 },
}

/// The three directional strategy presets, or a return to personal instructions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum QuickOrder {
    Cancel = 0,
    LeftPreset = 1,
    UpperPreset = 2,
    RightPreset = 3,
}

impl QuickOrder {
    pub(crate) fn preset_index(self) -> Option<usize> {
        (self as usize).checked_sub(1)
    }
}

#[derive(Debug, Default)]
pub struct Input {
    pub battle: BattleInput,
    pub command: command::Input,
    pub order: Option<QuickOrder>,
    pub confirm: bool,
    pub cook: bool,
}

#[derive(Clone, Copy)]
enum Phase {
    Combat,
    BossDefeat,
    VictoryFade,
    StageResults,
    Results(u16),
    Defeat(u8),
    EscapeNotice { delay: u8, speed: u8 },
    Closing,
    Finish,
    Finished,
    Faulted,
}

pub(crate) const VICTORY_MUSIC: u16 = 95;
pub(crate) const DEFEAT_MUSIC: u16 = 96;
// Alpha steps and scene ages use fixed 60 Hz battle updates.
const VICTORY_FADE_OUT_STEP: u8 = 6;
const VICTORY_FADE_IN_STEP: u8 = 5;
const RESULT_FADE_HOLD: u16 = 11;
const RESULT_PERFORMANCE_AGE: u16 = 40;
const RESULT_CONFIRM_DELAY: u16 = 120;
const COMPOUND_EX_CONFIRM_DELAY: u16 = 100;
const DEFEAT_NOTICE_DELAY: u8 = 90;
const ESCAPE_NOTICE_DELAY: u8 = 90;
const FORCED_ESCAPE_NOTICE_DELAY: u8 = 15;
const ESCAPE_FADE_STEP: u8 = 8;
const FORCED_ESCAPE_FADE_STEP: u8 = 4;
const CLOSING_WIPE_STEP: u8 = 4;
const DEFEAT_WIPE_STEP: u8 = 2;
const ENTRY_FADE_STEP: u8 = 16;
const ORDER_APPLY_DELAY: u8 = 60;
const ORDER_RESELECT_DELAY: u8 = 160;

pub struct Lifecycle {
    phase: Phase,
    command: command::Owner,
    command_setup: Option<command::Setup>,
    command_events: Vec<command::Event>,
    order: QuickOrder,
    order_age: u8,
    order_revision: u32,
    events: Option<event::Sequence>,
    entry_color: [u8; 3],
    entry_alpha: u8,
}

impl Lifecycle {
    pub fn prediction_available(&self) -> bool {
        !matches!(self.phase, Phase::Finish | Phase::Finished | Phase::Faulted)
            && self
                .events
                .as_ref()
                .is_none_or(event::Sequence::prediction_available)
    }
    pub fn fork_for_prediction(&self, fork: &mut resonance_events::OperationFork) -> Self {
        Self {
            phase: self.phase,
            entry_color: self.entry_color,
            entry_alpha: self.entry_alpha,
            command: self.command.clone(),
            command_setup: self.command_setup.clone(),
            command_events: self.command_events.clone(),
            order: self.order,
            order_age: self.order_age,
            order_revision: self.order_revision,
            events: self
                .events
                .as_ref()
                .map(|event| event.fork_for_prediction(fork)),
        }
    }

    pub fn new(command_setup: Option<command::Setup>) -> Self {
        Self {
            phase: Phase::Combat,
            command: command::Owner::default(),
            command_setup,
            command_events: Vec::new(),
            order: QuickOrder::Cancel,
            order_age: 0,
            order_revision: 0,
            events: None,
            entry_color: [0; 3],
            entry_alpha: 255,
        }
    }

    /// Keep a completed field cover through activation and fade it into combat.
    pub fn with_entry_color(mut self, color: [u8; 3]) -> Self {
        self.entry_color = color;
        self
    }

    /// A retained-screen shatter reveals the opening pose without another cover.
    pub fn without_entry_fade(mut self) -> Self {
        self.entry_alpha = 0;
        self
    }

    pub fn with_events(
        mut self,
        plan: event::Plan,
        party: resonance_events::party::Party,
        boss: (
            resonance_battle::ActorId,
            resonance_content::battle_action::EventHpHold,
        ),
        battle: &Battle,
    ) -> Result<Self> {
        self.events = Some(event::Sequence::new(plan, party, boss, battle)?);
        Ok(self)
    }

    pub fn has_events(&self) -> bool {
        self.events.is_some()
    }

    pub fn event_scenes(&self) -> &[std::sync::Arc<resonance_content::battle_event::Scene>] {
        self.events.as_ref().map_or(&[], |events| &events.scenes)
    }

    pub fn event(&self) -> Option<&event::Playback> {
        self.events
            .as_ref()
            .and_then(|event| event.playback.as_ref())
    }

    /// Move the isolated event's dialogue and camera state into its render endpoint.
    pub fn into_event(self) -> Option<event::Playback> {
        self.events.and_then(|event| event.playback)
    }

    pub fn take_event_audio(&mut self) -> Vec<resonance_events::AudioCommand> {
        self.events
            .as_mut()
            .map_or_else(Vec::new, event::Sequence::take_audio)
    }

    pub fn step(
        &mut self,
        battle: &mut Battle,
        input: Input,
        candidate: &mut Candidate,
        presentation: &mut impl Presentation,
    ) -> Result<BattleFrame> {
        ensure!(
            !matches!(self.phase, Phase::Finished | Phase::Faulted),
            "encounter lifecycle has ended"
        );
        if battle.phase() != BattlePhase::Combat {
            self.command.close(Some(candidate));
        }
        let result = (|| {
            if matches!(self.phase, Phase::Finish) {
                let frame = battle.finish_result()?;
                self.phase = Phase::Finished;
                return Ok(frame);
            }
            let visit = match &mut self.events {
                Some(events) => events.step(battle, input.confirm)?,
                None => Visit::Combat,
            };
            let cues = if visit == Visit::Combat {
                self.advance_combat(battle, input, candidate, presentation)?
            } else {
                self.command.close(Some(candidate));
                let paused = BattleInput {
                    paused: true,
                    ..Default::default()
                };
                let mut cues = candidate.world_update(battle, paused)?;
                match visit {
                    Visit::Enter => cues.extend(battle.clear_event_effects()?),
                    Visit::Return => {
                        if let Some(events) =
                            self.events.as_ref().filter(|e| e.restores_formation())
                        {
                            cues.extend(battle.resume_event_combat(&events.formation)?);
                        }
                    }
                    Visit::Transition => battle.advance_event_transition()?,
                    _ => {}
                }
                cues
            };
            let mut frame = battle.publish(cues);
            let paused = visit == Visit::Combat && frame.clock.feedback_paused();
            if !paused {
                self.entry_alpha = self.entry_alpha.saturating_sub(ENTRY_FADE_STEP);
            }
            if let Some(events) = &mut self.events {
                events.advance_dissolve(visit, paused);
            }
            self.apply_view(&mut frame)?;
            presentation.present(&frame)?;
            Ok(frame)
        })();
        if result.is_err() {
            self.phase = Phase::Faulted;
            self.command.close(Some(candidate));
            self.command_events.clear();
            battle.invalidate();
        }
        result
    }

    /// Publish the same cover during activation and ordinary encounter updates.
    pub fn apply_view(&self, frame: &mut BattleFrame) -> Result<()> {
        if let Some(events) = &self.events {
            events.apply_view(frame)?;
        }
        // Authored event fades take precedence over the shared entry cover.
        if self.entry_alpha != 0 && frame.event_fade.as_ref().is_none_or(|fade| fade.alpha == 0) {
            frame.event_fade = Some(resonance_battle::TransitionFrame {
                color: self.entry_color,
                alpha: self.entry_alpha,
                wipe: None,
            });
        }
        Ok(())
    }

    fn advance_combat(
        &mut self,
        battle: &mut Battle,
        mut input: Input,
        candidate: &mut Candidate,
        presentation: &mut impl Presentation,
    ) -> Result<Vec<Cue>> {
        if input.battle.paused {
            return candidate.world_update(battle, input.battle);
        }
        let phase = battle.phase();
        let accepts_orders = matches!(phase, BattlePhase::Entry | BattlePhase::Combat);
        let command_kind = self.command.input_kind();
        let admission = self
            .command_setup
            .as_ref()
            .and_then(|setup| setup.admission(battle, input.command.controller));
        let command =
            self.command
                .step_with_candidate(input.command, admission, battle, candidate)?;
        if accepts_orders
            && !command.consumed
            && command_kind == command::InputKind::Command
            && let Some(order) = input.order
            && (order != self.order || self.order_age >= ORDER_RESELECT_DELAY)
        {
            if order != self.order {
                self.command_events.push(command::Event::Cue(
                    symphonia_constants::EffectId::Navigate.raw(),
                ));
            }
            self.order = order;
            self.order_age = 0;
            self.order_revision = self.order_revision.wrapping_add(1);
        }
        self.command_events.extend(command.events);
        if accepts_orders {
            // Opening orders set the initial tactics. Mid-fight changes wait for the notice.
            if (phase == BattlePhase::Entry || self.order_age >= ORDER_APPLY_DELAY)
                && self.command.controller().is_none()
                && candidate.active_order() != self.order
            {
                candidate.apply_order(battle, self.order)?;
                if phase == BattlePhase::Combat {
                    battle.record_strategy_order(self.order != QuickOrder::Cancel);
                }
            }
            self.order_age = self.order_age.saturating_add(1).min(ORDER_RESELECT_DELAY);
        }
        input.battle.paused = command.paused;
        if input.battle.paused {
            if self.command.strip_open() {
                battle.frame_command_menu()?;
            }
            candidate.world_update(battle, input.battle)
        } else {
            self.advance(battle, input, candidate, presentation)
        }
    }

    pub fn command_controller(&self) -> Option<resonance_battle::ControllerPort> {
        self.command.controller()
    }

    pub fn order_selection(&self) -> QuickOrder {
        self.order
    }

    pub fn order_revision(&self) -> u32 {
        self.order_revision
    }

    pub fn command_input_kind(&self) -> command::InputKind {
        self.command.input_kind()
    }

    pub fn take_menu_memory(&mut self, candidate: Option<&mut Candidate>) -> command::Memory {
        self.command.close(candidate);
        self.command.memory()
    }

    pub fn restore_menu_memory(&mut self, memory: command::Memory) {
        self.command.restore_memory(memory);
    }

    /// Immutable command state is consumed directly by the presentation strip.
    pub fn command_frame(&self) -> Option<command::Frame> {
        self.command.frame()
    }

    pub fn take_menu_failure(&mut self) -> Option<anyhow::Error> {
        self.command.take_failure()
    }

    pub fn formation_notice(&self) -> Option<command::FormationNotice> {
        if matches!(self.phase, Phase::Combat) {
            self.command.formation_notice()
        } else {
            None
        }
    }

    pub fn recover_command_page(
        &mut self,
        battle: &mut Battle,
        candidate: &mut Candidate,
    ) -> Result<()> {
        self.command.return_to_strip(battle, candidate)
    }

    pub fn take_command_events(&mut self) -> Vec<command::Event> {
        std::mem::take(&mut self.command_events)
    }

    fn advance(
        &mut self,
        battle: &mut Battle,
        input: Input,
        candidate: &mut Candidate,
        presentation: &mut impl Presentation,
    ) -> Result<Vec<Cue>> {
        use Phase::*;
        let entered = if matches!(self.phase, Combat | BossDefeat) {
            let result = battle.recognize_update();
            let pending = battle.victory_pending();
            if !pending && result != Some(BattleResult::Victory) {
                self.phase = Combat;
            }
            let entered = matches!(self.phase, Combat) && (pending || result.is_some());
            if entered {
                self.phase = match result {
                    None | Some(BattleResult::Victory) => {
                        battle.begin_transition(FadeOut, [255; 3], VICTORY_FADE_OUT_STEP)?;
                        BossDefeat
                    }
                    Some(BattleResult::Defeat) => {
                        presentation.request(Request::DefeatNotice, None, battle)?;
                        presentation.request(Request::StopMusic { fade_ms: 1500 }, None, battle)?;
                        Defeat(0)
                    }
                    Some(BattleResult::Escaped) => match battle.departure_reason() {
                        Some(DepartureReason::EnemyRetreat) => {
                            battle.begin_transition(WipeOut, [0; 3], CLOSING_WIPE_STEP)?;
                            Closing
                        }
                        Some(DepartureReason::ForcedEscape) => EscapeNotice {
                            delay: FORCED_ESCAPE_NOTICE_DELAY,
                            speed: FORCED_ESCAPE_FADE_STEP,
                        },
                        _ => {
                            presentation.request(Request::EscapeNotice, None, battle)?;
                            EscapeNotice {
                                delay: ESCAPE_NOTICE_DELAY,
                                speed: ESCAPE_FADE_STEP,
                            }
                        }
                    },
                };
            }
            if result == Some(BattleResult::Victory) {
                candidate.choose_victory(battle)?;
                presentation.request(Request::VictoryBanner, None, battle)?;
                self.phase = VictoryFade;
            }
            entered
        } else {
            false
        };
        let voice_busy = input.battle.voice_busy;
        let mut cues = candidate.world_update(battle, input.battle)?;
        // A newly entered phase keeps its opening pose for one full frame.
        if entered {
            return Ok(cues);
        }

        match self.phase {
            BossDefeat | VictoryFade if battle.advance_victory_fade()? => {
                cues.extend(battle.retire_combat()?);
                self.phase = StageResults;
            }
            StageResults => {
                cues.extend(battle.stop_result_voices()?);
                cues.extend(candidate.prepare_results(battle)?);
                presentation.request(Request::SynchronizeResults, candidate.results(), battle)?;
                battle.begin_transition(FadeIn, [255; 3], VICTORY_FADE_IN_STEP)?;
                if candidate.result_style().play_music {
                    let music = Request::PlayMusic {
                        track: VICTORY_MUSIC,
                        fade_ms: 50,
                    };
                    presentation.request(music, None, battle)?;
                }
                self.phase = Results(0);
            }
            Results(age) => {
                if age == RESULT_PERFORMANCE_AGE {
                    candidate.start_victory_performance(battle)?;
                }
                cues.extend(candidate.result_advancement(battle, age));
                let visible = age >= RESULT_FADE_HOLD && battle.advance_transition()?;
                self.phase = Results(age.saturating_add(1));
                // Cooking owns a simultaneous press so its new outcome stays readable.
                if input.cook {
                    if candidate.update_cooking(battle)? {
                        presentation.request(
                            Request::SynchronizeResults,
                            candidate.results(),
                            battle,
                        )?;
                    }
                } else if visible && input.confirm {
                    let compound = candidate.results().is_some_and(|r| {
                        r.notices
                            .iter()
                            .any(|n| matches!(n, ResultNotice::CompoundEx { .. }))
                    });
                    let extra = if compound {
                        COMPOUND_EX_CONFIRM_DELAY
                    } else {
                        0
                    };
                    if !presentation.results_on_last_page() {
                        presentation.request(Request::NextResultPage, None, battle)?;
                    } else if age > RESULT_CONFIRM_DELAY + extra
                        && !candidate.first_victory_exchange_playing(voice_busy)
                    {
                        candidate.accept_victory()?;
                        battle.begin_transition(WipeOut, [0; 3], CLOSING_WIPE_STEP)?;
                        self.phase = Closing;
                    }
                }
            }
            Defeat(age) if age > DEFEAT_NOTICE_DELAY && input.confirm => {
                battle.begin_transition(WipeOut, [0; 3], DEFEAT_WIPE_STEP)?;
                self.phase = Closing;
            }
            Defeat(age) => {
                if age == DEFEAT_NOTICE_DELAY {
                    let music = Request::PlayMusic {
                        track: DEFEAT_MUSIC,
                        fade_ms: 100,
                    };
                    presentation.request(music, None, battle)?;
                }
                self.phase = Defeat(age.saturating_add(1));
            }
            EscapeNotice { delay: 0, speed } => {
                battle.begin_transition(FadeOut, [0; 3], speed)?;
                self.phase = Closing;
            }
            EscapeNotice { delay, speed } => {
                self.phase = EscapeNotice {
                    delay: delay - 1,
                    speed,
                }
            }
            Closing if battle.advance_transition()? => {
                if battle.recognize_result() == Some(BattleResult::Escaped)
                    && battle.departure_reason() != Some(DepartureReason::EnemyRetreat)
                {
                    candidate.record_escape(battle)?;
                }
                self.phase = Finish;
            }
            _ => {}
        }
        Ok(cues)
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod victory_tests;
