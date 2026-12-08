//! Branch/resource validation through the field runtime and silent presentation audio.
use anyhow::{Context as ContextExt, Result};
use std::path::Path;

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let map = args
        .next()
        .context("MAP STORY OUTPUT.json [COOKED_ROOT]")?
        .parse()?;
    let story = args.next().context("STORY")?.parse()?;
    let output = args.next().context("OUTPUT.json")?;
    let root = args.next().unwrap_or_else(|| "local/cooked".into());
    let library = resonance_content::library::Library::open(Path::new(&root), &[])?;
    let key = library.native_key::<resonance_content::field::document::Definition>(map)?;
    resonance_presentation::check_field_events(Path::new(&root), &key, story, Path::new(&output))
}
