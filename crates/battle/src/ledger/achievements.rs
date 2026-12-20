//! Per-encounter facts for settlement and title awards, ordered by actor slot.
use crate::{ActorId, Battle, TechniqueId};

/// The only achievements that can compete while combat is still running.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TitleMilestone {
    NormalChain(u8),
    SoleCommand,
    RepeatedTechnique(u16),
    Theft(u16),
}

impl TitleMilestone {
    fn same_kind(self, other: Self) -> bool {
        std::mem::discriminant(&self) == std::mem::discriminant(&other)
    }

    pub fn reaches(self, required: Self) -> bool {
        match (self, required) {
            (Self::NormalChain(n), Self::NormalChain(goal)) => n >= goal,
            (Self::RepeatedTechnique(n), Self::RepeatedTechnique(goal))
            | (Self::Theft(n), Self::Theft(goal)) => n >= goal,
            (Self::SoleCommand, Self::SoleCommand) => true,
            _ => false,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ActorAchievements {
    /// Settlement credits these counts to the character occupying this slot.
    pub kills: u16,
    pub deaths: u8,
    /// Inventory items consumed by this actor. Potions count the recipient separately.
    pub items: u8,
    pub(super) reward_excluded: bool,
    /// New discoveries in this encounter, independent of prior knowledge and AI defaults.
    pub scanned: bool,
    pub discovered_location: bool,
    pub discovered_weakness: bool,
    pub discovered_resistance: bool,
    /// Element mask of actual spell releases.
    pub released_elements: u8,
    pub nullified_contacts: u8,
    pub attacked_or_hit: bool,
    last_technique: Option<TechniqueId>,
    technique_streak: u16,
    pub weapon_changes: u8,
    pub guard_breaks: u8,
    pub knockdowns: u8,
    pub potions: u8,
    pub voices: u8,
    pub unison_starts: u8,
    pub used_arte: bool,
    pub ran: bool,
    pub poisoned_at_entry: bool,
    pub available_at_entry: bool,
    pub orders_as_leader: u8,
    pub assist_commands: u8,
    /// Best combo reached on either side while this recipient was available.
    pub title_combo: u16,
    /// Successive personal bests with the combo and player control at that point.
    /// Track player and auto separately so a higher auto count cannot mask a player milestone.
    pub title_milestones: Vec<(TitleMilestone, u16, bool)>,
}
impl ActorAchievements {
    pub(crate) fn qualify(&mut self, event: TitleMilestone, control: crate::Control) {
        let manual = control != crate::Control::Auto;
        if self
            .title_milestones
            .iter()
            .rfind(|(seen, _, player)| *player == manual && seen.same_kind(event))
            .is_some_and(|(best, _, _)| best.reaches(event))
        {
            return;
        }
        self.title_milestones
            .push((event, self.title_combo, manual));
    }

    pub(crate) fn admit_technique(&mut self, catalogue: TechniqueId, control: crate::Control) {
        self.used_arte = true;
        // Count starts, including the first one and canceled chants.
        self.technique_streak = if self.last_technique == Some(catalogue) {
            self.technique_streak.saturating_add(1)
        } else {
            1
        };
        self.last_technique = Some(catalogue);
        self.qualify(
            TitleMilestone::RepeatedTechnique(self.technique_streak),
            control,
        );
    }

    pub(crate) fn release_spell(&mut self, element: Option<crate::Element>) {
        // Darkness falls beyond the original eight-bit mask. Use its bit for neutral.
        if element != Some(crate::Element::Darkness) {
            self.released_elements |= element.map_or(0x80, |element| 1 << element as u8);
        }
    }
}
impl Battle {
    /// Called only after the equipment transaction is accepted.
    pub fn record_weapon_change(&mut self, actor: ActorId) {
        let count = &mut self.ledger.achievements[actor].weapon_changes;
        *count = count.saturating_add(1);
    }
    /// A quick order counts after its notice completes, not while browsing Strategy.
    pub fn record_strategy_order(&mut self, preset: bool) {
        // The preferred leader can differ from the issuer when the notice ends.
        if let Some(leader) = self.preferred_party_leader() {
            let count = &mut self.ledger.achievements[leader].orders_as_leader;
            *count = count.saturating_add(1);
        }
        // Returning to personal instructions counts above. Only a preset
        // credits the sole survivor present when the order takes effect.
        let party = self.actors.iter().enumerate().filter(|(_, actor)| {
            actor.side == crate::Side::Party
                && actor.availability != crate::ActorAvailability::Absent
        });
        if !preset || party.clone().count() < 2 {
            return;
        }
        let mut available = party.filter(|(_, actor)| actor.available());
        if let Some((index, owner)) = available.next()
            && available.next().is_none()
        {
            self.ledger.achievements[index].qualify(TitleMilestone::SoleCommand, owner.control);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Control;

    #[test]
    fn orders_credit_the_leader_and_only_presets_credit_a_sole_survivor() {
        use crate::{ActorAvailability, Side};
        let mut battle =
            crate::tests::prepare_actors([Side::Party, Side::Party, Side::Party, Side::Enemy], 1)
                .finish()
                .unwrap();
        battle.actors[1].availability = ActorAvailability::Dead;
        battle.record_strategy_order(true);
        assert!(battle.ledger.achievements[0].title_milestones.is_empty());
        battle.actors[0].control = Control::Auto;
        battle.actors[2].control = Control::Manual;
        battle.actors[1].control = Control::Auto;
        assert_eq!(battle.ledger.achievements[0].orders_as_leader, 1);
        assert_eq!(battle.ledger.achievements[2].orders_as_leader, 0);
        battle.actors[0].availability = ActorAvailability::Dead;
        battle.record_strategy_order(false);
        assert_eq!(battle.ledger.achievements[2].orders_as_leader, 1);
        assert!(battle.ledger.achievements[2].title_milestones.is_empty());
        battle.ledger.combo_contact(&battle.actors, Side::Enemy, 10);
        battle.record_strategy_order(true);
        let facts = &battle.ledger.achievements;
        resonance_content::observe!(
            facts[2].title_milestones => [(TitleMilestone::SoleCommand, 10, true)],
            facts[0].title_milestones.is_empty(),
            facts[0].title_combo => 0,
        );
    }

    #[test]
    fn technique_streak_and_element_cycle_track_distinct_requirements() {
        let mut facts = ActorAchievements::default();
        for _ in 0..10 {
            facts.admit_technique(TechniqueId(223), Control::Auto);
        }
        assert_eq!(
            facts.title_milestones.last(),
            Some(&(TitleMilestone::RepeatedTechnique(10), 0, false))
        );
        facts.title_combo = 12;
        facts.admit_technique(TechniqueId(223), Control::Auto);
        facts.admit_technique(TechniqueId(224), Control::Manual);
        facts.admit_technique(TechniqueId(225), Control::SemiAuto);
        assert_eq!(
            facts.title_milestones[10..],
            [
                (TitleMilestone::RepeatedTechnique(11), 12, false),
                (TitleMilestone::RepeatedTechnique(1), 12, true)
            ]
        );
        assert_eq!(facts.released_elements, 0);
        for element in crate::Element::ALL {
            facts.release_spell(Some(element));
        }
        assert_eq!(facts.released_elements, 0b111_1111, "light also counts");
        facts.release_spell(None);
        assert_eq!(facts.released_elements, 0xff);
    }
}
