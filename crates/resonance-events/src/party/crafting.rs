//! Atomic inventory exchanges, independent of menu selection and focus.
use super::{PartyData, SessionData};
use resonance_content::menu_data::crafting::Recipe;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CraftError {
    MissingMaterials,
    InventoryFull,
}

impl PartyData {
    pub fn check_recipe(&self, data: &SessionData, recipe: &Recipe) -> Result<(), CraftError> {
        let required = &recipe.ingredients;
        if required
            .iter()
            .any(|(id, &count)| u16::from(self.item_count(id)) < count)
        {
            return Err(CraftError::MissingMaterials);
        }
        let result_count = u16::from(self.item_count(&recipe.result))
            - required.get(&recipe.result).copied().unwrap_or(0);
        if result_count >= u16::from(self.item_limit(&data.rules.items[&recipe.result])) {
            return Err(CraftError::InventoryFull);
        }
        Ok(())
    }
    pub fn craft(&mut self, data: &SessionData, recipe: &Recipe) -> Result<(), CraftError> {
        self.check_recipe(data, recipe)?;
        for (id, &count) in &recipe.ingredients {
            // check_recipe established that this fits the current stack.
            self.consume(id, count as u8);
        }
        self.change_item(data, &recipe.result, 1)
            .expect("validated crafting result");
        Ok(())
    }
}
