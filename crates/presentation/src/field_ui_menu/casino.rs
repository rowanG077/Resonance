use super::*;

#[test]
#[ignore = "requires cooked menus; CPU only"]
fn paint_samples_deals_translated_pages_and_reel_wins() -> Result<()> {
    use resonance_game::casino::{BlackjackPhase as P, Card, Casino, Game, Outcome, SlotPhase};
    use resonance_game::menu::script::UiState;
    use symphonia_constants::PartyCharacterId::Lloyd;

    let mut fixture = test_support::Fixture::load()?;
    for (row, rank) in [(2, "A"), (3, "1"), (4, "2")] {
        fixture.art.labels.insert(
            format!("blackjack_help_{row}"),
            format!("{{move}} First{{page}}Second {{card:{rank}}}"),
        );
    }
    let mut field = script_external::service(&fixture, resonance_events::menu::Target::Blackjack)?;
    let casino = field.service.as_mut().unwrap();
    let mut render = |game: &Casino, ui: &UiState| -> Result<DrawBatches> {
        casino.activity.controller = FieldController::Casino(game.clone());
        let draw = fixture.stock(Owner::Service(casino, &fixture.party), ui, 10)?;
        assert!(draw.batches.keys().any(|key| key.1 == DrawRole::Content));
        assert!(
            draw.batches
                .values()
                .flat_map(|b| b.iter())
                .flat_map(|q| &q.positions)
                .flatten()
                .all(|v| v.is_finite())
        );
        Ok(draw.batches)
    };
    let table = |phase, age| {
        let mut game = Casino::blackjack(100, Lloyd);
        let Game::Blackjack(t) = &mut game.game else {
            unreachable!()
        };
        t.phase = phase;
        t.age = age;
        t.bet = 10;
        t.dealer = vec![Card { suit: 1, rank: 10 }, Card { suit: 2, rank: 8 }];
        t.player = t.dealer.clone();
        t.second = t.player.clone();
        t.outcome = Outcome::Win;
        if phase == P::Deal {
            t.dealt = Some(0);
            t.dealer_hidden = true;
        } else if phase == P::Hit {
            t.limit = 60;
            t.remaining = 60 - age;
        }
        game
    };
    // Focus tags from menu::casino_menu. Each overlay uses the same table.
    let mut ui = UiState::default();
    let betting = table(P::Bet, 0);
    ui.set_instance("menu::casino_state::view.focus", 3);
    ui.set_instance("menu::casino_state::view.row", 2);
    let first = render(&betting, &ui)?;
    ui.set_instance("menu::casino_state::view.page", -1);
    let last = render(&betting, &ui)?;
    ui.set_instance("menu::casino_state::view.page", 1);
    assert!(first != last && last == render(&betting, &ui)?);
    // Both ace spellings select the same glyph. The next rank must change it.
    for (row, same) in [(3, true), (4, false)] {
        ui.set_instance("menu::casino_state::view.row", row);
        assert_eq!(last == render(&betting, &ui)?, same);
    }
    ui.set_instance("menu::casino_state::view.row", 2);
    for focus in [1, 2, 4] {
        ui.set_instance("menu::casino_state::view.focus", focus);
        render(&betting, &ui)?;
    }
    let ui = UiState::default();
    for phase in [
        P::Bet,
        P::Split,
        P::Insurance,
        P::Showdown,
        P::Again,
        P::Collect,
        P::InsuranceWin,
        P::InsuranceLoss,
        P::InsuranceVoid,
        P::Bust,
        P::NoSplit,
        P::SplitResult,
    ] {
        render(&table(phase, 0), &ui)?;
    }
    for phase in [P::Deal, P::Hit, P::Result] {
        assert!(render(&table(phase, 1), &ui)? != render(&table(phase, 6), &ui)?);
    }
    let slots = |phase, line| {
        let mut game = Casino::slots(500, 10, Lloyd);
        let Game::Slots(machine) = &mut game.game else {
            unreachable!()
        };
        machine.phase = phase;
        machine.lines = 5;
        machine.age = 10;
        machine.winning_line = line;
        machine.wins = [10; 5];
        game
    };
    for phase in [SlotPhase::Bet, SlotPhase::Spin] {
        render(&slots(phase, None), &ui)?;
    }
    let machine = slots(SlotPhase::Bet, None);
    let mut overlay = UiState::default();
    for focus in [3, 5] {
        overlay.set_instance("menu::casino_state::view.focus", focus);
        assert!(render(&machine, &overlay)? != render(&machine, &ui)?);
    }
    assert!(
        render(&slots(SlotPhase::Payout, Some(0)), &ui)?
            != render(&slots(SlotPhase::Payout, Some(3)), &ui)?
    );
    Ok(())
}
