use super::{Cue, MAX_CHIPS, MAX_HAND_CARDS, Order, PartyCharacterId, Random};
use BlackjackPhase::*;

pub const DEAL_TICKS: u16 = 10;
const TABLE_LIMIT: u32 = 2_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Card {
    /// Spades, diamonds, clubs, hearts, then the two special cards.
    pub suit: u8,
    /// Ace is 1. On special cards 1 means Lloyd and 2 means Colette.
    pub rank: u8,
}

pub fn total(hand: &[Card]) -> u8 {
    let low: u8 = hand.iter().map(|card| card.rank.min(10)).sum();
    if low <= 11 && hand.iter().any(|card| card.rank == 1) {
        low + 10
    } else {
        low
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BlackjackPhase {
    #[default]
    Bet,
    Deal,
    Split,
    Insurance,
    Hit,
    Showdown,
    Result,
    Again,
    Collect,
    InsuranceWin,
    InsuranceLoss,
    InsuranceVoid,
    Bust,
    NoSplit,
    SplitResult,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Outcome {
    Win,
    Lose,
    #[default]
    Push,
}

#[derive(Clone, Debug, Default)]
pub struct Blackjack {
    pub phase: BlackjackPhase,
    pub age: u16,
    pub player: Vec<Card>,
    pub second: Vec<Card>,
    pub dealer: Vec<Card>,
    pub hand: usize,
    pub dealer_hidden: bool,
    /// During a deal, the destination of the flying card (left, right, dealer).
    pub dealt: Option<usize>,
    pub joker: Option<Card>,
    pub bet: u32,
    pub premium: u32,
    pub payout: u32,
    pub outcome: Outcome,
    pub record: [u32; 3],
    pub remaining: u16,
    pub limit: u16,
    deck: Vec<Card>,
    stood: bool,
}

impl Blackjack {
    fn enter(&mut self, phase: BlackjackPhase) {
        self.phase = phase;
        self.age = 0;
        self.limit = 0;
        self.remaining = 0;
        self.dealt = None;
        self.joker = None;
    }

    fn decide(&mut self, phase: BlackjackPhase, leader: PartyCharacterId) {
        self.enter(phase);
        // Higher stakes shorten the decision period, with an adjustment
        // for the active party leader.
        let base = match self.bet {
            ..=100 => 300,
            101..=200 => 240,
            201..=400 => 180,
            401..=800 => 120,
            _ => 60,
        };
        let adjustment = [0, 120, -60, 60, 60, 0, 180, -60, 0][leader.index()];
        self.limit = (base + adjustment).max(60) as u16;
        self.remaining = self.limit;
    }

    fn shuffle(&mut self, leader: PartyCharacterId, random: &mut Random) -> Cue {
        // Add ten leader-specific cards to the standard 54-card deck.
        // Ordinary extras get a random suit.
        const LLOYD: u8 = 14;
        const COLETTE: u8 = 15;
        let extras = match leader {
            PartyCharacterId::Lloyd => [LLOYD, LLOYD, COLETTE, 1, 10, 9, 8, 4, 3, 2],
            PartyCharacterId::Colette => [COLETTE, COLETTE, LLOYD, 6, 5, 4, 3, 2, 2, 2],
            PartyCharacterId::Genis => [11, 11, 11, LLOYD, LLOYD, 4, 3, 3, 2, 2],
            PartyCharacterId::Raine => [11, 11, LLOYD, COLETTE, 8, 7, 6, 5, 4, 3],
            PartyCharacterId::Sheena => [12, 12, LLOYD, COLETTE, 7, 6, 5, 4, 3, 2],
            PartyCharacterId::Zelos => [12, 12, 10, 9, 9, 9, 8, 8, 7, 7],
            PartyCharacterId::Presea => [13, 13, 3, 3, 3, 2, 2, 2, 1, 1],
            PartyCharacterId::Regal => [13, 13, 13, 10, 10, 9, 9, 9, 8, 8],
            PartyCharacterId::Kratos => [1, 1, 1, LLOYD, LLOYD, 10, 10, 4, 3, 2],
        };
        self.deck.clear();
        self.deck.extend((0..54).map(|id| Card {
            suit: id / 13,
            rank: id % 13 + 1,
        }));
        for rank in extras {
            self.deck.push(if rank >= LLOYD {
                Card {
                    suit: 4,
                    rank: rank - 13,
                }
            } else {
                Card {
                    suit: random.next_u32() as u8 % 4,
                    rank,
                }
            });
        }
        self.enter(Deal);
        Cue::Shuffle
    }

    fn draw(&mut self, target: usize, random: &mut Random) -> Cue {
        let card = self
            .deck
            .swap_remove(random.next_u32() as usize % self.deck.len());
        self.enter(Deal);
        self.dealt = Some(target);
        if target != 2 {
            self.stood = false;
        }
        let hand = match target {
            0 => &mut self.player,
            1 => &mut self.second,
            _ => &mut self.dealer,
        };
        if card.suit != 4 {
            hand.push(card);
            return Cue::Deal;
        }
        self.joker = Some(card);
        if card.rank == 1 {
            // Lloyd replaces the entire hand with a natural 21.
            if target == 2 {
                self.dealer_hidden |= hand.is_empty();
            } else {
                self.stood = true;
            }
            *hand = vec![Card { suit: 0, rank: 1 }, Card { suit: 0, rank: 11 }];
        } else if target == 2 {
            self.bet = (self.bet / 2).max(1);
        } else {
            self.bet = (self.bet * 2).min(MAX_CHIPS);
        }
        Cue::Special
    }

    fn player_hand(&self) -> &[Card] {
        if self.hand == 0 {
            &self.player
        } else {
            &self.second
        }
    }

    fn finish_hand(&mut self, random: &mut Random) -> Option<Cue> {
        if !self.second.is_empty() && self.hand == 0 {
            self.hand = 1;
            return Some(self.draw(1, random));
        }
        self.dealer_hidden = false;
        let all_bust =
            total(&self.player) > 21 && (self.second.is_empty() || total(&self.second) > 21);
        if self.dealer.len() < MAX_HAND_CARDS && total(&self.dealer) < 17 && !all_bust {
            return Some(self.draw(2, random));
        }
        self.hand = 0;
        self.enter(Showdown);
        None
    }

    fn after_deal(
        &mut self,
        chips: u32,
        leader: PartyCharacterId,
        random: &mut Random,
    ) -> Option<Cue> {
        let Some(target) = self.dealt else {
            return Some(self.draw(0, random));
        };
        if let Some(card) = self.joker {
            if card.rank == 2 {
                return Some(self.draw(target, random));
            }
            if target == 2 && self.premium != 0 {
                self.premium = 0;
                self.enter(InsuranceVoid);
                return None;
            }
        }
        if self.dealer.is_empty() {
            return Some(self.draw(2, random));
        }
        if target == 2 && self.dealer.len() == 1 && self.dealer[0].rank == 1 {
            self.decide(Insurance, leader);
            return None;
        }
        if self.player_hand().len() == 1 {
            return Some(self.draw(self.hand, random));
        }
        if self.dealer.len() == 1 {
            if self.second.is_empty()
                && self.player[0].rank == self.player[1].rank
                && self.premium == 0
            {
                if chips < self.bet {
                    self.enter(NoSplit);
                } else {
                    self.decide(Split, leader);
                }
                return None;
            }
            self.dealer_hidden = true;
            return Some(self.draw(2, random));
        }
        if target == 2 && self.premium != 0 {
            if self.dealer[1].rank >= 10 {
                self.dealer_hidden = false;
                self.outcome = Outcome::Win;
                self.payout = (self.bet * 3).min(MAX_CHIPS);
                self.enter(InsuranceWin);
                return Some(Cue::Win);
            }
            self.enter(InsuranceLoss);
            return None;
        }
        if total(self.player_hand()) > 21 {
            if self.dealer_hidden {
                self.enter(Bust);
                return Some(Cue::Error);
            }
        } else if self.player_hand().len() == MAX_HAND_CARDS {
            self.dealer_hidden = false;
            self.outcome = Outcome::Win;
            self.payout = (self.bet * 10).min(MAX_CHIPS);
            self.enter(Result);
            return Some(Cue::Win);
        } else if self.dealer_hidden && !self.stood {
            self.decide(Hit, leader);
            return None;
        }
        self.finish_hand(random)
    }

    fn settle(&mut self) -> Cue {
        // Split rounds compare the two results as one wager. A win and a
        // loss offset one another, and a draw leaves the other hand decisive.
        let [wins, losses, _] = self.record;
        let (outcome, payout, cue) = match wins.cmp(&losses) {
            std::cmp::Ordering::Greater => (Outcome::Win, self.bet * 2, Cue::Win),
            std::cmp::Ordering::Less => (Outcome::Lose, 0, Cue::Lose),
            std::cmp::Ordering::Equal => (Outcome::Push, self.bet, Cue::Draw),
        };
        self.outcome = outcome;
        self.payout = payout.min(MAX_CHIPS);
        self.enter(Result);
        cue
    }

    fn cash_out(&mut self, chips: &mut u32) -> Cue {
        *chips = (*chips + self.payout).min(MAX_CHIPS);
        self.bet = 0;
        self.enter(Collect);
        Cue::Collect
    }

    pub(crate) fn max_bet(&self, chips: u32) -> u32 {
        (chips + self.bet).min(100)
    }

    pub(crate) fn expires(&self) -> bool {
        self.limit != 0 && self.remaining <= 1
    }

    pub(super) fn step(
        &mut self,
        order: Order,
        chips: &mut u32,
        leader: PartyCharacterId,
        random: &mut Random,
    ) -> Option<Cue> {
        use Order::*;
        self.age = self.age.saturating_add(1);
        self.remaining = self.remaining.saturating_sub(1);
        let cancel = order == Cancel;
        let advance = matches!(order, Advance | Cancel | Yes | No);
        let yes = order == Yes;
        match self.phase {
            Bet if cancel => {
                *chips += self.bet;
                *self = Self::default();
            }
            Bet if order == Play => {
                if self.bet == 0 {
                    return Some(Cue::Error);
                }
                return Some(self.shuffle(leader, random));
            }
            Bet => {
                let Stake(wager) = order else { return None };
                if wager == self.bet || wager > self.max_bet(*chips) {
                    return None;
                }
                *chips = *chips + self.bet - wager;
                self.bet = wager;
                return Some(Cue::Bet);
            }
            Deal => {
                if self.dealt.is_none() && self.age < 45 {
                    return self.age.is_multiple_of(15).then_some(Cue::Shuffle);
                }
                if self.age == DEAL_TICKS && self.joker.is_some() {
                    return Some(if self.dealt == Some(2) {
                        Cue::DealerBonus
                    } else {
                        Cue::PlayerBonus
                    });
                }
                if self.age < if self.joker.is_some() { 40 } else { DEAL_TICKS } {
                    return None;
                }
                return self.after_deal(*chips, leader, random);
            }
            Insurance if advance => {
                if yes {
                    self.premium = (self.bet / 2).max(1);
                }
                return Some(self.draw(if self.player.len() == 1 { 0 } else { 2 }, random));
            }
            InsuranceLoss if advance => {
                *chips = chips.saturating_sub(self.premium);
                self.premium = 0;
                if self.stood {
                    return self.finish_hand(random);
                }
                self.decide(Hit, leader);
            }
            InsuranceVoid if advance => return self.finish_hand(random),
            Split | NoSplit if advance => {
                if self.phase == Split && yes {
                    *chips -= self.bet;
                    self.bet *= 2;
                    self.second.push(self.player.pop().unwrap());
                    return Some(self.draw(0, random));
                }
                self.dealer_hidden = true;
                return Some(self.draw(2, random));
            }
            Hit if advance => {
                if yes {
                    return Some(self.draw(self.hand, random));
                }
                return self.finish_hand(random).or(Some(Cue::Confirm));
            }
            Again if !advance => return None,
            Bust if advance => return self.finish_hand(random),
            Showdown if advance => {
                let score = |hand: &[Card]| if total(hand) > 21 { 0 } else { total(hand) };
                let index = match score(self.player_hand()).cmp(&score(&self.dealer)) {
                    std::cmp::Ordering::Greater => 0,
                    std::cmp::Ordering::Less => 1,
                    std::cmp::Ordering::Equal => 2,
                };
                self.record[index] += 1;
                if self.second.is_empty() {
                    return Some(self.settle());
                }
                if self.hand == 0 {
                    self.hand = 1;
                } else {
                    self.enter(SplitResult);
                }
            }
            SplitResult if advance => return Some(self.settle()),
            Result | InsuranceWin if advance => {
                if self.phase == InsuranceWin {
                    // Return the premium now. The tripled wager remains
                    // available for the next hand or cashing out.
                    *chips = (*chips + self.premium).min(MAX_CHIPS);
                    self.premium = 0;
                }
                if self.outcome == Outcome::Win {
                    if self.payout >= TABLE_LIMIT {
                        return Some(self.cash_out(chips));
                    }
                } else {
                    *chips = (*chips + self.payout).min(MAX_CHIPS);
                    self.bet = 0;
                }
                self.enter(Again);
            }
            Again if yes && self.bet != 0 => {
                let bet = self.payout;
                *self = Self::default();
                self.bet = bet;
                return Some(self.shuffle(leader, random));
            }
            Again if self.bet != 0 => return Some(self.cash_out(chips)),
            Again | Collect if advance => *self = Self::default(),
            _ => return None,
        }
        Some(if cancel { Cue::Cancel } else { Cue::Confirm })
    }
}

#[test]
fn split_reserves_the_second_wager_and_cashes_both_hands_once() {
    // The opening wager has already been deducted. Three nines finish the
    // left, dealer and right hands at 19, 17 and 19 in any draw order.
    let card = |rank| Card { suit: 0, rank };
    let mut table = Blackjack {
        phase: Split,
        player: vec![card(10), card(10)],
        dealer: vec![card(8)],
        deck: vec![card(9); 3],
        bet: 100,
        ..Default::default()
    };
    let mut chips = 900;
    let mut random = Random::default();
    for _ in 0..60 {
        let order = match table.phase {
            Split => Order::Yes,
            Deal => Order::Wait,
            Hit | Again => Order::Cancel,
            Result => {
                assert_eq!(chips, 800);
                assert_eq!(table.payout, 400);
                Order::Advance
            }
            Bet => break,
            _ => Order::Advance,
        };
        table.step(order, &mut chips, PartyCharacterId::Lloyd, &mut random);
    }
    assert_eq!(table.phase, Bet);
    assert_eq!(chips, 1200);
}
