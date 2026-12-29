use super::*;
use resonance_content::menu_data::{SYNOPSIS_COUNT, SynopsisEntry};
use resonance_events::EventRecord;

impl Checkpoint {
    /// The journal and save previews expose the same set of story records.
    pub fn unlocked_synopsis(&self) -> impl Iterator<Item = (u8, &EventRecord)> {
        self.progress()
            .event_records
            .iter()
            .filter_map(|(&id, record)| {
                (usize::from(id) < SYNOPSIS_COUNT && record.unlocked()).then_some((id, record))
            })
    }
}

impl Menu {
    pub fn synopsis_data(&self) -> anyhow::Result<&menu_data::SynopsisData> {
        self.synopsis_data
            .as_deref()
            .context("synopsis page has not been prepared")
    }

    fn unlocked_synopsis(&self) -> impl Iterator<Item = (u8, &EventRecord)> {
        self.checkpoint
            .iter()
            .flat_map(Checkpoint::unlocked_synopsis)
    }

    pub fn synopsis_count(&self) -> usize {
        self.unlocked_synopsis().count()
    }

    pub fn synopsis_records(&self) -> Vec<u8> {
        self.unlocked_synopsis().map(|(id, _)| id).collect()
    }

    pub fn has_synopsis(&self) -> bool {
        self.resources.is_some() && self.unlocked_synopsis().next().is_some()
    }

    pub fn synopsis_entry_at(&self, row: usize) -> anyhow::Result<(&SynopsisEntry, &EventRecord)> {
        let (id, record) = self
            .unlocked_synopsis()
            .nth(row)
            .context("missing synopsis selection")?;
        let entry = self.synopsis_data()?.record(id)?;
        Ok((entry, record))
    }
}
