//! Start from the shared playable party and publish only a case's extra documents.
use super::menu_fixture as source;
use resonance_content::{library::Library, session::SessionData};
use resonance_events::{ResourceLibrary, party::Party};
use std::sync::Arc;

pub fn package(files: serde_json::Value) -> anyhow::Result<(tempfile::TempDir, Library)> {
    source::library_with(|root| source::publish(root, files))
}

pub fn session(library: &Library) -> anyhow::Result<SessionData> {
    SessionData::load(source::files(library)?.as_ref())
}

/// Start both halves of a scene from the same captured resource namespace.
pub fn resources(data: impl Into<Arc<SessionData>>) -> ResourceLibrary {
    let data = data.into();
    ResourceLibrary {
        library: Some(data.namespace.clone()),
        session_data: Some(data),
        ..Default::default()
    }
}

pub fn party(resources: &ResourceLibrary) -> Party {
    Party::new(resources.session_data.as_ref().unwrap(), Default::default()).unwrap()
}
