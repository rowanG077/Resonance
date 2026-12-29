//! Apply Strategy page edits to the suspended battle candidate.
use super::*;
use crate::menu::strategy::Page as StrategyPage;
use resonance_battle::StrategyRefresh;

impl Candidate {
    pub fn preset_name(&self, order: QuickOrder) -> Result<Option<std::borrow::Cow<'_, str>>> {
        order
            .preset_index()
            .map(|index| {
                self.party
                    .preset_name(&self.menus, index, self.dialogue_font())
            })
            .transpose()
    }

    pub(in crate::battle) fn active_order(&self) -> QuickOrder {
        self.active_order
    }

    pub fn strategy_page(&self) -> StrategyPage<'_> {
        StrategyPage {
            party: self.menu_party(),
            data: &self.menus,
            draft_name: self.editor().map_or("", |m| &m.drafts().strategy_name),
        }
    }

    pub(in crate::battle) fn finish_strategy(&mut self, battle: &mut Battle) -> Result<()> {
        self.apply_order(battle, self.active_order)
    }

    pub(in crate::battle) fn apply_order(
        &mut self,
        battle: &mut Battle,
        order: QuickOrder,
    ) -> Result<()> {
        let preset = order
            .preset_index()
            .map(|index| self.party.preset_orders(&self.menus.strategy, index));
        let rows: Vec<_> = self
            .setup
            .actors
            .iter()
            .map(|(actor, character)| StrategyRefresh {
                actor: *actor,
                choices: preset.map_or(
                    self.party
                        .member(character)
                        .expect("validated strategy owner")
                        .strategy,
                    |members| members[character],
                ),
            })
            .collect();
        battle.refresh_strategy(&rows)?;
        self.active_order = order;
        Ok(())
    }
}
