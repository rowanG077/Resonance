//! Equipment customization. The vendor owns stock and the pending field
//! operation. A script can request an exchange only from this vendor's list.
use super::{FieldInput, service};
use crate::menu::{
    Resources,
    script::{External, ServiceView, UiState},
};
use anyhow::{Context, Result};
use resonance_content::{
    field_audio::ServiceCue,
    menu_data::crafting::{Recipe, RecipeKey, VendorKey},
};
use resonance_events::{Operation, party::Party};
use std::sync::Arc;

#[derive(Clone)]
pub struct Crafting {
    pub resources: Arc<Resources>,
    pub scripts: Option<External>,
    pub vendor: VendorKey,
    recipes: Arc<[RecipeKey]>,
    pub closed: bool,
    pub(crate) scaling_unlocked: bool,
    operation: Operation,
    clock: service::Clock,
}

impl Crafting {
    service::vendor!(Crafting, "menus/crafting", Craft, exchange);

    pub fn open(
        vendor: VendorKey,
        resources: Arc<Resources>,
        operation: Operation,
        party: &Party,
        ui: UiState,
        scaling_unlocked: bool,
    ) -> Result<Self> {
        let recipes = resources
            .session
            .rules
            .crafting
            .vendors
            .get(&vendor)
            .context("crafting vendor is not prepared")
            .inspect_err(|_| operation.cancel())?
            .recipes();
        let mut service = Self {
            resources,
            scripts: None,
            vendor,
            recipes: recipes.into(),
            operation,
            closed: false,
            scaling_unlocked,
            clock: Default::default(),
        };
        service.start(party, ui)?;
        Ok(service)
    }

    pub fn recipes(&self) -> &[RecipeKey] {
        &self.recipes
    }

    pub fn recipe(&self, row: usize) -> Option<&Recipe> {
        self.recipes()
            .get(row)
            .and_then(|key| self.resources.session.rules.crafting.recipes.get(key))
    }

    // Commit only after the VM yields a complete frame. Party::craft
    // validates all materials and stack capacity before touching inventory.
    fn exchange(&self, row: usize, party: &mut Party) -> Result<()> {
        let recipe = self.recipe(row).context("unknown crafting recipe")?;
        party
            .craft(&self.resources.session, recipe)
            .map_err(|error| anyhow::anyhow!("invalid crafting order: {error:?}"))
    }
}
