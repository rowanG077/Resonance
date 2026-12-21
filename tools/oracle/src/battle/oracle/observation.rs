//! Checked access to the shared Dolphin and native trace format. Optional
//! observations may be absent. A present but malformed value is still an error.
use super::{BTreeMap, Trace};
use anyhow::{Context, Result};
use glam::{DAffine3, DMat3, DVec3};
use resonance_content::Required;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;

/// Event tags are the common wire vocabulary of both observers. Keep raw
/// fields alongside the tag: a column not interpreted by an evidence rule
/// must still participate in the final exhaustive comparison.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Event {
    Started,
    Completed,
    Released,
    Rejected,
    Payment,
    Departed,
    Returned,
    RecoveryStarted,
    SelfDefeated,
    ProjectileStarted,
    ProjectileExpired,
    ProjectileClashed,
    Hit,
    KnockdownImpact,
    HpDrained,
    TpDrained,
    Recovered,
    SelfCost,
    PoisonPulse,
    TimeStopStarted,
    ConditionChanged,
    EnchantmentChanged,
    SpecialGuardStarted,
    Revived,
    TpRecovered,
    Guarded,
    Countered,
    ProgramStarted,
    DeclarationStarted,
    UnattributedHpLoss,
    UnattributedHpGain,
}

impl Event {
    pub fn from_row(row: &Value) -> Option<Self> {
        Self::from_tag(&row["kind"])
    }

    fn from_tag(tag: &Value) -> Option<Self> {
        tag.as_str()?;
        Self::deserialize(tag).ok()
    }

    pub fn effect_slot(self) -> Option<&'static str> {
        match self {
            Self::ProgramStarted => Some("program"),
            Self::DeclarationStarted => Some("member"),
            _ => None,
        }
    }

    pub fn damaging(row: &Value) -> bool {
        row["kind"] == Self::Hit && row["hp_change"].as_i64().is_some_and(|change| change < 0)
    }
}

impl PartialEq<Event> for Value {
    fn eq(&self, wanted: &Event) -> bool {
        Event::from_tag(self) == Some(*wanted)
    }
}

/// A complete scheduler stamp. Programs can start repeatedly in the same
/// update. The observers coalesce declarations by member in that update.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Emission {
    pub kind: Event,
    pub owner: u64,
    pub bank: String,
    pub slot: u64,
    pub at: (u64, u64),
}

impl Emission {
    pub fn read(row: &Value) -> Option<Self> {
        let kind = Event::from_row(row)?;
        Some(Self {
            kind,
            owner: row["owner"].as_u64()?,
            slot: row[kind.effect_slot()?].as_u64()?,
            bank: row["bank"].as_str()?.into(),
            at: row.event_clock().ok()?,
        })
    }
}

/// A one-member program records every execution, while simultaneous
/// declarations coalesce. Trails, floor callbacks and dust share this rule.
#[derive(Clone, Copy)]
pub(super) struct Emitter<'a> {
    pub owner: u64,
    pub bank: &'a str,
    pub program: u64,
    pub member: u64,
}

impl Emitter<'_> {
    pub fn matches(self, event: &Value) -> bool {
        event["owner"] == self.owner
            && event["bank"] == self.bank
            && match Event::from_row(event) {
                Some(Event::ProgramStarted) => event["program"] == self.program,
                Some(Event::DeclarationStarted) => event["member"] == self.member,
                _ => false,
            }
    }

    pub fn starts(self, at: (u64, u64)) -> [Emission; 2] {
        [
            (Event::ProgramStarted, self.program),
            (Event::DeclarationStarted, self.member),
        ]
        .map(|(kind, slot)| Emission {
            kind,
            owner: self.owner,
            bank: self.bank.into(),
            slot,
            at,
        })
    }
}

/// The same evidence verifies the complete capture and removes only proved
/// feedback from comparison. Programs repeat, declarations coalesce.
#[derive(Clone, Default)]
pub(super) struct Schedule(BTreeMap<Emission, usize>);

impl FromIterator<Emission> for Schedule {
    fn from_iter<I: IntoIterator<Item = Emission>>(starts: I) -> Self {
        Self(starts.into_iter().map(|stamp| (stamp, 1)).collect())
    }
}

impl Schedule {
    pub fn expect(&mut self, emitter: Emitter, at: (u64, u64), count: usize) {
        let [program, declaration] = emitter.starts(at);
        *self.0.entry(program).or_default() += count;
        self.0.insert(declaration, 1);
    }

