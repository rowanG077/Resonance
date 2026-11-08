//! Altamira suspends its field script until the player leaves the table.
use super::{FieldInput, FieldSession};
use crate::casino::{Casino, Cue, Game, SlotPhase};
use anyhow::{Context, Result};
use resonance_events::{AudioCommand, menu::Target};
use symphonia_constants::{GlobalId, PartyCharacterId};
use symphonia_script::{Width, scenario::known_global_address};

const REELS: u8 = 4;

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
        Ok(if target == Target::Blackjack {
            Casino::blackjack(chips, leader)
        } else {
            let unit = match read(GlobalId::CasinoMachine)? {
                1 => 1,
                2 => 10,
                3 => 100,
                machine => anyhow::bail!("unknown slot machine {machine}"),
            };
            Casino::slots(chips, unit, leader)
        })
    }

    pub(super) fn step_casino(&mut self, input: FieldInput) -> Result<()> {
        let casino = self.casino.as_mut().unwrap();
        let Some(cue) = casino.step(input, &mut self.events.world.gameplay_random) else {
            return Ok(());
        };
        if cue == Cue::Exit {
            self.close_casino()?;
            return self.menu_sound(Some(Cue::Cancel.raw()));
        }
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
        let casino = self.casino.take().context("no casino game")?;
        self.events.set_global(
            known_global_address(GlobalId::CasinoChips) / 4,
            casino.chips as i32,
        )?;
        self.menu_operation
            .take()
            .context("missing casino caller")?
            .complete(Some(0))
            .map_err(anyhow::Error::msg)
    }
}
