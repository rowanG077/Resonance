//! Checked access to the shared Dolphin and native trace format. Optional
//! observations may be absent. A present but malformed value is still an error.
use super::Trace;
use anyhow::{Context, Result, ensure};
use serde::de::DeserializeOwned;
use serde_json::Value;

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
            assert!(($check).is_err(), "unexpectedly accepted {}", stringify!($edit));
        })+
    }};
}

/// Multiplicity belongs to the evidence rule, independently of the fields
/// being selected. Stop on the second match so a duplicate can never qualify.
pub(super) trait Witness: Iterator + Sized {
    fn only(self) -> Option<Self::Item> {
        self.unique().ok().flatten()
    }

    fn unique(mut self) -> Result<Option<Self::Item>> {
        let first = self.next();
        ensure!(
            first.is_none() || self.next().is_none(),
            "duplicate observation"
        );
        Ok(first)
    }

    fn observed_when(self, expected: bool) -> Result<Option<Self::Item>> {
        let observation = self.unique()?;
        ensure!(
            expected == observation.is_some(),
            "unexpected observation count"
        );
        Ok(observation)
    }
}
impl<I: Iterator> Witness for I {}

pub(super) trait Observation {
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
    fn actor(&self, id: u64) -> Option<&Value>;
    fn shot(&self, id: u64) -> Option<&Value>;
    fn event_clock(&self) -> Result<(u64, u64)>;
}

impl Observation for Value {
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

    fn actor(&self, id: u64) -> Option<&Value> {
        self["actors"]
            .as_array()?
            .iter()
            .find(|row| row["actor"] == id)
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
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Clock {
    pub combat: u64,
    pub presentation: u64,
}

impl Clock {
    /// The absolute tick, corresponding relative event column and offset
    /// for each of the two independent clocks, including callback provenance.
    pub fn event_columns(self) -> [(&'static str, &'static str, u64); 4] {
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
    pub(super) fn onset(&self) -> Result<Clock> {
        self.frames
            .first()
            .context("missing admission frame")?
            .frame_clock()
    }

    pub(super) fn at(&self, (combat, presentation): (u64, u64)) -> Option<usize> {
        let start = self.onset().ok()?;
        let tick = Clock {
            combat: start.combat.checked_add(combat)?,
            presentation: start.presentation.checked_add(presentation)?,
        };
        self.frames
            .iter()
            .position(|frame| frame.frame_clock().ok() == Some(tick))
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
