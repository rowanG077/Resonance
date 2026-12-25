//! Altamira's widescreen table games use the regular menu atlas, keymap and font.
use super::*;
use resonance_content::{input::StandardAction as Action, menu::casino as art};
use resonance_game::casino::{Casino, Game};

#[path = "casino/blackjack.rs"]
mod blackjack;
#[path = "casino/slots.rs"]
mod slots;

impl<'a> Drawing<'a> {
    pub(super) fn casino(&mut self, casino: &Casino) -> Result<()> {
        self.plane = 1;
        match &casino.game {
            Game::Blackjack(table) => self.blackjack(casino, table)?,
            Game::Slots(machine) => self.slot_machine(casino, machine)?,
        }

        // Fit the complete 16:9 board into the output, including 4:3 and
        // ultrawide displays. The menu projection expands 448 rows to 480.
        let width = HEIGHT as f32 * 16. / 9.;
        let scale = ((self.screen[2] - self.screen[0]) / width).min(1.);
        for v in self.batches.values_mut().flat_map(|b| &mut b.positions) {
            v[0] = (v[0] - 80.) * width / 800. * scale;
            v[1] *= scale;
        }
        self.plane = 0;
        self.quad(FONT, self.screen, [0.5; 4], [0., 0., 0., 1.]);
        Ok(())
    }

    fn caption(&self, key: &str) -> Result<&'a str> {
        menu_label(&self.spec.labels, key)
    }

    fn casino_icon(&mut self, action: Action, at: [f32; 2], size: f32) -> Result<()> {
        if let Some(input) = self.preferences.and_then(|settings| {
            crate::input_icons::action_input(&settings.keymap, action, self.prompt_device)
        }) {
            self.physical_icon(input, at, size)?;
        }
        Ok(())
    }

    fn casino_portrait(
        &mut self,
        character: usize,
        expression: usize,
        tick: u32,
        [x, y]: [f32; 2],
    ) -> Result<()> {
        // Only neutral and surprised faces blink. The dealer and player
        // use different periods, and both keep the expression's resting mouth.
        let phase = if character == 0 {
            tick.wrapping_add(60) % 128
        } else {
            tick % 256
        };
        let frame = usize::from(matches!(expression, 0 | 2) && phase < 4);
        self.catalogue_sprite(
            Sprite::CasinoPortraits,
            art::portrait(character, expression, frame),
            [x - 62., y - 77., x + 62., y + 77.],
            [1.; 4],
        )
    }

    fn casino_balance(
        &mut self,
        labels: [&str; 2],
        [bet, chips]: [u32; 2],
        [x, y]: [f32; 2],
    ) -> Result<()> {
        self.frame([x, y, 184., 60.])?;
        for (row, value) in [bet, chips].into_iter().enumerate() {
            let y = y + 5. + row as f32 * 27.;
            self.fitted_text(
                self.caption(labels[row])?,
                [x + 8., y],
                [18., 22.],
                77.,
                GOLD,
            )?;
            let amount = value.to_string();
            let width = self.fitted_width(&amount, 20., 91.)?;
            let left = x + 176. - self.text_width(&amount, width)?;
            self.text_size(&amount, [left, y], [width, 22.], WHITE)?;
        }
        Ok(())
    }

    fn casino_choices(
        &mut self,
        keys: [&str; 2],
        selected: usize,
        [center, y]: [f32; 2],
    ) -> Result<()> {
        let left = center - 107.;
        for (index, key) in keys.into_iter().enumerate() {
            let x = left + index as f32 * 126.;
            if selected == index {
                self.highlight([x - 3., y, 96., 24.], 255);
                self.cursor_trail([x - 5., y - 6.], 255);
            }
            self.fitted_text(self.caption(key)?, [x, y], [22., 24.], 93., WHITE)?;
        }
        Ok(())
    }

    fn casino_help(&mut self, text: &str, offset: isize) -> Result<()> {
        self.plane = 5;
        self.shade([0., 0., 800., 448.]);
        self.plane += 1;
        self.frame([100., 22., 600., 404.])?;
        let count = text.split("{page}").count();
        let page = offset.rem_euclid(count as isize) as usize;
        let body = text
            .split("{page}")
            .nth(page)
            .context("missing casino instructions")?;
        let pitch = (354. / body.lines().count().max(1) as f32).min(29.);
        for (row, line) in body.lines().enumerate() {
            let y = 33. + pitch * row as f32;
            self.casino_line(
                line,
                [118., y],
                566.,
                pitch - 1.,
                if row == 0 { GOLD } else { WHITE },
            )?;
        }
        if count > 1 {
            self.casino_icon(Action::MoveLeft, [564., 395.], 24.)?;
            self.text_size(
                &format!("{} / {count}", page + 1),
                [594., 397.],
                [17., 21.],
                GOLD,
            )?;
            self.casino_icon(Action::MoveRight, [659., 395.], 24.)?;
        }
        Ok(())
    }

    // Substitutions can occur anywhere in the localized line. Keep the
    // controls at the same size when a long caption needs narrower letters.
    fn casino_line(
        &mut self,
        line: &str,
        [mut x, y]: [f32; 2],
        max: f32,
        height: f32,
        color: usize,
    ) -> Result<()> {
        let token = |name| match name {
            "move" => &[Action::MoveUp, Action::MoveDown][..],
            "stick" => &[Action::MoveLeft, Action::MoveRight],
            "ok" => &[Action::Confirm],
            "cancel" => &[Action::Cancel],
            "repeat" | "max" => &[Action::Menu],
            "ten" => &[Action::Next],
            "spin" => &[Action::Alternate],
            "help" => &[Action::Skit],
            _ => &[],
        };
        let mut line = line.split('{');
        let first = line.next().unwrap();
        let parts = line
            .filter_map(|part| part.split_once('}'))
            .collect::<Vec<_>>();
        let mut width = height.min(20.);
        let mut letters = self.text_width(first, width)?;
        let mut fixed = 0.;
        for &(name, tail) in &parts {
            letters += self.text_width(tail, width)?;
            fixed += (height + 2.) * token(name).len().max(1) as f32;
        }
        width *= ((max - fixed) / (letters + width)).clamp(0., 1.);
        self.text_size(first, [x, y], [width, height], color)?;
        x += self.text_width(first, width)?;
        for (name, tail) in parts {
            if let Some(rank) = name.strip_prefix("card:") {
                let rank = match rank {
                    "A" => 1,
                    "J" => 11,
                    "Q" => 12,
                    "K" => 13,
                    _ => rank.parse::<usize>()?,
                };
                self.catalogue_sprite(
                    Sprite::Blackjack,
                    art::RANK + rank - 1,
                    [x, y, x + height, y + height],
                    [1.; 4],
                )?;
                x += height + 2.;
            } else {
                for &action in token(name) {
                    self.casino_icon(action, [x, y], height)?;
                    x += height + 2.;
                }
            }
            self.text_size(tail, [x, y], [width, height], color)?;
            x += self.text_width(tail, width)?;
        }
        Ok(())
    }
}
