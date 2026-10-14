//! Type-checked traces of the same updates a caller sends to the battle.
//! Each row pairs the next input with the expected observation. The projection
//! can read live state, the published frame, or both. Nothing is serialized.
use super::action_request;
use crate::{ActionId, ActionKey, ActorFrame, ActorId, Battle, BattleFrame, BattleInput};
use crate::{ApproachParameters, Control, Cue, HitResult, PreparedBattle, Side};
use anyhow::{Context, Result, ensure};
use std::fmt::Debug;

/// Positions are specified in the horizontal XZ plane, before spawn and
/// formation offsets are calculated. Side and control are independent.
pub(crate) fn formation(
    seed: u64,
    radius: Option<f32>,
    rows: impl IntoIterator<Item = (Side, Control, [f32; 2])>,
) -> PreparedBattle {
    let actors = rows
        .into_iter()
        .map(|(side, control, [x, z])| {
            let mut actor = super::actor(side);
            actor.control = control;
            actor.position = [x, 0., z];
            actor.body.collider = radius.map(crate::Collider::sphere);
            actor
        })
        .collect();
    super::prepare_actors(actors, seed)
}

pub(crate) fn approach([minimum, maximum]: [f32; 2]) -> ApproachParameters {
    ApproachParameters {
        minimum,
        maximum,
        motion: None,
        motion_rate: 0.5,
        speed: 6.,
        turn_ticks: 8,
    }
}

/// Runs one sequence on a mutable subject, including lower-level models that
/// do not produce a BattleFrame. Report both the row number and the input.
#[track_caller]
pub(crate) fn check_steps<S, I: Debug, O: PartialEq + Debug>(
    state: &mut S,
    rows: impl IntoIterator<Item = (I, O)>,
    mut observe: impl FnMut(&mut S, &I) -> Result<O>,
) -> Result<()> {
    for (number, (input, expected)) in (1..).zip(rows) {
        let actual =
            observe(state, &input).with_context(|| format!("step {number} with {input:?}"))?;
        assert_eq!(actual, expected, "step {number} with {input:?}");
    }
    Ok(())
}

#[derive(Clone, Debug)]
pub(crate) enum Step {
    Tick,
    Pause,
    Start(u8, usize, u8),
    Interrupt(ActionId),
    Input(BattleInput),
    /// Observe the last frame of this many gameplay visits. For assertions
    /// on every visit, supply a row per visit with repeat_n or map.
    Wait(u32),
    /// Repeat the exact sample, including pressed and released edges.
    Hold(BattleInput, u32),
}

impl Battle {
    pub(crate) fn has_sequence(&self, action: ActionKey) -> bool {
        self.sequences()
            .any(|(_, sequence)| sequence.action == action)
    }

    pub(crate) fn idle(&mut self) -> Result<BattleFrame> {
        self.step(BattleInput::default())
    }

    /// Observe every update, including the last allowed one. The caller gets
    /// the first matching frame without accidentally advancing past it.
    #[track_caller]
    pub(crate) fn idle_until(
        &mut self,
        limit: usize,
        observed: impl FnMut(&Battle, &BattleFrame) -> bool,
    ) -> Result<BattleFrame> {
        self.drive_until(limit, |_, _| BattleInput::default(), observed)
    }

    pub(crate) fn step_paused(&mut self) -> Result<BattleFrame> {
        self.step(BattleInput {
            paused: true,
            ..Default::default()
        })
    }

    pub(crate) fn step_interrupt(&mut self, action: ActionId) -> Result<BattleFrame> {
        self.step(BattleInput {
            interrupt: vec![action],
            ..Default::default()
        })
    }

    pub(crate) fn play(&mut self, step: Step) -> Result<BattleFrame> {
        use Step::*;
        match step {
            Tick => self.idle(),
            Pause => self.step_paused(),
            Start(actor, action, target) => {
                self.step(action_request(actor, ActionKey(action), target).into())
            }
            Interrupt(action) => self.step_interrupt(action),
            Input(input) => self.step(input),
            Wait(n) => {
                ensure!(n > 0, "a wait must produce a frame");
                step_idle(self, n - 1)?;
                self.idle()
            }
            Hold(input, n) => {
                ensure!(n > 0, "a hold must produce a frame");
                for _ in 1..n {
                    self.step(input.clone())?;
                }
                self.step(input)
            }
        }
    }

