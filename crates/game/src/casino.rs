//! Altamira table games. Keep wagers separate from the field's balance until
//! the player leaves, and consume only the session's deterministic RNG.
mod blackjack;
mod slots;

pub use blackjack::{Blackjack, BlackjackPhase, Card, DEAL_TICKS, Outcome, total};
pub use slots::{LINES, SlotPhase, Slots};

use crate::field::{FieldInput, service::Clock};
use resonance_content::random::Random;
use symphonia_constants::PartyCharacterId;

const MAX_CHIPS: u32 = 9_999_999;
pub(crate) const MAX_HAND_CARDS: usize = 7;

#[derive(Clone)]
pub struct Casino {
    pub scripts: Option<crate::menu::script::External>,
    pub chips: u32,
    pub game: Game,
    pub leader: PartyCharacterId,
    clock: Clock<false>,
}

#[derive(Clone, Debug)]
pub enum Game {
    Blackjack(Blackjack),
    Slots(Slots),
}

pub use symphonia_constants::CasinoCue as Cue;

/// One menu decision per simulation tick. Wagers, deals and payouts remain
/// in the table game, including during automatic animation ticks.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Order {
    Wait,
    Stake(u32),
    Play,
    Advance,
    Cancel,
    Yes,
    No,
}

/// Stake changes transfer chips between the purse and the table. The
/// script supplies units, while the balance and refunds always use chips.
fn stake(chips: &mut u32, bet: &mut u32, units: u32, limit: u32, unit: u32) -> Option<bool> {
    if units > limit || units * unit == *bet {
        return None;
    }
    let previous = std::mem::replace(bet, units * unit);
    *chips = *chips + previous - *bet;
    Some(*bet > previous)
}

impl Casino {
    pub fn blackjack(chips: u32, leader: PartyCharacterId) -> Self {
        Self::new(chips, leader, Game::Blackjack(Blackjack::default()))
    }

    pub fn slots(chips: u32, unit: u32, leader: PartyCharacterId) -> Self {
        Self::new(chips, leader, Game::Slots(Slots::new(unit)))
    }

    fn new(chips: u32, leader: PartyCharacterId, game: Game) -> Self {
        Self {
            scripts: None,
            chips,
            game,
            leader,
            clock: Clock::default(),
        }
    }

    /// A script can leave at the betting screen. Once a hand or spin starts,
    /// the native game owns the wager until it has resolved the payout.
    pub(crate) fn settled_chips(&self) -> Option<u32> {
        let refund = match &self.game {
            Game::Blackjack(table) if table.phase == BlackjackPhase::Collect => 0,
            Game::Blackjack(table) if table.phase == BlackjackPhase::Bet => table.bet,
            Game::Slots(machine) if machine.phase == SlotPhase::Bet => machine.bet,
            _ => return None,
        };
        Some(self.chips + refund)
    }

    /// A script may read the next repeated directions several times, or
    /// pause the game. Commit repeat counters only on an actual table tick.
    pub(crate) fn directions(&self, input: FieldInput) -> [bool; 6] {
        self.clock.directions(input)
    }

    pub(crate) fn step(
        &mut self,
        order: Order,
        input: FieldInput,
        random: &mut Random,
    ) -> Option<Cue> {
        self.clock.advance(input, true);
        match &mut self.game {
            Game::Blackjack(table) => table.step(order, &mut self.chips, self.leader, random),
            Game::Slots(machine) => machine.step(order, &mut self.chips, self.leader, random),
        }
    }
}
