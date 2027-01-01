use super::Menu;

impl Menu {
    pub fn cooking_recipes(&self) -> Vec<resonance_content::cooking::Key> {
        let Some(resources) = &self.resources else {
            return vec![];
        };
        let mut rows: Vec<_> = resources.session.rules.cooking.recipes.iter().collect();
        rows.sort_by_key(|(key, recipe)| (recipe.order, *key));
        rows.into_iter().map(|(key, _)| key.clone()).collect()
    }
}
