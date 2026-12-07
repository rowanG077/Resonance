//! Checked access to the shared Dolphin and native trace format. Optional
//! observations may be absent. A present but malformed value is still an error.
use super::{BTreeMap, Trace};
use anyhow::{Context, Result, ensure};
use bevy::math::{DAffine3, DMat3, DVec3};
use resonance_content::requirements;
use serde::de::DeserializeOwned;
use serde_json::Value;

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
        bevy::math::EulerRot::ZYX,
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
        requirements!("duplicate observation" => first.is_none() || self.next().is_none());
        Ok(first)
    }

    fn observed_when(self, expected: bool) -> Result<Option<Self::Item>> {
        let observation = self.unique()?;
        requirements!("unexpected observation count" => expected == observation.is_some());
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
    fn condition_transition(&self, condition: &Value) -> Option<(bool, bool)>;
    fn required(&self, key: &str) -> Result<&Value>;
    fn list<T: DeserializeOwned>(&self, key: &str) -> Result<Vec<T>>;
    fn agrees(&self, other: &Value, fields: &[&str]) -> bool;
    fn frame_clock(&self) -> Result<Clock>;
    fn read<T: DeserializeOwned>(&self, key: &str) -> Result<T>;
    fn optional<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>>;
    fn rows(&self, key: &str) -> Result<&[Value]>;
    fn optional_rows(&self, key: &str) -> Result<&[Value]>;
    fn uint(&self, key: &str) -> Result<u64>;
    fn signed(&self, key: &str) -> Result<i64>;
    fn number(&self, key: &str) -> Result<f64>;
    fn text(&self, key: &str) -> Result<&str>;
    fn vector(&self, key: &str) -> Result<[f64; 3]>;
    fn actor<I>(&self, id: I) -> Option<&Value>
    where
        Value: PartialEq<I>;
    fn shot(&self, id: u64) -> Option<&Value>;
    fn source_slot(&self, actor: &Value) -> Option<u64>;
    fn event_clock(&self) -> Result<(u64, u64)>;
}

impl Observation for Value {
    /// Missing lists must still count as a potential intervening condition change.
    /// A positive witness, on the other hand, needs both before and after.
    fn condition_transition(&self, condition: &Value) -> Option<(bool, bool)> {
        let present = |column: &str| Some(self[column].as_array()?.contains(condition));
        Some((present("before")?, present("after")?))
    }

    fn list<T: DeserializeOwned>(&self, key: &str) -> Result<Vec<T>> {
        Ok(self.optional(key)?.unwrap_or_default())
    }

    fn agrees(&self, other: &Value, fields: &[&str]) -> bool {
        fields.iter().all(|&key| self[key] == other[key])
    }

    fn frame_clock(&self) -> Result<Clock> {
        Ok(Clock {
            combat: self.uint("combat_tick")?,
            presentation: self.uint("presentation_tick")?,
        })
    }

    fn required(&self, key: &str) -> Result<&Value> {
        self.get(key)
            .with_context(|| format!("missing required observation {key}"))
    }

    fn read<T: DeserializeOwned>(&self, key: &str) -> Result<T> {
        T::deserialize(self.required(key)?).with_context(|| format!("invalid observation {key}"))
    }

    fn optional<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        self.get(key)
            .map(T::deserialize)
            .transpose()
            .with_context(|| format!("invalid observation {key}"))
    }

    fn rows(&self, key: &str) -> Result<&[Value]> {
        self[key]
            .as_array()
            .map(Vec::as_slice)
            .with_context(|| format!("missing or invalid observation list {key}"))
    }

    fn optional_rows(&self, key: &str) -> Result<&[Value]> {
        self.get(key).map_or(Ok(&[]), |_| self.rows(key))
    }

    fn uint(&self, key: &str) -> Result<u64> {
        self[key]
            .as_u64()
            .with_context(|| format!("missing or invalid unsigned observation {key}"))
    }

    fn signed(&self, key: &str) -> Result<i64> {
        self[key]
            .as_i64()
            .with_context(|| format!("missing or invalid signed observation {key}"))
    }

    fn number(&self, key: &str) -> Result<f64> {
        self[key]
            .as_f64()
            .with_context(|| format!("missing or invalid numeric observation {key}"))
    }

    fn text(&self, key: &str) -> Result<&str> {
        self[key]
            .as_str()
            .with_context(|| format!("missing or invalid string observation {key}"))
    }

    fn vector(&self, key: &str) -> Result<[f64; 3]> {
        let v: [f64; 3] = self.read(key)?;
        ensure!(v.iter().all(|n| n.is_finite()), "nonfinite {key}");
        Ok(v)
    }

    fn actor<I>(&self, id: I) -> Option<&Value>
    where
        Value: PartialEq<I>,
    {
        self["actors"]
            .as_array()?
            .iter()
            .find(|row| row["actor"] == id)
    }

    fn source_slot(&self, actor: &Value) -> Option<u64> {
        let map = self["source_actor_map"].as_array()?;
        select!(map, actor = *actor).next()?["source_slot"].as_u64()
    }
    fn shot(&self, id: u64) -> Option<&Value> {
        self["projectiles"]
            .as_array()?
            .iter()
            .find(|row| row["id"] == id)
    }

    fn event_clock(&self) -> Result<(u64, u64)> {
        Ok((self.uint("clock")?, self.uint("presentation_clock")?))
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

    pub(super) fn index(&self) -> TraceIndex<'_> {
        let start = self.onset().ok();
        let mut frames = BTreeMap::new();
        if let Some(start) = start {
            for (index, row) in self.frames.iter().enumerate() {
                if let Ok(at) = row.frame_clock().and_then(|at| at.elapsed(start)) {
                    frames.entry((at.combat, at.presentation)).or_insert(index);
                }
            }
        }
        TraceIndex {
            trace: self,
            frames,
        }
    }

    pub(super) fn program_starts<'a>(
        &'a self,
        owner: u64,
        bank: &'a str,
        program: u64,
    ) -> impl Iterator<Item = &'a Value> {
        self.events_of("program_started")
            .filter(move |e| e["owner"] == owner && e["bank"] == bank && e["program"] == program)
    }

    pub(super) fn presentation_frame(&self, clock: impl Into<u64>) -> Result<usize> {
        let clock = clock.into();
        let start = self
            .frames
            .first()
            .context("missing admission frame")?
            .uint("presentation_tick")?;
        let tick = start
            .checked_add(clock)
            .context("presentation clock overflow")?;
        self.frames
            .iter()
            .position(|f| f["presentation_tick"] == tick)
            .with_context(|| format!("source presentation clock {clock} is absent"))
    }

    pub(super) fn start_tick(&self) -> Result<u64> {
        self.frames
            .first()
            .context("missing admission frame")?
            .uint("combat_tick")
    }

    pub(super) fn events_of(&self, kind: &'static str) -> impl Iterator<Item = &Value> {
        self.events
            .iter()
            .filter(move |event| event["kind"] == kind)
    }
}

/// Index both clocks as a unit. Combat can pause while presentation advances.
/// The first sample wins duplicates, exactly as with a forward capture scan.
/// A malformed stamp cannot witness an event. Admission still checks every row.
pub(super) struct TraceIndex<'a> {
    pub trace: &'a Trace,
    frames: BTreeMap<(u64, u64), usize>,
}

impl TraceIndex<'_> {
    pub fn at(&self, at: (u64, u64)) -> Option<usize> {
        self.frames.get(&at).copied()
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
