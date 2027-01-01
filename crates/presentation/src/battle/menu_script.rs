//! Exercise a single menu override against the same catalogue used by the game.
use crate::test_support::prelude::*;
use anyhow::Result;
use resonance_content::{library::Source, preparation, prepared::Files};
use resonance_game::menu::script::Catalog;

pub(crate) fn fixture(path: &str, source: &str) -> Result<Arc<Catalog>> {
    let base = Source::directory(&crate::test_support::asset_root())?;
    let files = [(path.to_owned(), Arc::from(source.as_bytes()))].into();
    let overlay = Source::memory("battle menu", files)?;
    let library = Library::from_sources(base, &[("test".into(), overlay)])?;
    let mut snapshot = library.snapshot();
    preparation::scripts(&mut snapshot)?;
    let files = Files::from_snapshot(snapshot)?;
    Ok(Arc::new(Catalog::prepare(&files)?))
}
