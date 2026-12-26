use super::*;
use resonance_content::monster::{Key, Monster};
use resonance_events::party::MonsterKnowledge;

impl Menu {
    pub(super) fn seen_monsters(
        &self,
    ) -> impl Iterator<Item = (&Key, &Monster, &MonsterKnowledge)> {
        let book = self
            .resources
            .as_ref()
            .and_then(|resources| resources.data.presentation.monsters.as_ref());
        self.checkpoint
            .iter()
            .flat_map(|_| &self.party().monsters)
            .filter(|(_, knowledge)| knowledge.seen)
            .filter_map(move |(key, knowledge)| {
                let record = book?.records.get(key)?;
                assert!(
                    usize::from(knowledge.variant) < record.statistics.len(),
                    "monster knowledge references an uncooked variant"
                );
                Some((key, record, knowledge))
            })
    }

    pub(super) fn monster_entries(&self) -> Vec<(&Key, &Monster, &MonsterKnowledge)> {
        let mut entries: Vec<_> = self.seen_monsters().collect();
        entries.sort_by_key(|(key, record, _)| (record.number, *key));
        entries
    }
    pub fn monster_records(&self) -> Vec<(&Monster, &MonsterKnowledge)> {
        self.monster_entries()
            .into_iter()
            .map(|(_, record, knowledge)| (record, knowledge))
            .collect()
    }
}
