//! Type-checked traces of the same updates a caller sends to the battle.
//! Each row pairs the next input with the expected observation. The projection
//! can read live state, the published frame, or both. Nothing is serialized.
use super::action_request;
use crate::{ActionId, ActionKey, ActorFrame, ActorId, Battle, BattleFrame, BattleInput};
use crate::{ApproachParameters, Control, Cue, HitResult, PreparedBattle, Side};
use anyhow::{Context, Result};
use resonance_content::Required;
use std::fmt::Debug;

/// Positions are specified in the horizontal XZ plane, before spawn and
/// formation offsets are calculated. Side and control are independent.
pub(crate) fn formation(
    seed: u64,
    radius: Option<f32>,
    rows: impl IntoIterator<Item = (Side, Control, [f32; 2])>,
) -> PreparedBattle {
    let actors = rows.into_iter().map(|(side, control, [x, z])| {
        let mut actor = super::actor(side).at([x, 0., z]).controlled(control);
        actor.body.collider = radius.map(crate::Collider::sphere);
        actor
    });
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
    /// Observe the last frame of this many gameplay visits. For assertions
    /// on every visit, supply a row per visit with repeat_n or map.
    Wait(u32),
    /// Repeat the exact sample, including pressed and released edges.
    Hold(BattleInput, u32),
}

impl<I: Into<BattleInput>> From<I> for Step {
    fn from(sample: I) -> Self {
        Self::Hold(sample.into(), 1)
    }
}

// Use commands! for a sequence whose observations differ between stages.
// A stage can arrange the battle, play commands in order, and inspect the
// last frame. Bound names stay in scope for later stages.
//
//     case(b[OWNER] = fixture()?) {
//         Start(0, 0, 1) -> first => [first.actions.len() => 1];
//         Pause, Wait(2) [live] -> frame[published] => [published.hp => live.hp];
//         { let id = first.actions[0].0; } Interrupt(id) => [b.action_age(id) => None];
//     }
//
// The actor selector is optional for cases that only inspect whole frames.
// [live] borrows the current actor, while frame[published] keeps a snapshot.
macro_rules! commands {
    ($(
        $case:ident($b:ident $([$id:expr])? = $setup:expr $(; $row:pat in $rows:expr)?) {
            $(
                $({$($arrange:tt)*})? $($command:ident $(($($args:tt)*))?),*
                $([$actor:pat])? $(-> $frame:ident $([$published:pat])?)? => [$($checks:tt)+];
            )+
        }
    )+) => {
        resonance_content::scenarios! {
            $($case(($b, _actor_id) = ($setup, ($($id)?)) $(; $row in $rows)?) {
                $({
                    $($($arrange)*)?
                    let _visit = {
                        $($b.play($command $(($($args)*))?).map_err(|error| {
                            error.context(concat!(stringify!($case), " playing ",
                                stringify!($command $(($($args)*))?)))
                        })?);*
                    };
                    $(let $actor = &$b.actors[*_actor_id];)?
                    $(let $frame = _visit; $(let $published = &$frame.actors[*_actor_id];)?)?
                } => [$($checks)+];)+
            })+
        }
    };
}

pub(crate) use commands;

impl Step {
    /// Expand a hold into independent visits, including the original input
    /// on the final tick. A single tick need not clone any input vectors.
    fn inputs(self) -> Result<impl ExactSizeIterator<Item = BattleInput>> {
        use Step::*;
        let mut input = BattleInput::default();
        let mut ticks = 1;
        match self {
            Tick => {}
            Pause => input.paused = true,
            Start(actor, action, target) => {
                input
                    .actions
                    .push(action_request(actor, ActionKey(action), target))
            }
            Interrupt(action) => input.interrupt.push(action),
            Wait(n) => ticks = n,
            Hold(sample, n) => (input, ticks) = (sample, n),
        }
        (ticks > 0).require("a step must produce a frame")?;
        Ok(std::iter::repeat_n(input, ticks as usize))
    }
}

impl Battle {
    /// Admit a preselected action without running the actor clock. Bind the
    /// start to the requesting actor even when another participant also acts.
    pub(crate) fn admit(&mut self, request: crate::ActionRequest) -> Result<ActionId> {
        let start = self.cues.len();
        self.start_admitted_action(request)?;
        super::cue_values!(self.cues[start..], Cue::Started { actor, action, .. }
            if *actor == request.actor => *action)
        .next()
        .context("admitted action did not start")
    }

