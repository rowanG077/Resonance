//! Service controllers share the active menu's caller and retained state.
//! Shops and crafting keep ownership of their event operation until the player leaves.
use super::{
    FieldInput,
    crafting::Crafting,
    menu_sound,
    shop::{self, Shop},
    skit::Skits,
};
use crate::{
    DirectionRepeat,
    casino::Casino,
    menu::script::{External, UiState},
};
use crate::{
    clock::PlayTime,
    menu::{Menu, Resources},
};
use anyhow::{Context, Result, ensure};
use resonance_events::{EventRuntime, menu::Request as MenuRequest};
use std::sync::Arc;

/// A field event can own one service at a time. The ordinary equipment menu
/// may temporarily cover a shop without replacing its pending operation.
pub enum Service {
    Shop(Shop),
    Crafting(Crafting),
    Casino(Casino),
}

impl Service {
    pub fn scripts(&self) -> Option<&External> {
        match self {
            Self::Shop(s) => s.scripts.as_ref(),
            Self::Crafting(s) => s.scripts.as_ref(),
            Self::Casino(s) => s.scripts.as_ref(),
        }
    }

    pub fn scripts_mut(&mut self) -> &mut Option<External> {
        match self {
            Self::Shop(s) => &mut s.scripts,
            Self::Crafting(s) => &mut s.scripts,
            Self::Casino(s) => &mut s.scripts,
        }
    }

    pub fn closed(&self) -> bool {
        match self {
            Self::Shop(s) => s.closed,
            Self::Crafting(s) => s.closed,
            // A casino settles its wager and leaves the field in the same tick.
            Self::Casino(_) => false,
        }
    }
}

impl resonance_events::Fork for Service {
    fn fork(&self, fork: &mut resonance_events::OperationFork) -> Self {
        match self {
            Self::Shop(s) => Self::Shop(s.fork_for_prediction(fork)),
            Self::Crafting(s) => Self::Crafting(s.fork_for_prediction(fork)),
            Self::Casino(s) => Self::Casino(s.clone()),
        }
    }
}

resonance_events::scene_state! {
/// One running scene owns its event tasks and all controllers that can suspend them.
/// Predictions fork this whole graph, including pending screen operations.
pub struct Live {
    pub(crate) skits: Skits => clone,
    pub events: EventRuntime = events => fork,
    pub play_time: PlayTime = play_time => copy,
    pub active_skit: Option<crate::skit::Playback> => fork,
    pub menu: Option<Menu> => clone,
    pub service: Option<Service> => fork,
    pub(crate) caller: Option<MenuRequest> => fork,
    pub(crate) memory: UiState => clone,
}
pub(crate) fn new(events: EventRuntime, play_time: PlayTime) -> Self;
}

/// The map restores travel sounds on exit. A field instead reapplies equipment
/// changes to character models before the next scene update.
pub(crate) enum Host<'a> {
    Field,
    World(
        &'a crate::overworld::Assets,
        crate::overworld::travel::Mount,
    ),
}

impl Live {
    /// A suspended script hands off before either map advances its play clock.
    pub(crate) fn suspended(&mut self) -> bool {
        let world = &mut self.events.world;
        world
            .skit_request
            .take_if(|request| !request.operation.is_pending());
        world.skit_request.is_some() || world.screen_request.is_some()
    }

    pub(crate) fn advance_clock(&mut self) {
        self.play_time.advance();
        self.events.world.played_ticks = self.play_time.total();
    }

    pub(crate) fn control_available(&self) -> bool {
        !self.menu_is_open()
            && self.events.world.menu_request.is_none()
            && self.active_skit.is_none()
            && self.events.world.skit_request.is_none()
            && self.events.player_has_control()
    }

    pub(crate) fn require_main_menu(&self) -> Result<()> {
        ensure!(
            self.menu().is_none_or(Menu::can_change_language),
            "cannot change language until the menu closes or returns to the main screen"
        );
        Ok(())
    }

    pub(crate) fn switch_language(
        &mut self,
        program: Arc<symphonia_script::Program>,
        resources: Arc<resonance_events::ResourceLibrary>,
        menu: Arc<Resources>,
    ) -> Result<()> {
        self.events.change_language(program, resources)?;
        if let Some(active) = &mut self.menu {
            active.change_language(menu);
        }
        Ok(())
    }

    pub fn menu(&self) -> Option<&Menu> {
        self.menu.as_ref()
    }

    pub fn menu_mut(&mut self) -> Option<&mut Menu> {
        self.menu.as_mut()
    }

