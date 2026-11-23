//! Service controllers share the active menu's caller and retained state.
//! Shops and crafting keep ownership of their event operation until the player leaves.
use super::{FieldInput, shop};
use crate::{DirectionRepeat, menu::script::UiState};
use resonance_events::menu::Request as MenuRequest;

crate::field::scene_state! {
/// A scene keeps the calling operation until the menu has published all party changes.
#[derive(Default)]
pub(crate) struct Menus {
    pub caller: Option<MenuRequest> => optional,
    pub memory: UiState => clone,
}
}

/// Control enters a scene through exactly one menu or skit operation. Keeping
/// these entry points together also binds the same requests when predicting.
macro_rules! scene_controls {
    () => {
        /// An active menu keeps ownership of its state until it returns.
        pub fn set_menu_memory(&mut self, memory: UiState) {
            if !self.menu_is_open() {
                self.menus.memory = memory;
            }
        }

        pub fn menu_memory(&self) -> &UiState {
            &self.menus.memory
        }

        fn build_menu(
            &self,
            page: crate::menu::Page,
            checkpoint: crate::Checkpoint,
            resources: Option<Arc<Resources>>,
            can_save: bool,
        ) -> Menu {
            let mut menu = Menu::new(page, Some(checkpoint), can_save);
            menu.ui = self.menus.memory.clone();
            menu.resources = resources;
            menu.set_play_time(self.play_time);
            menu.begin_opening();
            menu
        }

        fn step_menu(&mut self, input: crate::field::FieldInput) -> Result<()> {
            let result = (|| {
                let menu = self.menu.as_mut().unwrap();
                menu.set_play_time(self.play_time);
                let cue = menu.step_with_caller(input, self.menus.caller.as_ref())?;
                self.menus.memory = menu.ui.retained();
                if let Some((party, random)) = menu.take_party_changes() {
                    self.events.world.party = Some(party);
                    self.events.world.gameplay_random = random;
                }
                if let Some(menu) = self.finish_menu()? {
                    if let Some(request) = &self.menus.caller {
                        menu.finish_caller(&mut self.events, request)?;
                        self.menus.caller = None;
                    } else {
                        self.events.world.input_enabled = true;
                    }
                }
                menu_sound(&mut self.events, cue)
            })();
            result.inspect_err(|_| {
                if let Some(request) = self.menus.caller.take() {
                    self.events.cancel_screen(&request.operation);
                    self.menu = None;
                }
            })
        }

        fn player_menu(&mut self, menu: Menu) -> Result<()> {
            let (menu, cue) = menu.prime_player_menu()?;
            if let Some(menu) = menu {
                self.show_menu(menu);
                self.events.world.input_enabled = false;
            }
            menu_sound(&mut self.events, Some(cue))
        }

        fn scripted_menu(&mut self, request: resonance_events::menu::Request) -> Result<()> {
            let menu = self
                .event_menu(&request.target)
                .inspect_err(|_| self.events.cancel_screen(&request.operation))?;
            self.show_menu(menu);
            self.menus.caller = Some(request);
            Ok(())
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

        fn step_skit(&mut self, input: crate::skit::Input) -> Result<bool> {
            let skit = self.active_skit.as_mut().context("skit is not active")?;
            let finished = skit.step(&mut self.events, input)?;
            if finished {
                self.active_skit = None;
                self.skits.reset();
            }
            Ok(finished)
        }
    };
}
pub(crate) use scene_controls;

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
                    let (step, request) = frame?;
                    let cue = step
                        .cue
                        .map(ServiceCue::try_from)
                        .transpose()
                        .ok()
                        .context("unknown service cue")?;
                    (step.closed, cue, request)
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
