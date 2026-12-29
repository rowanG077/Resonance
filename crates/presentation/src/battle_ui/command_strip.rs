//! The battle paint pass uses the HUD's four ordered atlas batches.
use super::*;
use resonance_content::{battle_ui::CommandArt, font::uses_proportional_advance};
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
#[derive(Default)]
pub(super) struct Motion {
    paint: Option<(Paint, UiState)>,
}

pub(super) fn validate_font(art: &CommandArt, font: &BitmapFont) -> Result<()> {
    for text in art.names.iter().chain([&art.cancel_escape]) {
        font.validate_text(text)?;
    }
    Ok(())
}

impl Artwork {
    pub fn hide_commands(&mut self, commands: &mut Commands) {
        for layer in &mut self.ui.commands {
            layer.show(false, commands);
        }
        self.command_motion = Default::default();
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "The command state and its paint program are independent snapshots."
    )]
    pub fn render_commands(
        &mut self,
        state: Option<&Frame>,
        menu: Option<&MenuFrame>,
        formation: Option<FormationNotice>,
        time: HudTime,
        pending: Option<resonance_battle::item::Release>,
        characters: &[resonance_content::characters::Key],
        commands: &mut Commands,
    ) -> Result<()> {
        let menu_data = &self.menu_data;
        let pending = pending.map(|release| {
            let character = characters
                .get(release.user.index())
                .context("pending item user has no prepared character")?;
            Ok((
                self.character_role(character)?,
                menu_data.item_ui_text(release.item)?.name.as_str(),
            ))
        });
        let snapshot = Snapshot {
            state,
            formation,
            tick: time.tick,
            fraction: time.visit,
            screen: self.resolution.ui_rect(),
            pending,
            art: &self.art,
            font: &self.font,
        };
        let batches = snapshot.draw(menu, &mut self.command_motion)?;
        for (layer, batch) in self.ui.commands.iter_mut().zip(batches) {
            layer.upload(batch, commands)?;
        }
        Ok(())
    }
}

struct Snapshot<'a> {
    state: Option<&'a Frame>,
    formation: Option<FormationNotice>,
    tick: u32,
    fraction: f32,
    screen: [f32; 4],
    pending: Option<Result<(Option<Character>, &'a str)>>,
    art: &'a Art,
    font: &'a BitmapFont,
}

impl Snapshot<'_> {
    fn draw(&self, menu: Option<&MenuFrame>, motion: &mut Motion) -> Result<[Batch; 4]> {
        // Only a live frame can start a pass. Keep its program around for
        // the tail of an existing formation notice, never as a default UI.
        let program = match (self.state, self.formation) {
            (Some(_), _) => menu.and_then(|m| Some((m.paint.clone()?, m.ui.clone()))),
            (None, Some(_)) => motion.paint.clone(),
            (None, None) => None,
        };
        let Some((program, ui)) = program else {
            *motion = Motion::default();
            return Ok(Default::default());
        };
        let mut canvas = Canvas {
            snapshot: self,
            batches: Default::default(),
            strings: TextStore::with_limit(65_536),
            glyphs: 0,
        };
        program.run(&ui, &mut canvas)?;
        motion.paint = (self.state.is_some()
            || canvas.batches.iter().any(|b| !b.indices.is_empty()))
        .then_some((program, ui));
        Ok(canvas.batches)
    }
}

struct Canvas<'a> {
    snapshot: &'a Snapshot<'a>,
    batches: [Batch; 4],
    strings: TextStore,
    glyphs: usize,
}

fn checked<const N: usize>(values: [f32; N]) -> Result<[f32; N]> {
    ensure!(
        values.iter().all(|v| v.abs() <= 8192.),
        "invalid battle drawing coordinates"
    );
    Ok(values)
}

fn gradient(batch: &mut Batch, bounds: [f32; 4], colors: [[f32; 4]; 4], skew: f32) {
    // The HUD consumes byte colors in reading order and doubles RGB.
    let [tl, tr, br, bl] = colors.map(|c| c.map(|v| (v * 255.).round() as u8));
    party::slanted_quad(batch, bounds, [0.5; 4], skew, [tl, tr, bl, br]);
}

impl Canvas<'_> {
    fn string(&mut self, value: &str) -> Result<i32> {
        self.strings.insert(value).map_err(anyhow::Error::msg)
    }
}

