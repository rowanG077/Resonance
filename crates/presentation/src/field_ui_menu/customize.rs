use super::*;
use resonance_content::menu_data::{
    ANTI_ALIASING_OPTION, AUDIO_LANGUAGE_OPTION, COMBINED_BATTLES_OPTION, DISPLAY_MODE_OPTION,
    EXPERIMENTAL_HIGH_FPS_OPTION, FLEXIBLE_BATTLE_PARTY_OPTION, GRAPHICS_BACKEND_OPTION,
    LEARN_BOTH_ARTE_PATHS_OPTION, LEARN_ELEMENTAL_ARTES_OPTION, RESOLUTION_OPTION,
    TEXT_LANGUAGE_OPTION, VSYNC_OPTION,
};
use resonance_content::options;
use resonance_game::menu::customize::{Customize, Focus, VISIBLE_OPTIONS};

const GROUP_WIDTH: f32 = 320.;
const COLOR_STEP: f32 = 16.;
const COLOR_CYCLE: f32 = 7. * GROUP_WIDTH;

fn color_center(state: &Customize) -> f32 {
    (state.color_group as f32 - f32::from(state.color_scroll.signum())) * GROUP_WIDTH
        + f32::from(state.color_scroll) * COLOR_STEP
}

pub(super) fn sample_color_center(from: &Customize, to: &Customize, alpha: f32) -> f32 {
    let center = color_center(from);
    let half = COLOR_CYCLE / 2.;
    let travel = (color_center(to) - center + half).rem_euclid(COLOR_CYCLE) - half;
    if travel.abs() == COLOR_STEP {
        center + travel * alpha
    } else {
        center
    }
}

