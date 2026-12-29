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
    pub(crate) fn fork_for_prediction(&self, fork: &mut resonance_events::OperationFork) -> Self {
        let mut next = self.clone();
        next.operation = fork.fork(&self.operation);
        next
    }

    pub fn open(
        vendor: VendorKey,
        resources: Arc<Resources>,
        operation: Operation,
        party: &Party,
        ui: UiState,
        scaling_unlocked: bool,
    ) -> Result<Self> {
        let recipes = resources
            .data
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
        service.scripts = Some(
            External::open_service(
                &service.resources,
                "menus/crafting",
                ServiceView::Crafting(&service, party),
                ui,
            )
            .inspect_err(|_| service.operation.cancel())?,
        );
        Ok(service)
    }

    pub fn recipes(&self) -> &[RecipeKey] {
        &self.recipes
    }

    pub fn recipe(&self, row: usize) -> Option<&Recipe> {
        self.recipes()
            .get(row)
            .and_then(|key| self.resources.data.crafting.recipes.get(key))
    }

    pub(crate) fn directions(&self, input: FieldInput) -> [bool; 6] {
        self.clock.directions(input)
    }

    pub fn step(&mut self, input: FieldInput, party: &mut Party) -> Result<Option<ServiceCue>> {
        let mut scripts = self.scripts.take();
        let tick = service::step(
            &mut scripts,
            input,
            &self.operation,
            ServiceView::Crafting(self, party),
            self.closed,
        );
        self.scripts = scripts;
        let tick = tick.inspect_err(|_| self.operation.cancel())?;
        self.closed = tick.closed;
        self.clock
            .advance(input, !matches!(tick.request, service::Request::Idle));
        if let service::Request::Craft(row) = tick.request {
            self.exchange(row, party)
                .inspect_err(|_| self.operation.cancel())?;
        }
        Ok(tick.cue)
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