    fn take(&mut self, event: &Value) -> bool {
        if let Some(count) = Emission::read(event).and_then(|key| self.0.get_mut(&key))
            && *count > 0
        {
            *count -= 1;
            return true;
        }
        false
    }

    /// A dedicated callback owns every matching birth. Trails can coexist
    /// with unrelated executions of the same program in the same update.
    pub fn observed(&self, trace: &Trace, exclusive: Option<Emitter>) -> bool {
        if self.0.is_empty() && exclusive.is_none() {
            return true;
        }
        let mut pending = self.clone();
        trace
            .events
            .iter()
            .all(|row| pending.take(row) || exclusive.is_none_or(|emitter| !emitter.matches(row)))
            && pending.0.values().all(|n| *n == 0)
    }

    pub fn remove(&self, rows: &mut Vec<Value>) -> Result<()> {
        if self.0.is_empty() {
            return Ok(());
        }
        let mut pending = self.clone();
        rows.retain(|row| !pending.take(row));
        pending
            .0
            .values()
            .all(|n| *n == 0)
            .require("qualified events disappeared before comparison")
    }
}

/// Capture matrices contain three rows of a 3×4 affine transform. Keep the
/// translation separate from the basis while evaluating local coordinates.
/// Authored animation is f32, but the observation calculations use f64.
pub(super) fn model_world(effect: &Value) -> Result<DAffine3> {
    let [a, b, c, x, d, e, f, y, g, h, i, z]: [f64; 12] = effect["model"].read("world")?;
    let basis = DMat3::from_cols_array(&[a, d, g, b, e, h, c, f, i]);
    Ok(DAffine3::from_mat3_translation(basis, DVec3::new(x, y, z)))
}

pub(super) fn row_major(transform: DAffine3) -> [f64; 12] {
    let [a, d, g, b, e, h, c, f, i, x, y, z] = transform.to_cols_array();
    [a, b, c, x, d, e, f, y, g, h, i, z]
}

/// The source transform applies pitch, then yaw, then roll, in degrees.
pub(super) fn angle_basis([pitch, yaw, roll]: [f64; 3]) -> DMat3 {
    DMat3::from_euler(
        glam::EulerRot::ZYX,
        roll.to_radians(),
        yaw.to_radians(),
        pitch.to_radians(),
    )
}

pub(super) fn scale(basis: DMat3) -> [f64; 3] {
    [basis.x_axis, basis.y_axis, basis.z_axis].map(DVec3::length)
}

/// A row pattern is a conjunction of exact field comparisons. It deliberately
/// leaves unrelated columns in the observation for the full comparison later.
/// Use required or read where a missing field must differ from an explicit null.
macro_rules! observes {
    ($row:expr, $($field:ident $(= $expected:expr)?),+ $(,)?) => {{
        let row = &$row;
        $(row[stringify!($field)] == observes!(@value $field $(= $expected)?))&&+
    }};
    (@value $field:ident) => { $field };
    (@value $field:ident = $expected:expr) => { $expected };
}

/// Query a borrowed set of observations without allocating JSON for a pattern.
/// Callers still choose first-match, exact multiplicity or a unique witness.
macro_rules! select {
    ($rows:expr, $($field:ident $(= $expected:expr)?),+ $(,)?) => {
        ($rows).iter().filter(|row| observes!(row, $($field $(= $expected)?),+))
    };
}

/// Each edit below a negative check is an independent case. Rebuild from
/// the known fixture so a previous rejection cannot mask a later omission.
macro_rules! rejects {
    ($original:expr, $case:ident, $check:expr, $($edit:expr),+ $(,)?) => {{
        let baseline = &$original;
        $({
            let mut $case = (*baseline).clone();
            let _ = $edit;
            assert!(
                ($check).is_err(),
                "{} unexpectedly accepted {}",
                stringify!($check),
                stringify!($edit),
            );
        })+
    }};
}

/// Multiplicity belongs to the evidence rule, independently of the fields
/// being selected. Stop on the second match so a duplicate can never qualify.
pub(super) trait Witness: Iterator + Sized {
    /// Keep a missing observation distinct from a duplicate. Both failures
    /// retain the rule label the caller uses when reporting a rejected case.
    fn witness(self, rule: &'static str) -> Result<Self::Item> {
        self.unique().context(rule)?.context(rule)
    }

    fn only(self) -> Option<Self::Item> {
        self.unique().ok().flatten()
    }

    fn unique(mut self) -> Result<Option<Self::Item>> {
        let first = self.next();
        (first.is_none() || self.next().is_none()).require("duplicate observation")?;
        Ok(first)
    }