impl Drawing<'_> {
    fn customize_choices(
        &mut self,
        labels: &[String],
        selected: usize,
        applied: Option<usize>,
    ) -> Result<[f32; 2]> {
        let visible = labels.len().min(VISIBLE_OPTIONS);
        let first = selected
            .saturating_sub(visible / 2)
            .min(labels.len() - visible);
        let height = (12. + visible as f32 * 26.).max(238.);
        // An opaque plane above the option text keeps both dropdowns readable,
        // including when the player's menu theme is transparent.
        self.plane = 2;
        let mut background = self.menu_color();
        background[3] = 255;
        self.quad_role(
            DrawRole::Background,
            FONT,
            [320., 60., 600., 60. + height],
            [0.5; 4],
            rgba(background),
        );
        self.plane = 3;
        self.framed([320., 60., 280., height], false)?;
        for (index, label) in labels.iter().enumerate().skip(first).take(visible) {
            let y = 66. + (index - first) as f32 * 26.;
            if index == selected {
                self.highlight([328., y, 264., 24.], 255);
            }
            self.fitted_text(
                label,
                [344., y],
                [20., 24.],
                244.,
                if Some(index) == applied { WHITE } else { GOLD },
            )?;
        }
        if first > 0 {
            self.scroll_arrow(SCROLL_UP, [580., 54.])?;
        }
        if first + visible < labels.len() {
            self.scroll_arrow(SCROLL_DOWN, [580., 60. + height - 4.])?;
        }
        Ok([330., 74. + (selected - first) as f32 * 26.])
    }

    fn keymap(&mut self, state: &Customize, data: &options::Document) -> Result<[f32; 2]> {
        use resonance_content::input::{Keymap, StandardAction as A};
        use resonance_game::menu::customize::VISIBLE_KEYMAP_ACTIONS;
        let label = |key: &str| menu_label(&data.labels, key);
        self.opacity = 255;
        self.offset = [0.; 2];
        self.heading(data.option_name(6))?;
        self.framed([16., 60., 604., 278.], true)?;
        let first = state.keymap_first();
        for (offset, action) in A::ALL
            .into_iter()
            .skip(first)
            .take(VISIBLE_KEYMAP_ACTIONS)
            .enumerate()
        {
            let y = 68. + offset as f32 * 28.;
            if action as usize == state.button {
                self.highlight([24., y, 588., 26.], 255);
            }
            self.fitted_text(
                label(action.label_key())?,
                [40., y + 3.],
                [14., 20.],
                280.,
                GOLD,
            )?;
            self.binding_icons(
                state.draft.keymap.get(action).iter(),
                "/",
                [336., y],
                28.,
                600.,
            )?;
        }
        if first > 0 {
            self.scroll_arrow(SCROLL_UP, [300., 54.])?;
        }
        if first + VISIBLE_KEYMAP_ACTIONS < A::ALL.len() {
            self.scroll_arrow(SCROLL_DOWN, [300., 326.])?;
        }
        self.framed([16., 344., 604., 84.], true)?;
        if let Some(capture) = &state.capture {
            self.fitted_text(
                label("keymap_capture")?,
                [28., 352.],
                [16., 20.],
                580.,
                GOLD,
            )?;
            self.binding_icons(capture.inputs(), "+", [28., 386.], 28., 600.)?;
        } else {
            let navigation = Keymap::default();
            for (action, key, x, right) in [
                (A::Confirm, "keymap_record", 28., 160.),
                (A::Alternate, "keymap_clear", 176., 302.),
                (A::Menu, "keymap_defaults", 320., 464.),
                (A::Cancel, "keymap_back", 484., 608.),
            ] {
                self.input_hint(&navigation, action, label(key)?, [x, 352.], right)?;
            }
            let message = state
                .binding_message
                .as_deref()
                .unwrap_or(label("keymap_select")?);
            for (line, text) in self
                .wrap_notice(message, 14., 576.)?
                .iter()
                .take(2)
                .enumerate()
            {
                self.text_size(text, [28., 384. + line as f32 * 20.], [14., 20.], WHITE)?;
            }
        }
        Ok([32., 76. + (state.button - first) as f32 * 28.])
    }
    pub(super) fn customize(&mut self, menu: &Menu) -> Result<[f32; 2]> {
        let state = &menu.customize;
        let data = &menu.customize_data()?.document;
        if state.focus == Focus::Controls {
            return self.keymap(state, data);
        }
        let settings = &state.draft;
        let count = state.option_count();
        let label = |key: &str| menu_label(&data.labels, key);
        let resolution_label = |size: [u32; 2]| -> Result<String> {
            let [w, h] = size;
            Ok(if state.native_resolution() == Some(size) {
                format!("{w} x {h} ({})", label("display_native")?)
            } else {
                format!("{w} x {h}")
            })
        };
        let fade = u32::from(state.transition.page_fade);
        let opacity = 255 - state.transition.page_fade;
        let left = -((fade * 612 / 256) as f32);
        let right = (fade * 236 / 256) as f32;
        let bottom = (fade * 140 / 256) as f32;
        self.opacity = opacity;
        self.offset = [0., -((fade * 76 / 256) as f32)];
        self.heading(menu_label(&self.spec.labels, "customize")?)?;
        self.offset = [right, 0.];
        self.frame([396., 16., 224., 32.])?;
        for (index, key) in ["cancel", "default"].into_iter().enumerate() {
            let x = 408. + index as f32 * 100.;
            if state.row == count && state.defaults == (index == 1) {
                self.highlight([x, 20., if index == 0 { 80. } else { 100. }, 24.], 255);
            }
            self.fitted_text(label(key)?, [x, 20.], [20., 24.], 98., WHITE)?;
        }
        self.offset = [left, 0.];
        self.framed([16., 60., 604., 238.], true)?;
        if state.row != count {
            let y = 62. + (state.row - state.first) as f32 * 26.;
            self.highlight(
                [
                    32.,
                    y,
                    self.text_width(data.option_name(state.option_id(state.row)), 20.)?
                        .min(276.),
                    24.,
                ],
                255,
            );
        }
        let rows = self
            .scroll
            .primary
            .rows(state.first, state.scroll, VISIBLE_OPTIONS, 1, 26);
        let starts = self.vertex_counts();
        for (index, row) in (rows.first..count).take(rows.count).enumerate() {
            let y = 62. + index as f32 * 26. - rows.offset;
            let row = state.option_id(row);
            self.fitted_text(data.option_name(row), [32., y], [20., 24.], 276., GOLD)?;
            let mut x = 320.;
            match row {
                0..=3 => {
                    let (count, selected) = match row {
                        0 => (10, settings.message_speed),
                        1 => (2, settings.battle_rank),
                        2 => (3, settings.window),
                        _ => (6, settings.background),
                    };
                    for value in 0..count {
                        let text = match row {
                            0 => value.to_string(),
                            1 => {
                                data.difficulties[options::DIFFICULTIES[usize::from(value)]].clone()
                            }
                            _ => char::from(b'A' + value).to_string(),
                        };
                        self.text(
                            &text,
                            [x, y],
                            20.,
                            if value == selected { WHITE } else { DISABLED },
                        )?;
                        x += if row == 1 {
                            self.text_width(&text, 20.)? + 20.
                        } else {
                            30.
                        };
                    }
                }
                4 | 5 => {
                    let phase = self.tick % 60;
                    let fade = if phase < 20 { phase * 512 / 20 } else { 0 };
                    let pulse = 255 - if fade >= 256 { 511 - fade } else { fade };
                    self.opacity = (u32::from(opacity) * pulse / 255) as u8;
                    self.text(
                        menu_label(
                            &data.labels,
                            match row {
                                4 => "color",
                                5 => "volume",
                                _ => unreachable!(),
                            },
                        )?,
                        [x, y],
                        24.,
                        6,
                    )?;
                    self.opacity = opacity;
                }
                GRAPHICS_BACKEND_OPTION => {
                    let backend = label(settings.graphics_backend.label_key())?;
                    let unavailable;
                    let text = if state.backend_choices().contains(&settings.graphics_backend) {
                        backend
                    } else {
                        unavailable = format!("{backend} ({})", label("backend_unavailable")?);
                        &unavailable
                    };
                    self.fitted_text(text, [x, y], [20., 24.], 292., WHITE)?;
                }
                ANTI_ALIASING_OPTION => {
                    self.fitted_text(
                        label(settings.anti_aliasing.label_key())?,
                        [x, y],
                        [20., 24.],
                        292.,
                        WHITE,
                    )?;
                }
                DISPLAY_MODE_OPTION => {
                    let mode = label(state.display_mode().label_key())?;
                    self.fitted_text(&format!("< {mode} >"), [x, y], [20., 24.], 292., WHITE)?;
                }
                TEXT_LANGUAGE_OPTION | AUDIO_LANGUAGE_OPTION => {
                    let (mut label, id) = if row == TEXT_LANGUAGE_OPTION {
                        (state.text_language_label(), &settings.text_language)
                    } else {
                        (state.audio_language_label(), &settings.audio_language)
                    };
                    // A font can map unsupported characters to its replacement
                    // glyph until the selected language's own font is loaded.
                    if !label.chars().all(|ch| self.font.covers(ch)) {
                        bevy::log::warn_once!(
                            "Cannot draw language name {label:?}. Showing the language ID."
                        );
                        label = id;
                    }
                    self.fitted_text(&format!("< {label} >"), [x, y], [20., 24.], 292., WHITE)?;
                }
                RESOLUTION_OPTION => {
                    self.fitted_text(
                        &resolution_label(settings.resolution)?,
                        [x, y],
                        [20., 24.],
                        292.,
                        WHITE,
                    )?;
                }
                6 => self.button(6, [x, y])?,
                7..=12
                | VSYNC_OPTION
                | EXPERIMENTAL_HIGH_FPS_OPTION
                | FLEXIBLE_BATTLE_PARTY_OPTION
                | COMBINED_BATTLES_OPTION
                | LEARN_ELEMENTAL_ARTES_OPTION
                | LEARN_BOTH_ARTE_PATHS_OPTION => {
                    let on = match row {
                        7 => settings.battle_voiceover,
                        8 => settings.event_voiceover,
                        9 => settings.skit_notifications,
                        10 => settings.movie_subtitles,
                        11 => settings.battle_auto_zoom,
                        12 => settings.rumble,
                        VSYNC_OPTION => settings.vsync,
                        EXPERIMENTAL_HIGH_FPS_OPTION => settings.experimental_high_fps,
                        FLEXIBLE_BATTLE_PARTY_OPTION => settings.flexible_battle_party,
                        COMBINED_BATTLES_OPTION => settings.combined_battles,
                        LEARN_ELEMENTAL_ARTES_OPTION => settings.learn_elemental_artes,
                        LEARN_BOTH_ARTE_PATHS_OPTION => settings.learn_both_arte_paths,
                        _ => unreachable!(),
                    };
                    for (index, key) in ["on", "off"].into_iter().enumerate() {
                        self.text(
                            menu_label(&data.labels, key)?,
                            [x + index as f32 * 60., y],
                            20.,
                            if on == (index == 0) { WHITE } else { DISABLED },
                        )?;
                    }
                }
                _ => unreachable!(),
            }
        }
        self.clip_rows(starts, [60., 294.]);
        if state.first > 0 {
            self.scroll_arrow(SCROLL_UP, [296., 52.])?;
        }
        if state.first + VISIBLE_OPTIONS < count {
            self.scroll_arrow(SCROLL_DOWN, [296., 282.])?;
        }

        self.offset = [0., bottom];
        let mut cursor = state.options_cursor();
        if matches!(state.row, 2..=4) {
            // Choose visible cards at the sampled position so a departing card
            // never shares a batch slot with the incoming card during a blend.
            let center = self
                .scroll
                .color_center
                .unwrap_or_else(|| color_center(state));
            for (index, color) in settings.colors.groups().into_iter().enumerate() {
                let mut x = 160. + index as f32 * GROUP_WIDTH - center;
                if x <= -COLOR_CYCLE / 2. {
                    x += COLOR_CYCLE;
                } else if x >= COLOR_CYCLE / 2. {
                    x -= COLOR_CYCLE;
                }
                if x + 312. < self.screen[0] || x > self.screen[2] {
                    continue;
                }
                if matches!(index, 4 | 5) {
                    self.shade([x + 4., 308., x + 312., 432.]);
                }
                self.colored_frame(
                    [x + 8., 308., 304., 124.],
                    false,
                    if index < 4 {
                        color
                    } else {
                        settings.colors.menu
                    },
                )?;
                let title = &data.color_groups[options::COLOR_GROUPS[index]];
                let width = self.text_width(title, 16.)?;
                let title_x = x + 8. + ((304. - width) / 2.).trunc();
                let active = state.focus == Focus::Colors && index == state.color_group;
                if active && state.component == 0 {
                    self.highlight([title_x, 309., width, 20.], 255);
                    cursor = [title_x, 316.];
                }
                self.text_size(title, [title_x, 308.], [16., 20.], GOLD)?;
                for (component, label) in ["R", "G", "B", "A"].into_iter().enumerate() {
                    let y = 332. + component as f32 * 24.;
                    if active && state.component == component + 1 {
                        self.highlight([x + 26., y, 278., 24.], 255);
                        cursor = [x + 26., y + 8.];
                    }
                    let mut tint = [0., 0., 0., 1.];
                    if component < 3 {
                        tint[component] = 1.;
                    } else {
                        tint = [0.5, 0.5, 0.5, 1.];
                    }
                    self.quad(
                        FONT,
                        [
                            x + 48.,
                            y + 8.5,
                            x + 48. + f32::from(color[component]),
                            y + 15.5,
                        ],
                        [0.5; 4],
                        tint,
                    );
                    self.text(label, [x + 26., y], 16., WHITE)?;
                    self.text(
                        &format!("{:3}", color[component]),
                        [x + 152., y],
                        16.,
                        WHITE,
                    )?;
                }
            }
        } else {
            self.colored_frame(
                [16., 308., 604., 124.],
                false,
                if state.row == 0 {
                    settings.colors.dialogue
                } else {
                    settings.colors.menu
                },
            )?;
            match state.row {
                0 => {
                    let text = data.option_description(0);
                    let speed = i32::from(settings.message_speed);
                    let shown = if speed == 0 {
                        255
                    } else {
                        usize::from(state.preview_shown)
                    };
                    let [mut x, mut y] = [32., 316.];
                    let mut index = 0;
                    for ch in text.chars() {
                        match ch {
                            '\n' => {
                                x = 32.;
                                y += 28.;
                            }
                            ' ' => x += 12.,
                            _ => {
                                // Keep the sliding text layer stable as the preview reveals glyphs.
                                self.opacity = if speed != 0 && index >= shown + 4 {
                                    0
                                } else if speed == 0 || index < shown {
                                    state.preview_opacity
                                } else {
                                    ((speed * 4
                                        - (speed - i32::from(state.preview_wait)
                                            + speed * (index - shown) as i32))
                                        * i32::from(state.preview_opacity)
                                        / (speed * 4)) as u8
                                };
                                let mut buffer = [0; 4];
                                let glyph = ch.encode_utf8(&mut buffer);
                                self.text(glyph, [x, y], 24., WHITE)?;
                                x += self.text_width(glyph, 24.)?;
                                index += 1;
                            }
                        }
                    }
                    self.opacity = opacity;
                }
                5 => {
                    for (channel, name) in options::VOLUME_CHANNELS.into_iter().enumerate() {
                        let label = &data.volume_channels[name];
                        let y = 310. + channel as f32 * 20.;
                        if state.focus == Focus::Volume && state.channel == channel {
                            let (x, width) = if channel < 5 {
                                (48., self.text_width(label, 16.)?)
                            } else {
                                (
                                    if settings.stereo { 368. } else { 480. },
                                    self.text_width(
                                        &data.labels
                                            [if settings.stereo { "stereo" } else { "mono" }],
                                        16.,
                                    )?,
                                )
                            };
                            self.highlight(
                                [x, y + if channel < 5 { 2. } else { 0. }, width, 18.],
                                255,
                            );
                            cursor = [
                                if channel < 5 {
                                    48.
                                } else if settings.stereo {
                                    320.
                                } else {
                                    432.
                                },
                                y + 2.,
                            ];
                        }
                        self.text_size(label, [48., y], [16., 18.], GOLD)?;
                        if channel < 5 {
                            let value = settings.volumes.channels()[channel];
                            self.quad(
                                FONT,
                                [367., y + 4.5, 496., y + 13.5],
                                [0.5; 4],
                                [0., 0., 0., 1.],
                            );
                            self.quad(
                                FONT,
                                [368., y + 5.5, 368. + f32::from(value), y + 12.5],
                                [0.5; 4],
                                [0.5, 0.5, 0.5, 1.],
                            );
                            self.text_size(&format!("{value:3}"), [500., y], [16., 18.], WHITE)?;
                        } else {
                            for (key, x, active) in [
                                ("stereo", 368., settings.stereo),
                                ("mono", 480., !settings.stereo),
                            ] {
                                self.text_size(
                                    menu_label(&data.labels, key)?,
                                    [x, y],
                                    [16., 18.],
                                    if active { WHITE } else { DISABLED },
                                )?;
                            }
                        }
                    }
                }
                6 => {
                    self.fitted_text(data.option_name(6), [32., 316.], [24.; 2], 576., GOLD)?;
                    self.fitted_text(
                        data.option_description(6),
                        [32., 350.],
                        [18., 24.],
                        576.,
                        WHITE,
                    )?;
                }
                GRAPHICS_BACKEND_OPTION => {
                    let active = match state.active_backend {
                        Some(backend) => label(backend.label_key())?,
                        None => label("backend_unknown")?,
                    };
                    let status = label("backend_current")?.replace("%s", active);
                    let help = label(if state.backend_override {
                        "backend_override"
                    } else {
                        "backend_saved"
                    })?;
                    let text = format!(
                        "{status}\n{}\n{help}",
                        data.option_description(GRAPHICS_BACKEND_OPTION)
                    );
                    self.fitted_text(&text, [32., 316.], [18., 24.], 576., WHITE)?;
                }
                row if row == count => self.fitted_text(
                    menu_label(
                        &data.labels,
                        if state.defaults {
                            "default_help"
                        } else {
                            "cancel_help"
                        },
                    )?,
                    [32., 316.],
                    [20., 24.],
                    576.,
                    WHITE,
                )?,
                _ => self.fitted_text(
                    data.option_description(state.option_id(state.row)),
                    [32., 316.],
                    [20., 24.],
                    576.,
                    WHITE,
                )?,
            }
        }
        if matches!(state.focus, Focus::Colors | Focus::Volume | Focus::Controls) {
            cursor[1] += bottom;
        }
        self.offset = [0.; 2];
        self.opacity = 255;
        if let Focus::GraphicsBackend { choice } = state.focus {
            let choices = state.backend_choices();
            let selected = choices
                .iter()
                .position(|value| *value == choice)
                .unwrap_or(0);
            let applied = choices
                .iter()
                .position(|value| *value == settings.graphics_backend);
            let labels: Vec<_> = choices
                .iter()
                .map(|mode| label(mode.label_key()).map(str::to_owned))
                .collect::<Result<_>>()?;
            cursor = self.customize_choices(&labels, selected, applied)?;
        }
        if let Focus::AntiAliasing { choice } = state.focus {
            let choices = state.anti_aliasing_choices();
            let selected = choices
                .iter()
                .position(|value| *value == choice)
                .unwrap_or(0);
            let applied = choices
                .iter()
                .position(|value| *value == settings.anti_aliasing);
            let labels: Vec<_> = choices
                .iter()
                .map(|mode| label(mode.label_key()).map(str::to_owned))
                .collect::<Result<_>>()?;
            cursor = self.customize_choices(&labels, selected, applied)?;
        }
        if let Focus::Resolution { choice } = state.focus {
            let choices = state.resolution_choices();
            let selected = choices
                .iter()
                .position(|value| *value == choice)
                .unwrap_or(0);
            let applied = choices
                .iter()
                .position(|value| *value == settings.resolution);
            let labels: Vec<_> = choices
                .iter()
                .copied()
                .map(resolution_label)
                .collect::<Result<_>>()?;
            cursor = self.customize_choices(&labels, selected, applied)?;
        }
        if let Focus::DisplayConfirmation {
            keep,
            remaining_secs,
            ..
        } = state.focus
        {
            let question = data.confirmation("display")?;
            let mode = label(state.display_mode().label_key())?;
            let [w, h] = settings.resolution;
            let timeout = label("display_timeout")?.replace("%d", &remaining_secs.to_string());
            let text = format!("{question}\n{mode}  {w} x {h}\n{timeout}");
            cursor = self
                .popup_layout(
                    &self.wrap_notice(&text, 24., 600.)?.join("\n"),
                    Some(keep),
                    255,
                    None,
                    Some([label("display_keep")?, label("display_revert")?]),
                )?
                .context("display confirmation has no choices")?;
        }
        if let Focus::ForgetArtes { yes } = state.focus {
            cursor = self
                .popup(
                    data.confirmation(
                        state
                            .forget_confirmation_key()
                            .context("missing arte confirmation")?,
                    )?,
                    Some(yes),
                    255,
                )?
                .context("arte confirmation has no choices")?;
        }
        Ok(cursor)
    }
}

