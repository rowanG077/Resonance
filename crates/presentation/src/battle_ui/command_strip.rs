//! Battle command emblems and selectors on one packed sprite atlas.
use super::*;
use resonance_content::battle_ui::CommandArt;
use resonance_game::battle::command::{Command, FormationNotice, Frame, View};

const FIRST_BUTTON: f32 = 152.;
const BUTTON_PITCH: f32 = 56.;
const BUTTON_TOP: f32 = 128.;
const BUTTON_SIZE: f32 = 48.;
const SELECTED_INSET: f32 = 8.;
const WHITE: [u8; 4] = [128, 128, 128, 255];

#[derive(Default)]
pub(super) struct Motion {
    selected: Option<Command>,
    since: u32,
    trail: CursorTrail,
}

#[derive(Clone, Copy, Default)]
struct Phase {
    tick: u32,
    fraction: f32,
}

impl Phase {
    fn sample(self, value: impl Fn(u32) -> f32) -> f32 {
        let from = value(self.tick);
        if self.fraction == 0. {
            from
        } else {
            from.lerp(value(self.tick.wrapping_add(1)), self.fraction)
        }
    }

    fn bob(self, amplitude: f32, step: u32, offset: u32, wave: fn(u32) -> f32) -> f32 {
        self.sample(|tick| (amplitude * wave(tick.wrapping_mul(step).wrapping_add(offset))).trunc())
    }
}

/// Movement leaves a fading trail between selection anchors; idle bobbing does not.
#[derive(Default)]
struct CursorTrail {
    anchor: Option<[i32; 2]>,
    previous: [i32; 2],
    since: u32,
}

impl CursorTrail {
    fn sample(&mut self, time: Phase, position: [i32; 2]) -> impl Iterator<Item = ([i32; 2], u8)> {
        const COPIES: i32 = 8;
        const OPACITY: u32 = 224;
        const COPY_FADE: u32 = 16;
        const TICK_FADE: u32 = 8;
        if self.anchor.is_none() {
            self.previous = position;
        }
        let anchor = self.anchor.get_or_insert(position);
        if *anchor != position {
            self.previous = *anchor;
            *anchor = position;
            self.since = time.tick;
        }
        let moving = self.previous != position;
        let age =
            time.tick.wrapping_sub(self.since).min(OPACITY / TICK_FADE) as f32 + time.fraction;
        let step: [i32; 2] =
            std::array::from_fn(|axis| (self.previous[axis] - position[axis]) / COPIES);
        (0..COPIES).filter_map(move |copy| {
            let opacity =
                ((OPACITY - copy as u32 * COPY_FADE) as f32 - age * TICK_FADE as f32).round() as u8;
            (moving && opacity != 0).then(|| {
                (
                    std::array::from_fn(|axis| position[axis] + copy * step[axis]),
                    opacity,
                )
            })
        })
    }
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
        reason = "The formation notice can remain visible after the command frame closes."
    )]
    pub fn render_commands(
        &mut self,
        state: Option<&Frame>,
        formation: Option<FormationNotice>,
        time: HudTime,
        pending: Option<resonance_battle::item::Release>,
        characters: &[resonance_content::characters::Key],
        commands: &mut Commands,
    ) -> Result<()> {
        let characters_catalogue = self
            .session
            .catalogue::<resonance_content::characters::Entry>()?;
        let menu_data = &self.menu_data;
        let pending = pending
            .filter(|_| {
                state.is_some_and(|state| {
                    state.selected == Command::Items && matches!(state.view, View::Strip)
                })
            })
            .map(|release| -> Result<_> {
                let character = characters
                    .get(release.user.index())
                    .context("pending item user has no prepared character")?;
                Ok((
                    characters_catalogue.get(character)?.native_role,
                    menu_data.item_ui_text(release.item)?.name.as_str(),
                ))
            })
            .transpose()?;
        let mut batches = draw(
            state,
            Phase {
                tick: time.tick,
                fraction: time.visit,
            },
            pending,
            &self.art,
            &self.font,
            &mut self.command_motion,
        )?;
        if let Some(notice) = formation {
            draw_formation_notice(&mut batches, &self.art.font, notice)?;
        }
        for (layer, batch) in self.ui.commands.iter_mut().zip(batches) {
            layer.upload(batch, commands)?;
        }
        Ok(())
    }
}

