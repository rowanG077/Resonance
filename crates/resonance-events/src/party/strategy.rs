use super::*;
use resonance_content::menu_data::StrategyData;

impl Party {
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
        if self
            .members
            .get(member)
            .is_none_or(|member| !definition.characters.contains(&member.character))
        {
            return Err("strategy is unavailable for this character".into());
        }
        let target = if let Some(index) = preset {
            if index >= data.presets.len() {
                return Err("unknown strategy preset".into());
            }
            &mut self
                .strategy_presets
                .as_mut()
                .ok_or("strategy presets have not been prepared")?[index]
                .members
                .get_mut(&self.members[member].character)
                .ok_or("strategy preset has no character")?[group]
        } else {
            &mut self.members[member].strategy[group]
        };
        let changed = *target != option;
        *target = option;
        Ok(changed)
    }
}