#[cfg(test)]
#[test]
#[ignore = "requires current menu artwork/options; CPU drawing only"]
fn named_options_render_every_editor_and_modded_confirmation() -> Result<()> {
    use super::test_support::Fixture;
    use resonance_content::localization::{Language, TextLanguage};
    use resonance_content::options::{self, Document};
    let fixture = Fixture::load()?;
    let mut doc: Document = fixture.files.json(options::PATH)?;
    doc.options.get_mut("combined_battles").unwrap().name = "Nearby Battles".into();
    doc.confirmations
        .insert("forget_artes".into(), "Forget both kinds?".into());
    let mut menu = Menu::title_customize(
        resonance_content::menu_data::CustomizeSettings {
            learn_elemental_artes: true,
            learn_both_arte_paths: true,
            ..doc.validated_defaults()?
        },
        doc,
    )?;
    let opening_text = |menu: &Menu| -> Result<Batch> {
        let mut draw = fixture.drawing(0);
        draw.customize(menu)?;
        Ok(draw.batches.remove(&(1, DrawRole::Text, FONT)).unwrap())
    };
    menu.customize.draft.message_speed = 1;
    let mut heading = opening_text(&menu)?;
    let start_y = heading.positions[0][1];
    menu.step(Default::default());
    let next = opening_text(&menu)?;
    heading.interpolate(&next, 0.5);
    assert!(
        next.positions[0][1] < heading.positions[0][1] && heading.positions[0][1] < start_y,
        "revealing a preview glyph held the sliding heading"
    );
    menu.customize.transition = Default::default();
    // A mod label may require a font that is only available after switching.
    menu.customize.set_languages(
        &[
            Language::English.into(),
            TextLanguage {
                id: "custom".into(),
                label: "🙂".into(),
            },
        ],
        &[
            Language::English.into(),
            TextLanguage {
                id: "japanese".into(),
                label: "Japanese".into(),
            },
        ],
    );
    menu.customize.draft.text_language = "custom".into();
    menu.customize.draft.audio_language = "japanese".into();
    for row in 0..menu.customize.option_count() {
        menu.customize.row = row;
        menu.customize.first = row.saturating_sub(8);
        fixture.drawing(0).customize(&menu)?;
    }
    for display_mode in resonance_content::menu_data::DisplayMode::ALL {
        menu.customize.row = DISPLAY_MODE_OPTION;
        menu.customize.first = DISPLAY_MODE_OPTION - 8;
        menu.customize.draft.display_mode = display_mode;
        fixture.drawing(0).customize(&menu)?;
    }
    for resolution in resonance_content::menu_data::DISPLAY_RESOLUTIONS {
        menu.customize.row = RESOLUTION_OPTION;
        menu.customize.first = RESOLUTION_OPTION - 8;
        menu.customize.draft.resolution = resolution;
        fixture.drawing(0).customize(&menu)?;
    }
    for anti_aliasing in resonance_content::menu_data::AntiAliasing::ALL {
        menu.customize.row = ANTI_ALIASING_OPTION;
        menu.customize.first = ANTI_ALIASING_OPTION - 8;
        menu.customize.draft.anti_aliasing = anti_aliasing;
        menu.customize.focus = Focus::AntiAliasing {
            choice: anti_aliasing,
        };
        let mut transparent = menu.customize.draft.clone();
        transparent.colors.menu[3] = 0;
        let mut drawing = fixture.drawing(0);
        drawing.preferences = Some(&transparent);
        drawing.customize(&menu)?;
        let backing = drawing
            .batches
            .get(&(2, DrawRole::Background, FONT))
            .context("AA dropdown needs a backing above the underlying options")?;
        assert!(backing.colors.iter().all(|color| color[3] == 1.));
        assert!(backing.uv.iter().all(|uv| *uv == [0.5; 2]));
        assert_eq!(backing.positions[0][0] + 320., 320.);
        assert_eq!(backing.positions[2][0] + 320., 600.);
        let top = (240. - backing.positions[0][1]) * 448. / 480.;
        let bottom = (240. - backing.positions[2][1]) * 448. / 480.;
        let height = (12.
            + menu
                .customize
                .anti_aliasing_choices()
                .len()
                .min(VISIBLE_OPTIONS) as f32
                * 26.)
            .max(238.);
        assert!((top - 60.).abs() < 0.001);
        assert!((bottom - (60. + height)).abs() < 0.001);
        assert!(
            DepthBand::Field.at(2, DrawRole::Background.depth())
                > DepthBand::Field.at(1, DrawRole::Text.depth())
        );
        assert!(drawing.batches.contains_key(&(3, DrawRole::Text, FONT)));
    }
    use resonance_content::menu_data::GraphicsBackend;
    let backends = [
        GraphicsBackend::Automatic,
        GraphicsBackend::Dx12,
        GraphicsBackend::Vulkan,
        GraphicsBackend::Metal,
    ];
    menu.customize
        .set_backend_choices(&backends, GraphicsBackend::Dx12, false);
    menu.customize.row = GRAPHICS_BACKEND_OPTION;
    menu.customize.first = GRAPHICS_BACKEND_OPTION - 8;
    for choice in backends {
        menu.customize.focus = Focus::GraphicsBackend { choice };
        fixture.drawing(0).customize(&menu)?;
    }
    menu.customize.row = RESOLUTION_OPTION;
    menu.customize.first = RESOLUTION_OPTION - 8;
    let native = [3024, 1964];
    let mut resolutions = resonance_content::menu_data::DISPLAY_RESOLUTIONS.to_vec();
    resolutions.push(native);
    menu.customize
        .set_resolution_choices(resolutions, Some(native));
    for choice in [[640, 480], native, [5120, 1440]] {
        menu.customize.focus = Focus::Resolution { choice };
        let mut drawing = fixture.drawing(0);
        let cursor = drawing.customize(&menu)?;
        assert!(
            (74. ..=282.).contains(&cursor[1]),
            "scroll the selected resolution into view"
        );
        let backing = &drawing.batches[&(2, DrawRole::Background, FONT)];
        assert!(backing.colors.iter().all(|color| color[3] == 1.));
        let top = (240. - backing.positions[0][1]) * 448. / 480.;
        let bottom = (240. - backing.positions[2][1]) * 448. / 480.;
        assert!((top - 60.).abs() < 0.001);
        assert!(
            (bottom - 306.).abs() < 0.001,
            "only nine choices fit in the dropdown"
        );
    }
    menu.customize.focus = Focus::Options;
    for window in 0..3 {
        for background in 0..6 {
            menu.customize.row = 3;
            menu.customize.first = 0;
            menu.customize.draft.window = window;
            menu.customize.draft.background = background;
            fixture.drawing(0).customize(&menu)?;
        }
    }
    menu.customize.row = 4;
    menu.customize.focus = Focus::Colors;
    for group in 0..7 {
        // Cover every card and component, both wraps and a card entering the viewport.
        let (phase, next_group, next_phase, dx) = match group {
            0 => (0, 6, -1, 8.),
            6 => (0, 0, 1, -8.),
            _ => (9, group, 10, -8.),
        };
        (menu.customize.color_group, menu.customize.color_scroll) = (group, phase);
        menu.customize.component = group % 5;
        let [x, y] = fixture.drawing(0).customize(&menu)?;
        let mut next = menu.clone();
        (next.customize.color_group, next.customize.color_scroll) = (next_group, next_phase);
        let mut draw = fixture.drawing(0);
        draw.scroll =
            ScrollMotion::between(Source::Title(Some(&menu)), Source::Title(Some(&next)), 0.5)
                .unwrap();
        assert_eq!(draw.customize(&menu)?, [x + dx, y]);
        if group == 2 {
            let mut future = fixture.drawing(0);
            future.scroll = draw.scroll;
            future.customize(&next)?;
            assert!(draw.batches == future.batches);
        }
    }
    menu.customize.row = 5;
    for channel in 0..6 {
        menu.customize.focus = Focus::Volume;
        menu.customize.channel = channel;
        fixture.drawing(0).customize(&menu)?;
    }
    menu.customize.row = 6;
    for button in 0..7 {
        menu.customize.focus = Focus::Controls;
        menu.customize.button = button;
        fixture.drawing(0).customize(&menu)?;
    }
    menu.customize.row = 13;
    menu.customize.first = 5;
    menu.customize.focus = Focus::Options;
    fixture.drawing(0).customize(&menu)?;
    menu.customize.draft.learn_elemental_artes = false;
    menu.customize.draft.learn_both_arte_paths = false;
    menu.customize.focus = Focus::ForgetArtes { yes: false };
    assert_eq!(
        menu.customize_data()?
            .document
            .confirmation(menu.customize.forget_confirmation_key().unwrap())?,
        "Forget both kinds?"
    );
    fixture.drawing(0).customize(&menu)?;
    Ok(())
}

