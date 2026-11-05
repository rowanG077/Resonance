use super::*;
use resonance_content::figurine::{Figurine, Key};

impl Menu {
    pub(super) fn owned_figurines(&self) -> impl Iterator<Item = (&Key, &Figurine)> {
        self.checkpoint
            .iter()
            .flat_map(|c| &c.progress().party.figurines)
            .filter_map(|key| {
                Some((
                    key,
                    self.optional
                        .figurines_data
                        .as_ref()?
                        .records
                        .get(key)
                        .ok()?,
                ))
            })
    }

    pub(super) fn figurine_entries(&self) -> Vec<(&Key, &Figurine)> {
        let mut entries: Vec<_> = self.owned_figurines().collect();
        entries.sort_by_key(|(key, record)| (record.number, *key));
        entries
    }
    pub fn figurine_records(&self) -> Vec<&Figurine> {
        self.figurine_entries()
            .into_iter()
            .map(|(_, record)| record)
            .collect()
    }
}
