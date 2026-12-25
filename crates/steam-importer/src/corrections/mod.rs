//! Corrections that need multiple cooked resources run in the staging library
//! before validation and publication. Other fixes run with their own converter.
use crate::source::Source;
use anyhow::{Context, Result};
use std::path::Path;

pub(crate) mod actors;
mod filters;
pub(crate) mod messages;
pub(crate) mod motion;
pub(crate) mod scenarios;
pub(crate) mod scenery;
mod spells;
pub(crate) mod wings;

pub(super) fn finish(source: &Source, output: &Path) -> Result<()> {
    scenery::portal(output).context("world portal")?;
    spells::cook(source, output).context("spell artwork")?;
    wings::field(source, output).context("angel wings")?;
    filters::actors(output).context("field actor texture filtering")?;
    motion::apply(output).context("model motion and materials")
}