    pub(crate) fn has_sequence(&self, action: ActionKey) -> bool {
        self.sequences().any(|sequence| sequence.action == action)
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

    /// Observe every publication, including intermediate frames of a Hold or
    /// Wait. This is the one place timed commands turn into simulation visits.
    pub(crate) fn visit(
        &mut self,
        steps: impl IntoIterator<Item = impl Into<Step>>,
        mut observe: impl FnMut(&Battle, BattleFrame),
    ) -> Result<()> {
        for step in steps {
            for input in step.into().inputs()? {
                let frame = self.step(input)?;
                observe(self, frame);
            }
        }
        Ok(())
    }

    /// Keep only the final publication of a nonempty command.
    pub(crate) fn play(&mut self, step: impl Into<Step>) -> Result<BattleFrame> {
        let mut last = None;
        self.visit([step], |_, frame| last = Some(frame))?;
        last.context("a command must produce a frame")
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

    /// Return the number of visits through the first matching activity.
    #[track_caller]
    pub(crate) fn until_activity(
        &mut self,
        actor: ActorId,
        expected: crate::Activity,
        limit: usize,
    ) -> Result<usize> {
        let mut visits = 0;
        self.idle_until(limit, |battle, _| {
            visits += 1;
            battle.activity(actor) == expected
        })
        .with_context(|| format!("{actor:?} did not reach {expected:?}"))?;
        Ok(visits)
    }

    /// Keep the action key observed on the start visit. The sequence may be
    /// over by the end of the trace, especially when an attack is interrupted.
    pub(crate) fn starts_during(
        &mut self,
        owner: ActorId,
        steps: impl IntoIterator<Item = impl Into<Step>>,
    ) -> Result<Vec<(ActionId, Option<ActionKey>)>> {
        let mut starts = Vec::new();
        self.visit(steps, |battle, frame| {
            starts.extend(
                frame
                    .started_actions(owner)
                    .map(|id| (id, battle.action_definition(id))),
            );
        })?;
        Ok(starts)
    }

    /// One-based visits since the start of this input sequence. Retain every matching
    /// cue in publication order, including duplicates on the same visit and events
    /// during pauses. A short list of expected events also checks all the gaps.
    pub(crate) fn timeline<T>(
        &mut self,
        steps: impl IntoIterator<Item = impl Into<Step>>,
        mut select: impl FnMut(Cue) -> Option<T>,
    ) -> Result<Vec<(u32, T)>> {
        let mut tick = 0;
        let mut events = vec![];
        self.visit(steps, |_, frame| {
            tick += 1;
            events.extend(
                frame
                    .cues
                    .into_iter()
                    .filter_map(&mut select)
                    .map(|event| (tick, event)),
            );
        })?;
        Ok(events)
    }

    pub(crate) fn record(
        &mut self,
        steps: impl IntoIterator<Item = impl Into<Step>>,
    ) -> Result<Vec<Cue>> {
        let mut cues = Vec::new();
        self.visit(steps, |_, frame| cues.extend(frame.cues))?;
        Ok(cues)
    }

    #[track_caller]
    pub(crate) fn trace<I: Clone + Debug + Into<Step>, O: Debug + PartialEq>(
        &mut self,
        rows: impl IntoIterator<Item = (I, O)>,
        mut observe: impl FnMut(&Battle, &BattleFrame) -> O,
    ) -> Result<()> {
        check_steps(self, rows, |battle, step| {
            let frame = battle.play(step.clone())?;
            Ok(observe(battle, &frame))
        })
    }

    #[track_caller]
    pub(crate) fn trace_actor<I: Clone + Debug + Into<Step>, O: Debug + PartialEq>(
        &mut self,
        actor: ActorId,
        rows: impl IntoIterator<Item = (I, O)>,
        mut observe: impl FnMut(&ActorFrame) -> O,
    ) -> Result<()> {
        self.trace(rows, |_, frame| observe(&frame.actors[actor]))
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

    #[track_caller]
    pub(crate) fn first_start(&self, owner: ActorId) -> ActionId {
        self.started_actions(owner)
            .next()
            .unwrap_or_else(|| panic!("no action start for {owner:?} in {:?}", self.cues))
    }

    /// Use the launch cue to distinguish a new projectile from an older
    /// one that is still visible. These probes require a visible birth.
    pub(crate) fn launches(
        &self,
        source: ActionId,
    ) -> impl Iterator<Item = &crate::ProjectileFrame> {
        self.cues
            .iter()
            .filter_map(move |cue| match cue {
                Cue::ProjectileStarted {
                    projectile, action, ..
                } if *action == source => Some(*projectile),
                _ => None,
            })
            .map(|id| {
                self.projectiles
                    .iter()
                    .find(|p| p.id == id)
                    .expect("missing launch frame")
            })
    }

    pub(crate) fn release_count(&self) -> usize {
        super::count_cues!(self.cues, Cue::Released { .. })
    }

    pub(crate) fn sounds(&self) -> Vec<u16> {
        super::cue_values!(self.cues, Cue::Sound {sound: crate::Sound::Cue(id), ..} => *id)
            .collect()
    }

    #[track_caller]
    pub(crate) fn first_hit(&self, target: ActorId) -> &HitResult {
        self.hits_on(target)
            .next()
            .unwrap_or_else(|| panic!("no hit on {target:?} in {:?}", self.cues))
    }

    pub(crate) fn hits_on(&self, target: ActorId) -> impl Iterator<Item = &HitResult> {
        self.cues.iter().filter_map(move |cue| match cue {
            Cue::Hit { actor, result, .. } if *actor == target => Some(result),
            _ => None,
        })
    }
}
