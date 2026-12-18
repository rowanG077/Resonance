//! Recover optional selections and history without inventing progression.
use super::*;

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
                preset.name = preset
                    .name
                    .chars()
                    .filter(|c| c.is_ascii_graphic() || *c == ' ')
                    .take(7)
                    .collect();
                if preset.name.is_empty() {
                    preset.name = "Custom".into();
                }
                for choices in preset.members.values_mut() {
                    strategy(choices);
                }
            }
        }
        for member in &mut self.members {
            if let Some(name) = &mut member.name {
                *name = name.chars().filter(|c| !c.is_control()).take(12).collect();
                if name.is_empty() {
                    member.name = None;
                }
            }
            strategy(&mut member.strategy);
        }
    }
}
