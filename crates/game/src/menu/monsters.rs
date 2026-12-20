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
            .map(|r| &r.session.rules)
            .filter(|data| data.presentation.monsters.is_some());
        self.checkpoint
            .iter()
            .flat_map(|_| &self.party().monsters)
            .filter(|(_, knowledge)| knowledge.seen)
            .filter_map(move |(key, knowledge)| {
                let record = book?.monsters.get(key).ok()?;
                assert!(
                    usize::from(knowledge.variant) < record.statistics.len(),
                    "monster knowledge references an uncooked variant"
                );
                Some((key, record, knowledge))
            })
    }

    pub(super) fn monster_entries(
        &self,
    ) -> impl Iterator<Item = (&Key, &Monster, &MonsterKnowledge)> {
        ordered(self.seen_monsters(), |(key, record, _)| {
            (record.number, *key)
        })
    }
    pub fn monster_records(&self) -> Vec<(&Monster, &MonsterKnowledge)> {
        self.monster_entries()
            .map(|(_, record, knowledge)| (record, knowledge))
            .collect()
    }
}