    pub fn skit_active(&self) -> bool {
        self.active_skit.is_some()
    }

    fn show_menu(&mut self, menu: Menu) {
        if matches!(menu.checkpoint, Some(crate::Checkpoint::World(_))) {
            self.events
                .world
                .audio_commands
                .push(resonance_events::AudioCommand::StopSound(15));
        }
        self.menu = Some(menu);
    }

    fn finish_menu(&mut self, host: Host<'_>) -> Result<Option<Menu>> {
        if matches!(host, Host::Field) && !self.events.prepare_costumes()? {
            return Ok(None);
        }
        let Some(menu) = self.menu.take_if(|menu| menu.closed) else {
            return Ok(None);
        };
        if self.shop().is_none() {
            self.events.finish_script_scene()?;
        }
        match host {
            Host::World(assets, mount) => assets.travel_audio(&mut self.events, mount)?,
            Host::Field => {
                if menu.field_leader_changed() {
                    self.events.restore_field_leader()?;
                }
                if let Some(Service::Shop(shop)) = &mut self.service {
                    shop.return_from_equipment(&self.memory);
                    return Ok(None);
                }
            }
        }
        Ok(Some(menu))
    }

    pub fn menu_is_open(&self) -> bool {
        self.menu.is_some() || self.service.is_some()
    }

    pub fn shop(&self) -> Option<&shop::Shop> {
        match &self.service {
            Some(Service::Shop(shop)) => Some(shop),
            _ => None,
        }
    }

    pub fn crafting(&self) -> Option<&Crafting> {
        match &self.service {
            Some(Service::Crafting(crafting)) => Some(crafting),
            _ => None,
        }
    }

    /// An active menu keeps ownership of its state until it returns.
    pub fn set_menu_memory(&mut self, memory: UiState) {
        if !self.menu_is_open() {
            self.memory = memory;
        }
    }

    pub fn menu_memory(&self) -> &UiState {
        &self.memory
    }

    pub(crate) fn build_menu(
        &self,
        page: crate::menu::Page,
        checkpoint: crate::Checkpoint,
        resources: Option<Arc<Resources>>,
        can_save: bool,
    ) -> Menu {
        let mut menu = Menu::new(page, Some(checkpoint), can_save);
        menu.ui = self.memory.clone();
        menu.resources = resources;
        menu.set_play_time(self.play_time);
        menu.begin_opening();
        menu
    }

    pub(crate) fn step_menu(&mut self, input: FieldInput, host: Host<'_>) -> Result<()> {
        let result = (|| {
            let menu = self.menu.as_mut().unwrap();
            menu.set_play_time(self.play_time);
            let cue = menu.step_with_caller(input, self.caller.as_ref())?;
            self.memory = menu.ui.retained();
            if let Some((party, random)) = menu.take_party_changes() {
                self.events.world.party = Some(party);
                self.events.world.gameplay_random = random;
            }
            if let Some(menu) = self.finish_menu(host)? {
                if let Some(request) = &self.caller {
                    menu.finish_caller(&mut self.events, request)?;
                    self.caller = None;
                } else {
                    self.events.world.input_enabled = true;
                }
            }
            menu_sound(&mut self.events, cue)
        })();
        result.inspect_err(|_| {
            if let Some(request) = self.caller.take() {
                self.events.cancel_screen(&request.operation);
                self.menu = None;
            }
        })
    }

    pub(crate) fn player_menu(&mut self, menu: Menu) -> Result<()> {
        let (menu, cue) = menu.prime_player_menu()?;
        if let Some(menu) = menu {
            self.show_menu(menu);
            self.events.world.input_enabled = false;
        }
        menu_sound(&mut self.events, Some(cue))
    }

    pub(crate) fn scripted_menu(
        &mut self,
        request: MenuRequest,
        prepared: Result<Menu>,
    ) -> Result<()> {
        let menu = prepared.inspect_err(|_| self.events.cancel_screen(&request.operation))?;
        self.show_menu(menu);
        self.caller = Some(request);
        Ok(())
    }

    pub(crate) fn open_skit(&mut self) -> Result<bool> {
        self.skits.open(&mut self.events)
    }

    pub fn pending_skit(&self) -> Option<&resonance_events::skit::Request> {
        self.events
            .world
            .skit_request
            .as_ref()
            .filter(|r| r.operation.is_pending())
    }

    pub fn activate_skit(&mut self, prepared: crate::skit::Prepared) -> Result<()> {
        ensure!(self.active_skit.is_none(), "another skit is active");
        self.active_skit = Some(crate::skit::Playback::start_pending(
            &prepared,
            &mut self.events,
        )?);
        Ok(())
    }

