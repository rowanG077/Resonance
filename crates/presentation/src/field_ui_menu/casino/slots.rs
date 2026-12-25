use super::*;
use resonance_game::casino::{LINES, SlotPhase, Slots};

impl Drawing<'_> {
    pub(super) fn slot_machine(&mut self, casino: &Casino, slots: &Slots) -> Result<()> {
        let playing = slots.phase == SlotPhase::Bet;
        let win = slots.winning_line.map(|i| slots.wins[i]);
        let flash = slots.age % 12 < 7;
        self.catalogue_sprite(
            Sprite::Slots,
            art::WOOD,
            [0., 0., 800., 448.],
            [0.85, 0.45, 0.40, 1.],
        )?;
        for y in [6., 360., 434.] {
            self.catalogue_sprite(Sprite::Slots, art::TRIM, [18., y, 546., y + 6.], [1.; 4])?;
        }
        self.plane = 2;
        self.slot_marquee(slots, win.map(|amount| amount / slots.unit))?;
        self.slot_reels(slots)?;
        let expression = match slots.phase {
            SlotPhase::Payout if slots.payout > 0 => 1,
            SlotPhase::Payout => 3,
            SlotPhase::Spin if slots.stopped == 2 => 2,
            _ => 0,
        };
        self.casino_portrait(
            casino.leader.index() + 1,
            expression,
            casino.tick,
            [677., 203.],
        )?;

        self.plane = 3;
        self.casino_balance(
            ["slots_bet", "slots_chips"],
            [slots.bet, casino.chips],
            [583., 38.],
        )?;
        self.slot_coin(slots.unit, [619., 283., 655., 307.])?;
        self.text_size(&format!("x {}", slots.unit), [664., 283.], [19., 23.], GOLD)?;
        if let Some(amount) = win {
            self.frame([582., 331., 185., 57.])?;
            self.text_size(
                &format!("+{amount}"),
                [603., 344.],
                [24., 30.],
                if flash { GOLD } else { WHITE },
            )?;
            self.coin_shower(slots.unit, slots.age)?;
        } else if playing {
            self.frame([577., 326., 198., 88.])?;
            self.fitted_text(
                self.caption("slots_set_bet")?,
                [586., 335.],
                [20., 21.],
                178.,
                GOLD,
            )?;
            let info = self.caption("slots_instructions")?;
            for (row, line) in info.lines().enumerate() {
                self.casino_line(line, [586., 363. + 21. * row as f32], 180., 19., WHITE)?;
            }
        }
        let can_raise = playing && slots.lines < 5 && casino.chips >= slots.unit;
        for (i, (button, action, enabled)) in [
            (art::BET, Action::Confirm, can_raise),
            (art::MAX, Action::Menu, can_raise),
            (art::SPIN, Action::Alternate, playing && slots.lines != 0),
        ]
        .into_iter()
        .enumerate()
        {
            let left = 165. + 105. * i as f32;
            self.catalogue_sprite(
                Sprite::Slots,
                art::BUTTON_WELL,
                [left - 3., 370., left + 55., 429.],
                [1.; 4],
            )?;
            self.catalogue_sprite(
                Sprite::Slots,
                art::BUTTON_SIDE,
                [left, 421., left + 52., 427.],
                [1.; 4],
            )?;
            self.catalogue_sprite(
                Sprite::CasinoLabels,
                button + usize::from(!enabled),
                [left, 373., left + 52., 422.],
                [1.; 4],
            )?;
            self.casino_icon(action, [left - 35., 387.], 26.)?;
        }
        if slots.phase == SlotPhase::Again {
            self.plane = 4;
            self.frame([238., 176., 324., 96.])?;
            let label = self.caption("slots_continue")?.replace('\n', " ");
            self.fitted_text(&label, [258., 190.], [21., 24.], 285., GOLD)?;
            self.casino_choices(["slots_yes", "slots_no"], slots.selection, [400., 229.])?;
        }
        if slots.help {
            self.casino_help(self.caption("slots_help")?, 0)?;
        }
        Ok(())
    }

    fn slot_marquee(&mut self, slots: &Slots, win: Option<u32>) -> Result<()> {
        // The large, cycling jackpot sign sits between descending columns of
        // prizes. The seven smaller signs each have an illuminated variant.
        let cycle = match win {
            Some(1000) => 1 + slots.age as usize / 3 % 3,
            None if slots.phase == SlotPhase::Bet => slots.age as usize / 8 % 4,
            _ => 0,
        };
        self.catalogue_sprite(
            Sprite::Slots,
            art::JACKPOT + cycle,
            [195., 12., 369., 99.],
            [1.; 4],
        )?;
        for (i, (value, x, y)) in [
            (25, 369., 55.5),
            (500, 21., 12.),
            (100, 21., 55.5),
            (1, 369., 99.),
            (5, 195., 99.),
            (10, 21., 99.),
            (50, 369., 12.),
        ]
        .into_iter()
        .enumerate()
        {
            let lit = win == Some(value) && slots.age % 12 < 7;
            self.catalogue_sprite(
                Sprite::Slots,
                art::PAYOUT + 2 * i + usize::from(lit),
                [x, y, x + 174., y + 43.5],
                [1.; 4],
            )?;
        }
        Ok(())
    }

    fn slot_reels(&mut self, slots: &Slots) -> Result<()> {
        // Match the three openings and ten lamps on the front panel. The
        // remaining portion of this sheet textures the base of the machine.
        let panel_x = |x: f32| 21. + x * 522. / 956.;
        let panel_y = |y: f32| 142.5 + y * 0.5;
        self.slot_crop(
            art::CABINET,
            [0., 0., 790., 435.],
            [21., 142.5, panel_x(790.), panel_y(435.)],
        )?;
        self.slot_crop(
            art::CABINET,
            [166., 0., 0., 435.],
            [panel_x(790.), 142.5, 543., panel_y(435.)],
        )?;
        let active = slots.winning_line;
        for (column, u) in [195., 388., 581.].into_iter().enumerate() {
            let (symbols, offset) = slots.reel(column, 0.);
            let x = panel_x(u);
            let right = panel_x(u + 180.);
            for (i, symbol) in symbols.into_iter().enumerate() {
                let top = i as f32 - 1. + offset;
                let [a, b] = [top.max(0.), (top + 1.).min(3.)];
                if a >= b {
                    continue;
                }
                let row = i.saturating_sub(1);
                let highlighted = active.is_some_and(|line| LINES[line][column] == row);
                let project = |r: f32| {
                    let angle = (r - 1.5) * 0.52;
                    let light = angle.cos().powi(3)
                        * if active.is_some() && !highlighted {
                            0.58
                        } else {
                            1.
                        };
                    let tint = if highlighted && slots.age % 12 < 7 {
                        [1., 0.86, 0.36]
                    } else {
                        [1.; 3]
                    };
                    (
                        panel_y(219.) + 86. * angle.sin() / 0.78_f32.sin(),
                        [tint[0] * light, tint[1] * light, tint[2] * light, 1.],
                    )
                };
                let (upper, ca) = project(a);
                let (lower, cb) = project(b);
                let (rect, texture) = self
                    .spec
                    .sprite_with_texture(Sprite::Slots, symbol)?
                    .context("missing reel symbol")?;
                let [u0, v0, u1, v1] = glyph_uv(rect);
                let v = |y: f32| v0 + (y - top) * (v1 - v0);
                let material = MaterialKey::Texture(texture);
                self.quad_role(
                    DrawRole::Content,
                    material,
                    [x, upper, right, lower],
                    [u0, v(a), u1, v(b)],
                    ca,
                );
                let colors = &mut self.batch_role(DrawRole::Content, material).colors;
                let end = colors.len();
                colors[end - 2..].fill(cb);
            }
        }
        for (side, x) in [132., 823.].into_iter().enumerate() {
            for (line, y) in [215., 97., 334., 48., 381.].into_iter().enumerate() {
                let lit = match active {
                    Some(i) => i == line && slots.age % 12 < 7,
                    None => line < slots.lines,
                };
                let r = [17., 13., 13., 11., 11.][line];
                let y = if side == 1 && line >= 3 { 429. - y } else { y };
                let (x, y) = (panel_x(x), panel_y(y));
                let index = art::LINE + side * 10 + line * 2 + usize::from(lit);
                self.slot_disc(index, [0., 0., 64., 64.], [x - r, y - r, x + r, y + r])?;
            }
        }
        Ok(())
    }

    fn slot_region(&self, image: usize, region: [f32; 4]) -> Result<(MaterialKey, [f32; 4])> {
        let (cell, texture) = self
            .spec
            .sprite_with_texture(Sprite::Slots, image)?
            .context("missing machine texture")?;
        let uv = std::array::from_fn(|i| region[i] + cell[i % 2] as f32);
        Ok((MaterialKey::Texture(texture), uv))
    }

    fn slot_crop(&mut self, image: usize, region: [f32; 4], target: [f32; 4]) -> Result<()> {
        let (material, uv) = self.slot_region(image, region)?;
        self.quad_role(DrawRole::Content, material, target, uv, [1.; 4]);
        Ok(())
    }

    // The lamps and coin faces texture round meshes. Their source cells
    // have opaque corners, so map them onto an ellipse in screen space.
    fn slot_disc(&mut self, image: usize, region: [f32; 4], target: [f32; 4]) -> Result<()> {
        let (material, uv) = self.slot_region(image, region)?;
        for slice in 0..12 {
            self.quad_role(DrawRole::Content, material, target, uv, [1.; 4]);
            let batch = self.batch_role(DrawRole::Content, material);
            let first = batch.positions.len() - 4;
            let [l, t, _] = batch.positions[first];
            let [r, b, _] = batch.positions[first + 2];
            batch.clipped_bounds.insert(first, uv);
            for (i, end) in [slice, slice, slice + 1, slice + 1].into_iter().enumerate() {
                let (s, c) = (end as f32 * std::f32::consts::PI / 12.).sin_cos();
                let x = 0.5 + if i == 1 || i == 2 { s } else { -s } * 0.5;
                let y = (1. - c) * 0.5;
                batch.positions[first + i] = [l + x * (r - l), t + y * (b - t), 0.];
                batch.uv[first + i] = [uv[0] + x * (uv[2] - uv[0]), uv[1] + y * (uv[3] - uv[1])];
            }
        }
        Ok(())
    }

    fn slot_coin(&mut self, unit: u32, target: [f32; 4]) -> Result<()> {
        let y = match unit {
            100 => 171.,
            10 => 343.,
            _ => 0.,
        };
        self.slot_disc(art::COINS, [1., y, 254., y + 168.], target)
    }

    fn coin_shower(&mut self, unit: u32, age: u16) -> Result<()> {
        for i in 0..10 {
            let t = (f32::from(age) - i as f32 * 1.6) / 23.;
            if !(0.0..1.0).contains(&t) {
                continue;
            }
            let x = 482. + (106. + (i * 43 % 148) as f32) * t;
            let y = 309. + 107. * t - 320. * t * (1. - t);
            let h = 9. * (t * 13.).cos().abs();
            self.slot_coin(unit, [x - 14., y - h, x + 14., y + h])?;
        }
        Ok(())
    }
}
