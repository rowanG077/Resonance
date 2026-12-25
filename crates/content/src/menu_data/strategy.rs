use super::*;
use crate::characters::Key;

/// Stored preset names include localized defaults longer than the editor's seven cells.
pub const STRATEGY_NAME_CHARACTERS: usize = 31;

pub const STRATEGY_COUNTS: [usize; 3] = [9, 9, 7];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StrategyOption {
    pub characters: crate::items::Characters,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StrategyPreset {
    pub name: String,
    /// Action, skill/magic, and position for each character.
    pub members: BTreeMap<Key, [u8; 3]>,
}

impl StrategyPreset {
    pub fn validate(&self) -> Result<()> {
        Self::validate_parts(Some(&self.name), &self.members)
    }

    /// Saved orders may use an authored name resolved only when displayed.
    pub fn validate_parts(name: Option<&str>, members: &BTreeMap<Key, [u8; 3]>) -> Result<()> {
        ensure!(
            name.is_none_or(|name| !name.is_empty()
                && name.chars().count() <= STRATEGY_NAME_CHARACTERS
                && name.chars().all(|c| !c.is_control()))
                && valid_orders(members),
            "invalid strategy preset"
        );
        Ok(())
    }
}

fn valid_orders(members: &BTreeMap<Key, [u8; 3]>) -> bool {
    members.values().all(|choices| {
        choices
            .iter()
            .zip(STRATEGY_COUNTS)
            .all(|(&choice, count)| usize::from(choice) < count)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_names_preserve_localized_native_captions() {
        let preset = |name: &str| StrategyPreset {
            name: name.into(),
            members: BTreeMap::from([(Key::new("characters/lloyd").unwrap(), [0; 3])]),
        };
        for name in ["Défense", "Economie", "Reserve", "防御"] {
            assert!(preset(name).validate().is_ok());
        }
        for name in ["", "Bad\n", &"é".repeat(STRATEGY_NAME_CHARACTERS + 1)] {
            assert!(preset(name).validate().is_err());
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StrategyData {
    pub groups: [Vec<StrategyOption>; 3],
    pub presets: [BTreeMap<Key, [u8; 3]>; 3],
    pub default_positions: BTreeMap<Key, u8>,
    pub positions: [u8; 6],
}

impl StrategyData {
    pub fn validate_rules(&self) -> Result<()> {
        ensure!(
            self.groups
                .iter()
                .zip(STRATEGY_COUNTS)
                .all(|(group, count)| group.len() == count
                    && group.iter().all(|item| !item.characters.is_empty()))
                && self
                    .default_positions
                    .values()
                    .chain(&self.positions)
                    .all(|v| *v < 3),
            "invalid strategy definitions"
        );
        ensure!(
            self.presets.iter().all(valid_orders),
            "invalid strategy preset choices"
        );
        Ok(())
    }
    pub fn lane(&self, member: &Key, choice: u8) -> usize {
        usize::from(if choice == 0 {
            self.default_positions[member]
        } else {
            self.positions[usize::from(choice - 1)]
        })
    }
}
