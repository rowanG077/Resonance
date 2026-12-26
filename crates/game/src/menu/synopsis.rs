use super::*;
use resonance_content::menu_data::{SYNOPSIS_COUNT, SynopsisEntry};

impl Menu {
    pub fn synopsis_data(&self) -> anyhow::Result<&menu_data::SynopsisData> {
        self.synopsis_data
            .as_deref()
            .context("synopsis page has not been prepared")
    }

    fn synopsis_record_ids(&self) -> impl Iterator<Item = u8> + '_ {
        self.checkpoint
            .iter()
            .flat_map(|checkpoint| &checkpoint.progress().event_records)
            .filter_map(|(&id, record)| {
                (usize::from(id) < SYNOPSIS_COUNT && (1..=3).contains(&record.value)).then_some(id)
            })
    }

    pub fn synopsis_count(&self) -> usize {
        self.synopsis_record_ids().count()
    }

    pub fn synopsis_records(&self) -> Vec<u8> {
        self.synopsis_record_ids().collect()
    }

    pub fn has_synopsis(&self) -> bool {
        self.resources.is_some() && self.synopsis_record_ids().next().is_some()
    }

    pub fn synopsis_entry_at(
        &self,
        row: usize,
    ) -> anyhow::Result<(&SynopsisEntry, &resonance_events::EventRecord)> {
        let id = self
            .synopsis_record_ids()
            .nth(row)
            .context("missing synopsis selection")?;
        let entry = self.synopsis_data()?.record(id)?;
        let record = self
            .checkpoint
            .as_ref()
            .and_then(|checkpoint| checkpoint.progress().event_records.get(&id))
            .context("missing synopsis event record")?;
        Ok((entry, record))
    }
}