fn draw_formation_notice(
    batches: &mut [Batch; 4],
    font: &BitmapFont,
    notice: FormationNotice,
) -> Result<()> {
    let alpha = notice.opacity;
    let (caption, backdrop) = if notice.reversed {
        ("FORMATION REVERSE", [32, 32, 96, alpha / 2])
    } else {
        ("FORMATION DEFAULT", [32, 96, 32, alpha / 2])
    };
    let clear = [backdrop[0], backdrop[1], backdrop[2], 0];
    for (top, bottom, colors) in [
        (372., 376., [clear, clear, backdrop, backdrop]),
        (376., 388., [backdrop; 4]),
        (388., 392., [backdrop, backdrop, clear, clear]),
    ] {
        party::slanted_quad(
            &mut batches[0],
            [0., top, 640., bottom],
            [0.5; 4],
            0.,
            colors,
        );
    }
    for (position, colors) in [
        ([138., 372.], [[0, 0, 0, alpha / 2]; 2]),
        ([136., 370.], [[64, 64, 128, alpha], [128, 128, 48, alpha]]),
    ] {
        text::italic(
            &mut batches[3],
            font,
            caption,
            position,
            [14., 18.],
            13.,
            0.,
            colors,
        )?;
    }
    Ok(())
}

fn sine(degrees: u32) -> f32 {
    ((degrees % 360) as f32).to_radians().sin()
}
fn half_sine(degrees: u32) -> f32 {
    sine(degrees % 180)
}
fn button_center(command: usize) -> f32 {
    FIRST_BUTTON + BUTTON_PITCH * command as f32 + BUTTON_SIZE / 2.
}

fn sprite(batch: &mut Batch, [x, y, w, h]: [f32; 4], [u, v, uw, vh]: [u16; 4], color: [u8; 4]) {
    batch.quad(
        [x, y, x + w, y + h],
        [u as f32, v as f32, (u + uw) as f32, (v + vh) as f32],
        hud_color(color),
    );
}

fn emblem(
    batch: &mut Batch,
    art: &CommandArt,
    command: Command,
    selected: bool,
    enabled: bool,
    phase: Phase,
    time: Phase,
) {
    let inset = if selected { SELECTED_INSET } else { 0. };
    let x = FIRST_BUTTON + BUTTON_PITCH * f32::from(command.index()) - inset;
    let y = BUTTON_TOP - inset;
    let size = BUTTON_SIZE + 2. * inset;
    sprite(
        batch,
        [x, y, size + 4., size + 4.],
        art.shadow,
        art.shadow_color,
    );
    sprite(batch, [x, y, size, size], art.background, WHITE);
    let motion = &art.motion;
    let phase = if selected && enabled {
        phase
    } else {
        Phase::default()
    };
    let shade = if selected {
        motion.selected_shade[0]
            + motion.selected_shade[1] * time.sample(|tick| sine(tick.wrapping_mul(16)))
    } else {
        128.
    } as u8;
    let icons = &art.icons[usize::from(command.index())];
    let count = match command {
        Command::Unison => 3,
        Command::Escape => 2,
        _ => icons.len(),
    };
    for part in 0..count {
        let mut at = [x, y];
        let mut transform = None;
        let mut frame = if command == Command::Escape { 0 } else { part };
        match command {
            Command::Tech if selected => {
                if part == 0 {
                    transform = Some(((phase.tick as f32 + phase.fraction) * 8., [0., 0.]));
                } else {
                    at[1] += phase.bob(motion.bob, 6, if part == 1 { 180 } else { 0 }, sine);
                }
            }
            Command::Unison if selected => {
                if part < 2 {
                    at[1] -= phase.bob(motion.bob, 6, 0, half_sine);
                } else {
                    frame += (time.tick / 6 % 3) as usize;
                }
            }
            Command::Strategy => {
                if part == 3 && (!selected || ((phase.tick + 30) / 18) & 1 != 0) {
                    continue;
                }
                if selected && part == 0 {
                    at[0] -= 5.;
                    transform = Some((
                        motion.strategy_rotation * phase.sample(|phase| sine(phase * 10)),
                        [2., 2.],
                    ));
                }
                if selected && part == 2 {
                    at[1] += phase.bob(motion.small_bob, 8, 0, sine);
                }
            }
            Command::Equipment if selected => {
                at[1] += phase.bob(motion.lift, 6, if part == 1 { 90 } else { 0 }, half_sine);
            }
            Command::Items if selected => match part {
                0 => at[1] += phase.bob(motion.lift, 6, 0, half_sine),
                1 => {
                    at[0] += 12.;
                    at[1] += 24.;
                    transform = Some((
                        motion.label_bob * phase.sample(|phase| sine(phase * 5)),
                        [-14., -24.],
                    ));
                }
                _ => {
                    at[0] -= 10.;
                    at[1] += 16. + phase.bob(motion.small_bob, 3, 0, sine);
                    transform = Some((
                        motion.item_sway * phase.sample(|phase| sine(phase * 6)),
                        [8., -16.],
                    ));
                }
            },
            Command::Escape => {
                at[1] -= 8.;
                let rotation = if selected {
                    motion.escape_rotation
                        * phase.sample(|phase| sine(phase * 8 + part as u32 * 180))
                } else {
                    0.
                };
                transform = Some((rotation, [0., 8.]));
            }
            _ => {}
        }
        sprite(
            batch,
            [at[0], at[1], size, size],
            icons[frame],
            [shade, shade, shade, 255],
        );
        if let Some((rotation, pivot)) = transform {
            let center = [at[0] + size / 2. - 320., 240. - at[1] - size / 2.];
            let (sin, cos) = rotation.to_radians().sin_cos();
            let tilt = motion.tilt.to_radians().cos();
            for point in batch.positions.iter_mut().rev().take(4) {
                let x = point[0] - center[0] + pivot[0];
                let y = center[1] - point[1] + pivot[1];
                point[0] = center[0] + tilt * (cos * x - sin * y);
                point[1] = center[1] - sin * x - cos * y;
            }
        }
    }
    if !enabled {
        sprite(batch, [x, y, size, size], art.disabled, WHITE);
    }
}

