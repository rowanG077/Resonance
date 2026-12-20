//! Script screens for scenes that own input and commits outside the field.
use super::*;
use anyhow::Result;

impl std::fmt::Debug for Menu {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Menu")
            .field("screen", &self.script_key())
            .field("closed", &self.closed)
            .finish_non_exhaustive()
    }
}

impl Menu {
    pub fn open(catalog: Arc<Catalog>, key: &str) -> Result<Box<Self>> {
        Self::prepare(catalog, key, UiState::default(), Tick::default(), |_| {})
    }

    pub fn open_battle(
        catalog: Arc<Catalog>,
        command: &crate::battle::command::Frame,
        ui: UiState,
    ) -> Result<Box<Self>> {
        Self::open_battle_with_resources(catalog, command, ui, None)
    }

    pub(crate) fn open_service(
        key: &str,
        activity: &crate::field::Activity,
        party: &resonance_events::party::Party,
        ui: UiState,
    ) -> Result<Box<Self>> {
        Self::prepare(
            activity.resources.menu_catalog()?,
            key,
            ui,
            Tick::vendor(activity, party),
            |menu| menu.resources = Some(activity.resources.clone()),
        )
    }

    pub(super) fn prepare(
        catalog: Arc<Catalog>,
        key: &str,
        ui: UiState,
        tick: Tick<'_>,
        initialize: impl FnOnce(&mut Menu),
    ) -> Result<Box<Self>> {
        let key = Key::new(key)?;
        let mut menu = Box::new(Menu::new(Page::Main, None, false));
        menu.install_scripts(catalog)?;
        menu.ui = ui;
        menu.open_root(key, catalog::Caller::Engine, None)?;
        initialize(&mut menu);
        menu.prime_with(tick)?;
        Ok(menu)
    }

    pub fn advance(&mut self, input: FieldInput) -> Result<Visit> {
        self.external(input, None, Tick::default())
    }

    pub(crate) fn advance_service(
        &mut self,
        input: FieldInput,
        activity: &crate::field::Activity,
        party: &resonance_events::party::Party,
    ) -> Result<Visit> {
        self.external(input, None, Tick::vendor(activity, party))
    }
}
