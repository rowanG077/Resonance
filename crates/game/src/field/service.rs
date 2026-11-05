//! Service controllers share the active menu's caller and retained state.
//! Shops and crafting keep ownership of their event operation until the player leaves.
use super::{FieldInput, shop};
use crate::{
    DirectionRepeat,
    clock::PlayTime,
    menu::{
        Menu,
        script::{External, ServiceView, UiState},
    },
    overworld::{Assets, travel::Mount},
};
use anyhow::{Context, Result};
use resonance_events::{EventRuntime, Operation, menu::Request as MenuRequest};
use symphonia_constants::ServiceCue;

crate::field::scene_state! {
/// A scene keeps the calling operation until the menu has published all party changes.
#[derive(Default)]
pub(crate) struct Menus {
    pub caller: Option<MenuRequest> => optional,
    pub memory: UiState => clone,
}
}

pub(crate) enum ReturnTo<'a> {
    Field(Option<&'a mut shop::Shop>),
    World(&'a Assets, Mount),
}

impl Menus {
    pub fn step(
        &mut self,
        active: &mut Option<Menu>,
        events: &mut EventRuntime,
        time: PlayTime,
        input: FieldInput,
        destination: ReturnTo<'_>,
    ) -> Result<()> {
        let result = (|| {
            let menu = active.as_mut().unwrap();
            menu.set_play_time(time);
            let cue = menu.step_with_caller(input, self.caller.as_ref())?;
            self.memory = menu.ui.retained();
            if let Some((party, random)) = menu.take_party_changes() {
                events.world.party = Some(party);
                events.world.gameplay_random = random;
            }
            let waiting =
                matches!(destination, ReturnTo::Field(_)) && !events.prepare_costumes()?;
            if waiting || !menu.closed {
                return super::menu_sound(events, cue);
            }
            let menu = active.take().unwrap();
            if !matches!(destination, ReturnTo::Field(Some(_))) {
                events.finish_script_scene()?;
            }
            match destination {
                ReturnTo::Field(shop) => {
                    if menu.field_leader_changed() {
                        events.restore_field_leader()?;
                    }
                    if let Some(shop) = shop {
                        shop.return_from_equipment(&self.memory);
                        return super::menu_sound(events, cue);
                    }
                }
                ReturnTo::World(assets, mount) => assets.travel_audio(events, mount)?,
            }
            if let Some(request) = &self.caller {
                menu.finish_caller(events, request)?;
                self.caller = None;
            } else {
                events.world.input_enabled = true;
            }
            super::menu_sound(events, cue)
        })();
        result.inspect_err(|_| {
            if let Some(request) = self.caller.take() {
                events.cancel_screen(&request.operation);
                *active = None;
            }
        })
    }
}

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

#[derive(Default)]
pub(super) struct Tick {
    pub request: Request,
    pub cue: Option<ServiceCue>,
    pub closed: bool,
}

pub(super) fn step(
    scripts: &mut Option<External>,
    input: FieldInput,
    operation: &Operation,
    view: ServiceView<'_>,
    closed: bool,
) -> Result<Tick> {
    let mut tick = Tick {
        closed: true,
        ..Default::default()
    };
    if !operation.is_pending() {
        return Ok(tick);
    }
    if !closed {
        let scripts = scripts.as_mut().context("missing service script")?;
        let (step, request) = scripts.advance_service(input, view)?;
        tick.closed = step.closed;
        if !step.closed {
            tick.request = request;
        }
        tick.cue = step
            .cue
            .map(ServiceCue::try_from)
            .transpose()
            .ok()
            .context("unknown service cue")?;
    }
    // A replacement may exit immediately, even during the opening fade.
    // Wait::Menu always receives zero, independent of the screen's own result.
    if tick.closed {
        operation.complete(Some(0)).map_err(anyhow::Error::msg)?;
    }
    Ok(tick)
}
