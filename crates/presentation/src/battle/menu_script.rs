//! Exercise a single menu override against the same catalogue used by the game.
use anyhow::Result;
use resonance_content::{
    library::{Library, Source},
    preparation,
    prepared::Files,
};
use resonance_game::menu::script::Catalog;
use std::sync::Arc;

pub(crate) fn fixture(path: &str, source: &str) -> Result<Arc<Catalog>> {
    let base = Source::directory(&crate::test_support::asset_root())?;
    let files = [(path.to_owned(), Arc::from(source.as_bytes()))].into();
    let overlay = Source::memory("battle menu", files)?;
    let library = Library::from_sources(base, &[("test".into(), overlay)])?;
    let mut snapshot = library.snapshot();
    preparation::scripts(&mut snapshot, &|| false)?;
    let files = Files::from_snapshot(snapshot, || false, Default::default())?;
    Ok(Arc::new(Catalog::prepare(&files)?))
}
