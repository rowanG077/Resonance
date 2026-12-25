//! Commands are staged while the VM runs. The table consumes at most one
//! validated decision once the script yields, preserving transaction timing.
use super::*;
use crate::casino::{
    BlackjackPhase, Casino, DEAL_TICKS, Game, LINES, MAX_HAND_CARDS, Order, Outcome, SlotPhase,
    total,
};
use service::number;

macro_rules! commands {
    ($($name:ident),+) => {
        menu_enum!(COMMAND, "game::casino::Command", Command { $($name),+ });
        const COMMANDS: &[Command] = &[$(Command::$name),+];
    }
}
commands!(Wait, Stake, Play, Advance, Cancel, Yes, No);

macro_rules! phases {
    ($($name:ident),+) => {
        const PHASE: Type = variants! {
            "game::casino::Phase",
            $($name = BlackjackPhase::$name as i32,)+
            SlotsBet = SLOTS + SlotPhase::Bet as i32,
            Spin = SLOTS + SlotPhase::Spin as i32,
            Payout = SLOTS + SlotPhase::Payout as i32,
        };
    }
}
const SLOTS: i32 = BlackjackPhase::SplitResult as i32 + 1;
phases!(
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
    SplitResult
);

const VIEW: Type = record! {
    "game::casino::View",
    phase: PHASE, expires: Bool, stake, maximum, chips, bet, payout, age, leader,
};
const OUTCOME: Type = variants!("game::casino::Outcome", Outcome, Win, Lose, Push);
const CARD: Type = record!("game::casino::Card", suit, rank);
const HAND: Type = record! {
    "game::casino::Hand", count, score,
    cards: Type::Array { element: &CARD, len: MAX_HAND_CARDS as u16 },
};
const ROUND: Type = record! {
    "game::casino::Round",
    hand, hidden: Bool, dealt, deal_ticks, joker, premium, outcome: OUTCOME,
    wins, losses, draws, remaining, limit,
};
const BLACKJACK: Type = record! {
    "game::casino::Blackjack", round: ROUND,
    hands: Type::Array { element: &HAND, len: 3 },
};
const REELS: usize = LINES[0].len();
const REEL: Type = record! {
    "game::casino::Reel", offset: Type::F32, symbols: Type::Array { element: &I32, len: 4 },
};
const PAYLINE: Type = record! {
    "game::casino::Payline", win, rows: Type::Array { element: &I32, len: REELS as u16 },
};
const MACHINE: Type = record! {
    "game::casino::Slots", unit, stopped, active,
    reels: Type::Array { element: &REEL, len: REELS as u16 },
    paylines: Type::Array { element: &PAYLINE, len: LINES.len() as u16 },
};

impl<'a> ServiceView<'a> {
    fn casino(self) -> Result<&'a Casino, String> {
        match self {
            Self::Casino(c) => Ok(c),
            _ => Err("no active casino table".into()),
        }
    }
}

fn order(casino: &Casino, tag: i32, value: i32) -> Option<Order> {
    use Command::*;
    let command = *COMMANDS.get(tag as usize)?;
    if value != 0 && !matches!(command, Stake) {
        return None;
    }
    let stake = u32::try_from(value).ok()?;
    Some(match &casino.game {
        Game::Blackjack(table) => {
            use BlackjackPhase::*;
            match (table.phase, command) {
                (_, Wait) => Order::Wait,
                (Bet, Stake) if stake <= table.max_bet(casino.chips) => Order::Stake(stake),
                (Bet, Play) => Order::Play,
                (Insurance | Split | Hit | Again, Yes) => Order::Yes,
                (Insurance | Split | Hit | Again, No) => Order::No,
                (
                    NoSplit | InsuranceLoss | InsuranceVoid | InsuranceWin | Bust | Showdown
                    | SplitResult | Result | Collect,
                    Advance,
                ) => Order::Advance,
                (Deal, Cancel) => return None,
                (_, Cancel) => Order::Cancel,
                _ => return None,
            }
        }
        Game::Slots(machine) => {
            use SlotPhase::*;
            match (machine.phase, command) {
                (_, Wait) => Order::Wait,
                (Bet, Stake) if stake <= machine.max_lines(casino.chips) => Order::Stake(stake),
                (Bet, Play) => Order::Play,
                _ => return None,
            }
        }
    })
}

