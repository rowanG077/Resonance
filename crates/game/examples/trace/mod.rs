//! Trace both the raw event scheduler and the full field using the same admitted scene.
use anyhow::Result;
use resonance_content::{
    diagnostics::Diagnostics,
    field::{
        FieldAssets,
        document::{self, Catalogue, Key},
    },
    library::{Library, Snapshot},
    prepared::Files,
    session::SessionData,
};
use resonance_events::party::Party;
use resonance_game::field::{FieldCheckpoint, FieldEntry, FieldSession};
use std::sync::Arc;

pub struct Probe {
    pub fields: Catalogue,
    pub assets: FieldAssets,
    pub files: Arc<Files>,
}

impl Probe {
    pub fn open(field: Option<&Key>, selection: &[u32]) -> Result<(Self, Snapshot<'static>)> {
        let library = Library::open(std::path::Path::new("local/cooked"), &[])?;
        let key = match field {
            Some(key) => key.clone(),
            None => library.native_key::<document::Definition>(340)?,
        };
        let catalogue = library.catalogue::<document::Definition>()?;
        let fields = if selection.is_empty() {
            catalogue.clone()
        } else {
            let keys = selection
                .iter()
                .map(|&id| library.native_key(id))
                .collect::<Result<Vec<_>>>()?;
            catalogue.select(keys)?
        };
        let mut snapshot = library.prepare(Diagnostics::new(true), &|| false);
        let (_, assets) = document::capture_scene(&mut snapshot, &key)?;
        resonance_content::preparation::gameplay(&mut snapshot)?;
        let files = Files::capture_snapshot(&snapshot)?;
        Ok((
            Self {
                fields,
                assets,
                files: Arc::new(files),
            },
            snapshot,
        ))
    }

    pub fn start(
        &self,
        data: Arc<SessionData>,
        saved: Option<FieldCheckpoint>,
    ) -> Result<FieldSession> {
        let content = resonance_game::menu::Resources::probe(self.files.clone(), data)?;
        let prepared = resonance_game::field::Prepared::captured(self.assets.clone(), content)?;
        let entry = if let Some(saved) = saved {
            saved.entry(&prepared, self.fields.clone())?
        } else {
            let mut entry = FieldEntry::default();
            entry.persistent.party =
                Some(Party::new(&prepared.menu().session, Default::default())?);
            entry.available_fields = self.fields.clone();
            entry
        };
        prepared.enter(entry)
    }
}
