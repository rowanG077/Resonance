//! Altamira table games. Keep wagers separate from the field's balance until
//! the player leaves, and consume only the session's deterministic RNG.
mod blackjack;
mod slots;

pub use blackjack::{Blackjack, BlackjackPhase, Card, DEAL_TICKS, Outcome, total};
pub use slots::{LINES, SlotPhase, Slots};

use crate::{DirectionRepeat, field::FieldInput};
use resonance_content::random::Random;
use resonance_events::input::Button;
use symphonia_constants::PartyCharacterId;

const MAX_CHIPS: u32 = 9_999_999;

#[derive(Clone)]
pub struct Casino {
    pub chips: u32,
    pub game: Game,
    pub leader: PartyCharacterId,
    pub tick: u32,
    repeat: [DirectionRepeat; 4],
}

#[derive(Clone, Debug)]
pub enum Game {
    Blackjack(Blackjack),
    Slots(Slots),
}

pub use symphonia_constants::CasinoCue as Cue;

impl Casino {
    pub fn blackjack(chips: u32, leader: PartyCharacterId) -> Self {
        Self::new(chips, leader, Game::Blackjack(Blackjack::new()))
    }

    pub fn slots(chips: u32, unit: u32, leader: PartyCharacterId) -> Self {
        Self::new(chips, leader, Game::Slots(Slots::new(unit)))
    }

    fn new(chips: u32, leader: PartyCharacterId, game: Game) -> Self {
        Self {
            chips,
            game,
            leader,
            tick: 0,
            repeat: Default::default(),
        }
    }

    pub fn step(&mut self, input: FieldInput, random: &mut Random) -> Option<Cue> {
        self.tick = self.tick.wrapping_add(1);
        let navigation = input.navigation();
        let [left, right, up, down] = std::array::from_fn(|i| {
            let (held, pressed) = navigation[i];
            self.repeat[i].step(held, pressed, self.tick)
        });
        let controls = Controls {
            input,
            horizontal: right as i8 - left as i8,
            vertical: down as i8 - up as i8,
        };
        match &mut self.game {
            Game::Blackjack(table) => table.step(controls, &mut self.chips, self.leader, random),
            Game::Slots(machine) => machine.step(controls, &mut self.chips, self.leader, random),
        }
    }
}

#[derive(Clone, Copy)]
struct Controls {
    input: FieldInput,
    horizontal: i8,
    vertical: i8,
}

impl Controls {
    fn pressed(self, button: Button) -> bool {
        self.input.pressed(button)
    }

    fn navigate(self, selection: &mut usize, count: usize) -> Option<Cue> {
        let delta = if self.vertical != 0 {
            self.vertical
        } else {
            self.horizontal
        };
        if delta == 0 {
            return None;
        }
        *selection = (*selection as isize + delta as isize).rem_euclid(count as isize) as usize;
        Some(Cue::Move)
    }
}