    fn observed_when(self, expected: bool) -> Result<Option<Self::Item>> {
        let observation = self.unique()?;
        (expected == observation.is_some()).require("unexpected observation count")?;
        Ok(observation)
    }
}
impl<I: Iterator> Witness for I {}

/// Run a positive replay and its counterexamples against the same rule.
/// A source-only failure proves evidence is required. A native failure tests
/// divergence. A malformed capture on both sides must fail validation too.
macro_rules! replay {
    ($check:path, $source:expr $(, $native:expr)?; $($side:ident { $($edit:expr),+ $(,)? })+) => {{
        let source = &$source;
        let native = replay!(@other source $(, $native)?);
        $check(source, native).unwrap();
        $(
            replay!(@trial $check, source, native, $side, $side, $($edit),+);
        )+
    }};
    (@other $same:ident) => { $same };
    (@other $same:ident, $other:expr) => { &$other };
    (@trial $check:path, $s:ident, $n:ident, source, $case:ident, $($edit:expr),+) => {
        rejects!(*$s, $case, $check(&$case, $n), $($edit),+);
    };
    (@trial $check:path, $s:ident, $n:ident, native, $case:ident, $($edit:expr),+) => {
        rejects!(*$n, $case, $check($s, &$case), $($edit),+);
    };
    (@trial $check:path, $s:ident, $n:ident, both, $case:ident, $($edit:expr),+) => {
        rejects!(*$s, $case, $check(&$case, &$case), $($edit),+);
    };
}

pub(super) trait Observation {
    fn value(&self) -> &Value;
    /// Missing lists must still count as a potential intervening condition change.
    /// A positive witness, on the other hand, needs both before and after.
    fn condition_transition(&self, condition: &Value) -> Option<(bool, bool)> {
        let present = |column: &str| Some(self.value()[column].as_array()?.contains(condition));
        Some((present("before")?, present("after")?))
    }

    fn list<T: DeserializeOwned>(&self, key: &str) -> Result<Vec<T>> {
        Ok(self.optional(key)?.unwrap_or_default())
    }

    fn agrees(&self, other: &Value, fields: &[&str]) -> bool {
        fields.iter().all(|&key| self.value()[key] == other[key])
    }

    fn frame_clock(&self) -> Result<Clock> {
        Ok(Clock {
            combat: self.uint("combat_tick")?,
            presentation: self.uint("presentation_tick")?,
        })
    }

    fn required(&self, key: &str) -> Result<&Value> {
        self.value()
            .get(key)
            .with_context(|| format!("missing required observation {key}"))
    }

    fn read<'a, T: Deserialize<'a>>(&'a self, key: &str) -> Result<T> {
        T::deserialize(self.required(key)?).with_context(|| format!("invalid observation {key}"))
    }

    fn optional<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        self.value()
            .get(key)
            .map(T::deserialize)
            .transpose()
            .with_context(|| format!("invalid observation {key}"))
    }

    fn rows(&self, key: &str) -> Result<&[Value]> {
        self.value()[key]
            .as_array()
            .map(Vec::as_slice)
            .with_context(|| format!("missing or invalid observation list {key}"))
    }

    fn optional_rows(&self, key: &str) -> Result<&[Value]> {
        self.value().get(key).map_or(Ok(&[]), |_| self.rows(key))
    }

    fn uint(&self, key: &str) -> Result<u64> {
        self.read(key)
    }
    fn signed(&self, key: &str) -> Result<i64> {
        self.read(key)
    }
    fn number(&self, key: &str) -> Result<f64> {
        self.read(key)
    }
    fn text(&self, key: &str) -> Result<&str> {
        self.read(key)
    }
    fn vector(&self, key: &str) -> Result<[f64; 3]> {
        let v: [f64; 3] = self.read(key)?;
        v.iter()
            .all(|n| n.is_finite())
            .require_with(|| format!("nonfinite {key}"))?;
        Ok(v)
    }

    fn actor<I>(&self, id: I) -> Option<&Value>
    where
        Value: PartialEq<I>,
    {
        self.value()["actors"]
            .as_array()?
            .iter()
            .find(|row| row["actor"] == id)
    }

    fn source_slot(&self, actor: &Value) -> Option<u64> {
        let map = self.value()["source_actor_map"].as_array()?;
        select!(map, actor = *actor).next()?["source_slot"].as_u64()
    }
    fn shot(&self, id: u64) -> Option<&Value> {
        self.value()["projectiles"]
            .as_array()?
            .iter()
            .find(|row| row["id"] == id)
    }

    fn event_clock(&self) -> Result<(u64, u64)> {
        Ok((self.uint("clock")?, self.uint("presentation_clock")?))
    }
}

