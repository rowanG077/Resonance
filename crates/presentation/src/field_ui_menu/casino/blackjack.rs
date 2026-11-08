use super::{Action, Casino, Drawing, FONT, GOLD, Sprite, WHITE, art};
use resonance_game::casino::{Blackjack, BlackjackPhase::*, Card, DEAL_TICKS, Outcome, total};

const DECK: [f32; 2] = [95., 109.];

impl Drawing<'_> {
    pub(super) fn blackjack(&mut self, casino: &Casino, table: &Blackjack) -> anyhow::Result<()> {
        self.catalogue_sprite(Sprite::Blackjack, art::TABLE, [0., 0., 800., 448.], [1.; 4])?;
        let (dealer, player) = match table.phase {
            Result | InsuranceWin | Collect => match table.outcome {
                Outcome::Win => (3, 1),
                Outcome::Lose => (1, 3),
                Outcome::Push => (0, 0),
            },
            Bust => (1, 2),
            Deal if table.joker.is_some() => (2, 2),
            _ => (0, 0),
        };
        self.casino_portrait(0, dealer, casino.tick, [719., 106.])?;
        self.casino_portrait(
            casino.leader.index() + 1,
            player,
            casino.tick + 60,
            [81., 341.],
        )?;
        self.plane = 2;
        if table.phase == Rules {
            return self.blackjack_menu(table);
        }
        if table.phase == Help {
            return self.casino_help(
                self.caption(&format!("blackjack_help_{}", table.selection))?,
                table.page,
            );
        }
        self.casino_balance(
            ["blackjack_bet", "blackjack_chips"],
            [
                if table.phase == Again && table.bet != 0 {
                    table.payout
                } else {
                    table.bet
                },
                casino.chips,
            ],
            [579., 346.],
        )?;
        let shuffle = if table.phase == Deal && table.dealt.is_none() {
            ((table.age % 15) as f32 * std::f32::consts::PI / 15.).sin()
        } else {
            0.
        };
        for i in 0..5 {
            let slide = if i >= 2 { shuffle } else { 0. };
            self.table_card(
                art::BACK,
                [
                    DECK[0] - 4. + i as f32 + 69. * slide,
                    DECK[1] + 8. - 2. * i as f32 - 24. * slide,
                ],
                96.,
                1.,
            )?;
        }
        if table.phase == Menu {
            return self.blackjack_menu(table);
        }
        self.plane = 3;
        let split = !table.second.is_empty();
        self.card_row(table, 2, &table.dealer, [400., 101.], 432.)?;
        if split {
            self.card_row(table, 0, &table.player, [266., 340.], 181.)?;
            self.card_row(table, 1, &table.second, [464., 340.], 181.)?;
        } else {
            self.card_row(table, 0, &table.player, [365., 340.], 374.)?;
        }
        self.plane = 4;
        if let Some(card) = table.joker {
            let age = f32::from(table.age);
            let scale = (age / f32::from(DEAL_TICKS)).min(1.);
            let [x, y] = [
                DECK[0] + (400. - DECK[0]) * scale,
                DECK[1] + (224. - DECK[1]) * scale,
            ];
            self.catalogue_sprite(
                Sprite::Blackjack,
                art::SEAL,
                [x - 146., y - 146., x + 146., y + 146.],
                [1.; 4],
            )?;
            self.table_card(card_face(card), [x, y], 120. + 10. * (age / 5.).sin(), 1.)?;
            self.sparkles(casino.tick, [x, y])?;
        }
        self.blackjack_prompt(table)
    }

    fn blackjack_menu(&mut self, table: &Blackjack) -> anyhow::Result<()> {
        let topics = table.phase == Rules;
        let (key, left, top, width, pitch) = if topics {
            ("blackjack_topics", 165., 35., 470., 25.)
        } else {
            ("blackjack_menu", 262., 167., 276., 31.)
        };
        let entries = self.caption(key)?;
        self.frame([
            left,
            top,
            width,
            entries.lines().count() as f32 * pitch + 19.,
        ])?;
        if topics {
            self.frame([207., 391., 386., 30.])?;
            let prompt = self.caption("blackjack_choose_topic")?.replace('\n', " ");
            self.fitted_text(&prompt, [222., 395.], [18., 22.], 359., GOLD)?;
        }
        for (i, label) in entries.lines().enumerate() {
            let y = top + 9. + pitch * i as f32;
            let (x, label) = if let Some((group, label)) = label.split_once("{tab}") {
                self.fitted_text(group, [left + 9., y], [17., 21.], 124., GOLD)?;
                (left + 165., label)
            } else {
                (left + 34., label)
            };
            let space = left + width - x - 11.;
            if table.selection == i {
                self.highlight([x - 4., y, space, 23.], 255);
                self.cursor_trail([x - 5., y - 6.], 255);
            }
            self.fitted_text(
                label,
                [x, y],
                if topics { [18., 22.] } else { [21., 24.] },
                space,
                WHITE,
            )?;
        }
        Ok(())
    }

    fn table_card(
        &mut self,
        face: usize,
        [x, y]: [f32; 2],
        width: f32,
        turn: f32,
    ) -> anyhow::Result<()> {
        let w = width * 0.5 * turn;
        let h = width * 0.5 * 256. / 198.;
        let rect = [x - w, y - h, x + w, y + h];
        self.catalogue_sprite(
            Sprite::Blackjack,
            face,
            rect.map(|v| v + 3.),
            [0., 0., 0., 0.45],
        )?;
        self.catalogue_sprite(Sprite::Blackjack, face, rect, [1.; 4])
    }

    fn card_row(
        &mut self,
        table: &Blackjack,
        id: usize,
        hand: &[Card],
        [x, y]: [f32; 2],
        span: f32,
    ) -> anyhow::Result<()> {
        let active = table.hand == id && matches!(table.phase, Deal | Hit | Bust | Showdown);
        let split = id != 2 && !table.second.is_empty();
        let width: f32 = if split { 72. } else { 96. };
        let steps = hand.len().saturating_sub(1) as f32;
        let spacing = (width * 0.85).min((span - width) / steps.max(1.));
        let hidden = id == 2 && table.dealer_hidden;
        if hand.is_empty() || split && active {
            let w = (width + spacing * steps) / 2. + 7.;
            let h = width * 0.65 + 7.;
            let xs = [x - w, x - w + 16., x + w - 16., x + w];
            let ys = [y - h, y - h + 16., y + h - 16., y + h];
            for (i, cell) in [0, 1, 2, 3, 5, 6, 7, 8].into_iter().enumerate() {
                let (u, v) = (cell % 3, cell / 3);
                self.catalogue_sprite(
                    Sprite::Blackjack,
                    art::BORDER + i,
                    [xs[u], ys[v], xs[u + 1], ys[v + 1]],
                    [1.; 4],
                )?;
            }
        }
        let dealing = table.dealt == Some(id) && table.joker.is_none();
        for (index, &card) in hand.iter().enumerate() {
            let dest = x + (index as f32 - steps / 2.) * spacing;
            let face = if hidden && index == 1 {
                art::BACK
            } else {
                card_face(card)
            };
            if dealing && index + 1 == hand.len() {
                let t = f32::from(table.age) / f32::from(DEAL_TICKS);
                let center = [
                    DECK[0] + (dest - DECK[0]) * t,
                    DECK[1] + (y - DECK[1]) * t - 90. * t * (1. - t),
                ];
                let turn = (t * std::f32::consts::PI).cos();
                self.table_card(
                    if turn > 0. { art::BACK } else { face },
                    center,
                    width,
                    turn.abs(),
                )?;
            } else {
                self.table_card(face, [dest, y], width, 1.)?;
            }
        }
        if !hand.is_empty() && !hidden && !dealing {
            let score = total(hand);
            let bottom = y + width * 0.65;
            self.plane += 1;
            self.quad(
                FONT,
                [x - 24., bottom - 10., x + 24., bottom + 15.],
                [0.5; 4],
                [0.01, 0.03, 0.06, 0.95],
            );
            let value = score.to_string();
            let left = x - self.text_width(&value, 21.)? / 2.;
            self.text_size(
                &value,
                [left, bottom - 9.],
                [21., 22.],
                if score > 21 { 1 } else { GOLD },
            )?;
            self.plane -= 1;
        }
        Ok(())
    }

    fn blackjack_prompt(&mut self, table: &Blackjack) -> anyhow::Result<()> {
        let selected = if table.hand == 0 {
            &table.player
        } else {
            &table.second
        };
        let player = u32::from(total(selected));
        let dealer = u32::from(total(&table.dealer));
        let key = match table.phase {
            Bet => "blackjack_set_bet",
            Hit => "blackjack_ask_hit",
            Split => "blackjack_ask_split",
            Insurance => "blackjack_ask_insurance",
            InsuranceWin => "blackjack_insurance_won",
            InsuranceLoss => "blackjack_insurance_lost",
            InsuranceVoid => "blackjack_insurance_void",
            Again => "blackjack_continue",
            NoSplit => "blackjack_split_funds",
            Broke => "blackjack_no_chips",
            Bust => "blackjack_bust",
            SplitResult => "blackjack_record",
            Showdown => match (player > 21, dealer > 21) {
                (false, false) => "blackjack_scores",
                (true, false) => "blackjack_player_bust",
                (false, true) => "blackjack_dealer_bust",
                (true, true) => "blackjack_both_bust",
            },
            Result => match table.outcome {
                Outcome::Win => "blackjack_win",
                Outcome::Lose => "blackjack_lose",
                Outcome::Push => "blackjack_draw",
            },
            Collect => "blackjack_payout",
            Deal | Menu | Help | Rules => return Ok(()),
        };
        let numbers = match table.phase {
            Showdown => [player, dealer, 0],
            InsuranceLoss => [table.premium, 0, 0],
            SplitResult => table.record,
            Result if table.outcome == Outcome::Lose => [table.bet, 0, 0],
            _ => [table.payout, 0, 0],
        };
        let mut text = self.caption(key)?.to_owned();
        for (i, value) in numbers.into_iter().enumerate() {
            text = text.replace(&format!("{{{i}}}"), &value.to_string());
        }
        if table.phase == Showdown && !table.second.is_empty() {
            let side = if table.hand == 0 {
                "blackjack_left"
            } else {
                "blackjack_right"
            };
            text = format!("{}\n{text}", self.caption(side)?);
        }
        let choice = matches!(table.phase, Split | Insurance | Hit | Again);
        let betting = table.phase == Bet;
        // Keep the choices clear of the countdown, including the two-line
        // German hit/stay prompt.
        let rows = (text.lines().count() + usize::from(choice || betting)) as f32;
        let (center, height) = if table.limit > 0 {
            (218., 60.)
        } else {
            (224., 72.)
        };
        let pitch = (height / rows).min(24.);
        let y = center - pitch * rows / 2.;
        self.frame([231., 182., 338., 84.])?;
        for (i, line) in text.lines().enumerate() {
            let width = self.fitted_width(line, 20., 308.)?;
            let left = 400. - self.text_width(line, width)? / 2.;
            self.text_size(line, [left, y + i as f32 * pitch], [width, pitch], WHITE)?;
        }
        let bottom = y + pitch * text.lines().count() as f32;
        if choice {
            let choices = if table.phase == Hit {
                ["blackjack_hit", "blackjack_stay"]
            } else {
                ["blackjack_yes", "blackjack_no"]
            };
            self.casino_choices(choices, table.selection, [400., bottom])?;
            if table.limit > 0 {
                let t = f32::from(table.remaining) / f32::from(table.limit);
                self.quad(FONT, [243., 256., 557., 260.], [0.5; 4], [0., 0., 0., 0.7]);
                self.quad(
                    FONT,
                    [243., 256., 243. + 314. * t, 260.],
                    [0.5; 4],
                    [1., t, 0.12, 1.],
                );
            }
        } else if betting {
            self.casino_icon(Action::MoveUp, [329., bottom], 25.)?;
            self.casino_icon(Action::MoveDown, [354., bottom], 25.)?;
            let amount = table.bet.to_string();
            let left = 406. - self.text_width(&amount, 23.)? / 2.;
            self.text_size(&amount, [left, bottom], [23., 24.], GOLD)?;
            self.casino_icon(Action::Confirm, [447., bottom], 25.)?;
        } else {
            self.casino_icon(Action::Confirm, [541., 241.], 22.)?;
        }
        if matches!(table.phase, Result | InsuranceWin) {
            let label = match table.outcome {
                Outcome::Win => art::WIN,
                Outcome::Lose => art::LOSE,
                Outcome::Push => art::DRAW,
            };
            let [_, _, w, h] = self.spec.sprite(Sprite::CasinoLabels, label)?;
            let t = (f32::from(table.age) / 12.).min(1.);
            let scale = (280. / w as f32).min(85. / h as f32) * (1. + 0.5 * (1. - t).powi(2));
            let (w, h) = (w as f32 * scale / 2., h as f32 * scale / 2.);
            self.catalogue_sprite(
                Sprite::CasinoLabels,
                label,
                [400. - w, 114. - h, 400. + w, 114. + h],
                [1.; 4],
            )?;
            if table.outcome == Outcome::Win {
                self.sparkles(table.age.into(), [400., 89.])?;
            }
        }
        Ok(())
    }

    fn sparkles(&mut self, tick: u32, [x, y]: [f32; 2]) -> anyhow::Result<()> {
        for i in 0..12 {
            let t = (tick as usize + 11 * i) % 40;
            let angle = std::f32::consts::TAU * i as f32 / 12.;
            let x = x + angle.cos() * (90. + t as f32);
            let y = y + angle.sin() * (45. + t as f32);
            let r = (t as f32 * std::f32::consts::PI / 40.).sin() * 18.;
            self.catalogue_sprite(
                Sprite::Blackjack,
                art::STAR + t / 10,
                [x - r, y - r, x + r, y + r],
                [1.; 4],
            )?;
        }
        Ok(())
    }
}

fn card_face(card: Card) -> usize {
    match (card.suit, card.rank) {
        (4, 1) => art::LLOYD,
        (4, _) => art::COLETTE,
        _ => usize::from(card.suit) * 13 + usize::from(card.rank) - 1,
    }
}
