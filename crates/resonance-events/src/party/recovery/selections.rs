//! Recover optional selections and history without inventing progression.
use super::*;

fn recover_name(saved: &mut Option<String>, max: usize) {
    if let Some(name) = saved {
        *name = name.chars().filter(|c| !c.is_control()).take(max).collect();
        if name.is_empty() {
            *saved = None;
        }
    }
}

fn strategy(choices: &mut [u8; 3]) {
    for (choice, count) in choices
        .iter_mut()
        .zip(resonance_content::menu_data::STRATEGY_COUNTS)
    {
        if usize::from(*choice) >= count {
            *choice = 0;
        }
    }
}

impl Party {
    pub(super) fn recover_selections(&mut self) {
        self.travel.opened_treasures.retain(|id| *id < 1024);
        for knowledge in self.monsters.values_mut() {
            if knowledge.variant >= 16 {
                knowledge.variant = 0;
            }
        }
        self.battle_rules.modifiers &= crate::battle::Rules::SUPPORTED_MODIFIERS;
        for (control, default) in self
            .settings
            .battle_controls
            .iter_mut()
            .zip(Settings::default().battle_controls)
        {
            if *control > 2 {
                *control = default;
            }
        }
        let preferences = &mut self.settings.preferences;
        if preferences.battle_rank > 2 {
            preferences.battle_rank = Default::default();
        }
        if let Some(presets) = &mut self.strategy_presets {
            for preset in presets {
                recover_name(
                    &mut preset.name,
                    resonance_content::menu_data::STRATEGY_NAME_CHARACTERS,
                );
                for choices in preset.members.values_mut() {
                    strategy(choices);
                }
            }
        }
        for member in &mut self.members {
            recover_name(&mut member.name, 12);
            strategy(&mut member.strategy);
        }
    }
}
