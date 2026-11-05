//! Adapt saved progress to the active content before validating live gameplay state.
use super::*;

mod inactive;
pub(crate) use inactive::Inactive;
mod numbers;
mod selections;
pub(super) use numbers::{array, counts, number};
#[cfg(test)]
mod tests;

impl Party {
    /// Clamp edited save values to gameplay limits, then validate the result.
    pub fn recover(&mut self, data: &SessionData) -> anyhow::Result<()> {
        // Scripts may briefly remove the last member, but a saved scene needs a leader.
        anyhow::ensure!(
            !self.formation.is_empty(),
            "saved party has no active members"
        );
        self.recover_content(data)?;
        self.bind_rules(data);
        self.recover_dolls(data);
        self.gald = self.gald.min(MAX_GALD);
        self.grade_hundredths = self.grade_hundredths.min(MAX_GRADE);
        self.unison_gauge = self.unison_gauge.min(MAX_UNISON_GAUGE);
        self.game_clears = self.game_clears.min(MAX_GAME_CLEARS);
        self.battles.recover();

        let mut items = std::mem::take(&mut self.items);
        items.retain(|id, count| {
            if let Some(item) = data.items.get(id) {
                *count = (*count).min(self.item_limit(item));
            }
            *count != 0
        });
        self.items = items;
        self.recent_items.truncate(32);
        if let Some(modifier) = &mut self.encounter_modifier {
            modifier.remaining = modifier.remaining.min(EncounterModifier::DURATION);
            if modifier.remaining == 0 || !(1..=2).contains(&modifier.rate) {
                self.encounter_modifier = None;
            }
        }

        // Vitals depend on equipment and EX skills. Check their references before
        // calculating maxima so a broken save produces an error rather than a panic.
        self.recover_selections();
        let max_level = data.max_level();
        anyhow::ensure!(max_level > 0, "missing experience levels");
        for member in &mut self.members {
            member.level = member.level.clamp(1, max_level);
            member.experience = member.experience.min(MAX_EXPERIENCE);
            member.overlimit = member.overlimit.min(MAX_OVERLIMIT);
            member.technique_balance = member
                .technique_balance
                .clamp(-MAX_TECHNIQUE_BALANCE, MAX_TECHNIQUE_BALANCE);
            for (stat, limit) in member.base_stats.iter_mut().zip(BASE_STAT_LIMITS) {
                *stat = (*stat).min(limit);
            }
            for mastery in member.cooking.values_mut() {
                *mastery = (*mastery).min(MAX_COOKING_MASTERY);
            }
            for count in member.technique_uses.values_mut() {
                *count = (*count).min(resonance_content::arte::MAX_USES);
            }
            let [hp, tp] = member.checked_vitals(data)?;
            member.hp = member.hp.min(hp);
            member.tp = member.tp.min(tp);
        }
        self.validate_state(data)
    }
}
