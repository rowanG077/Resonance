use super::{Button, Controls, Cue, MAX_CHIPS, PartyCharacterId, Random};
use SlotPhase::*;

/// The first coin enables the center row, the next two add horizontal
/// lines, and the final two add the diagonals.
pub const LINES: [[usize; 3]; 5] = [[1, 1, 1], [0, 0, 0], [2, 2, 2], [0, 1, 2], [2, 1, 0]];

// Reel strip symbols in order of prize value, then their artwork indices.
// Seven, BAR, crest, swords, armor, shield, gel.
const ART: [usize; 7] = [1, 0, 5, 2, 4, 3, 6];
const PAYOUT: [u32; 7] = [1000, 500, 100, 50, 25, 10, 5];
const GEL: u8 = 6;
type Strip = [u8; 21];

// The 1-, 10- and 100-chip machines each have three different strips.
// Adjacent symbols can create extra winning lines.
const STRIPS: [[Strip; 3]; 3] = [
    [
        [
            0, 5, 2, 5, 3, 4, 2, 0, 1, 3, 4, 6, 5, 6, 2, 3, 4, 6, 3, 1, 6,
        ],
        [
            0, 5, 6, 3, 2, 5, 6, 4, 3, 2, 4, 0, 5, 4, 3, 6, 2, 4, 3, 6, 1,
        ],
        [
            0, 1, 3, 6, 3, 6, 6, 2, 1, 5, 4, 4, 6, 5, 4, 2, 6, 3, 2, 5, 6,
        ],
    ],
    [
        [
            0, 6, 5, 4, 3, 2, 4, 3, 5, 2, 6, 1, 1, 4, 3, 3, 5, 2, 6, 6, 6,
        ],
        [
            6, 4, 5, 2, 5, 6, 4, 6, 3, 2, 5, 3, 1, 1, 5, 3, 4, 6, 6, 6, 0,
        ],
        [
            3, 5, 6, 6, 4, 5, 3, 4, 6, 2, 1, 4, 6, 3, 5, 2, 6, 6, 6, 0, 1,
        ],
    ],
    [
        [
            0, 5, 4, 6, 5, 2, 3, 4, 1, 1, 1, 5, 6, 4, 2, 3, 6, 2, 3, 0, 0,
        ],
        [
            0, 4, 3, 5, 6, 4, 5, 1, 1, 6, 2, 2, 5, 6, 4, 0, 3, 0, 0, 6, 2,
        ],
        [
            0, 6, 5, 3, 6, 5, 3, 4, 1, 6, 1, 6, 2, 5, 2, 4, 3, 6, 4, 0, 0,
        ],
    ],
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotPhase {
    Bet,
    Spin,
    Payout,
    Again,
}

#[derive(Clone, Debug)]
pub struct Slots {
    pub phase: SlotPhase,
    pub age: u16,
    pub unit: u32,
    pub bet: u32,
    pub lines: usize,
    pub selection: usize,
    pub help: bool,
    pub stopped: usize,
    pub wins: [u32; 5],
    pub payout: u32,
    pub winning_line: Option<usize>,
    machine: usize,
    strips: [Strip; 3],
    angle: [u16; 3],
    speed: [u16; 3],
    target: [usize; 3],
    stop_after: u16,
    jackpots: [u32; 2],
    bonus: u8,
    bonus_spins: u8,
    special: bool,
}

impl Slots {
    pub(super) fn new(unit: u32) -> Self {
        let machine = match unit {
            1 => 0,
            10 => 1,
            100 => 2,
            _ => unreachable!("unknown Altamira machine"),
        };
        Self {
            phase: Bet,
            age: 0,
            unit,
            bet: 0,
            lines: 0,
            selection: 0,
            help: false,
            stopped: 3,
            wins: [0; 5],
            payout: 0,
            winning_line: None,
            machine,
            strips: STRIPS[machine],
            angle: [0; 3],
            speed: [0; 3],
            target: [0; 3],
            stop_after: 0,
            jackpots: [0; 2],
            bonus: 0,
            bonus_spins: 0,
            special: false,
        }
    }

    /// Test prizes in descending order, ending with any gel in the first
    /// position. Missing all eight prizes gives a blank spin.
    fn draw_prize(&mut self, leader: PartyCharacterId, random: &mut Random) -> usize {
        let mut odds = [
            [401, 287, 128, 64, 32, 12, 6, 4],
            [402, 356, 128, 64, 32, 24, 16, 10],
            [489, 401, 128, 64, 64, 48, 32, 32],
        ][self.machine];
        if self.bonus_spins > 0 {
            let boosted = if self.bonus == 0 {
                [128, 256, 64]
            } else {
                [80, 128, 48]
            };
            odds[0] = boosted[self.machine];
            odds[1] = boosted[self.machine];
            if self.bonus == 1 && self.machine == 0 {
                odds[2] = 64;
            }
        }
        use PartyCharacterId::*;
        let adjustment = match leader {
            Lloyd | Colette => [0; 8],
            Genis | Sheena | Presea => [20, 20, 0, 0, -6, -6, -2, -2],
            Raine => [-30, -30, -6, -6, -6, -6, -2, -2],
            Zelos | Regal | Kratos => [-50, -50, 0, 0, 0, 0, 10, 10],
        };
        let prize = (0..8)
            .find(|&i| {
                let divisor = ((odds[i] + adjustment[i]) * (6 - self.lines as i32)).max(2);
                random.next_u32() % 8192 < 8192 / divisor as u32
            })
            .unwrap_or(8);
        self.special = false;
        if prize < 2 {
            self.jackpots[prize] += 1;
            if self.bonus_spins == 0 {
                self.bonus = prize as u8;
                self.bonus_spins = if prize == 0 { 50 } else { 20 };
                self.special =
                    random.next_u32().is_multiple_of(32) || self.jackpots[0] == self.jackpots[1];
            }
        }
        self.bonus_spins = self.bonus_spins.saturating_sub(1);
        prize
    }

    fn spin(&mut self, leader: PartyCharacterId, random: &mut Random) -> Cue {
        let prize = self.draw_prize(leader, random);
        self.strips = STRIPS[self.machine];
        if self.special {
            // The alternate jackpot strips contain either all BARs/sevens
            // or two jackpot symbols for every gel.
            for strip in &mut self.strips {
                strip.fill(prize as u8);
                if random.next_u32() % 3 != 1 {
                    for i in (1..21).step_by(3) {
                        strip[i] = GEL;
                    }
                }
            }
        }
        let line = if prize == 8 {
            0
        } else {
            random.next_u32() as usize % self.lines
        };
        for (column, row) in LINES[line].into_iter().enumerate() {
            let strip = &self.strips[column];
            let matches = |&center: &usize| {
                let symbol = |row: usize| strip[(center + row + 20) % 21];
                match prize {
                    8 if column == 0 => (0..3).all(|row| symbol(row) != GEL),
                    // For a blank or single gel, the last reel avoids matching
                    // the middle horizontally and the first diagonally.
                    7 | 8 if column == 2 => LINES.iter().all(|&[a, b, c]| {
                        let (reel, row) = if a == c { (1, b) } else { (0, a) };
                        self.strips[reel][(self.target[reel] + row + 20) % 21] != symbol(c)
                    }),
                    7 | 8 if column == 1 => true,
                    _ => symbol(row) == prize.min(6) as u8,
                }
            };
            let mut candidates = (0..21).filter(matches);
            let choice = random.next_u32() as usize % candidates.clone().count();
            self.target[column] = candidates.nth(choice).unwrap();
        }
        self.age = 0;
        self.stopped = 0;
        self.stop_after = 45;
        self.phase = Spin;
        Cue::Spin
    }

    /// Visible artwork from the partly hidden symbol above the window
    /// downwards, with vertical displacement in symbol heights.
    pub fn reel(&self, column: usize, fraction: f32) -> ([usize; 4], f32) {
        let (center, offset) = if column < self.stopped {
            (self.target[column], 0.)
        } else {
            let position =
                (self.angle[column] as f32 + fraction * self.speed[column] as f32) * 21. / 65536.;
            (21 - position.floor() as usize % 21, position.fract())
        };
        let strip = if self.special && self.phase == Spin && self.age < 16 {
            &STRIPS[self.machine][column]
        } else {
            &self.strips[column]
        };
        (
            std::array::from_fn(|i| ART[strip[(center + 19 + i) % 21] as usize]),
            offset,
        )
    }

    fn roll(&mut self) -> Option<Cue> {
        // The reels can stop after 45, 90 and 135 updates respectively,
        // with at least 15 updates between stops.
        for column in self.stopped..3 {
            let speed = &mut self.speed[column];
            if column == self.stopped && self.age + 5 >= self.stop_after {
                *speed = speed.saturating_sub(32).max(0x200);
            } else {
                *speed = (*speed + 32).min(0xc00);
            }
            self.angle[column] = self.angle[column].wrapping_add(*speed);
        }
        let column = self.stopped;
        let target = 0u16.wrapping_sub(self.target[column] as u16 * 0xc30);
        let distance = self.angle[column].wrapping_sub(target) as i16;
        let stopped = self.age >= self.stop_after && distance.unsigned_abs() <= 0x200;
        if stopped {
            self.speed[column] = 0;
            self.angle[column] = target;
            self.stopped += 1;
            self.stop_after = (self.age + 15).max((self.stopped as u16 + 1) * 45);
        }
        if self.stopped == 3 {
            self.age = 0;
            self.phase = Payout;
            self.score();
        }
        if stopped {
            Some(Cue::Reel)
        } else if self.age == 15 {
            Some(Cue::Roll)
        } else if self.age == 16 && self.special {
            Some(Cue::BonusSpin)
        } else {
            None
        }
    }

    fn score(&mut self) {
        for (i, rows) in LINES.iter().take(self.lines).enumerate() {
            let [left, middle, right] = std::array::from_fn(|column| {
                self.strips[column][(self.target[column] + rows[column] + 20) % 21]
            });
            let multiplier = if left == middle && left == right {
                PAYOUT[left as usize]
            } else {
                u32::from(left == GEL)
            };
            self.wins[i] = self.unit * multiplier;
            self.payout += self.wins[i];
        }
    }

    fn pay(&mut self, chips: &mut u32) -> Option<Cue> {
        let next = self.winning_line.map_or(0, |line| line + 1);
        if let Some(line) = (next..self.lines).find(|&line| self.wins[line] != 0) {
            if self.age == 1 {
                self.winning_line = Some(line);
                *chips = (*chips + self.wins[line]).min(MAX_CHIPS);
                return Some(match self.wins[line] / self.unit {
                    500.. => Cue::WinBig,
                    25.. => Cue::WinMedium,
                    _ => Cue::SlotWin,
                });
            }
            if self.age >= 23 {
                self.age = 0;
            }
        } else if self.age >= if self.winning_line.is_some() { 38 } else { 15 } {
            self.lines = 0;
            self.bet = 0;
            self.age = 0;
            self.payout = 0;
            self.wins = [0; 5];
            self.winning_line = None;
            self.phase = Bet;
        }
        None
    }

    pub(super) fn step(
        &mut self,
        controls: Controls,
        chips: &mut u32,
        leader: PartyCharacterId,
        random: &mut Random,
    ) -> Option<Cue> {
        self.age = self.age.saturating_add(1);
        let accept = controls.pressed(Button::Accept);
        let cancel = controls.pressed(Button::Cancel);
        match self.phase {
            Spin => self.roll(),
            Payout => self.pay(chips),
            Again if cancel || (accept && self.selection == 1) => Some(Cue::Exit),
            Again if accept => {
                self.phase = Bet;
                self.age = 0;
                Some(Cue::Confirm)
            }
            Again => controls.navigate(&mut self.selection, 2),
            Bet if controls.pressed(Button::Skit) || (cancel && self.help) => {
                self.help = !self.help;
                Some(if self.help { Cue::Confirm } else { Cue::Cancel })
            }
            Bet if self.help => None,
            Bet => {
                let max = ((*chips + self.bet) / self.unit).min(5) as usize;
                let increase = accept || controls.vertical < 0;
                let maximum = controls.pressed(Button::Menu);
                if controls.pressed(Button::Ring)
                    || controls.pressed(Button::Start)
                    || ((increase || maximum) && self.lines == max)
                {
                    return Some(if self.lines > 0 {
                        self.spin(leader, random)
                    } else {
                        Cue::Error
                    });
                }
                if cancel && self.lines == 0 {
                    self.phase = Again;
                    self.age = 0;
                    self.selection = 0;
                    return Some(Cue::Cancel);
                }
                let lines = if cancel || controls.vertical > 0 {
                    self.lines.saturating_sub(1)
                } else if maximum {
                    max
                } else if increase {
                    self.lines + 1
                } else {
                    return None;
                };
                if self.lines == lines {
                    return None;
                }
                let cue = if lines > self.lines {
                    Cue::SlotBet
                } else {
                    Cue::Refund
                };
                self.lines = lines;
                *chips += self.bet;
                self.bet = lines as u32 * self.unit;
                *chips -= self.bet;
                Some(cue)
            }
        }
    }
}

#[test]
fn multiple_lines_pay_once_each_at_the_machine_denomination() {
    let mut slots = Slots::new(10);
    slots.lines = 4;
    slots.bet = 40;
    slots.target = [0, 20, 19];
    slots.phase = Payout;
    slots.score();
    // Sevens, three gels, then single gels. The fifth line is inactive.
    assert_eq!(slots.wins, [10_000, 50, 10, 10, 0]);
    let mut chips = 60;
    let mut random = Random::default();
    let controls = Controls {
        input: Default::default(),
        horizontal: 0,
        vertical: 0,
    };
    for _ in 0..150 {
        slots.step(controls, &mut chips, PartyCharacterId::Lloyd, &mut random);
    }
    assert_eq!((slots.phase, slots.bet, chips), (Bet, 0, 10_130));
}