menu_reads! {
    casino::view() -> VIEW => |h, _| {
        let c = h.service_view()?.casino()?;
        let chips = number(c.chips)?;
        // Stakes count chips in blackjack and active lines on slots.
        let (phase, expires, stake, max, bet, payout, age) = match &c.game {
            Game::Blackjack(t) => (
                t.phase as i32, t.expires(), number(t.bet)?, t.max_bet(c.chips),
                t.bet, t.payout, t.age,
            ),
            Game::Slots(s) => (
                SLOTS + s.phase as i32, false, number(s.lines)?, s.max_lines(c.chips),
                s.bet, s.payout, s.age,
            ),
        };
        Ok(NativeResult::Values(vec![
            phase, expires.into(), stake, number(max)?, chips, number(bet)?, number(payout)?,
            age.into(), number(c.leader.index())?,
        ]))
    };
    casino::blackjack() -> BLACKJACK => |h, _| {
        let Game::Blackjack(t) = &h.service_view()?.casino()?.game else {
            return Err("not playing blackjack".into());
        };
        let [wins, losses, draws] = t.record;
        let mut values = Vec::with_capacity(BLACKJACK.slots());
        values.extend([
            number(t.hand)?, t.dealer_hidden.into(), t.dealt.map_or(-1, |id| id as i32),
            DEAL_TICKS.into(), t.joker.map_or(0, |c| c.rank.into()), number(t.premium)?,
            t.outcome as i32, number(wins)?, number(losses)?, number(draws)?,
            t.remaining.into(), t.limit.into(),
        ]);
        // The indices match the destination of a dealt card.
        for cards in [&t.player, &t.second, &t.dealer] {
            if cards.len() > MAX_HAND_CARDS {
                return Err("oversized blackjack hand".into());
            }
            let end = values.len() + HAND.slots();
            values.extend([number(cards.len())?, total(cards).into()]);
            values.extend(cards.iter().flat_map(|c| [i32::from(c.suit), i32::from(c.rank)]));
            values.resize(end, 0);
        }
        Ok(NativeResult::Values(values))
    };
    casino::slots() -> MACHINE => |h, _| {
        let Game::Slots(s) = &h.service_view()?.casino()?.game else {
            return Err("not playing slots".into());
        };
        let mut values = Vec::with_capacity(MACHINE.slots());
        values.extend([
            number(s.unit)?, number(s.stopped)?, s.winning_line.map_or(-1, |id| id as i32),
        ]);
        for column in 0..REELS {
            let (symbols, offset) = s.reel(column, 0.);
            values.push(offset.to_bits() as i32);
            for symbol in symbols {
                values.push(number(symbol)?);
            }
        }
        for (win, rows) in s.wins.into_iter().zip(LINES) {
            values.push(number(win)?);
            for row in rows {
                values.push(number(row)?);
            }
        }
        Ok(NativeResult::Values(values))
    };
}

menu_api! {
    casino::submit(command: COMMAND, stake) => |h, a| {
        h.require_writable()?;
        let c = h.service_view()?.casino()?;
        let command = order(c, a[0], a[1])
            .filter(|_| matches!(h.menu.scripts.field_request, service::Request::Idle))
            .ok_or("invalid or duplicate casino command")?;
        h.menu.scripts.field_request = service::Request::Casino(command);
        Ok(DONE)
    };
}

#[test]
fn commands_require_a_matching_phase_and_affordable_unplayed_stake() {
    use symphonia_constants::PartyCharacterId::Lloyd;
    let mut table = Casino::blackjack(9, Lloyd);
    assert!(order(&table, Command::Stake as i32, -1).is_none());
    assert!(order(&table, Command::Yes as i32, 0).is_none());
    assert!(order(&table, Command::Play as i32, 1).is_none());
    assert!(order(&table, Command::Stake as i32, 10).is_none());
    assert!(matches!(
        order(&table, Command::Stake as i32, 9),
        Some(Order::Stake(9))
    ));

    let Game::Blackjack(t) = &mut table.game else {
        unreachable!()
    };
    t.phase = BlackjackPhase::Deal;
    assert!(order(&table, Command::Stake as i32, 1).is_none());
    assert!(order(&table, Command::Cancel as i32, 0).is_none());

    let mut slots = Casino::slots(19, 10, Lloyd);
    assert!(order(&slots, Command::Stake as i32, 2).is_none());
    assert!(matches!(
        order(&slots, Command::Stake as i32, 1),
        Some(Order::Stake(1))
    ));
    let Game::Slots(machine) = &mut slots.game else {
        unreachable!()
    };
    machine.phase = SlotPhase::Spin;
    assert!(order(&slots, Command::Stake as i32, 0).is_none());
    assert!(order(&slots, Command::Play as i32, 0).is_none());
}
