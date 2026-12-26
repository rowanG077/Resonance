//! Strategy orders are resolved against the current formation, including a
//! suspended battle's filtered roster. Presets and personal orders are distinct.
use anyhow::{Context, Result};
use resonance_content::menu_data::{MenuData, StrategyPreset};
use resonance_events::party::Party;

#[derive(Clone, Copy)]
pub struct Page<'a> {
    pub party: &'a Party,
    pub data: &'a MenuData,
    pub draft_name: &'a str,
}

impl<'a> Page<'a> {
    fn character(self, slot: usize) -> Result<&'a resonance_content::characters::Key> {
        self.party
            .formation
            .get(slot)
            .context("invalid Strategy slot")
    }

    pub fn orders(self, slot: usize, preset: Option<usize>) -> Result<[u8; 3]> {
        let character = self.character(slot)?;
        match preset {
            None => Ok(self
                .party
                .member(character)
                .context("missing Strategy character")?
                .strategy),
            Some(index) if index < self.data.strategy.presets.len() => self
                .party
                .preset_orders(&self.data.strategy, index)
                .get(character)
                .copied()
                .context("missing Strategy preset order"),
            Some(_) => anyhow::bail!("invalid Strategy preset"),
        }
    }

    pub fn order(self, slot: usize, group: usize, preset: Option<usize>) -> Result<u8> {
        self.orders(slot, preset)?
            .get(group)
            .copied()
            .context("invalid Strategy group")
    }

    pub fn options(self, slot: usize, group: usize) -> Result<impl Iterator<Item = usize> + 'a> {
        let character = self.character(slot)?;
        let choices = self
            .data
            .strategy
            .groups
            .get(group)
            .context("invalid Strategy group")?;
        Ok(choices
            .iter()
            .enumerate()
            .filter_map(move |(index, row)| row.characters.contains(character).then_some(index)))
    }

    pub fn option_id(self, slot: usize, group: usize, row: usize) -> Result<u8> {
        let id = self
            .options(slot, group)?
            .nth(row)
            .context("invalid Strategy option")?;
        u8::try_from(id).context("invalid Strategy option id")
    }

    pub fn presets(self) -> Result<[StrategyPreset; 3]> {
        let preset = |index| -> Result<_> {
            Ok(StrategyPreset {
                name: self.party.preset_name(self.data, index, None)?.into_owned(),
                members: self.party.preset_orders(&self.data.strategy, index).clone(),
            })
        };
        Ok([preset(0)?, preset(1)?, preset(2)?])
    }
}

impl super::Menu {
    pub fn strategy_page(&self) -> Page<'_> {
        Page {
            party: self.party(),
            data: &self.resources.as_ref().unwrap().data,
            draft_name: &self.drafts().strategy_name,
        }
    }

    pub fn strategy_presets(&self) -> Result<[StrategyPreset; 3]> {
        self.strategy_page().presets()
    }
}

/// Keep longer localized defaults intact until the first actual change.
pub(super) fn replace_cell(
    value: &mut String,
    position: usize,
    text: &str,
    capacity: usize,
) -> bool {
    let mut chars = value.char_indices();
    let start = chars.nth(position).map_or(value.len(), |(i, _)| i);
    let end = chars.offset();
    if &value[start..end] == text {
        return false;
    }
    value.replace_range(start..end, text);
    if let Some((end, _)) = value.char_indices().nth(capacity) {
        value.truncate(end);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn localized_preset_editor_uses_character_cells() {
        let mut name = "Défense".to_owned();
        assert!(replace_cell(&mut name, 2, "A", 7));
        assert_eq!(name, "DéAense");
        assert!(replace_cell(&mut name, 3, "", 7));
        assert_eq!(name, "DéAnse");
        let end = name.chars().count();
        assert!(!replace_cell(&mut name, end, "", 7));
        assert!(replace_cell(&mut name, end, "é", 7));
        assert_eq!(name, "DéAnseé");
        assert!(replace_cell(&mut name, end, "Z", 7));
        assert_eq!(name, "DéAnseZ");

        name = "Economie".into();
        assert!(!replace_cell(&mut name, 0, "E", 7));
        assert_eq!(name, "Economie");
        assert!(replace_cell(&mut name, 1, "é", 7));
        assert_eq!(name, "Eéonomi");
        name = "Economie".into();
        assert!(replace_cell(&mut name, 2, "", 7));
        assert_eq!(name, "Ecnomie");
    }
}