    pub(crate) fn step_skit(&mut self, input: crate::skit::Input) -> Result<bool> {
        let skit = self.active_skit.as_mut().context("skit is not active")?;
        let finished = skit.step(&mut self.events, input)?;
        if finished {
            self.active_skit = None;
            self.skits = Skits::default();
        }
        Ok(finished)
    }
}

macro_rules! live_scene {
    ($($session:ty),+) => { $(
        impl std::ops::Deref for $session {
            type Target = Live;
            fn deref(&self) -> &Live { &self.live }
        }
        impl std::ops::DerefMut for $session {
            fn deref_mut(&mut self) -> &mut Live { &mut self.live }
        }
    )+ };
}
live_scene!(super::FieldSession, crate::overworld::Session);

/// All six directions repeat independently. Previewing a sample for a script
/// must not consume it, since the script may pause the service. Vendors
/// treat a new hold as a press. At a casino a hold continues an earlier tap.
#[derive(Clone, Default)]
pub(crate) struct Clock<const HELD_EDGES: bool = true> {
    tick: u32,
    held: [bool; 6],
    repeat: [DirectionRepeat; 6],
}

impl<const HELD_EDGES: bool> Clock<HELD_EDGES> {
    pub(crate) fn directions(&self, input: FieldInput) -> [bool; 6] {
        self.clone().sample(input)
    }

    fn sample(&mut self, input: FieldInput) -> [bool; 6] {
        let navigation = input.navigation();
        std::array::from_fn(|i| {
            let (held, pressed) = navigation[i];
            let edge = pressed || HELD_EDGES && held && !self.held[i];
            self.held[i] = held;
            self.repeat[i].step(held, edge, self.tick.wrapping_add(1))
        })
    }

    pub(super) fn release(&mut self) {
        self.held = [false; 6];
    }

    pub(crate) fn advance(&mut self, input: FieldInput, active: bool) {
        // The global phase runs during fades, but a held direction starts
        // repeating only when the controller samples input.
        if active {
            self.sample(input);
        }
        self.tick = self.tick.wrapping_add(1);
    }
}

/// The active controller can sample directions without committing an order.
/// A real order also consumes the sample, even if directions were never read.
#[derive(Clone, Default)]
pub(crate) enum Request {
    #[default]
    Idle,
    Sampled,
    Shop(shop::Order),
    Craft(usize),
    Casino(crate::casino::Order),
}

/// Script evaluation sees the old basket and party. A complete frame can
/// submit one order to the service that owns the pending operation.
macro_rules! vendor {
    ($view:ident, $script:literal, $request:ident, $commit:ident) => {
        pub(crate) fn fork_for_prediction(
            &self,
            fork: &mut resonance_events::OperationFork,
        ) -> Self {
            Self {
                operation: fork.fork(&self.operation),
                ..self.clone()
            }
        }

        fn start(&mut self, party: &Party, ui: UiState) -> Result<()> {
            let view = ServiceView::$view(self, party);
            self.scripts = Some(
                External::open_service(&self.resources, $script, view, ui)
                    .inspect_err(|_| self.operation.cancel())?,
            );
            Ok(())
        }

        pub(crate) fn directions(&self, input: FieldInput) -> [bool; 6] {
            self.clock.directions(input)
        }

        pub fn step(&mut self, input: FieldInput, party: &mut Party) -> Result<Option<ServiceCue>> {
            let result = (|| {
                let pending = self.operation.is_pending();
                let (closed, cue, request) = if pending && !self.closed {
                    let mut scripts = self.scripts.take().context("missing service script")?;
                    let frame = scripts.advance_service(input, ServiceView::$view(self, party));
                    self.scripts = Some(scripts);
                    let step = frame?;
                    (step.closed, step.cue, step.order)
                } else {
                    (true, None, service::Request::Idle)
                };
                // A replacement may exit immediately, even during its opening fade.
                // Wait::Menu receives zero independent of the screen's own result.
                if pending && closed {
                    self.operation
                        .complete(Some(0))
                        .map_err(anyhow::Error::msg)?;
                }
                self.closed = closed;
                self.clock
                    .advance(input, !closed && !matches!(request, service::Request::Idle));
                if !closed && let service::Request::$request(order) = request {
                    self.$commit(order, party)?;
                }
                Ok(cue)
            })();
            result.inspect_err(|_| self.operation.cancel())
        }
    };
}
pub(super) use vendor;
