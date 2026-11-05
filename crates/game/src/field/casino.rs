//! Altamira suspends its field script until the player leaves the table.
use super::{FieldInput, FieldSession, service::Request};
use crate::casino::{Casino, Cue, Game, SlotPhase};
use crate::menu::script::{External, ServiceView};
use anyhow::{Context, Result, ensure};
use resonance_events::{AudioCommand, menu::Target};
use symphonia_constants::{GlobalId, PartyCharacterId};
use symphonia_script::{Width, scenario::known_global_address};

const REELS: u8 = 4;

#[cfg(test)]
mod tests;

impl FieldSession {
    pub(super) fn open_casino(&self, target: Target) -> Result<Casino> {
        let menu = self
            .menu_resources
            .as_ref()
            .context("missing casino resources")?;
        let characters = menu
            .session
            .catalogue::<resonance_content::characters::Entry>()?;
        let party = self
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
            self.events
                .memory()
                .read(known_global_address(key), Width::S32)
        };
        let chips = read(GlobalId::CasinoChips)?.max(0) as u32;
        let mut casino = if target == Target::Blackjack {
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
        casino.scripts = Some(External::open_service(
            menu,
            "menus/casino",
            ServiceView::Casino(&casino),
            self.menus.memory.clone(),
        )?);
        Ok(casino)
    }

    pub(super) fn step_casino(&mut self, input: FieldInput) -> Result<()> {
        let result = self.advance_casino(input);
        // A broken script must not turn a committed wager into a refund, or
        // leave a field event waiting for a screen that can no longer run.
        if result.is_err()
            && self.casino.is_some()
            && let Some(caller) = &self.menus.caller
        {
            caller.operation.cancel();
            self.close_casino()?;
        }
        result
    }

    fn advance_casino(&mut self, input: FieldInput) -> Result<()> {
        let casino = self.casino.as_mut().unwrap();
        let operation = &self
            .menus
            .caller
            .as_ref()
            .context("missing casino caller")?
            .operation;
        if !operation.is_pending() {
            return self.close_casino();
        }
        let mut scripts = casino.scripts.take().context("missing casino script")?;
        let (step, request) = scripts.advance_service(input, ServiceView::Casino(casino))?;
        self.menus.memory = scripts.ui().retained();
        if step.closed {
            if let Some(chips) = casino.settled_chips() {
                self.finish_casino(chips)?;
            } else {
                // A committed wager cannot be refunded by returning. Reopen
                // the installed script with the same table and neutral input.
                let menu = self
                    .menu_resources
                    .as_ref()
                    .context("missing casino resources")?;
                let next = External::open_service(
                    menu,
                    "menus/casino",
                    ServiceView::Casino(casino),
                    self.menus.memory.clone(),
                )?;
                ensure!(
                    !next.closed(),
                    "casino script returned with an unsettled wager"
                );
                casino.scripts = Some(next);
            }
            return super::menu_sound(&mut self.events, step.cue);
        }
        casino.scripts = Some(scripts);
        let Request::Casino(order) = request else {
            return super::menu_sound(&mut self.events, step.cue);
        };
        let Some(cue) = casino.step(order, input, &mut self.events.world.gameplay_random) else {
            return super::menu_sound(&mut self.events, step.cue);
        };
        let audio = &mut self.events.world.audio_commands;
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
        let casino = self.casino.as_ref().context("no casino game")?;
        self.finish_casino(casino.settled_chips().unwrap_or(casino.chips))
    }

    fn finish_casino(&mut self, chips: u32) -> Result<()> {
        let casino = self.casino.take().context("no casino game")?;
        let caller = self.menus.caller.take().context("missing casino caller")?;
        if matches!(&casino.game, Game::Slots(machine) if machine.phase == SlotPhase::Spin) {
            self.events
                .world
                .audio_commands
                .push(AudioCommand::StopSound(REELS.into()));
        }
        self.events.set_global(
            known_global_address(GlobalId::CasinoChips) / 4,
            chips as i32,
        )?;
        if caller.operation.is_pending() {
            caller
                .operation
                .complete(Some(0))
                .map_err(anyhow::Error::msg)?;
        }
        Ok(())
    }
}
