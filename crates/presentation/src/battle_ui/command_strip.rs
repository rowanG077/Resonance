//! The battle paint pass uses the HUD's four ordered atlas batches.
use super::*;
use resonance_content::Required;
use resonance_content::battle_ui::CommandArt;
use resonance_game::{
    battle::command::{FormationNotice, Frame, View},
    menu::script::{
        Draw, Frame as MenuFrame, Paint, UiState,
        paint::{
            self, Operation,
            art::{Brush, Texture},
            query,
        },
    },
};
use symphonia_script::stdlib::TextStore;

/// Keep the current script drawable until formation feedback has finished.
pub(super) type Motion = Option<(Paint, UiState)>;

pub(super) fn validate_font(art: &CommandArt, font: &BitmapFont) -> Result<()> {
    for text in art.names.iter().chain([&art.cancel_escape]) {
        font.validate_text(text)?;
    }
    Ok(())
}

impl Artwork {
    pub fn hide_commands(&mut self) {
        layers::clear(&mut self.ui.commands);
        self.command_motion = Default::default();
    }

    pub fn render_commands(
        &mut self,
        state: Option<&Frame>,
        menu: Option<&MenuFrame>,
        formation: Option<FormationNotice>,
        time: HudTime,
        pending: Option<resonance_battle::item::Release>,
        characters: &[resonance_content::characters::Key],
    ) -> Result<()> {
        let menu_data = &self.session.rules;
        let pending = pending.map(|release| {
            let character = characters
                .get(release.user.index())
                .context("pending item user has no prepared character")?;
            Ok((
                character_role(&self.session, character)?,
                menu_data.item_ui_text(release.item)?.name.as_str(),
            ))
        });
        layers::paint(&mut self.ui.commands, |layers| {
            Canvas {
                formation,
                tick: time.tick,
                fraction: time.visit,
                screen: self.resolution.ui_rect(),
                pending,
                ..Canvas::new(state, &self.art, &self.font, layers)
            }
            .paint(menu, &mut self.command_motion)
        })
    }
}

struct Canvas<'a> {
    state: Option<&'a Frame>,
    formation: Option<FormationNotice>,
    tick: u32,
    fraction: f32,
    screen: [f32; 4],
    pending: Option<Result<(Option<Character>, &'a str)>>,
    art: &'a Art,
    font: &'a BitmapFont,
    batches: &'a mut [HudLayer; 4],
    strings: TextStore,
    glyphs: usize,
}

fn checked<const N: usize>(values: [f32; N]) -> Result<[f32; N]> {
    values
        .iter()
        .all(|v| v.abs() <= 8192.)
        .require("invalid battle drawing coordinates")?;
    Ok(values)
}

fn gradient(batch: &mut Batch, bounds: [f32; 4], colors: [[f32; 4]; 4], skew: f32) {
    // The HUD consumes byte colors in reading order and doubles RGB.
    let [tl, tr, br, bl] = colors.map(|c| c.map(|v| (v * 255.).round() as u8));
    batch.strip(bounds, skew, [tl, tr, bl, br]);
}

impl<'a> Canvas<'a> {
    fn new(
        state: Option<&'a Frame>,
        art: &'a Art,
        font: &'a BitmapFont,
        batches: &'a mut [HudLayer; 4],
    ) -> Self {
        Canvas {
            state,
            art,
            font,
            batches,
            strings: TextStore::with_limit(65_536),
            glyphs: 0,
            tick: 0,
            fraction: 0.,
            screen: crate::Resolution::default().ui_rect(),
            pending: None,
            formation: None,
        }
    }

    fn paint(&mut self, menu: Option<&MenuFrame>, motion: &mut Motion) -> Result<()> {
        // Only a live frame can start a pass. Keep the existing paint program
        // and UI state borrowed for the tail of a formation notice.
        if self.state.is_some()
            && let Some(menu) = menu
            && let Some(program) = &menu.paint
        {
            program.run(&menu.ui, self)?;
            *motion = Some((program.clone(), menu.ui.clone()));
        } else if self.state.is_none()
            && self.formation.is_some()
            && let Some((program, ui)) = motion
        {
            program.run(ui, self)?;
            if self.batches.iter().all(|batch| batch.is_empty()) {
                *motion = None;
            }
        } else {
            *motion = None;
        }
        Ok(())
    }

