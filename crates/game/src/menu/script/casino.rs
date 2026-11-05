//! Commands are staged while the VM runs. The table consumes at most one
//! validated decision once the script yields, preserving transaction timing.
use super::*;
use crate::casino::{
    Blackjack, BlackjackPhase, Card, Casino, DEAL_TICKS, Game, LINES, MAX_HAND_CARDS, Order,
    Outcome, SlotPhase, Slots, total,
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

const OUTCOME: Type = variants!("game::casino::Outcome", Outcome, Win, Lose, Push);
const CARD: Type = record!("game::casino::Card", suit, rank);
const REELS: usize = LINES[0].len();

menu_record! {
    ROUND = casino::Round;
    fn round(t: &Blackjack) {
        let [wins, losses, draws] = t.record;
    } -> {
        hand = number(t.hand)?, hidden: Bool = t.dealer_hidden,
        dealt = t.dealt.map_or(-1, |id| id as i32), deal_ticks = DEAL_TICKS,
        joker = t.joker.map_or(0, |c| c.rank), premium = number(t.premium)?,
        outcome: OUTCOME = t.outcome as i32, wins = number(wins)?,
        losses = number(losses)?, draws = number(draws)?, remaining = t.remaining, limit = t.limit,
    }
}

menu_record! {
    HAND = casino::Hand;
    fn hand(cards: &[Card]) {
        if cards.len() > MAX_HAND_CARDS {
            return Err("oversized blackjack hand".into());
        }
        let mut dealt = [[0; 2]; MAX_HAND_CARDS];
        for (pair, card) in dealt.iter_mut().zip(cards) {
            *pair = [card.suit, card.rank];
        }
    } -> {
        count = number(cards.len())?, score = total(cards), cards: [CARD; MAX_HAND_CARDS] = dealt,
    }
}

menu_record! {
    REEL = casino::Reel;
    fn reel(s: &Slots, column: usize) {
        let (symbols, offset) = s.reel(column, 0.);
    } -> {
        offset: Type::F32, symbols: [I32; 4] = map_array(symbols, number)?,
    }
}

menu_record! {
    PAYLINE = casino::Payline;
    fn payline(win: u32, rows: [usize; REELS]) {} -> {
        win = number(win)?, rows: [I32; REELS] = map_array(rows, number)?,
    }
}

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
    casino::view() => |h| {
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
    } -> View {
        phase: PHASE, expires: Bool, stake,
        maximum = number(max)?, chips,
        bet = number(bet)?, payout = number(payout)?, age,
        leader = number(c.leader.index())?,
    };
    casino::blackjack() => |h| {
        let Game::Blackjack(t) = &h.service_view()?.casino()?.game else {
            return Err("not playing blackjack".into());
        };
    } -> Blackjack {
        round: ROUND = round(t)?,
        // The indices match the destination of a dealt card.
        hands: [HAND; 3] = [hand(&t.player)?, hand(&t.second)?, hand(&t.dealer)?],
    };
    casino::slots() => |h| {
        let Game::Slots(s) = &h.service_view()?.casino()?.game else {
            return Err("not playing slots".into());
        };
    } -> Slots {
        unit = number(s.unit)?, stopped = number(s.stopped)?,
        active = s.winning_line.map_or(-1, |id| id as i32),
        reels: [REEL; REELS] = indexed::<REELS, _>(|i| reel(s, i))?,
        paylines: [PAYLINE; LINES.len()] =
            indexed::<{ LINES.len() }, _>(|i| payline(s.wins[i], LINES[i]))?,
    };
}

menu_api! {
    casino::submit(command: COMMAND, stake) => |h| {
        h.require_writable()?;
        let c = h.service_view()?.casino()?;
        let command = order(c, command, stake)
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