    /// Run one visit per input until a state transition occurs. Compute the
    /// next input from the live battle, then inspect the resulting publication.
    #[track_caller]
    pub(crate) fn drive_until(
        &mut self,
        limit: usize,
        mut next: impl FnMut(&Battle, usize) -> BattleInput,
        mut observed: impl FnMut(&Battle, &BattleFrame) -> bool,
    ) -> Result<BattleFrame> {
        for tick in 0..limit {
            let frame = self.step(next(self, tick))?;
            if observed(self, &frame) {
                return Ok(frame);
            }
        }
        anyhow::bail!(
            "{} expected an observation within {limit} updates",
            std::panic::Location::caller()
        )
    }

    /// Keep the action key observed on the start visit. The sequence may be
    /// over by the end of the trace, especially when an attack is interrupted.
    pub(crate) fn starts_during(
        &mut self,
        owner: ActorId,
        inputs: impl IntoIterator<Item = BattleInput>,
    ) -> Result<Vec<(ActionId, Option<ActionKey>)>> {
        let mut starts = Vec::new();
        for input in inputs {
            let frame = self.step(input)?;
            starts.extend(
                frame
                    .started_actions(owner)
                    .map(|id| (id, self.action_definition(id))),
            );
        }
        Ok(starts)
    }

    #[track_caller]
    pub(crate) fn trace<O: Debug + PartialEq>(
        &mut self,
        rows: impl IntoIterator<Item = (Step, O)>,
        mut observe: impl FnMut(&Battle, &BattleFrame) -> O,
    ) -> Result<()> {
        check_steps(self, rows, |battle, step| {
            let frame = battle.play(step.clone())?;
            Ok(observe(battle, &frame))
        })
    }

    #[track_caller]
    pub(crate) fn trace_actor<O: Debug + PartialEq>(
        &mut self,
        actor: ActorId,
        rows: impl IntoIterator<Item = (Step, O)>,
        mut observe: impl FnMut(&ActorFrame) -> O,
    ) -> Result<()> {
        self.trace(rows, |_, frame| observe(&frame.actors[actor.index()]))
    }

    #[track_caller]
    pub(crate) fn check_steps<I: Debug, O: PartialEq + Debug>(
        &mut self,
        rows: impl IntoIterator<Item = (I, O)>,
        observe: impl FnMut(&mut Self, &I) -> Result<O>,
    ) -> Result<()> {
        check_steps(self, rows, observe)
    }
}

impl BattleFrame {
    pub(crate) fn has_cue(&self, predicate: impl FnMut(&Cue) -> bool) -> bool {
        self.cues.iter().any(predicate)
    }

    pub(crate) fn count_cues(&self, mut predicate: impl FnMut(&Cue) -> bool) -> usize {
        self.cues.iter().filter(|cue| predicate(cue)).count()
    }

    pub(crate) fn started_actions(&self, owner: ActorId) -> impl Iterator<Item = ActionId> + '_ {
        self.cues.iter().filter_map(move |cue| match cue {
            Cue::Started { actor, action, .. } if *actor == owner => Some(*action),
            _ => None,
        })
    }

    pub(crate) fn hits_on(&self, target: ActorId) -> impl Iterator<Item = &HitResult> {
        self.cues.iter().filter_map(move |cue| match cue {
            Cue::Hit { actor, result, .. } if *actor == target => Some(result),
            _ => None,
        })
    }
}

/// Advance a fixture when only the resulting state is relevant to its assertions.
pub(crate) fn step_idle(battle: &mut Battle, ticks: u32) -> Result<()> {
    for _ in 0..ticks {
        battle.idle()?;
    }
    Ok(())
}