impl Observation for Value {
    fn value(&self) -> &Value {
        self
    }
}

/// Absolute frame ticks and elapsed event clocks use opposite field order in
/// the capture. Keep them named until the point where a tuple key is needed.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) struct Clock<T = u64> {
    pub combat: T,
    pub presentation: T,
}

impl<T: Copy> Clock<T> {
    /// The absolute tick, corresponding relative event column and offset
    /// for each of the two independent clocks, including callback provenance.
    pub fn event_columns(self) -> [(&'static str, &'static str, T); 4] {
        [
            ("combat_tick", "clock", self.combat),
            ("presentation_tick", "presentation_clock", self.presentation),
            ("contact_combat_tick", "contact_clock", self.combat),
            (
                "contact_presentation_tick",
                "contact_presentation_clock",
                self.presentation,
            ),
        ]
    }
}

/// Retain native ticks until admission. The preceding chain may have negative
/// elapsed clocks and a rejected run has only absolute ticks. A deferred hit
/// or drain carries its own contact time independently of its callback time.
pub(super) struct RecordedEvent {
    pub at: Clock<u32>,
    pub contact: Option<Clock<u32>>,
    pub body: Value,
}

impl RecordedEvent {
    pub fn render(mut self, origin: Option<Clock<u32>>) -> Value {
        let columns = origin.unwrap_or_default().event_columns();
        let ticks = std::iter::once(self.at)
            .chain(self.contact)
            .flat_map(|at| [at.combat, at.presentation]);
        for ((absolute, elapsed, offset), time) in columns.into_iter().zip(ticks) {
            if origin.is_some() {
                self.body[elapsed] = (i64::from(time) - i64::from(offset)).into();
            } else {
                self.body[absolute] = time.into();
            }
        }
        self.body
    }
}

impl Clock {
    pub fn elapsed(self, start: Self) -> Result<Self> {
        Ok(Self {
            combat: self
                .combat
                .checked_sub(start.combat)
                .context("combat clock moved backwards")?,
            presentation: self
                .presentation
                .checked_sub(start.presentation)
                .context("display clock moved backwards")?,
        })
    }
}

impl Trace {
    /// In uninterrupted intervals either relative clock is the frame index.
    pub(super) fn uninterrupted(&self) -> bool {
        self.frames.windows(2).all(|pair| {
            let Some((a, b)) = pair[0].frame_clock().ok().zip(pair[1].frame_clock().ok()) else {
                return false;
            };
            a.combat.checked_add(1) == Some(b.combat)
                && a.presentation.checked_add(1) == Some(b.presentation)
        })
    }

    pub(super) fn onset(&self) -> Result<Clock> {
        self.frames
            .first()
            .context("missing admission frame")?
            .frame_clock()
    }

    pub(super) fn start_tick(&self) -> Result<u64> {
        self.frames
            .first()
            .context("missing admission frame")?
            .uint("combat_tick")
    }

    /// Keep observations in wire order, including duplicates. Different roles
    /// admit different multiplicities, even for the same event at the same tick.
    pub(super) fn events_of(&self, kind: Event) -> impl Iterator<Item = &Value> {
        self.events.iter().filter(move |row| row["kind"] == kind)
    }

    pub(super) fn projectile(&self, id: u64, kind: Event) -> impl Iterator<Item = &Value> {
        self.events_of(kind)
            .filter(move |row| row["projectile"] == id)
    }

    pub fn program_starts<'s>(
        &'s self,
        owner: u64,
        bank: &'s str,
        program: u64,
    ) -> impl Iterator<Item = &'s Value> {
        self.events_of(Event::ProgramStarted)
            .filter(move |row| observes!(row, owner, bank, program))
    }

    /// A pause may give one combat tick several display observations. A
    /// one-clock query takes the first. Callbacks always specify both clocks.
    fn tick(&self, key: &str, clock: u64) -> Option<usize> {
        let absolute = self.frames.first()?[key].as_u64()?.checked_add(clock)?;
        self.frames.iter().position(|row| row[key] == absolute)
    }

    pub fn combat_frame(&self, tick: u64) -> Option<&Value> {
        self.frames.get(self.tick("combat_tick", tick)?)
    }

    pub fn presentation_frame(&self, clock: impl Into<u64>) -> Result<usize> {
        let clock = clock.into();
        self.tick("presentation_tick", clock)
            .with_context(|| format!("source presentation clock {clock} is absent"))
    }

    pub fn at(&self, at: (u64, u64)) -> Option<usize> {
        let start = self.onset().ok()?;
        let combat = start.combat.checked_add(at.0)?;
        let presentation = start.presentation.checked_add(at.1)?;
        self.frames
            .iter()
            .position(|row| observes!(row, combat_tick = combat, presentation_tick = presentation))
    }

    pub fn when(&self, event: &Value) -> Option<usize> {
        self.at(event.event_clock().ok()?)
    }
}

