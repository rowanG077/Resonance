use anyhow::{Context as _, Result};
use resonance_content::{
    overworld::Terrain,
    skit::document::{Condition, Value},
};
use resonance_events::{EventRuntime, party::Party};
use symphonia_constants::{EquipmentSlot, GlobalId};

pub(super) struct Context<'a> {
    pub events: &'a EventRuntime,
    pub party: &'a Party,
    pub field: Option<&'a resonance_content::field::document::Key>,
    pub exploration_ticks: u32,
    pub overworld: Option<(u8, Option<Terrain>)>,
}

impl Context<'_> {
    pub fn matches(&self, condition: &Condition) -> Result<bool> {
        use Condition::*;
        Ok(match condition {
            None => true,
            Never => false,
            Overworld => self.overworld.is_some(),
            AnyField => self.field.is_some(),
            Sylvarant | TetheAlla => {
                self.overworld.is_some()
                    && self.value(&Value::WorldSide)?
                        == Some(i64::from(matches!(condition, TetheAlla)))
            }
            Party(required) => required
                .iter()
                .all(|member| self.party.formation.contains(member)),
            Fields(fields) => self.field.is_some_and(|field| fields.contains(field)),
            All(conditions) | Any(conditions) => {
                let all = matches!(condition, All(_));
                for condition in conditions {
                    if self.matches(condition)? != all {
                        return Ok(!all);
                    }
                }
                all
            }
            Not(condition) => !self.matches(condition)?,
            Flag(id) => self.events.world.event_flags.contains(id),
            Viewed(id) => self.party.viewed_skits.contains(id),
            Member(id) => self.party.formation.contains(id),
            MildPoison(character) => self
                .party
                .member(character)
                .is_some_and(|member| member.ailments.poison.has_mild()),
            Title { character, title } => self
                .party
                .member(character)
                .is_some_and(|member| &member.title == title),
            Item(id) => self.party.items.get(id).is_some_and(|count| *count > 0),
            CookingFull => self.party.cooking.full,
            CookingSuccess => self.party.cooking.last_success,
            Chef(character) => &self.party.cooking.chef == character,
            Terrain(required) => self
                .overworld
                .is_some_and(|(_, terrain)| terrain == Some(*required)),
            Range { value, min, max } => self
                .value(value)?
                .is_some_and(|v| min.is_none_or(|min| v >= min) && max.is_none_or(|max| v <= max)),
        })
    }

    fn value(&self, value: &Value) -> Result<Option<i64>> {
        use Value::*;
        let member = |key| self.party.member(key);
        let global =
            |index| resonance_events::script_global(self.events.memory(), index).map(i64::from);
        Ok(match value {
            StoryProgress => Some(global(GlobalId::Story.into())?),
            WorldSide => Some(global(GlobalId::WorldMusicBank.into())?),
            Global(index) => Some(global(i32::from(*index))?),
            Gald => Some(i64::from(self.party.gald)),
            AffinityRank { character, among } => {
                let candidate_order = among
                    .iter()
                    .position(|key| key == character)
                    .context("affinity rank character is missing from its cohort")?;
                member(character).map(|candidate| {
                    1 + among
                        .iter()
                        .enumerate()
                        .filter(|(index, key)| {
                            member(key).is_some_and(|other| {
                                other.affinity > candidate.affinity
                                    || other.affinity == candidate.affinity
                                        && *index < candidate_order
                            })
                        })
                        .count() as i64
                })
            }
            Level(id) => member(id).map(|member| i64::from(member.level)),
            BattleParticipation(id) => {
                member(id).map(|_| i64::from(self.party.battles.count(Some(id))))
            }
            Battles => Some(i64::from(self.party.battles.total)),
            HeadgearCategory(id) => member(id).and_then(|member| {
                let Some(item) = &member.equipment[EquipmentSlot::Head.index()] else {
                    return Some(0);
                };
                self.events
                    .resources()
                    .rules()?
                    .items
                    .get(item)
                    .map(|item| i64::from(item.category.raw()))
            }),
            RingMode => {
                let [mode, _]: [u8; 2] = self.party.travel.sorcerers_ring.into();
                Some(i64::from(mode))
            }
            ExplorationSeconds => Some(i64::from(self.exploration_ticks / 60)),
            PlayedSeconds => {
                Some((self.events.world.played_ticks / 60).min(i64::MAX as u64) as i64)
            }
            WorldArea => self.overworld.map(|(area, _)| i64::from(area)),
        })
    }
}