#[cfg(test)]
#[test]
#[ignore = "requires locally cooked menus; keymap navigation, capture and CPU drawing"]
fn keymap_scrolls_all_actions_and_records_physical_controller_axes() -> Result<()> {
    use super::test_support::Fixture;
    use resonance_content::input::{AxisDirection, PhysicalInput, StandardAction};
    let fixture = Fixture::load()?;
    let document: resonance_content::options::Document =
        fixture.files.json(resonance_content::options::PATH)?;
    let mut menu = Menu::title_customize(Default::default(), document)?;
    menu.customize.transition = Default::default();
    menu.customize.focus = Focus::Controls;
    menu.customize.row = 6;
    for (row, _) in StandardAction::ALL.into_iter().enumerate() {
        menu.customize.button = row;
        let mut drawing = fixture.drawing(0);
        let cursor = drawing.customize(&menu)?;
        assert!((68. ..=308.).contains(&cursor[1]));
        assert!(
            drawing
                .batches
                .keys()
                .any(|key| key.2 == MaterialKey::InputIcons)
        );
    }
    menu.customize.button = StandardAction::Skit as usize;
    menu.customize.capture = Some(Default::default());
    menu.capture_physical(&Default::default());
    let axis = PhysicalInput::Axis(AxisDirection::RightUp);
    menu.capture_physical(&[axis.clone()].into());
    menu.capture_physical(&Default::default());
    assert!(
        menu.customize
            .draft
            .keymap
            .get(StandardAction::Skit)
            .contains(&axis)
    );
    assert!(
        menu.customize
            .draft
            .keymap
            .get(StandardAction::Skit)
            .contains(&PhysicalInput::Key("KeyZ".into()))
    );
    let before = menu.customize.draft.keymap.clone();
    menu.customize.capture = Some(Default::default());
    menu.capture_physical(&Default::default());
    menu.capture_physical(
        &[
            PhysicalInput::Key("KeyA".into()),
            PhysicalInput::Key("KeyB".into()),
        ]
        .into(),
    );
    menu.capture_physical(&Default::default());
    assert!(menu.notice.as_ref().unwrap().contains("Choose one"));
    assert!(menu.popup.is_some());
    assert_eq!(menu.customize.draft.keymap, before);
    fixture.drawing(0).customize(&menu)?;
    Ok(())
}

