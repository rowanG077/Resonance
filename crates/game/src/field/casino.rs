//! Altamira suspends its field script until the player leaves the table.
use super::{FieldInput, FieldSession, Service, service::Request};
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
            self.live.memory.clone(),
        )?);
        Ok(casino)
    }

    pub(super) fn step_casino(&mut self, input: FieldInput) -> Result<()> {
        let result = self.advance_casino(input);
        // A broken script must not turn a committed wager into a refund, or
        // leave a field event waiting for a screen that can no longer run.
        if result.is_err()
            && matches!(self.live.service, Some(Service::Casino(_)))
            && let Some(caller) = &self.live.caller
        {
            caller.operation.cancel();
            self.close_casino()?;
        }
        result
    }

    fn advance_casino(&mut self, input: FieldInput) -> Result<()> {
        let Some(Service::Casino(casino)) = &mut self.live.service else {
            anyhow::bail!("no casino game")
        };
        let operation = &self
            .live
            .caller
            .as_ref()
            .context("missing casino caller")?
            .operation;
        if !operation.is_pending() {
            return self.close_casino();
        }
        let mut scripts = casino.scripts.take().context("missing casino script")?;
        let step = scripts.advance_service(input, ServiceView::Casino(casino))?;
        let menu_cue = step.raw_cue();
        self.live.memory = scripts.ui().retained();
        if step.closed {
            if casino.settled_chips().is_some() {
                self.close_casino()?;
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
                    self.live.memory.clone(),
                )?;
                ensure!(
                    !next.closed(),
                    "casino script returned with an unsettled wager"
                );
                casino.scripts = Some(next);
            }
            return super::menu_sound(&mut self.live.events, menu_cue);
        }
        casino.scripts = Some(scripts);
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
        let Some(Service::Casino(casino)) = &self.live.service else {
            anyhow::bail!("no casino game")
        };
        let chips = casino.settled_chips().unwrap_or(casino.chips);
        let spinning =
            matches!(&casino.game, Game::Slots(machine) if machine.phase == SlotPhase::Spin);
        self.live.service = None;
        let caller = self.live.caller.take().context("missing casino caller")?;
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
        if caller.operation.is_pending() {
            caller
                .operation
                .complete(Some(0))
                .map_err(anyhow::Error::msg)?;
        }
        Ok(())
    }
}