fn nameplate(
    batch: &mut Batch,
    art: &CommandArt,
    center: f32,
    width: f32,
    offset: f32,
    color: [u8; 4],
) {
    // Caps enclose 24-pixel cells; the middle pair carries the downward pointer.
    let cells = (width / 24.).floor() as usize + 1;
    let left =
        center - 40. - offset - cells.saturating_sub(2) as f32 * 12. - (24. - width % 24.) / 2.;
    let y = 80. - offset;
    let [u, v, _, _] = art.plate;
    sprite(batch, [left, y, 16., 40.], [u, v, 16, 40], color);
    let mut x = left + 16.;
    for cell in 0..cells * 2 {
        let middle = cells;
        let source = if cell + 1 == middle {
            28
        } else if cell == middle {
            40
        } else {
            16
        };
        sprite(batch, [x, y, 12., 40.], [u + source, v, 12, 40], color);
        x += 12.;
    }
    sprite(batch, [x, y, 16., 40.], [u + 64, v, 16, 40], color);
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
    color: [u8; 4],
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
            [color; 4],
        );
        x += if resonance_content::font::is_single_byte(character) {
            (glyph.advance as f32 * spacing / font.line_height as f32).trunc()
        } else {
            spacing
        };
    }
    Ok(())
}

fn draw(
    state: Option<&Frame>,
    time: Phase,
    pending: Option<(Option<Character>, &str)>,
    art: &Art,
    font: &BitmapFont,
    motion: &mut Motion,
) -> Result<[Batch; 4]> {
    let mut panels = Batch::default();
    let mut sprites = Batch::default();
    let mut labels = Batch::default();
    let mut numbers = Batch::default();
    // Submenus are translucent and keep the command strip underneath them.
    let Some(state) =
        state.filter(|s| !matches!(s.view, View::Enemy { .. } | View::TechTarget { .. }))
    else {
        *motion = Default::default();
        return Ok([panels, sprites, labels, numbers]);
    };
    let selected = usize::from(state.selected.index());
    if motion.selected != Some(state.selected) {
        motion.selected = Some(state.selected);
        motion.since = time.tick;
    }
    let phase = Phase {
        tick: time.tick.wrapping_sub(motion.since) % 360,
        ..time
    };
    let a = &art.commands;
    // Selected artwork overlaps its neighbors and is therefore submitted last.
    for command in Command::ALL
        .into_iter()
        .filter(|&command| command != state.selected)
        .chain([state.selected])
    {
        emblem(
            &mut sprites,
            a,
            command,
            command == state.selected,
            state.enabled & command.mask() != 0,
            phase,
            time,
        );
    }
    let name = if state.selected == Command::Escape && state.escape_requested {
        &a.cancel_escape
    } else {
        &a.names[selected]
    };
    let width = name
        .chars()
        .map(|c| font.glyphs[&c].advance as f32 * 24. / font.line_height as f32)
        .sum::<f32>();
    let center = button_center(selected);
    nameplate(&mut sprites, a, center, width, -4., a.shadow_color);
    nameplate(&mut sprites, a, center, width, 0., WHITE);
    let cells = (width / 24.).floor() + 1.;
    label(
        &mut labels,
        font,
        name,
        [
            center - cells * 12.,
            76. - time.bob(a.motion.label_bob, 6, 0, half_sine),
        ],
        [22., 32.],
        24.,
        0.,
        a.text_color,
    )?;
    let mut cursor = [center - 44., 172.];
    if let View::User(selection) | View::Ally(selection) = &state.view {
        ensure!(selection.slot < 4, "invalid item selector slot");
        sprite(
            &mut sprites,
            [cursor[0], cursor[1], 32., 32.],
            a.cursor,
            [128, 128, 128, 128],
        );
        let [left, top, _, _] = party::card_rect(usize::from(selection.slot));
        cursor = [left - 20., top + 44.];
        if !selection.eligible {
            sprite(&mut sprites, [left, top, 64., 64.], a.disabled, WHITE);
        }
        party::slanted_quad(
            &mut panels,
            [left + 8., 388., left + 104., 406.],
            [0.5; 4],
            0.,
            a.selector_plate_colors,
        );
        let units = selection
            .name
            .chars()
            .map(|c| {
                if resonance_content::font::is_single_byte(c) {
                    1
                } else {
                    2
                }
            })
            .sum::<usize>()
            / 2;
        let position = [
            left + 52. - (14. * units as f32 + 4.) / 2.,
            380. - time.bob(a.motion.selector_bob, 8, 0, half_sine),
        ];
        for (offset, color) in [(2., a.shadow_color), (0., a.text_color)] {
            label(
                &mut labels,
                font,
                &selection.name,
                [position[0] + offset, position[1] + offset],
                [16., 24.],
                16.,
                2.,
                color,
            )?;
        }
        let role = &a.selector_labels[usize::from(matches!(state.view, View::Ally(_)))];
        for (offset, colors) in [
            (2., [a.shadow_color; 2]),
            (0., a.selector_colors[usize::from(!selection.eligible)]),
        ] {
            text::italic(
                &mut numbers,
                &art.font,
                role,
                [left + 20. + offset, 454. + offset],
                [16., 16.],
                13.,
                0.,
                colors,
            )?;
        }
    }
    for ([x, y], alpha) in motion.trail.sample(time, cursor.map(|v| v as i32)) {
        sprite(
            &mut sprites,
            [x as f32, y as f32, 32., 32.],
            a.cursor,
            [128, 128, 128, alpha],
        );
    }
    let bob = time.bob(a.motion.cursor_bob, 8, 0, half_sine);
    cursor[0] += bob;
    cursor[1] -= bob;
    sprite(
        &mut sprites,
        [cursor[0] + 4., cursor[1] + 4., 32., 32.],
        a.cursor_shadow,
        a.shadow_color,
    );
    sprite(
        &mut sprites,
        [cursor[0], cursor[1], 32., 32.],
        a.cursor,
        WHITE,
    );
    let player = a
        .player_format
        .replacen("%d", &(state.controller.index() + 1).to_string(), 1);
    for (offset, colors) in [(2., [a.shadow_color; 2]), (0., a.player_colors)] {
        text::italic(
            &mut numbers,
            &art.font,
            &player,
            [center - 14. + offset, 184. + offset],
            [20., 20.],
            18.,
            2.,
            colors,
        )?;
    }
    if let Some((character, name)) = pending {
        let face = character
            .map(|character| {
                a.faces
                    .get(character.index())
                    .copied()
                    .context("pending item character is missing")
            })
            .transpose()?;
        let width = name.chars().count() as f32 * 9.;
        let x = 405. - width / 2.;
        panels.quad(
            [x - 34., 210., x + width + 2., 230.],
            [0.5; 4],
            hud_color(a.pending_item_color),
        );
        if let Some(face) = face {
            sprite(&mut sprites, [x - 32., 204., 32., 32.], face, WHITE);
        }
        for (offset, color) in [(2., a.shadow_color), (0., a.text_color)] {
            label(
                &mut labels,
                font,
                name,
                [x + offset, 208. + offset],
                [18., 24.],
                18.,
                0.,
                color,
            )?;
        }
    }
    Ok([panels, sprites, labels, numbers])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn battle_cursor_keeps_its_movement_trail_after_ten_updates() {
        let mut trail = CursorTrail::default();
        let time = |tick| Phase { tick, fraction: 0. };
        assert_eq!(trail.sample(time(10), [132, 172]).count(), 0);
        assert_eq!(trail.sample(time(20), [188, 172]).count(), 8);
        let settled = trail.sample(time(30), [188, 172]).collect::<Vec<_>>();
        assert_eq!(settled.first(), Some(&([188, 172], 144)));
        let halfway = Phase {
            fraction: 0.5,
            ..time(30)
        };
        assert_eq!(
            trail.sample(halfway, [188, 172]).next(),
            Some(([188, 172], 140))
        );
        assert_eq!(settled.last(), Some(&([139, 172], 32)));
        assert_eq!(
            trail.sample(time(30), [188, 172]).collect::<Vec<_>>(),
            settled
        );
        assert_eq!(trail.sample(time(48), [188, 172]).count(), 0);
        assert_eq!(trail.sample(time(60), [244, 172]).count(), 8);
    }

    #[test]
    #[ignore = "requires current cooked battle artwork; CPU command drawing only"]
    fn command_emblems_selection_and_disabled_overlay_use_prepared_art() -> Result<()> {
        let art = fixtures::battle_art()?;
        let font = fixtures::dialogue_font()?;
        let mut state = Frame {
            actor: resonance_battle::ActorId::from_index(0)?,
            selected: Command::Tech,
            enabled: u8::MAX,
            controller: resonance_battle::ControllerPort::One,
            connected: [true, false, false, false],
            view: View::Strip,
            escape_requested: false,
        };
        for reversed in [false, true] {
            let mut batches = std::array::from_fn(|_| Batch::default());
            draw_formation_notice(
                &mut batches,
                &art.font,
                FormationNotice {
                    reversed,
                    opacity: 255,
                },
            )?;
            assert!(!batches[0].indices.is_empty());
            assert!(!batches[3].indices.is_empty());
        }
        let mut motion = Motion::default();
        let mut sample = |state: Option<&Frame>, time, pending| {
            draw(state, time, pending, &art, &font, &mut motion)
        };
        let start = Phase::default();
        let visible = sample(Some(&state), start, None)?;
        let between = sample(
            Some(&state),
            Phase {
                fraction: 0.5,
                ..start
            },
            None,
        )?;
        assert_ne!(between[1].positions, visible[1].positions);
        assert_eq!(between[1].uv, visible[1].uv);
        assert!(!visible[1].indices.is_empty());
        state.view = View::Strategy(Default::default());
        let submenu = sample(Some(&state), start, None)?;
        assert!(
            visible == submenu,
            "translucent submenus keep the command strip beneath their panels"
        );
        state.view = View::Strip;
        state.enabled &= !Command::Tech.mask();
        let disabled = sample(Some(&state), start, None)?;
        assert_eq!(disabled[1].positions.len(), visible[1].positions.len() + 4);
        state.selected = Command::Items;
        let next = Phase { tick: 1, ..start };
        let items = sample(
            Some(&state),
            next,
            Some((Some(Character::Lloyd), "Apple Gel")),
        )?;
        assert!(items[2] != visible[2]);
        assert!(
            sample(None, next, None)?
                .iter()
                .all(|b| b.indices.is_empty())
        );
        Ok(())
    }
}
