//! The encounter owns combat, results, and the final handoff to the field.
//! Each update advances the world once and applies result mutations directly.
use crate::prelude::*;
pub mod victory_selection;
use super::{
    Presentation, command,
    event::{self, Visit},
    results::{Candidate, Completed, PendingResults, ResultNotice},
};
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
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum QuickOrder {
    #[default]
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
    /// Sampled alongside confirm. A pending page consumes the press before settlement.
    pub more_result_pages: bool,
}

#[derive(Clone)]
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
    Ended(Option<Box<Completed>>),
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
resonance_events::scene_state! {
    pub struct Lifecycle {
        phase: Phase = Phase::Combat => clone,
        candidate: Option<Box<Candidate>> => clone,
        command: command::Owner = command::Owner::new(commands) => clone,
        events: Option<event::Sequence> => fork,
        entry_color: [u8; 3] => copy,
        entry_alpha: u8 = 255 => copy,
    }
    pub fn new(commands: Option<u8>) -> Self;
}

impl Lifecycle {
    /// Bind the suspended party once the prepared scene is ready. Replay
    /// openings can rebind their party before continuing in the main scene.
    pub fn admit(&mut self, candidate: Candidate) {
        self.candidate = Some(Box::new(candidate));
    }

    pub fn candidate(&self) -> Option<&Candidate> {
        self.candidate.as_deref()
    }
    pub fn candidate_mut(&mut self) -> Option<&mut Candidate> {
        self.candidate.as_deref_mut()
    }