#[cfg(test)]
#[test]
#[ignore = "requires locally cooked menus; checks keymap geometry, navigation and published cursors"]
fn keymap_is_icon_only_bounded_and_keeps_its_window_and_single_cursor() -> Result<()> {
    use super::test_support::Fixture;
    use resonance_game::field::FieldInput;
    let fixture = Fixture::load()?;
    let document: resonance_content::options::Document =
        fixture.files.json(resonance_content::options::PATH)?;
    let mut menu = Menu::title_customize(Default::default(), document)?;
    menu.customize.transition = Default::default();
    menu.customize.focus = Focus::Controls;
    menu.customize.row = 6;
    let move_row = |menu: &mut Menu, y| {
        menu.step(FieldInput::default());
        menu.step(FieldInput {
            direction: [0., y],
            ..Default::default()
        });
    };
    for _ in 0..14 {
        move_row(&mut menu, -1.);
    }
    assert_eq!(menu.customize.button, 14);
    assert_eq!(menu.customize.button_first, 6);
    move_row(&mut menu, 1.);
    assert_eq!(menu.customize.button, 13);
    assert_eq!(
        menu.customize.button_first, 6,
        "moving within the window must not scroll it"
    );
    for _ in 0..7 {
        move_row(&mut menu, 1.);
    }
    assert_eq!(menu.customize.button, 6);
    assert_eq!(menu.customize.button_first, 6);
    move_row(&mut menu, 1.);
    assert_eq!(menu.customize.button_first, 5);

    for row in 0..resonance_content::input::StandardAction::ALL.len() {
        menu.customize.button = row;
        menu.customize.button_first = menu.customize.keymap_first();
        let mut draw = fixture.drawing(0);
        draw.customize(&menu)?;
        let slash = glyph_uv(fixture.font.glyphs[&'/'].rect);
        let dash = glyph_uv(fixture.font.glyphs[&'-'].rect);
        let z = glyph_uv(fixture.font.glyphs[&'Z'].rect);
        for ((_, role, material), batch) in &draw.batches {
            if !matches!(material, MaterialKey::Font | MaterialKey::InputIcons) {
                continue;
            }
            for (quad, uv) in batch
                .positions
                .as_chunks::<4>()
                .0
                .iter()
                .zip(batch.uv.as_chunks::<4>().0)
            {
                let x = quad[0][0] + 320.;
                let y = (240. - quad[0][1]) * 448. / 480.;
                if y >= 60.
                    && (*material == MaterialKey::InputIcons
                        || *role == DrawRole::Text && uv[0] != [0.5, 0.5])
                {
                    assert!(
                        quad.iter()
                            .all(|p| p[0] + 320. >= 20. && p[0] + 320. <= 612.),
                        "horizontal overflow at row {row}"
                    );
                    assert!(
                        quad.iter().all(|p| (240. - p[1]) * 448. / 480. <= 428.01),
                        "vertical overflow at row {row}"
                    );
                }
                if *material == MaterialKey::Font
                    && *role == DrawRole::Text
                    && x >= 330.
                    && (66. ..=320.).contains(&y)
                {
                    assert!(
                        [slash, dash, z].iter().any(|g| uv[0] == [g[0], g[1]]),
                        "binding rendered as prose at row {row}"
                    );
                }
            }
        }
    }
    menu.customize.button = 19;
    menu.customize.button_first = 11;
    let mut world = World::new();
    let mut art = fixture.artwork(&mut world)?;
    let mut queue = bevy::ecs::world::CommandQueue::default();
    art.render(
        Source::Title(Some(&menu)),
        &fixture.font,
        &fixture.dialogue,
        0,
        crate::Resolution::default(),
        None,
        &mut Commands::new(&mut queue, &world),
    )?;
    queue.apply(&mut world);
    let mut stream = crate::materials::GeometryFrame::default();
    let cursor_vertices: usize = art
        .layers
        .iter()
        .filter(|((_, role, _), layer)| *role == DrawRole::Cursor && layer.visible)
        .map(|(_, layer)| layer.geometry.append_to(&mut stream).len())
        .sum();
    assert_eq!(
        cursor_vertices, 12,
        "keymap must publish only one cursor and its shadow"
    );
    if let Ok(output) = std::env::var("RESONANCE_KEYMAP_PREVIEW") {
        let batches:Vec<_> = art.layers.iter().filter(|(_,l)| l.visible).map(|((plane,role,key),layer)| {
            let (batch,_) = layer.uploaded.as_ref().unwrap();
            let texture = match key {
                MaterialKey::Font=>fixture.font.texture.clone(),
                MaterialKey::Cursor=>fixture.dialogue.cursor.path.clone(),
                MaterialKey::InputIcons=>resonance_content::input_prompts::IMAGE_PATH.into(),
                MaterialKey::Texture(i)=>fixture.art.textures[i].path.clone(),
            };
            serde_json::json!({"plane":plane,"role":format!("{role:?}"),"texture":texture,"positions":batch.positions,"uv":batch.uv,"colors":batch.colors})
        }).collect();
        std::fs::write(output, serde_json::to_vec(&batches)?)?;
    }
    Ok(())
}
