//! Corrections that need multiple cooked resources run in the staging library
//! before validation and publication. Other fixes run with their own converter.
use crate::prelude::*;

pub(crate) mod actors;
pub(crate) mod filters;
pub(crate) mod messages;
mod motion;
pub(crate) mod scenarios;
pub(crate) mod scenery;
mod spells;
pub(crate) mod wings;

pub(crate) use motion::{Owner, tassel};

pub(super) fn finish(job: Import<'_>) -> Result<()> {
    scenery::portal(job.output).context("world portal")?;
    spells::cook(job).context("spell artwork")?;
    wings::field(job).context("angel wings")
}
