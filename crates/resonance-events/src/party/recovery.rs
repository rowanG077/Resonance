//! Adapt saved progress to the active content before validating live gameplay state.
use super::*;
use resonance_content::Required;

mod inactive;
pub(crate) use inactive::Inactive;
mod numbers;
mod selections;
pub(super) use numbers::{array, counts, number};
#[cfg(test)]
mod tests;

impl PartyData {
    /// Clamp edited save values to gameplay limits, then validate the result.
    pub fn recover(&mut self, data: &SessionData) -> anyhow::Result<()> {
        // Scripts may briefly remove the last member, but a saved scene needs a leader.
        (!self.formation.is_empty()).require("saved party has no active members")?;
        self.recover_content(data)?;
        self.bind_rules(data);
        self.recover_dolls(data);
        self.cap_amounts();
        self.game_clears = self.game_clears.min(MAX_GAME_CLEARS);
        self.battles.recover();

        self.items.retain(|id, count| {
            if let Ok(item) = data.rules.items.get(id) {
                *count = (*count).min(self.new_game_plus.item_limit(item));
            }
            *count != 0
        });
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
        (max_level > 0).require("missing experience levels")?;
        for member in &mut self.members {
            member.level = member.level.clamp(1, max_level);
            member.cap_amounts();
            member.overlimit = member.overlimit.min(MAX_OVERLIMIT);
            member.training.clamp_progress();
            for mastery in member.cooking.values_mut() {
                *mastery = (*mastery).min(MAX_COOKING_MASTERY);
            }
            let [hp, tp] = member.checked_vitals(data)?;
            member.hp = member.hp.min(hp);
            member.tp = member.tp.min(tp);
        }
        self.validate_state(data)
    }
}