/// Keep the entire sequence under its observed identity. A repeated age,
/// delayed initialization, or skipped clock must be admitted by its own rule.
pub(super) struct Lifetime<'a> {
    pub first_frame: usize,
    pub samples: Vec<Sample<'a>>,
}

pub(super) struct Sample<'a> {
    pub index: usize,
    pub clock: (u64, u64),
    pub frame: &'a Value,
    pub row: &'a Value,
}

impl Trace {
    pub(super) fn lifetimes<K: Ord>(
        &self,
        field: &str,
        key: impl Fn(&Value) -> Result<Option<K>>,
    ) -> Result<BTreeMap<K, Lifetime<'_>>> {
        let start = self.onset()?;
        let mut lives = BTreeMap::new();
        for (index, frame) in self.frames.iter().enumerate() {
            let at = frame.frame_clock()?.elapsed(start)?;
            let clock = (at.combat, at.presentation);
            for row in frame.rows(field)? {
                if let Some(id) = key(row)? {
                    let life = lives.entry(id).or_insert_with(|| Lifetime {
                        first_frame: index,
                        samples: Vec::new(),
                    });
                    life.samples.push(Sample {
                        index,
                        clock,
                        frame,
                        row,
                    });
                }
            }
        }
        Ok(lives)
    }

    pub(super) fn particles(
        &self,
        include: impl Fn(&Value) -> bool,
    ) -> Result<BTreeMap<u64, Lifetime<'_>>> {
        self.lifetimes("particles", |row| {
            include(row).then(|| row.uint("id")).transpose()
        })
    }
}

pub(super) fn particle_matches(particle: &Value, model: &Value) -> bool {
    particle.agrees(model, &["owner", "bank", "member", "model"])
}

pub(super) type EffectKey = (u64, String, u64, u64);

pub(super) fn effect_key(model: &Value) -> Result<EffectKey> {
    Ok((
        model.uint("owner")?,
        model.text("bank")?.into(),
        model.uint("member")?,
        model.uint("ordinal")?,
    ))
}

impl<'a> Sample<'a> {
    pub fn particle(&self) -> Option<&'a Value> {
        self.frame["particles"]
            .as_array()?
            .iter()
            .filter(|particle| particle_matches(particle, self.row))
            .only()
    }
}

/// Bind model identities once per capture. Every rule sees the identical
/// sequence, including duplicate or interrupted lifetimes.
pub(super) struct Models<'a> {
    pub trace: &'a Trace,
    pub observed: BTreeMap<EffectKey, Lifetime<'a>>,
}

impl<'a> Models<'a> {
    pub fn record(trace: &'a Trace) -> Result<Self> {
        let observed = trace.lifetimes("effect_models", |model| effect_key(model).map(Some))?;
        Ok(Self { trace, observed })
    }
}

impl<'a> Lifetime<'a> {
    /// Detached feedback has at most one allocation visit, then one
    /// initialized sample per update. Some source pools do not publish a
    /// display clock for the allocation phase.
    pub fn initialized(&self, display_allocation: bool) -> Result<&[Sample<'a>]> {
        let mut live = self.samples.as_slice();
        if live[0].row["initialized"] != true {
            let allocation = &live[0];
            live = &live[1..];
            let first = live.first().context("particle never initialized")?;
            (allocation.row["age"] == 0
                && allocation.clock.0.checked_add(1) == Some(first.clock.0)
                && (!display_allocation
                    || allocation.clock.1.checked_add(1) == Some(first.clock.1)))
            .require("particle has an unbound allocation phase")?;
        }
        let first = &live[0];
        for (index, sample) in live.iter().enumerate() {
            let step = index as u64;
            (sample.clock.0.checked_sub(first.clock.0) == Some(step)
                && sample.clock.1.checked_sub(first.clock.1) == Some(step)
                && observes!(
                    sample.row,
                    initialized = true,
                    age = index + 1,
                    member = first.row["member"]
                ))
            .require_with(|| {
                format!(
                    "particle identity, age or clock changed at age {}",
                    index + 1
                )
            })?;
        }
        Ok(live)
    }
}
