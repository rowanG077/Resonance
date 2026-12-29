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

pub struct ExternalStep {
    pub cue: Option<i16>,
    pub closed: bool,
}

impl External {
    pub fn open(catalog: Arc<Catalog>, key: &str) -> Result<Self> {
        Self::prepare(catalog, key, UiState::default(), None, |_| {})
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
        let catalog = match &resources.scripts {
            Some(catalog) => catalog.clone(),
            None => Arc::new(Catalog::prepare(&resources.files)?),
        };
        Self::prepare(catalog, key, ui, Some(view), |menu| {
            menu.resources = Some(resources.clone());
        })
    }

    pub(super) fn prepare(
        catalog: Arc<Catalog>,
        key: &str,
        ui: UiState,
        service: Option<ServiceView<'_>>,
        initialize: impl FnOnce(&mut Menu),
    ) -> Result<Self> {
        let key = Key::new(key)?;
        let mut menu = Box::new(Menu::new(Page::Main, None, false));
        menu.install_scripts(catalog)?;
        menu.ui = ui;
        menu.open_root(key, catalog::Caller::Engine, None)?;
        initialize(&mut menu);
        menu.prime_with_service(service)?;
        // Opening draws with neutral input, before the first service tick.
        menu.scripts.field_request = service::Request::Idle;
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

    pub fn advance(&mut self, input: FieldInput) -> Result<ExternalStep> {
        self.update(input, None, None)
    }

    pub(crate) fn advance_service(
        &mut self,
        input: FieldInput,
        view: ServiceView<'_>,
    ) -> Result<(ExternalStep, service::Request)> {
        // All passes, including a child's first frame or return, share one order.
        // Drain it even when the update fails.
        let step = self.update(input, None, Some(view));
        let request = std::mem::take(&mut self.0.scripts.field_request);
        Ok((step?, request))
    }

    pub fn advance_action(&mut self, input: FieldInput, action: Input) -> Result<ExternalStep> {
        self.update(input, Some(action), None)
    }

    fn update(
        &mut self,
        input: FieldInput,
        action: Option<Input>,
        view: Option<ServiceView<'_>>,
    ) -> Result<ExternalStep> {
        let menu = &mut self.0;
        let cue = if menu.closed || menu.escape(input) {
            None
        } else {
            menu.transaction(|menu| menu.run_menu(input, action, None, view))?
        };
        Ok(ExternalStep {
            cue: cue.map(ServiceCue::raw),
            closed: menu.closed,
        })
    }
}
