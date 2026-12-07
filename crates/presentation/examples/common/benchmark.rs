//! Both benchmark entry points exercise the same live encounter and options.
use anyhow::Result;
use resonance_events::battle::{DefeatPolicy, Encounter, Setup};
use resonance_presentation::Resolution;
use std::path::Path;

pub fn measurement(
    args: &mut impl Iterator<Item = String>,
    default_seconds: u64,
) -> Result<(Resolution, (u64, bool))> {
    let resolution = args
        .next()
        .as_deref()
        .unwrap_or("1920x1080")
        .parse()
        .map_err(anyhow::Error::msg)?;
    let seconds = args
        .next()
        .map(|s| s.parse())
        .transpose()?
        .unwrap_or(default_seconds);
    let profile = args.next().is_some_and(|s| s == "profile");
    Ok((resolution, (seconds, profile)))
}

pub fn formation(root: &Path, formation: u32, arena: u16) -> Result<Setup> {
    let library = resonance_content::library::Library::open(root, &[])?;
    Ok(Setup {
        encounter: Encounter::Formation(library.native_key(formation)?),
        arena: library.native_key(arena.into())?,
        defeat: DefeatPolicy::ResumeEvent,
        music: None,
        route: [0; 5],
    })
}
