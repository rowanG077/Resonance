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
        preferences.message_speed = preferences.message_speed.min(9);
        preferences.window = preferences.window.min(2);
        preferences.background = preferences.background.min(5);
        for channel in 0..preferences.volumes.channels().len() {
            let volume = preferences.volumes.channel_mut(channel);
            *volume = (*volume).min(127);
        }
        for size in &mut preferences.resolution {
            *size = (*size).clamp(1, 8192);
        }
        if preferences
            .button_map
            .iter()
            .copied()
            .collect::<BTreeSet<_>>()
            != (0..7).collect()
        {
            preferences.button_map = [0, 1, 2, 3, 4, 5, 6];
        }
        if preferences.keymap.validate().is_err() {
            preferences.keymap = Default::default();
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
