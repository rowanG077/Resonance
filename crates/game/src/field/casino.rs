//! Altamira suspends its field script until the player leaves the table.
use super::{Activity, Controller};
use super::{FieldInput, FieldSession, Service, service::Request};
use crate::casino::{Casino, Cue, Game, SlotPhase};
use crate::prelude::*;
use resonance_events::{
    AudioCommand,
    menu::{Request as MenuRequest, Target},
};
use symphonia_constants::{GlobalId, PartyCharacterId};
use symphonia_script::{Width, scenario::known_global_address};

const REELS: u8 = 4;

#[cfg(test)]
mod tests;

impl FieldSession {
    pub(super) fn open_casino(&self, request: &MenuRequest) -> Result<Service> {
        let menu = self
            .menu_resources
            .as_ref()
            .context("missing casino resources")?;
        let characters = menu
            .session
            .catalogue::<resonance_content::characters::Entry>()?;
        let party = self
            .live
            .events
            .world
            .party
            .as_ref()
            .context("missing casino party")?;
        let leader = party
            .field_leader
            .as_ref()
            .and_then(|key| characters.get(key).ok()?.native_role)
            .unwrap_or(PartyCharacterId::Lloyd);
        let read = |key| {
            self.live
                .events
                .memory()
                .read(known_global_address(key), Width::S32)
        };
        let chips = read(GlobalId::CasinoChips)?.max(0) as u32;
        let casino = if request.target == Target::Blackjack {
            Casino::blackjack(chips, leader)
        } else {
            let unit = match read(GlobalId::CasinoMachine)? {
                1 => 1,
                2 => 10,
                3 => 100,
                machine => anyhow::bail!("unknown slot machine {machine}"),
            };
            Casino::slots(chips, unit, leader)
        };
        Service::open(
            Activity::new(Controller::Casino(casino), menu.clone(), false),
            party,
            request.operation.clone(),
            self.live.memory.clone(),
        )
    }

    pub(super) fn step_casino(&mut self, input: FieldInput) -> Result<()> {
        let result = self.advance_casino(input);
        // A broken script must not turn a committed wager into a refund, or
        // leave a field event waiting for a screen that can no longer run.
        if result.is_err()
            && let Some(service) = &self.live.service
        {
            service.operation.cancel();
            self.close_casino()?;
        }
        result
    }

    fn advance_casino(&mut self, input: FieldInput) -> Result<()> {
        let service = self.live.service.as_mut().context("no casino game")?;
        if !service.operation.is_pending() {
            return self.close_casino();
        }
        let party = self
            .live
            .events
            .world
            .party
            .as_ref()
            .context("missing casino party")?;
        let step = service
            .scripts
            .advance_service(input, &service.activity, party)?;
        let menu_cue = step.raw_cue();
        self.live.memory = service.scripts.ui.retained();
        let Controller::Casino(casino) = &mut service.activity.controller else {
            unreachable!()
        };
        if step.closed {
            if casino.settled_chips().is_some() {
                self.close_casino()?;
            } else {
                // A committed wager cannot be refunded by returning. Reopen
                // the installed script with the same table and neutral input.
                service.scripts = crate::menu::Menu::open_service(
                    "menus/casino",
                    &service.activity,
                    party,
                    self.live.memory.clone(),
                )?;
                (!service.scripts.closed)
                    .require("casino script returned with an unsettled wager")?;
            }
            return super::menu_sound(&mut self.live.events, menu_cue);
        }
        let Request::Casino(order) = step.order else {
            return super::menu_sound(&mut self.live.events, menu_cue);
        };
        let Some(cue) = casino.step(order, input, &mut self.live.events.world.gameplay_random)
        else {
            return super::menu_sound(&mut self.live.events, menu_cue);
        };
        let audio = &mut self.live.events.world.audio_commands;
        if cue == Cue::Reel
            && matches!(&casino.game, Game::Slots(machine) if machine.phase == SlotPhase::Payout)
        {
            audio.push(AudioCommand::StopSound(REELS.into()));
        }
        audio.push(AudioCommand::Sound {
            id: cue.raw(),
            volume: 127,
            pan: 64,
            slot: (cue == Cue::Roll).then_some(REELS),
        });
        Ok(())
    }

    pub fn close_casino(&mut self) -> Result<()> {
        let service = self.live.service.as_ref().context("no casino game")?;
        let casino = service.activity.casino().context("no casino game")?;
        let chips = casino.settled_chips().unwrap_or(casino.chips);
        let spinning =
            matches!(&casino.game, Game::Slots(machine) if machine.phase == SlotPhase::Spin);
        let operation = self.live.service.take().unwrap().operation;
        if spinning {
            self.live
                .events
                .world
                .audio_commands
                .push(AudioCommand::StopSound(REELS.into()));
        }
        self.live.events.set_global(
            known_global_address(GlobalId::CasinoChips) / 4,
            chips as i32,
        )?;
        if operation.is_pending() {
            operation.complete(Some(0)).map_err(anyhow::Error::msg)?;
        }
        Ok(())
    }
}