impl query::View for Canvas<'_> {
    fn frame(&mut self) -> Result<query::Frame> {
        let s = self.snapshot;
        Ok(query::Frame {
            tick: s.tick as i32,
            opacity: 255,
            battle: true,
            ..Default::default()
        })
    }
    fn battle_commands(&mut self) -> Result<query::BattleCommands> {
        let s = self.snapshot;
        query::BattleCommands::sample(s.state, s.formation, s.pending.is_some(), s.fraction)
            .map_err(anyhow::Error::msg)
    }
    fn battle_atlas(&mut self) -> Result<query::BattleAtlas> {
        let s = self.snapshot;
        let art = &s.art.commands;
        let cell = |uv: [u16; 4]| uv.map(i32::from);
        let mut icons = [[[0; 4]; 5]; 6];
        for (frames, source) in icons.iter_mut().zip(&art.icons) {
            for (dst, src) in frames.iter_mut().zip(source) {
                *dst = cell(*src);
            }
        }
        Ok(query::BattleAtlas {
            icons,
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
        let s = self.snapshot;
        let art = &s.art.commands;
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
            formation_default: self.string(&s.art.captions.formation_default)?,
            formation_reverse: self.string(&s.art.captions.formation_reverse)?,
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
        let s = self.snapshot;
        let actors = match &s.state.context("battle command closed")?.view {
            View::User(actors) | View::Ally(actors) => actors,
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
        let s = self.snapshot;
        let item = s.pending.as_ref().context("no pending item")?;
        let (face, name) = item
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
                bounds.unwrap_or(self.snapshot.screen),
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
        let atlas = &self.snapshot.art.commands.texture;
        ensure!(
            u >= 0
                && v >= 0
                && width > 0
                && height > 0
                && u as u32 + width as u32 <= atlas.width
                && v as u32 + height as u32 <= atlas.height,
            "sprite outside atlas"
        );
        let batch = &mut self.batches[1];
        let start = batch.positions.len();
        batch.quad(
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
            for point in &mut batch.positions[start..] {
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
                let font = self.snapshot.font;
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
                ensure!(self.glyphs <= 16_384, "battle glyph budget exceeded");
                let colors = [top, bottom].map(i32::to_be_bytes);
                match paint::art::font(font)? {
                    Font::Dialogue => label(
                        &mut self.batches[2],
                        self.snapshot.font,
                        value,
                        [x, y],
                        [w, h],
                        advance,
                        skew,
                        colors,
                    )?,
                    Font::Hud => text::italic(
                        &mut self.batches[3],
                        &self.snapshot.art.font,
                        value,
                        [x, y],
                        [w, h],
                        advance,
                        skew,
                        colors,
                    )?,
                }
                Ok(0)
            }
            _ => anyhow::bail!("unsupported battle paint operation {op:?}"),
        }
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "Glyph dimensions, spacing, slant, and color are independent drawing attributes."
)]
pub(super) fn label(
    batch: &mut Batch,
    font: &BitmapFont,
    text: &str,
    [mut x, y]: [f32; 2],
    [width, height]: [f32; 2],
    spacing: f32,
    skew: f32,
    [top, bottom]: [[u8; 4]; 2],
) -> Result<()> {
    for character in text.chars() {
        if character == ' ' {
            x += (spacing / 2.).trunc();
            continue;
        }
        let glyph = font
            .glyphs
            .get(&character)
            .context("missing battle command glyph")?;
        let [u, v, w, h] = glyph.rect.map(|v| v as f32);
        party::slanted_quad(
            batch,
            [x, y, x + width, y + height],
            [u, v, u + w, v + h],
            skew,
            [top, top, bottom, bottom],
        );
        x += if uses_proportional_advance(character) {
            (glyph.advance as f32 * spacing / font.line_height as f32).trunc()
        } else {
            spacing
        };
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use resonance_game::battle::command::{Command, ItemActor};
    use resonance_game::menu::script::{Catalog, External};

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
        assert_eq!(batch.colors, colors.map(hud_color));
        assert_eq!(batch.positions[0], [14.5 - 320., 220., 0.]);
        assert_eq!(batch.positions[2], [24. - 320., 204., 0.]);
    }

    fn snapshot<'a>(state: Option<&'a Frame>, art: &'a Art, font: &'a BitmapFont) -> Snapshot<'a> {
        Snapshot {
            state,
            art,
            font,
            tick: 0,
            fraction: 0.,
            screen: crate::Resolution::default().ui_rect(),
            pending: None,
            formation: None,
        }
    }

    #[test]
    #[ignore = "requires current cooked battle artwork; CPU menu composition only"]
    fn stock_battle_command_paint_draws_all_emblems() -> Result<()> {
        let art = fixtures::battle_art()?;
        let font = fixtures::dialogue_font()?;
        let [u, v, ..] = art.commands.background;
        let mut state = strip_state()?;
        state.controller = resonance_battle::ControllerPort::Three;
        state.connected = [false, true, true, false];
        let paint = include_str!("../../../../scripts/menu/paint/battle.sym")
            .replace("const Left: i32 = 152;", "const Left: i32 = 180;");
        let shifted = crate::battle::menu_script::fixture("scripts/menu/paint/battle.sym", &paint)?;
        let open = |catalog| {
            External::open_battle(catalog, &state, default()).map(|s| s.frame().unwrap().clone())
        };
        let mut menu = open(Catalog::stock()?)?;
        let mut shifted = open(shifted)?;
        for command in Command::ALL {
            menu.ui
                .set_encounter("menu::battle_state::selected", command as i32);
            shifted.ui.clone_from(&menu.ui);
            state.escape_requested = command == Command::Escape;
            let frame = snapshot(Some(&state), &art, &font);
            let stock = frame.draw(Some(&menu), &mut Motion::default())?;
            let moved = frame.draw(Some(&shifted), &mut Motion::default())?;
            let sprites = &stock[1];
            assert_eq!(sprites.uv, moved[1].uv);
            let backgrounds = (0..sprites.positions.len())
                .step_by(4)
                .filter(|&i| {
                    let width = sprites.positions[i + 1][0] - sprites.positions[i][0];
                    sprites.uv[i] == [u as f32, v as f32] && (width == 48. || width == 64.)
                })
                .collect::<Vec<_>>();
            assert_eq!(backgrounds.len(), Command::ALL.len());
            // The expanded button is submitted last so that it overlaps
            // both neighbors. Changing the paint source moves the button.
            let i = *backgrounds.last().unwrap();
            let x = 144. + 56. * f32::from(command.index()) - 320.;
            assert_eq!(sprites.positions[i], [x, 120., 0.]);
            assert_eq!(sprites.positions[i + 2], [x + 64., 56., 0.]);
            assert_eq!(moved[1].positions[i], [x + 28., 120., 0.]);
            assert!(!stock[2].indices.is_empty() && !stock[3].indices.is_empty());
        }
        Ok(())
    }

    fn strip_state() -> Result<Frame> {
        Ok(Frame {
            actor: resonance_battle::ActorId::from_index(0)?,
            enabled: u8::MAX,
            controller: resonance_battle::ControllerPort::One,
            connected: [true, false, false, false],
            view: View::Strip,
            escape_requested: false,
        })
    }

    fn advance(screen: &mut External, step: i8, ticks: usize) -> Result<()> {
        let input = resonance_game::battle::command::Input { step, ..default() };
        for _ in 0..ticks {
            screen.advance_battle(input)?;
        }
        Ok(())
    }

    #[test]
    fn cursor_anchor_keeps_the_previous_selection_until_the_next_move() -> Result<()> {
        let mut screen =
            External::open_battle(Catalog::stock()?, &strip_state()?, Default::default())?;
        for (previous, age) in [(0, 10), (1, 1)] {
            advance(&mut screen, 1, 1)?;
            advance(&mut screen, 0, age)?;
            let frame = screen.frame().unwrap();
            assert_eq!(frame.value("menu::battle_state::previous"), Some(previous));
            assert_eq!(
                frame.value("menu::battle_state::trail_age"),
                Some(age as i32)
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
        let mut frame = strip_state()?;
        let screen = External::open_battle(Catalog::stock()?, &frame, default())?;
        let menu = screen.frame().unwrap();
        let mut ui = menu.ui.clone();
        frame.view = View::Ally(Vec::new());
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
        let mut state = strip_state()?;
        let mut screen = External::open_battle(Catalog::stock()?, &state, Default::default())?;
        let menu = screen.frame();
        let mut motion = Motion::default();
        let visible = snapshot(Some(&state), &art, &font).draw(menu, &mut motion)?;
        let between = Snapshot {
            fraction: 0.5,
            ..snapshot(Some(&state), &art, &font)
        }
        .draw(menu, &mut motion)?;
        assert_ne!(between[1].positions, visible[1].positions);
        assert_eq!(between[1].uv, visible[1].uv);
        state.view = View::Editor(resonance_game::menu::Page::Strategy);
        let submenu = snapshot(Some(&state), &art, &font).draw(menu, &mut motion)?;
        assert!(
            visible == submenu,
            "translucent editors keep the command strip"
        );
        state.view = View::Strip;
        state.enabled &= !Command::Tech.mask();
        let disabled = snapshot(Some(&state), &art, &font).draw(menu, &mut motion)?;
        assert_eq!(disabled[1].positions.len(), visible[1].positions.len() + 4);

        state.enabled = u8::MAX;
        advance(&mut screen, 1, 1)?;
        let menu = screen.frame();
        let mut frame = snapshot(Some(&state), &art, &font);
        frame.tick = 20;
        frame.draw(menu, &mut motion)?;
        advance(&mut screen, 0, 10)?;
        let menu = screen.frame();
        frame.tick = 30;
        frame.fraction = 0.5;
        let trail = frame.draw(menu, &mut motion)?;
        // Eight fading copies precede the shadow and the idle pointer.
        let first = trail[1].positions.len() - 10 * 4;
        assert_eq!(trail[1].positions[first], [188. - 320., 240. - 172., 0.]);
        assert_eq!(trail[1].colors[first][3], 140. / 255.);
        assert_eq!(trail[1].colors[first + 28][3], 28. / 255.);
        advance(&mut screen, 0, 18)?;
        let menu = screen.frame();
        frame.tick = 48;
        let settled = frame.draw(menu, &mut motion)?;
        assert_eq!(settled[1].positions.len() + 32, trail[1].positions.len());

        advance(&mut screen, 1, 3)?;
        let menu = screen.frame();
        let mut items = snapshot(Some(&state), &art, &font);
        items.tick = 49;
        items.pending = Some(Ok((Some(Character::Lloyd), "Apple Gel")));
        let pending = items.draw(menu, &mut motion)?;
        assert_eq!(pending[0].positions.len(), 4);
        assert_eq!(
            pending[0].colors,
            [hud_color(art.commands.pending_item_color); 4]
        );
        for (eligible, palette) in [(false, 1), (true, 0)] {
            state.view = View::Ally(vec![
                ItemActor {
                    actor: state.actor,
                    name: "Lloyd".into(),
                    eligible,
                };
                3
            ]);
            let mut actor = snapshot(Some(&state), &art, &font);
            actor.tick = 50;
            actor.pending = Some(Err(anyhow::anyhow!(
                "actor selection should not query pending item"
            )));
            let selected = actor.draw(menu, &mut motion)?;
            let [tl, tr, bl, br] = art.commands.selector_plate_colors.map(hud_color);
            assert_eq!(selected[0].colors, [tl, tr, br, bl]);
            // The target caption follows its shadow. Eligibility changes its palette.
            let role = &art.commands.selector_labels[1];
            let start = role.chars().filter(|&ch| ch != ' ').count() * 4;
            let [top, bottom] = art.commands.selector_colors[palette].map(hud_color);
            assert_eq!(
                selected[3].colors[start..start + 4],
                [top, top, bottom, bottom]
            );
            assert!(selected[2] != pending[2]);
            assert!(selected[3].positions.len() > pending[3].positions.len());
        }
        state.view = View::TechTarget { target: None };
        let hidden = snapshot(Some(&state), &art, &font).draw(menu, &mut motion)?;
        assert!(hidden.iter().all(|b| b.indices.is_empty()));
        for reversed in [false, true] {
            let notice = Snapshot {
                formation: Some(FormationNotice {
                    reversed,
                    age: 30,
                    remaining: 30,
                }),
                ..snapshot(None, &art, &font)
            }
            .draw(None, &mut motion)?;
            assert_eq!(notice[0].positions.len(), 12);
            assert!(notice[1].indices.is_empty() && notice[2].indices.is_empty());
            assert!(!notice[3].indices.is_empty());
        }
        let closed = snapshot(None, &art, &font).draw(None, &mut motion)?;
        assert!(closed.iter().all(|b| b.indices.is_empty()));
        assert!(motion.paint.is_none());
        Ok(())
    }
}
