use super::Menu;
use resonance_events::party::CookingError;

impl Menu {
    pub fn cooking_recipes(&self) -> Vec<resonance_content::cooking::Key> {
        let Some(resources) = &self.resources else {
            return vec![];
        };
        let mut rows: Vec<_> = resources.data.cooking.recipes.iter().collect();
        rows.sort_by_key(|(key, recipe)| (recipe.order, *key));
        rows.into_iter().map(|(key, _)| key.clone()).collect()
    }

    pub(super) fn set_cooking_chef(&mut self, slot: usize) -> bool {
        let party = self.party_mut();
        let Some(chef) = party.formation.get(slot) else {
            return false;
        };
        party.cooking.chef = chef.clone();
        self.party_changed = true;
        true
    }

    pub(super) fn set_cooking_recipe(&mut self, row: usize) -> bool {
        let Some(recipe) = self.cooking_recipes().into_iter().nth(row) else {
            return false;
        };
        let party = self.party_mut();
        if !party.cooking.knows(&recipe) {
            return false;
        }
        party.cooking.recipe = Some(recipe);
        self.party_changed = true;
        true
    }

    /// The receipt records the ingredients actually consumed and the resulting effects.
    pub(super) fn cook_selected_meal(&mut self) -> Result<(), CookingError> {
        let progress = self.checkpoint.as_mut().unwrap().progress_mut();
        let data = &self.resources.as_ref().unwrap().data;
        self.drafts_mut().cooked_meal = Some(progress.cook(data)?);
        self.party_changed = true;
        Ok(())
    }
}