    pub fn pending_results(&self) -> Option<PendingResults<'_>> {
        self.candidate()?
            .pending_results(matches!(self.phase, Phase::Closing | Phase::Finish))
    }

    pub fn completed(&self) -> Option<&Completed> {
        match &self.phase {
            Phase::Ended(completed) => completed.as_deref(),
            _ => None,
        }
    }

    pub fn take_completed(&mut self) -> Option<Completed> {
        match &mut self.phase {
            Phase::Ended(completed) => completed.take().map(|value| *value),
            _ => None,
        }
    }

    /// Host fixtures can begin at the game-over transfer without simulating
    /// actors, combat input and a full defeat presentation first.
    #[cfg(feature = "test-support")]
    pub fn end_defeated(&mut self, gameplay_random: resonance_events::GameplayRandom) {
        let candidate = self.candidate.take().expect("encounter is not active");
        let mut party = candidate.persistent_party().clone();
        for member in &mut party.members {
            member.hp = 0;
        }
        self.phase = Phase::Ended(Some(Box::new(Completed {
            party,
            gameplay_random,
            result: BattleResult::Defeat,
        })));
    }

    pub fn prediction_available(&self) -> bool {
        !matches!(self.phase, Phase::Finish | Phase::Ended(_))
            && self
                .events
                .as_ref()
                .is_none_or(event::Sequence::prediction_available)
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
    pub(super) fn into_event(self) -> Option<event::Playback> {
        self.events.and_then(|event| event.playback)
    }

    pub(super) fn take_event_audio(&mut self) -> Vec<resonance_events::AudioCommand> {
        self.events
            .as_mut()
            .map_or_else(Vec::new, event::Sequence::take_audio)
    }

    /// The last visit publishes both the final frame and the sole field
    /// continuation. No external consumer can finish an unrelated party.
    pub fn step(
        &mut self,
        battle: &mut Battle,
        input: Input,
        presentation: &mut impl Presentation,
    ) -> Result<BattleFrame> {
        (!matches!(self.phase, Phase::Ended(_))).require("encounter lifecycle has ended")?;
        let mut candidate = self.candidate.take().context("missing battle candidate")?;
        if battle.phase() != BattlePhase::Combat {
            self.command.close(Some(&mut candidate));
        }
        let result = if matches!(self.phase, Phase::Finish) {
            battle.finish_result().and_then(|frame| {
                let outcome = frame.outcome.as_ref().context("missing battle outcome")?;
                self.phase = Phase::Ended(Some(Box::new(candidate.finish(battle, outcome)?)));
                Ok(frame)
            })
        } else {
            let frame = self.advance(battle, input, &mut candidate, presentation);
            self.candidate = Some(candidate);
            frame
        };
        if result.is_err() {
            self.phase = Phase::Ended(None);
            self.command.close(self.candidate.as_deref_mut());
            self.command.events.clear();
            battle.invalidate();
        }
        result
    }

    fn advance(
        &mut self,
        battle: &mut Battle,
        input: Input,
        candidate: &mut Candidate,
        presentation: &mut impl Presentation,
    ) -> Result<BattleFrame> {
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
                    if let Some(events) = self.events.as_ref().filter(|e| e.restores_formation()) {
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
        Ok(frame)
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

    /// Presentation and prediction read the same live command session.
    /// Only lifecycle updates can advance or replace it.
    pub fn commands(&self) -> &command::Owner {
        &self.command
    }

    /// Bind the active controller, roster and scripts to the same visit.
    pub fn command_page(&self) -> Option<command::Page<'_>> {
        let frame = self.command.frame()?;
        let candidate = self.candidate()?;
        let script = candidate.command_script()?;
        (frame.shared() || !script.themed() || !script.commands.is_empty()).then_some(
            command::Page {
                frame,
                candidate,
                script,
            },
        )
    }

    pub fn take_menu_memory(&mut self) -> crate::menu::script::UiState {
        self.command.close(self.candidate.as_deref_mut());
        self.command.memory()
    }

    pub fn restore_menu_memory(&mut self, memory: crate::menu::script::UiState) {
        self.command.restore_memory(memory);
    }

    pub(super) fn take_menu_failure(&mut self) -> Option<anyhow::Error> {
        self.command.take_failure()
    }

    pub fn formation_notice(&self) -> Option<command::FormationNotice> {
        if matches!(self.phase, Phase::Combat) {
            self.command.formation_notice()
        } else {
            None
        }
    }

    pub fn recover_command_page(&mut self, battle: &mut Battle) -> Result<()> {
        self.command.return_to_strip(
            battle,
            self.candidate
                .as_deref_mut()
                .context("missing battle candidate")?,
        )
    }

    pub(super) fn take_command_events(&mut self) -> Vec<command::Event> {
        std::mem::take(&mut self.command.events)
    }

    /// Recognize a departure before updating combat. Return true only on the
    /// opening frame of a new transition, so that pose lasts a full update.
    fn recognize(
        &mut self,
        battle: &mut Battle,
        candidate: &mut Candidate,
        presentation: &mut impl Presentation,
    ) -> Result<bool> {
        use Phase::*;
        if !matches!(self.phase, Combat | BossDefeat) {
            return Ok(false);
        }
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
                    presentation.request(Request::DefeatNotice, None)?;
                    presentation.request(Request::StopMusic { fade_ms: 1500 }, None)?;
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
                        presentation.request(Request::EscapeNotice, None)?;
                        EscapeNotice {
                            delay: ESCAPE_NOTICE_DELAY,
                            speed: ESCAPE_FADE_STEP,
                        }
                    }
                },
            };
        }
        // The fade can begin during the boss's death motion. Wait for the
        // confirmed victory to select a performance and show the banner.
        if result == Some(BattleResult::Victory) {
            candidate.choose_victory(battle)?;
            presentation.request(Request::VictoryBanner, None)?;
            self.phase = VictoryFade;
        }
        Ok(entered)
    }

    fn advance_combat(
        &mut self,
        battle: &mut Battle,
        mut input: Input,
        candidate: &mut Candidate,
        presentation: &mut impl Presentation,
    ) -> Result<Vec<Cue>> {
        use Phase::*;
        use Request::SynchronizeResults;
        if !input.battle.paused {
            input.battle.paused =
                self.command
                    .advance(input.command, input.order, battle, candidate)?;
            if input.battle.paused && self.command.strip_open() {
                battle.frame_command_menu()?;
            }
        }
        if input.battle.paused {
            return candidate.world_update(battle, input.battle);
        }

        let entered = self.recognize(battle, candidate, presentation)?;
        let voice_busy = input.battle.voices.map(|v| v.announcements);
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
                presentation.request(SynchronizeResults, candidate.results())?;
                battle.begin_transition(FadeIn, [255; 3], VICTORY_FADE_IN_STEP)?;
                if candidate.result_style().play_music {
                    let music = Request::PlayMusic {
                        track: VICTORY_MUSIC,
                        fade_ms: 50,
                    };
                    presentation.request(music, None)?;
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
                        presentation.request(SynchronizeResults, candidate.results())?;
                    }
                } else if visible && input.confirm {
                    let compound = candidate.results().is_some_and(|results| {
                        results
                            .notices
                            .iter()
                            .any(|n| matches!(n, ResultNotice::CompoundEx { .. }))
                    });
                    let delay =
                        RESULT_CONFIRM_DELAY + u16::from(compound) * COMPOUND_EX_CONFIRM_DELAY;
                    if input.more_result_pages {
                        presentation.request(Request::NextResultPage, None)?;
                    } else if age > delay && !candidate.first_victory_exchange_playing(voice_busy) {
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
                    presentation.request(music, None)?;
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
                    candidate.record_escape();
                }
                self.phase = Finish;
            }
            _ => {}
        }
        Ok(cues)
    }
}

#[cfg(test)]
impl Lifecycle {
    pub(super) fn live_mut(&mut self) -> &mut Candidate {
        self.candidate_mut().expect("encounter is not active")
    }

    pub(super) fn into_candidate(self) -> Candidate {
        *self.candidate.expect("encounter is not active")
    }

    pub(super) fn enable_commands(&mut self, enabled: u8) {
        self.command = command::Owner::new(Some(enabled));
    }

    /// Drive the same final publication as a forced escape without running
    /// the authored notice, departure motion and transition in editor tests.
    pub(super) fn settle_escape(
        &mut self,
        battle: &mut Battle,
        display: &mut impl Presentation,
    ) -> Result<Completed> {
        battle.recognize_escape(true)?;
        (battle.recognize_result() == Some(BattleResult::Escaped))
            .require("escape not recognized")?;
        self.live_mut().record_escape();
        self.phase = Phase::Finish;
        self.step(battle, Input::default(), display)?;
        self.take_completed().context("missing escape outcome")
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod victory_tests;
