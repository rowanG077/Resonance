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
pub(crate) mod wings;

pub(super) fn finish(source: &Source, output: &Path) -> Result<()> {
    wings::field(source, output).context("angel wings")?;
    filters::actors(output).context("field actor texture filtering")?;
    motion::apply(output).context("model motion and materials")
}
