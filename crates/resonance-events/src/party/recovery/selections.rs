//! Recover optional selections and history without inventing progression.
use super::*;
use resonance_content::menu_data::{STRATEGY_COUNTS, STRATEGY_NAME_CHARACTERS};

fn recover_name(saved: &mut Option<String>, max: usize) {
    if let Some(name) = saved {
        *name = name.chars().filter(|c| !c.is_control()).take(max).collect();
        if name.is_empty() {
            *saved = None;
        }
    }
}

// Choices outside an authored menu have no natural successor. Reset those
// slots independently, keeping the other controller or strategy selections.
fn reset<const N: usize>(choices: &mut [u8; N], counts: [usize; N], defaults: [u8; N]) {
    for index in 0..N {
        if usize::from(choices[index]) >= counts[index] {
            choices[index] = defaults[index];
        }
    }
}

impl PartyData {
    pub(super) fn recover_selections(&mut self) {
        self.travel.opened_treasures.retain(|id| *id < 1024);
        self.battle_rules.modifiers &= crate::battle::Rules::SUPPORTED_MODIFIERS;
        reset(&mut self.settings.battle_controls, [3; 4], DEFAULT_CONTROLS);
        if self.settings.preferences.battle_rank > 2 {
            self.settings.preferences.battle_rank = Default::default();
        }
        for preset in self.strategy_presets.iter_mut().flatten() {
            recover_name(&mut preset.name, STRATEGY_NAME_CHARACTERS);
            for choices in preset.members.values_mut() {
                reset(choices, STRATEGY_COUNTS, [0; 3]);
            }
        }
        for member in &mut self.members {
            recover_name(&mut member.name, 12);
            reset(&mut member.strategy, STRATEGY_COUNTS, [0; 3]);
        }
    }
}
