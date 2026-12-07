use resonance_content::{diagnostics::Diagnostics, library::Library, preparation, prepared::Files};

pub fn asset_root(default: &str) -> std::path::PathBuf {
    std::env::var_os("RESONANCE_TEST_ASSETS")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(default))
}

pub fn files(root: &std::path::Path) -> Files {
    let mut snapshot = Library::open(root, &[]).unwrap().snapshot();
    let diagnostics = Diagnostics::new(true);
    preparation::gameplay(&mut snapshot, &diagnostics, &|| false).unwrap();
    Files::from_snapshot(snapshot, || false, diagnostics).unwrap()
}

pub fn session(root: &std::path::Path) -> resonance_content::session::SessionData {
    resonance_content::session::SessionData::load(&files(root)).unwrap()
}
