//! Script screens for scenes that own input and commits outside the field.
use super::*;
use anyhow::Result;

#[derive(Clone)]
pub struct External(pub(crate) Box<Menu>);

impl std::fmt::Debug for External {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("External")
            .field("screen", &self.0.script_key())
            .field("closed", &self.closed())
            .finish_non_exhaustive()
    }
}

impl External {
    pub fn open(catalog: Arc<Catalog>, key: &str) -> Result<Self> {
        Self::prepare(catalog, key, UiState::default(), Tick::default(), |_| {})
    }

    pub fn open_battle(
        catalog: Arc<Catalog>,
        command: &crate::battle::command::Frame,
        ui: UiState,
    ) -> Result<Self> {
        Self::open_battle_with_resources(catalog, command, ui, None)
    }

    pub fn set_battle_command(&mut self, command: &crate::battle::command::Frame) {
        self.0.scripts.battle = Some(command.into());
    }

    pub(crate) fn open_service(
        resources: &Arc<crate::menu::Resources>,
        key: &str,
        view: ServiceView<'_>,
        ui: UiState,
    ) -> Result<Self> {
        Self::prepare(
            resources.menu_catalog()?,
            key,
            ui,
            Tick::vendor(view),
            |menu| {
                menu.resources = Some(resources.clone());
            },
        )
    }

    pub(super) fn prepare(
        catalog: Arc<Catalog>,
        key: &str,
        ui: UiState,
        tick: Tick<'_>,
        initialize: impl FnOnce(&mut Menu),
    ) -> Result<Self> {
        let key = Key::new(key)?;
        let mut menu = Box::new(Menu::new(Page::Main, None, false));
        menu.install_scripts(catalog)?;
        menu.ui = ui;
        menu.open_root(key, catalog::Caller::Engine, None)?;
        initialize(&mut menu);
        menu.prime_with(tick)?;
        Ok(Self(menu))
    }

    pub fn ui(&self) -> &UiState {
        &self.0.ui
    }

    pub fn ui_mut(&mut self) -> &mut UiState {
        &mut self.0.ui
    }

    pub fn frame(&self) -> Option<&Frame> {
        self.0.script_frame()
    }
    pub fn closed(&self) -> bool {
        self.0.closed
    }

    pub fn advance(&mut self, input: FieldInput) -> Result<Visit> {
        self.0.external(input, None, Tick::default())
    }

    pub(crate) fn advance_service(
        &mut self,
        input: FieldInput,
        view: ServiceView<'_>,
    ) -> Result<Visit> {
        self.0.external(input, None, Tick::vendor(view))
    }
}