    fn string(&mut self, value: &str) -> Result<i32> {
        self.strings.insert(value).map_err(anyhow::Error::msg)
    }
}

impl query::View for Canvas<'_> {
    fn frame(&mut self) -> Result<query::Frame> {
        Ok(query::Frame {
            tick: self.tick as i32,
            opacity: 255,
            battle: true,
            ..Default::default()
        })
    }
    fn battle_commands(&mut self) -> Result<query::BattleCommands> {
        query::BattleCommands::sample(
            self.state,
            self.formation,
            self.pending.is_some(),
            self.fraction,
        )
        .map_err(anyhow::Error::msg)
    }
    fn battle_atlas(&mut self) -> Result<query::BattleAtlas> {
        let art = &self.art.commands;
        let cell = |uv: [u16; 4]| uv.map(i32::from);
        Ok(query::BattleAtlas {
            icons: art.icons.each_ref().map(|frames| {
                std::array::from_fn(|i| cell(frames.get(i).copied().unwrap_or_default()))
            }),
            faces: art.faces.map(cell),
            background: cell(art.background),
            shadow: cell(art.shadow),
            disabled: cell(art.disabled),
            plate: cell(art.plate),
            cursor: cell(art.cursor),
            cursor_shadow: cell(art.cursor_shadow),
        })
    }
    fn battle_art(&mut self) -> Result<query::BattleArt> {
        let art = &self.art.commands;
        let motion = &art.motion;
        let color = i32::from_be_bytes;
        let mut names = [0; 6];
        for (name, label) in names.iter_mut().zip(&art.names) {
            *name = self.string(label)?;
        }
        let [user, target] = &art.selector_labels;
        let [user_colors, target_colors] = art.selector_colors.map(|pair| pair.map(color));
        Ok(query::BattleArt {
            names,
            cancel_escape: self.string(&art.cancel_escape)?,
            player_format: self.string(&art.player_format)?,
            user: self.string(user)?,
            target: self.string(target)?,
            formation_default: self.string(&self.art.captions.formation_default)?,
            formation_reverse: self.string(&self.art.captions.formation_reverse)?,
            shadow: color(art.shadow_color),
            text: color(art.text_color),
            pending_item: color(art.pending_item_color),
            player_colors: art.player_colors.map(color),
            user_colors,
            target_colors,
            plate_colors: art.selector_plate_colors.map(color),
            shade: motion.selected_shade[0],
            pulse: motion.selected_shade[1],
            bob: motion.bob,
            tilt: motion.tilt,
            small_bob: motion.small_bob,
            strategy_rotation: motion.strategy_rotation,
            lift: motion.lift,
            label_bob: motion.label_bob,
            item_sway: motion.item_sway,
            escape_rotation: motion.escape_rotation,
            cursor_bob: motion.cursor_bob,
            selector_bob: motion.selector_bob,
        })
    }
    fn battle_actor(&mut self, i: i32) -> Result<query::BattleActor> {
        let actors = match &self.state.context("battle command closed")?.view {
            View::User(actors, _) | View::Ally(actors, _) => actors,
            _ => anyhow::bail!("no active item selector"),
        };
        let actor = actors
            .get(i as usize)
            .context("invalid item selector slot")?;
        Ok(query::BattleActor {
            name: self.string(&actor.name)?,
            eligible: actor.eligible,
        })
    }
    fn battle_item(&mut self) -> Result<query::BattleItem> {
        let item = self.pending.as_ref().context("no pending item")?;
        let &(face, name) = item
            .as_ref()
            .map_err(|error| anyhow::anyhow!("{error:#}"))?;
        Ok(query::BattleItem {
            name: self.string(name)?,
            face: face.map_or(-1, |face| face.index() as i32),
        })
    }
}
impl paint::Canvas for Canvas<'_> {
    fn text_store(&mut self) -> Option<&mut TextStore> {
        Some(&mut self.strings)
    }

    fn draw(&mut self, command: Draw) -> Result<()> {
        if let Draw::Quad {
            bounds,
            brush: Brush::Gradient(colors),
            skew,
        } = command
        {
            gradient(
                &mut self.batches[0],
                bounds.unwrap_or(self.screen),
                colors,
                skew,
            );
            return Ok(());
        }
        let Draw::Texture(
            Texture::Atlas {
                region: [u, v, width, height],
                color,
                rotation,
            },
            [x, y, w, h],
        ) = command
        else {
            anyhow::bail!("expected an atlas texture or gradient quad")
        };
        let atlas = &self.art.commands.texture;
        (u >= 0
            && v >= 0
            && width > 0
            && height > 0
            && u as u32 + width as u32 <= atlas.width
            && v as u32 + height as u32 <= atlas.height)
            .require("sprite outside atlas")?;
        let batch = &mut self.batches[1];
        let sprite = batch.quad(
            [x, y, x + w, y + h],
            [
                u as f32,
                v as f32,
                (u as u32 + width as u32) as f32,
                (v as u32 + height as u32) as f32,
            ],
            hud_color(color),
        );
        if let Some(rotation) = rotation {
            let [cx, cy] = checked([x + w / 2., y + h / 2.])?;
            let center = [cx - 320., 240. - cy];
            let (sin, cos) = rotation.degrees.to_radians().sin_cos();
            let tilt = rotation.tilt.to_radians().cos();
            let [dx, dy] = rotation.offset;
            for point in &mut sprite.positions {
                let x = point[0] - center[0] + dx;
                let y = center[1] - point[1] + dy;
                point[0] = center[0] + tilt * (cos * x - sin * y);
                point[1] = center[1] - sin * x - cos * y;
            }
        }
        Ok(())
    }

    fn call(&mut self, op: Operation) -> Result<i32> {
        let float = |v| f32::from_bits(v as u32);
        let text = |id| self.strings.text(id).map_err(anyhow::Error::msg);
        match op {
            Operation::HalfCells([id]) => Ok(paint::art::half_cells(text(id)?)),
            Operation::Measure([id, width]) => {
                let font = self.font;
                let mut sum = 0.;
                for ch in text(id)?.chars() {
                    let glyph = font
                        .glyphs
                        .get(&ch)
                        .context("missing battle command glyph")?;
                    sum += glyph.advance as f32 * float(width) / font.line_height as f32;
                }
                Ok(sum.to_bits() as i32)
            }
            Operation::Glyphs([font, id, x, y, w, h, advance, skew, top, bottom]) => {
                use paint::art::Font;
                let [x, y, w, h, advance, skew] = checked([x, y, w, h, advance, skew].map(float))?;
                let value = text(id)?;
                self.glyphs += value.chars().count();
                (self.glyphs <= 16_384).require("battle glyph budget exceeded")?;
                let colors = [top, bottom].map(i32::to_be_bytes);
                let (layer, font, advance) = match paint::art::font(font)? {
                    Font::Dialogue => (2, self.font, text::Advance::Dialogue(advance)),
                    Font::Hud => (3, &self.art.font, text::Advance::Fixed(advance)),
                };
                self.batches[layer].caption(
                    font,
                    value,
                    [x, y],
                    ([w, h], advance, skew),
                    colors,
                )?;
                Ok(0)
            }
            _ => anyhow::bail!("unsupported battle paint operation {op:?}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    impl Canvas<'_> {
        fn sample(mut self, menu: Option<&MenuFrame>, motion: &mut Motion) -> Result<[Batch; 4]> {
            self.paint(menu, motion)?;
            Ok(self.batches.each_ref().map(|layer| layer.batch.clone()))
        }
    }
    use fixtures::strip_state;
    use resonance_content::observe;
    use resonance_game::battle::command::{Command, ItemActor};
    use resonance_game::menu::{Menu, script::Catalog};

    #[test]
    fn gradient_preserves_hud_colors_and_clockwise_corners() {
        let colors = [
            [0, 1, 2, 128],
            [255, 254, 253, 0],
            [100, 64, 30, 255],
            [17, 127, 192, 53],
        ];
        let mut batch = Batch::default();
        gradient(
            &mut batch,
            [12., 20., 24., 36.],
            colors.map(|c| c.map(|v| f32::from(v) / 255.)),
            2.5,
        );
        assert_eq!(batch.only().colors, colors.map(hud_color));
        assert_eq!(batch[0].positions[0], [14.5 - 320., 220., 0.]);
        assert_eq!(batch[0].positions[2], [24. - 320., 204., 0.]);
    }

    #[test]
    #[ignore = "requires current cooked battle artwork; CPU menu composition only"]
    fn stock_battle_command_paint_draws_all_emblems() -> Result<()> {
        let art = fixtures::battle_art()?;
        let font = fixtures::dialogue_font()?;
        let [u, v, ..] = art.commands.background;
        let mut state = strip_state();
        state.controller = resonance_battle::ControllerPort::Three;
        state.connected = [false, true, true, false];
        let paint = include_str!("../../../../scripts/menu/paint/battle.sym")
            .replace("const Left: i32 = 152;", "const Left: i32 = 180;");
        let shifted = crate::battle::menu_script::fixture("scripts/menu/paint/battle.sym", &paint)?;
        let open = |catalog| {
            Menu::open_battle(catalog, &state, default()).map(|s| s.script_frame().unwrap().clone())
        };
        let mut menu = open(Catalog::stock()?)?;
        let mut shifted = open(shifted)?;
        for command in Command::ALL {
            menu.ui
                .set_encounter("menu::battle_state::selected", command as i32);
            shifted.ui.clone_from(&menu.ui);
            state.escape_requested = command == Command::Escape;
            let draw = |menu| {
                Canvas::new(Some(&state), &art, &font, &mut default()).sample(Some(menu), &mut None)
            };
            let stock = draw(&menu)?;
            let moved = draw(&shifted)?;
            let sprites = &stock[1];
            assert_eq!(sprites.uv(), moved[1].uv());
            let backgrounds = sprites
                .iter()
                .enumerate()
                .filter_map(|(i, cell)| {
                    let width = cell.positions[1][0] - cell.positions[0][0];
                    (cell.uv[0] == [u as f32, v as f32] && (width == 48. || width == 64.))
                        .then_some(i)
                })
                .collect::<Vec<_>>();
            assert_eq!(backgrounds.len(), Command::ALL.len());
            // The expanded button is submitted last so that it overlaps
            // both neighbors. Changing the paint source moves the button.
            let i = *backgrounds.last().unwrap();
            let x = 144. + 56. * f32::from(command.index()) - 320.;
            observe!(format_args!("command {command:?} selected");
                sprites[i].positions[0] => [x, 120., 0.];
                sprites[i].positions[2] => [x + 64., 56., 0.];
                moved[1][i].positions[0] => [x + 28., 120., 0.];
                !stock[2].is_empty() && !stock[3].is_empty();
            );
        }
        Ok(())
    }

    fn actor_picker(state: &mut Frame, actors: impl IntoIterator<Item = ItemActor>) {
        state.view = View::Ally(
            actors.into_iter().collect(),
            resonance_game::battle::command::Draft {
                user: state.actor,
                item: 1,
            },
        );
    }

    fn advance(screen: &mut Menu, step: i8, ticks: usize) -> Result<()> {
        let input = resonance_game::battle::command::Input { step, ..default() };
        for _ in 0..ticks {
            screen.advance_battle(input)?;
        }
        Ok(())
    }

    #[test]
    fn cursor_anchor_keeps_the_previous_selection_until_the_next_move() -> Result<()> {
        let mut screen = Menu::open_battle(Catalog::stock()?, &strip_state(), Default::default())?;
        for (previous, age) in [(0, 10), (1, 1)] {
            advance(&mut screen, 1, 1)?;
            advance(&mut screen, 0, age)?;
            let frame = screen.script_frame().unwrap();
            observe!(format_args!("cursor age {age}");
                frame.value("menu::battle_state::previous") => Some(previous);
                frame.value("menu::battle_state::trail_age") => Some(age as i32);
            );
        }
        Ok(())
    }

    #[test]
    fn card_cursor_and_trail_align_with_the_party_hud() -> Result<()> {
        struct Probe {
            commands: query::BattleCommands,
            cursors: Vec<[f32; 4]>,
            strings: TextStore,
        }
        impl query::View for Probe {
            fn battle_actor(&mut self, _: i32) -> Result<query::BattleActor> {
                Ok(default())
            }
            fn battle_commands(&mut self) -> Result<query::BattleCommands> {
                Ok(self.commands)
            }
            fn battle_atlas(&mut self) -> Result<query::BattleAtlas> {
                Ok(query::BattleAtlas {
                    cursor: [5, 6, 32, 32],
                    ..default()
                })
            }
            fn battle_art(&mut self) -> Result<query::BattleArt> {
                Ok(query::BattleArt {
                    cursor_bob: 8.,
                    target: self.strings.insert("Target").map_err(anyhow::Error::msg)?,
                    player_format: self.strings.insert("P%d").map_err(anyhow::Error::msg)?,
                    ..default()
                })
            }
            fn frame(&mut self) -> Result<query::Frame> {
                Ok(default())
            }
        }
        impl paint::Canvas for Probe {
            fn text_store(&mut self) -> Option<&mut TextStore> {
                Some(&mut self.strings)
            }

            fn draw(&mut self, command: Draw) -> Result<()> {
                if let Draw::Texture(
                    Texture::Atlas {
                        region: [5, 6, 32, 32],
                        ..
                    },
                    rect,
                ) = command
                {
                    self.cursors.push(rect);
                }
                Ok(())
            }
            fn call(&mut self, _: Operation) -> Result<i32> {
                Ok(0)
            }
        }
        let mut frame = strip_state();
        let screen = Menu::open_battle(Catalog::stock()?, &frame, default())?;
        let menu = screen.script_frame().unwrap();
        let mut ui = menu.ui.clone();
        actor_picker(&mut frame, []);
        let mut probe = Probe {
            commands: query::BattleCommands::sample(Some(&frame), None, false, 0.5)
                .map_err(anyhow::Error::msg)?,
            cursors: Vec::new(),
            strings: TextStore::default(),
        };
        for slot in 0..4 {
            let previous = (slot + 1) % 4;
            ui.set_encounter("menu::battle_state::actor", slot as i32);
            ui.set_instance("menu::battle_state::anchor", 6 + previous as i32);
            probe.cursors.clear();
            menu.paint.as_ref().unwrap().run(&ui, &mut probe)?;
            // The first sprite marks the strip. Eight trail copies stay on
            // whole pixels, then the live pointer interpolates its idle bob.
            let [x, y, ..] = party::card_rect(slot);
            let dx = (party::card_rect(previous)[0] - x) / 8.;
            assert_eq!(probe.cursors.len(), 10);
            assert_eq!(probe.cursors[8], [x - 20. + 7. * dx, y + 44., 32., 32.]);
            assert_eq!(probe.cursors[9], [x - 19.5, y + 43.5, 32., 32.]);
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires current cooked battle artwork; CPU command drawing only"]
    fn command_emblems_selection_and_disabled_overlay_use_prepared_art() -> Result<()> {
        let art = fixtures::battle_art()?;
        let font = fixtures::dialogue_font()?;
        let mut state = strip_state();
        let mut screen = Menu::open_battle(Catalog::stock()?, &state, Default::default())?;
        let menu = screen.script_frame();
        let mut motion = Motion::default();
        let mut draw = |menu: Option<&MenuFrame>, state: &Frame, tick, fraction| {
            Canvas {
                tick,
                fraction,
                ..Canvas::new(Some(state), &art, &font, &mut default())
            }
            .sample(menu, &mut motion)
        };
        let visible = draw(menu, &state, 0, 0.)?;
        let between = draw(menu, &state, 0, 0.5)?;
        assert_ne!(between[1].positions(), visible[1].positions());
        assert_eq!(between[1].uv(), visible[1].uv());
        state.view = View::Editor(resonance_game::menu::Page::Strategy);
        let submenu = draw(menu, &state, 0, 0.)?;
        assert!(
            visible == submenu,
            "translucent editors keep the command strip"
        );
        state.view = View::Strip;
        state.enabled &= !Command::Tech.mask();
        let disabled = draw(menu, &state, 0, 0.)?;
        assert_eq!(disabled[1].len(), visible[1].len() + 1);

        state.enabled = u8::MAX;
        advance(&mut screen, 1, 1)?;
        draw(screen.script_frame(), &state, 20, 0.)?;
        advance(&mut screen, 0, 10)?;
        let trail = draw(screen.script_frame(), &state, 30, 0.5)?;
        // Eight fading copies precede the shadow and the idle pointer.
        let first = trail[1].len() - 10;
        assert_eq!(trail[1][first].positions[0], [188. - 320., 240. - 172., 0.]);
        assert_eq!(trail[1][first].colors[0][3], 140. / 255.);
        assert_eq!(trail[1][first + 7].colors[0][3], 28. / 255.);
        advance(&mut screen, 0, 18)?;
        let settled = draw(screen.script_frame(), &state, 48, 0.5)?;
        assert_eq!(settled[1].len() + 8, trail[1].len());

        advance(&mut screen, 1, 3)?;
        let menu = screen.script_frame();
        let mut layers = default();
        let mut items = Canvas::new(Some(&state), &art, &font, &mut layers);
        items.tick = 49;
        items.pending = Some(Ok((Some(Character::Lloyd), "Apple Gel")));
        let pending = items.sample(menu, &mut motion)?;
        assert_eq!(
            pending[0].only().colors,
            [hud_color(art.commands.pending_item_color); 4]
        );
        for (eligible, palette) in [(false, 1), (true, 0)] {
            let row = ItemActor {
                actor: state.actor,
                name: "Lloyd".into(),
                eligible,
            };
            actor_picker(&mut state, vec![row; 3]);
            let mut layers = default();
            let mut actor = Canvas::new(Some(&state), &art, &font, &mut layers);
            actor.tick = 50;
            actor.pending = Some(Err(anyhow::anyhow!(
                "actor selection should not query pending item"
            )));
            let selected = actor.sample(menu, &mut motion)?;
            let [tl, tr, bl, br] = art.commands.selector_plate_colors.map(hud_color);
            assert_eq!(selected[0].only().colors, [tl, tr, br, bl]);
            // The target caption follows its shadow. Eligibility changes its palette.
            let role = &art.commands.selector_labels[1];
            let start = role.chars().filter(|&ch| ch != ' ').count();
            let [top, bottom] = art.commands.selector_colors[palette].map(hud_color);
            assert_eq!(selected[3][start].colors, [top, top, bottom, bottom]);
            assert!(selected[2] != pending[2]);
            assert!(selected[3].len() > pending[3].len());
        }
        state.view = fixtures::tech_target(state.actor);
        let hidden =
            Canvas::new(Some(&state), &art, &font, &mut default()).sample(menu, &mut motion)?;
        assert!(fixtures::blank(&hidden));
        for reversed in [false, true] {
            let notice = Canvas {
                formation: Some(FormationNotice {
                    reversed,
                    age: 30,
                    remaining: 30,
                }),
                ..Canvas::new(None, &art, &font, &mut default())
            }
            .sample(None, &mut motion)?;
            observe!(format_args!("formation reversed={reversed}");
                notice[0].len() => 3;
                notice[1].is_empty() && notice[2].is_empty();
                !notice[3].is_empty();
            );
        }
        let closed = Canvas::new(None, &art, &font, &mut default()).sample(None, &mut motion)?;
        assert!(fixtures::blank(&closed));
        assert!(motion.is_none());
        Ok(())
    }
}
