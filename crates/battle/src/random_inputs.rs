//! Strict, finite random inputs for a directly admitted validation action.
use crate::{ActionId, ActorId, Battle, HammerRing, ProjectileScatter};
use anyhow::{Context, Result, ensure};
use resonance_content::Required;
use std::collections::{BTreeSet, VecDeque};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Contact {
    Attached,
    Projectile(u64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Key {
    pub clock: u32,
    pub owner: ActorId,
    pub target: ActorId,
    pub action: u64,
    pub contact: Contact,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum CriticalRole {
    Chance,
    Roll,
}

#[derive(Debug, Clone)]
pub struct Positioning {
    pub clock: u32,
    pub owner: ActorId,
    pub target: ActorId,
    pub action: u64,
    pub values: Vec<u16>,
}

// A missing optional stream leaves the native draw in charge. A present
// empty stream instead rejects every draw. Keep this distinction all the way
// from fixture validation to replay and its final unused-input report.
macro_rules! channels {
    (@row $name:ident { $($field:ident: $ty:ty),+ }) => {
        #[derive(Debug, Clone)]
        pub struct $name { pub key: Key, $(pub $field: $ty,)+ }
    };
    (required { $( $req:ident($req_label:literal) : $required:ident $fields:tt )+ }
     optional { $( $opt:ident($opt_label:literal) : $optional:ident $extra:tt )+ }) => {
        $(channels!(@row $required $fields);)+
        $(channels!(@row $optional $extra);)+

        #[derive(Default)]
        pub struct RecordedInputs {
            $(pub $req: Vec<$required>,)+
            $(pub $opt: Option<Vec<$optional>>,)+
            pub positioning: Option<Vec<Positioning>>,
        }

        #[derive(Clone)]
        struct Queues {
            $($req: VecDeque<$required>,)+
            $($opt: Option<VecDeque<$optional>>,)+
            positioning: Option<VecDeque<Positioning>>,
        }

        impl RecordedInputs {
            fn keys(&self) -> impl Iterator<Item = Key> + '_ {
                std::iter::empty()
                    $(.chain(self.$req.iter().map(|r| r.key)))+
                    $(.chain(self.$opt.iter().flatten().map(|r| r.key)))+
            }

            fn into_queues(self) -> Queues {
                Queues {
                    $($req: self.$req.into(),)+
                    $($opt: self.$opt.map(Into::into),)+
                    positioning: self.positioning.map(Into::into),
                }
            }
        }

        impl Queues {
            fn finish(&self) -> Result<()> {
                let streams = [
                    $((self.$req.len(), $req_label),)+
                    $((self.$opt.as_ref().map_or(0, VecDeque::len), $opt_label),)+
                    (self.positioning.as_ref().map_or(0, VecDeque::len), "positioning"),
                ];
                if streams.iter().any(|&(n, _)| n != 0) {
                    let report = streams.map(|(n, label)| format!("{n} {label}"));
                    anyhow::bail!("unused random inputs: {}", report.join(", "));
                }
                Ok(())
            }
        }
    };
}

channels! {
    required {
        scatter("scatter"): Scatter { values: [u16; 3], distribution: ProjectileScatter }
        hammer_ring("hammer ring"): HammerRingLaunch {
            index: u8, values: [u16; 3], distribution: HammerRing
        }
        velocity("velocity"): Velocity { axis: usize, amplitude: f32, value: u16 }
        stun("stun"): Stun { value: u16, chance_percent: u16 }
    }
    optional {
        ailments("ailment"): Ailment {
            condition: crate::HitCondition, resistance: bool, value: u16
        }
        seals("seal"): Seal {
            condition: crate::conditions::Condition, chance_percent: u16, percentile: u16
        }
        criticals("critical"): Critical { role: CriticalRole, value: u16 }
        targets("target"): TargetChoice { candidates: Vec<ActorId> }
    }
}

// Inspect each contact before consuming it. In particular an absent optional
// stream skips even the admission check and leaves the battle RNG in charge.
macro_rules! draw {
    ($name:ident($key:ident, $($arg:ident: $ty:ty),+) -> $out:ty,
     $stream:ident.$field:ident, $missing:literal, |$input:ident| $checks:tt) => {
        pub(crate) fn $name(&mut self, $key: Key, $($arg: $ty),+) -> Result<$out> {
            let $key = self.key($key)?;
            let rows = &mut self.rows.$stream;
            let $input = rows.front().context($missing)?;
            $checks
            Ok(rows.pop_front().unwrap().$field)
        }
    };
    (optional $name:ident($key:ident, $($arg:ident: $ty:ty),+),
     $stream:ident.$field:ident, $missing:literal, |$input:ident| $checks:tt) => {
        pub(crate) fn $name(&mut self, $key: Key, $($arg: $ty),+) -> Result<Option<u16>> {
            if self.rows.$stream.is_none() {
                return Ok(None);
            }
            let $key = self.key($key)?;
            let rows = self.rows.$stream.as_mut().unwrap();
            let $input = rows.front().context($missing)?;
            $checks
            Ok(Some(rows.pop_front().unwrap().$field))
        }
    };
}

#[derive(Clone)]
pub(crate) struct Inputs {
    origin: u32,
    owner: ActorId,
    action: u64,
    admission: ActionId,
    actions: BTreeSet<ActionId>,
    admitted: bool,
    rows: Queues,
}

impl Inputs {
    pub(crate) fn positioning(
        &mut self,
        clock: u32,
        owner: ActorId,
        target: ActorId,
    ) -> Result<Option<Vec<u16>>> {
        if owner != self.owner {
            return Ok(None);
        }
        let Some(rows) = &mut self.rows.positioning else {
            return Ok(None);
        };
        let row = rows.front().context("extra positioning search")?;
        (self.admitted
            && clock.checked_sub(self.origin) == Some(row.clock)
            && target == row.target)
            .require("positioning search clock or target differs")?;
        Ok(Some(rows.pop_front().unwrap().values))
    }

    pub(crate) fn target(
        &mut self,
        clock: u32,
        owner: ActorId,
        action: ActionId,
        projectile: u64,
        candidates: &[ActorId],
    ) -> Result<Option<usize>> {
        let Some(inputs) = &self.rows.targets else {
            return Ok(None);
        };
        let input = inputs.front().context("extra target choice")?;
        let key = self.key(Key {
            clock,
            owner,
            action: action.0,
            target: input.key.target,
            contact: Contact::Projectile(projectile),
        })?;
        (input.key == key && candidates == input.candidates)
            .require("target choice action or candidates differ")?;
        let choice = candidates
            .iter()
            .position(|actor| *actor == input.key.target)
            .context("recorded target is unavailable")?;
        self.rows.targets.as_mut().unwrap().pop_front();
        Ok(Some(choice))
    }

    pub(crate) fn owns_action(&self, action: ActionId) -> bool {
        self.actions.contains(&action)
    }

    /// Only requested streams need a contact key. In particular unrecorded
    /// damage on a detached weapon uses the ordinary battle RNG.
    pub(crate) fn damage(
        &mut self,
        draw: crate::damage::Draw,
        key: impl FnOnce() -> Result<Key>,
        condition: Option<crate::HitCondition>,
    ) -> Result<Option<u16>> {
        use crate::damage::Draw::*;
        match draw {
            Ailment | AilmentResistance if self.rows.ailments.is_some() => {
                self.ailment(key()?, condition, matches!(draw, AilmentResistance))
            }
            CriticalChance | Critical if self.rows.criticals.is_some() => {
                let role = if matches!(draw, CriticalChance) {
                    CriticalRole::Chance
                } else {
                    CriticalRole::Roll
                };
                self.critical(key()?, role)
            }
            _ => Ok(None),
        }
    }

    fn key(&self, mut actual: Key) -> Result<Key> {
        self.actions
            .contains(&ActionId(actual.action))
            .require("random input action identity differs")?;
        actual.action = self.action;
        actual.clock = actual
            .clock
            .checked_sub(self.origin)
            .context("random input requested before action admission")?;
        Ok(actual)
    }

    pub(crate) fn released(&mut self, owner: ActorId, parent: Option<ActionId>, action: ActionId) {
        if owner == self.owner && parent.is_some_and(|id| self.actions.contains(&id)) {
            self.actions.insert(action);
        }
    }

    draw! {
        scatter(key, distribution: ProjectileScatter) -> [u16; 3],
        scatter.values, "extra scatter draw", |input| {
            (input.key == key)
                .require_with(|| format!("scatter input key differs: {:?} / {key:?}", input.key))?;
            (input.distribution == distribution)
                .require("scatter input distribution differs")?;
        }
    }
    draw! {
        hammer_ring(key, index: u8, distribution: HammerRing) -> [u16; 3],
        hammer_ring.values, "extra hammer ring draw", |input| {
            (input.key == key && input.index == index && input.distribution == distribution)
                .require("hammer ring input key, index or distribution differs")?;
        }
    }
    draw! {
        stun(key, chance_percent: u16) -> u16,
        stun.value, "extra stun draw", |input| {
            (input.key == key)
                .require_with(|| format!("stun input key differs: {:?} / {key:?}", input.key))?;
            (input.chance_percent == chance_percent)
                .require("stun input chance differs")?;
        }
    }
    draw! {
        velocity(key, axis: usize, amplitude: f32) -> u16,
        velocity.value, "extra velocity jitter draw", |input| {
            (input.key == key && input.axis == axis && input.amplitude == amplitude)
                .require("velocity jitter input key or distribution differs")?;
        }
    }
    draw! {
        optional seal(key, condition: crate::conditions::Condition, chance_percent: u16),
        seals.percentile, "extra seal draw", |input| {
            (input.key == key && input.condition == condition
                && input.chance_percent == chance_percent)
                .require("seal input contact, condition or chance differs")?;
        }
    }
    draw! {
        optional ailment(key, condition: Option<crate::HitCondition>, resistance: bool),
        ailments.value, "extra ailment draw", |input| {
            (input.key == key && Some(input.condition) == condition
                && input.resistance == resistance)
                .require("ailment input contact, condition or draw role differs")?;
        }
    }
    draw! {
        optional critical(key, role: CriticalRole),
        criticals.value, "extra critical draw", |input| {
            (input.key == key && input.role == role)
                .require("critical input contact or draw role differs")?;
        }
    }
}

/// Rows are chronological. Independent draws at the same contact need
/// distinct roles (velocity axis, resistance, critical chance or roll).
fn ordered<T, R: Ord>(rows: &[T], identify: impl Fn(&T) -> (Key, R)) -> bool {
    let mut previous = 0;
    let mut seen = BTreeSet::new();
    rows.iter().all(|row| {
        let (key, role) = identify(row);
        let valid = key.clock >= previous && seen.insert((key, role));
        previous = key.clock;
        valid
    })
}

impl RecordedInputs {
    fn validate(&self, actors: usize) -> Result<(ActorId, u64)> {
        let positions = self.positioning.as_deref().unwrap_or_default();
        let identity = self
            .keys()
            .next()
            .map(|key| (key.owner, key.action))
            .or_else(|| positions.first().map(|r| (r.owner, r.action)))
            .context("empty random input fixture")?;
        let valid = |owner: ActorId, action, target: ActorId| {
            (owner, action) == identity
                && owner.index() < actors
                && target.index() < actors
                && action != 0
        };
        self.keys()
            .all(|k| valid(k.owner, k.action, k.target) && k.contact != Contact::Projectile(0))
            .require("random inputs must belong to one valid action")?;
        let shot = |key: Key| matches!(key.contact, Contact::Projectile(_));
        (self.scatter.iter().all(|r| shot(r.key)) && ordered(&self.scatter, |r| (r.key, ())))
            .require("unordered or duplicate scatter inputs")?;
        (self
            .hammer_ring
            .iter()
            .all(|r| shot(r.key) && r.index < r.distribution.count)
            && ordered(&self.hammer_ring, |r| (r.key, ())))
        .require("invalid, unordered or duplicate hammer ring inputs")?;
        ensure!(
            self.velocity.iter().all(|r| shot(r.key)
                && r.axis < 3
                && r.amplitude.is_finite()
                && r.amplitude.abs() >= 1.)
                && ordered(&self.velocity, |r| (r.key, r.axis)),
            "invalid, unordered or duplicate velocity jitter inputs"
        );
        ordered(&self.stun, |r| (r.key, ())).require("unordered or duplicate stun inputs")?;
        let ailments = self.ailments.as_deref().unwrap_or_default();
        ensure!(
            ordered(ailments, |r| (r.key, r.resistance))
                && ailments.iter().enumerate().all(|(i, r)| {
                    r.condition.chance != 0
                        && (!r.resistance
                            || i > 0
                                && ailments[i - 1].key == r.key
                                && ailments[i - 1].condition == r.condition
                                && !ailments[i - 1].resistance)
                }),
            "invalid, unordered or duplicate ailment inputs"
        );
        let seals = self.seals.as_deref().unwrap_or_default();
        (seals
            .iter()
            .all(|r| r.percentile < 100 && r.chance_percent <= 100)
            && ordered(seals, |r| (r.key, ())))
        .require("invalid, unordered or duplicate seal inputs")?;
        let criticals = self.criticals.as_deref().unwrap_or_default();
        ordered(criticals, |r| (r.key, r.role))
            .require("unordered or duplicate critical inputs")?;
        let targets = self.targets.as_deref().unwrap_or_default();
        (ordered(targets, |r| (r.key, ()))
            && targets.iter().all(|r| r.candidates.contains(&r.key.target)))
        .require("invalid, unordered or duplicate target choices")?;
        (positions.windows(2).all(|p| p[0].clock < p[1].clock)
            && positions.iter().all(|r| {
                valid(r.owner, r.action, r.target)
                    && !r.values.is_empty()
                    && r.values.len().is_multiple_of(2)
            }))
        .require("invalid or unordered positioning inputs")?;
        Ok(identity)
    }
}

impl Battle {
    pub fn install_random_inputs(&mut self, origin: u32, recorded: RecordedInputs) -> Result<()> {
        self.random_inputs
            .is_none()
            .require("random inputs already installed")?;
        let (owner, action) = recorded.validate(self.actors.len())?;
        // The selected request must own the next allocation. Its source ordinal
        // stays independent of this native ID and any explicitly linked releases.
        self.random_inputs = Some(Inputs {
            origin,
            owner,
            action,
            admission: ActionId(self.next_action),
            actions: BTreeSet::from([ActionId(self.next_action)]),
            admitted: false,
            rows: recorded.into_queues(),
        });
        Ok(())
    }

    /// Bind observed inputs to a chained action allocated before its first visit.
    pub fn install_allocated_random_inputs(
        &mut self,
        origin: u32,
        recorded: RecordedInputs,
        action: ActionId,
    ) -> Result<()> {
        let sequence = self
            .sequence(&action)
            .context("random input action is absent")?;
        let owner = sequence.actor;
        ensure!(
            origin == self.ledger.elapsed_ticks + 1
                && sequence.age == 0
                && matches!(
                    sequence.execution,
                    crate::action::Execution::Attack(crate::attack::AttackPhase::Opening {
                        selected: false
                    }) | crate::action::Execution::Casting(None)
                ),
            "random input action has already dispatched"
        );
        self.install_random_inputs(origin, recorded)?;
        let inputs = self.random_inputs.as_mut().unwrap();
        ensure!(inputs.owner == owner, "random input action owner differs");
        inputs.admission = action;
        inputs.actions = BTreeSet::from([action]);
        Ok(())
    }

    pub fn verify_random_input_admission(
        &mut self,
        owner: ActorId,
        action: ActionId,
    ) -> Result<()> {
        if let Some(inputs) = &mut self.random_inputs {
            ensure!(
                !inputs.admitted
                    && inputs.origin == self.ledger.elapsed_ticks
                    && inputs.owner == owner
                    && inputs.admission == action,
                "random input action admission differs: expected tick {}, owner {}, \
                 action {:?}, admitted {}; got tick {}, owner {}, action {:?}",
                inputs.origin,
                inputs.owner.index(),
                inputs.admission,
                inputs.admitted,
                self.ledger.elapsed_ticks,
                owner.index(),
                action,
            );
            inputs.admitted = true;
        }
        Ok(())
    }

    pub fn finish_random_inputs(&self) -> Result<()> {
        if let Some(inputs) = &self.random_inputs {
            ensure!(inputs.admitted, "random input action was not admitted");
            inputs.rows.finish()?;
        }
        Ok(())
    }
}
