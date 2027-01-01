use super::*;
use resonance_content::figurine::{Figurine, Key};

impl Menu {
    pub(super) fn owned_figurines(&self) -> impl Iterator<Item = (&Key, &Figurine)> {
        let records = self.optional.figurines_data.as_ref().map(|b| &b.records);
        self.progress()
            .into_iter()
            .flat_map(|p| &p.party.figurines)
            .filter_map(move |key| Some((key, records?.get(key).ok()?)))
    }

    pub(super) fn figurine_entries(&self) -> impl Iterator<Item = (&Key, &Figurine)> {
        ordered(self.owned_figurines(), |(key, record)| {
            (record.number, *key)
        })
    }
    pub fn figurine_records(&self) -> Vec<&Figurine> {
        self.figurine_entries().map(|(_, record)| record).collect()
    }
}
