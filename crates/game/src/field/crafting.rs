//! Equipment customization. The vendor owns stock and the pending field
//! operation. A script can request an exchange only from this vendor's list.
use crate::menu::Resources;
use crate::prelude::*;
use resonance_content::menu_data::crafting::{Recipe, RecipeKey, VendorKey};

#[derive(Clone)]
pub struct Crafting {
    pub vendor: VendorKey,
    recipes: Arc<[RecipeKey]>,
}

impl Crafting {
    pub(super) fn new(vendor: VendorKey, resources: &Resources) -> Result<Self> {
        let recipes = resources
            .session
            .rules
            .crafting
            .vendors
            .get(&vendor)
            .context("crafting vendor is not prepared")?
            .recipes();
        Ok(Self {
            vendor,
            recipes: recipes.into(),
        })
    }

    pub fn recipes(&self) -> &[RecipeKey] {
        &self.recipes
    }

    pub fn recipe<'a>(&self, resources: &'a Resources, row: usize) -> Option<&'a Recipe> {
        self.recipes()
            .get(row)
            .and_then(|key| resources.session.rules.crafting.recipes.get(key).ok())
    }

    // Commit only after the VM yields a complete frame. Party::craft
    // validates all materials and stack capacity before touching inventory.
    pub(super) fn exchange(
        &self,
        resources: &Resources,
        row: usize,
        party: &mut Party,
    ) -> Result<()> {
        let recipe = self
            .recipe(resources, row)
            .context("unknown crafting recipe")?;
        party
            .craft(&resources.session, recipe)
            .map_err(|error| anyhow::anyhow!("invalid crafting order: {error:?}"))
    }
}
