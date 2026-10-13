use super::*;
use resonance_content::menu_data::StrategyData;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SavedStrategyPreset {
    /// A missing name follows the active language. All existing save strings
    /// belong to the player, even when they match an authored caption.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub members: BTreeMap<CharacterKey, [u8; 3]>,
}

impl Party {
    /// Only player names need the font's fallback for unavailable glyphs.
    pub fn preset_name<'a>(
        &'a self,
        data: &'a resonance_content::menu_data::MenuData,
        index: usize,
        font: Option<&resonance_content::font::BitmapFont>,
    ) -> anyhow::Result<std::borrow::Cow<'a, str>> {
        use anyhow::Context;
        if let Some(name) = self
            .strategy_presets
            .as_ref()
            .and_then(|presets| presets.get(index))
            .and_then(|preset| preset.name.as_deref())
        {
            return Ok(match font {
                Some(font) => font.player_text(name),
                None => name.into(),
            });
        }
        let names = data
            .strategy_text()?
            .presets
            .as_ref()
            .context("Strategy presets were not prepared")?;
        Ok(names
            .get(index)
            .context("unknown strategy preset")?
            .as_str()
            .into())
    }

    pub fn preset_orders<'a>(
        &'a self,
        data: &'a StrategyData,
        index: usize,
    ) -> &'a BTreeMap<CharacterKey, [u8; 3]> {
        self.strategy_presets
            .as_ref()
            .map_or(&data.presets[index], |presets| &presets[index].members)
    }

    pub fn preset_mut(&mut self, data: &StrategyData, index: usize) -> &mut SavedStrategyPreset {
        &mut self.strategy_presets.get_or_insert_with(|| {
            data.presets.each_ref().map(|members| SavedStrategyPreset {
                name: None,
                members: members.clone(),
            })
        })[index]
    }

    /// Preset edits do not alter the character's current battle instructions.
    pub fn set_strategy(
        &mut self,
        data: &StrategyData,
        member: usize,
        group: usize,
        option: u8,
        preset: Option<usize>,
    ) -> Result<bool, String> {
        let definition = data
            .groups
            .get(group)
            .and_then(|g| g.get(usize::from(option)))
            .ok_or("unknown strategy option")?;
        let owner = self
            .members
            .get(member)
            .filter(|member| definition.characters.contains(&member.character))
            .ok_or("strategy is unavailable for this character")?;
        let mut orders = if let Some(index) = preset {
            if index >= data.presets.len() {
                return Err("unknown strategy preset".into());
            }
            *self
                .preset_orders(data, index)
                .get(&owner.character)
                .ok_or("strategy preset has no character")?
        } else {
            owner.strategy
        };
        if orders[group] == option {
            return Ok(false);
        }
        orders[group] = option;
        if let Some(index) = preset {
            let character = owner.character.clone();
            self.preset_mut(data, index)
                .members
                .insert(character, orders);
        } else {
            self.members[member].strategy = orders;
        }
        Ok(true)
    }
}
