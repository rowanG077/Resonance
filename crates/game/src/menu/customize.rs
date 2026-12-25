use super::*;
use resonance_content::localization::TextLanguage;
use resonance_content::menu_data::{
    ANTI_ALIASING_OPTION, AUDIO_LANGUAGE_OPTION, AntiAliasing, COMBINED_BATTLES_OPTION,
    CUSTOMIZE_OPTIONS, CustomizeSettings, DISPLAY_MODE_OPTION, DISPLAY_RESOLUTIONS, DisplayMode,
    EXPERIMENTAL_HIGH_FPS_OPTION, FLEXIBLE_BATTLE_PARTY_OPTION, GRAPHICS_BACKEND_OPTION,
    GraphicsBackend, LEARN_BOTH_ARTE_PATHS_OPTION, LEARN_ELEMENTAL_ARTES_OPTION, RESOLUTION_OPTION,
    TEXT_LANGUAGE_OPTION, VSYNC_OPTION,
};
use resonance_content::options;
use symphonia_constants::ServiceCue;

pub const VISIBLE_OPTIONS: usize = 9;
pub const VISIBLE_KEYMAP_ACTIONS: usize = 9;
pub const DISPLAY_CONFIRMATION_SECONDS: u8 = 15;

/// Display settings and the session override captured together for preview rollback.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct DisplayState {
    pub mode: DisplayMode,
    pub resolution: [u32; 2],
    pub mode_override: Option<DisplayMode>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum Focus {
    #[default]
    Options,
    AntiAliasing {
        choice: AntiAliasing,
    },
    GraphicsBackend {
        choice: GraphicsBackend,
    },
    Resolution {
        choice: [u32; 2],
    },
    DisplayConfirmation {
        previous: DisplayState,
        remaining_secs: u8,
        keep: bool,
        revision: u64,
    },
    Colors,
    Volume,
    Controls,
    ForgetArtes {
        yes: bool,
    },
}

#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct Customize {
    #[serde(flatten)]
    pub transition: super::Transition,
    pub draft: CustomizeSettings,
    #[serde(skip)]
    text_languages: LanguageChoices,
    #[serde(skip)]
    audio_languages: LanguageChoices,
    /// Session-only host shortcut, shown and cycled without changing saved settings.
    #[serde(skip)]
    pub display_mode_override: Option<DisplayMode>,
    #[serde(skip)]
    anti_aliasing_choices: Vec<AntiAliasing>,
    #[serde(skip)]
    backend_choices: Vec<GraphicsBackend>,
    pub active_backend: Option<GraphicsBackend>,
    pub backend_override: bool,
    #[serde(skip)]
    resolution_choices: Vec<[u32; 2]>,
    #[serde(skip)]
    native_resolution: Option<[u32; 2]>,
    #[serde(skip)]
    original: CustomizeSettings,
    #[serde(skip)]
    display_revision: u64,
    #[serde(skip)]
    pub(super) display_input_blocked: bool,
    pub focus: Focus,
    pub row: usize,
    pub first: usize,
    pub scroll: i8,
    pub defaults: bool,
    pub color_group: usize,
    pub color_scroll: i8,
    /// Zero selects the group heading; one through four select RGBA.
    pub component: usize,
    pub channel: usize,
    pub button: usize,
    pub button_first: usize,
    pub capture: Option<super::input_capture::Capture>,
    pub binding_message: Option<String>,
    pub binding_error: Option<String>,
    pub preview_wait: u8,
    pub preview_shown: u8,
    #[serde(skip)]
    pub preview_opacity: u8,
}
#[derive(Clone, Debug, Default)]
struct LanguageChoices(Arc<[TextLanguage]>);
impl LanguageChoices {
    fn visible(&self) -> bool {
        self.0.len() > 1
    }

    fn index(&self, id: &str) -> Option<usize> {
        self.0.iter().position(|language| language.id == id)
    }

    fn label<'a>(&'a self, id: &'a str) -> &'a str {
        self.index(id).map_or(id, |index| &self.0[index].label)
    }

    fn cycle(&self, id: &mut String, left: bool) {
        let index = cycle(self.index(id).unwrap_or(0), left, self.0.len());
        id.clone_from(&self.0[index].id);
    }

    // Keep preferences for other libraries when a selector is hidden or
    // the configured default is unavailable in this one.
    fn check_default(&self, id: &mut String, original: &str) {
        if !self.visible() || self.index(id).is_none() {
            original.clone_into(id);
        }
    }
}
impl Customize {
    pub fn set_languages(&mut self, text: &[TextLanguage], audio: &[TextLanguage]) {
        self.text_languages = LanguageChoices(text.into());
        self.audio_languages = LanguageChoices(audio.into());
    }

    pub fn text_language_label(&self) -> &str {
        self.text_languages.label(&self.draft.text_language)
    }

    pub fn audio_language_label(&self) -> &str {
        self.audio_languages.label(&self.draft.audio_language)
    }

    /// The Cancel/Default actions follow the last available option.
    pub fn option_count(&self) -> usize {
        CUSTOMIZE_OPTIONS
            + usize::from(self.text_languages.visible())
            + usize::from(self.audio_languages.visible())
    }

    /// Audio occupies the first optional row when text has no selector.
    pub fn option_id(&self, row: usize) -> usize {
        if row == CUSTOMIZE_OPTIONS && !self.text_languages.visible() {
            AUDIO_LANGUAGE_OPTION
        } else {
            row
        }
    }

    pub fn display_mode(&self) -> DisplayMode {
        self.display_mode_override
            .unwrap_or(self.draft.display_mode)
    }

    pub fn display_state(&self) -> DisplayState {
        DisplayState {
            mode: self.draft.display_mode,
            resolution: self.draft.resolution,
            mode_override: self.display_mode_override,
        }
    }

    fn preview_display_change(&mut self, previous: DisplayState) {
        if previous != self.display_state() {
            self.display_revision = self.display_revision.wrapping_add(1);
            self.focus = Focus::DisplayConfirmation {
                previous,
                remaining_secs: DISPLAY_CONFIRMATION_SECONDS,
                keep: true,
                revision: self.display_revision,
            };
        }
    }

    /// Also called by the host's wall-clock timeout, independently of game ticks.
    pub fn revert_display_change(&mut self) {
        if let Focus::DisplayConfirmation { previous, .. } = self.focus {
            self.draft.display_mode = previous.mode;
            self.draft.resolution = previous.resolution;
            self.display_mode_override = previous.mode_override;
            self.focus = Focus::Options;
            self.display_input_blocked = true;
        }
    }

    pub fn backend_choices(&self) -> &[GraphicsBackend] {
        if self.backend_choices.is_empty() {
            &[GraphicsBackend::Automatic]
        } else {
            &self.backend_choices
        }
    }

    pub fn set_backend_choices(
        &mut self,
        choices: &[GraphicsBackend],
        active: GraphicsBackend,
        overridden: bool,
    ) {
        self.backend_choices = choices.to_vec();
        self.active_backend = Some(active);
        self.backend_override = overridden;
    }

    fn backend_choice(&self, selected: GraphicsBackend) -> GraphicsBackend {
        if self.backend_choices().contains(&selected) {
            selected
        } else {
            GraphicsBackend::Automatic
        }
    }

    pub fn anti_aliasing_choices(&self) -> &[AntiAliasing] {
        if self.anti_aliasing_choices.is_empty() {
            &AntiAliasing::ALL
        } else {
            &self.anti_aliasing_choices
        }
    }
    pub fn resolution_choices(&self) -> &[[u32; 2]] {
        if self.resolution_choices.is_empty() {
            &DISPLAY_RESOLUTIONS
        } else {
            &self.resolution_choices
        }
    }
    pub fn native_resolution(&self) -> Option<[u32; 2]> {
        self.native_resolution
    }
    /// The host supplies sizes supported by the current monitor and GPU.
    /// Changing monitors updates the choices without changing the player's draft.
    pub fn set_resolution_choices(&mut self, mut choices: Vec<[u32; 2]>, native: Option<[u32; 2]>) {
        choices.sort_unstable();
        choices.dedup();
        self.native_resolution = native.filter(|size| choices.contains(size));
        self.resolution_choices = choices;
        if let Focus::Resolution { choice } = self.focus {
            self.focus = Focus::Resolution {
                choice: self.resolution_choice(choice),
            };
        }
    }
    fn resolution_choice(&self, current: [u32; 2]) -> [u32; 2] {
        let choices = self.resolution_choices();
        choices
            .iter()
            .copied()
            .find(|size| *size >= current)
            .unwrap_or(*choices.last().unwrap())
    }
    pub fn set_anti_aliasing_choices(&mut self, choices: &[AntiAliasing]) {
        self.anti_aliasing_choices = choices.to_vec();
        self.normalize_anti_aliasing();
    }
    fn normalize_anti_aliasing(&mut self) {
        self.draft.anti_aliasing = self
            .draft
            .anti_aliasing
            .supported_or_fallback(self.anti_aliasing_choices());
        self.original.anti_aliasing = self
            .original
            .anti_aliasing
            .supported_or_fallback(self.anti_aliasing_choices());
        if let Focus::AntiAliasing { choice } = self.focus {
            self.focus = Focus::AntiAliasing {
                choice: choice.supported_or_fallback(self.anti_aliasing_choices()),
            };
        }
    }
    pub fn keymap_first(&self) -> usize {
        self.button_first
            .min(self.button)
            .max(self.button.saturating_sub(VISIBLE_KEYMAP_ACTIONS - 1))
    }

    /// Returns true while physical input belongs to the recorder.
    pub(super) fn capture_input(
        &mut self,
        held: &std::collections::BTreeSet<resonance_content::input::PhysicalInput>,
        labels: &std::collections::BTreeMap<String, String>,
    ) -> bool {
        let Some(capture) = &mut self.capture else {
            return false;
        };
        if let Some(chord) = capture.sample(held) {
            let action = resonance_content::input::StandardAction::ALL[self.button];
            let result = if chord.0.len() != 1 {
                Err("keymap_single")
            } else if chord.validate_shape().is_err() {
                Err("keymap_unsupported")
            } else {
                self.draft.keymap.can_assign(action, &chord.0[0])
            };
            if let Err(key) = result {
                self.binding_message = labels.get(key).cloned();
                self.binding_error.clone_from(&self.binding_message);
            } else {
                self.draft.keymap.assign(action, chord.0[0].clone());
                self.binding_message = labels.get("keymap_assigned").cloned();
            }
            self.capture = None;
        }
        true
    }

    pub fn forget_confirmation_key(&self) -> Option<&'static str> {
        match (
            self.original.learn_elemental_artes && !self.draft.learn_elemental_artes,
            self.original.learn_both_arte_paths && !self.draft.learn_both_arte_paths,
        ) {
            (true, true) => Some("forget_artes"),
            (true, false) => Some("forget_elemental_artes"),
            (false, true) => Some("forget_arte_paths"),
            (false, false) => None,
        }
    }

    fn cancel_forgetting(&mut self) {
        self.draft.learn_elemental_artes |= self.original.learn_elemental_artes;
        self.draft.learn_both_arte_paths |= self.original.learn_both_arte_paths;
        self.focus = Focus::Options;
    }

    fn opening(preferences: CustomizeSettings) -> Self {
        Self {
            transition: super::Transition::opening(),
            preview_shown: 1,
            original: preferences.clone(),
            draft: preferences,
            anti_aliasing_choices: AntiAliasing::ALL.to_vec(),
            ..Default::default()
        }
    }

    pub fn options_cursor(&self) -> [f32; 2] {
        let fade = u32::from(self.transition.page_fade);
        if self.row == self.option_count() {
            [
                408. + f32::from(self.defaults) * 100. + (fade * 236 / 256) as f32,
                28.,
            ]
        } else {
            [
                32. - (fade * 612 / 256) as f32,
                70. + (self.row - self.first) as f32 * 26.,
            ]
        }
    }
}
impl Menu {
    /// Open the shared editor without a field or party checkpoint.
    pub fn title_customize(
        preferences: CustomizeSettings,
        document: impl Into<Arc<options::Document>>,
    ) -> anyhow::Result<Self> {
        let data = options::Prepared::new(document)?;
        let mut menu = Self::new(Page::Customize, None, false);
        menu.customize = Customize::opening(preferences);
        menu.direct = true;
        menu.customize_data = Some(data);
        Ok(menu)
    }

    pub fn customize_data(&self) -> anyhow::Result<&options::Prepared> {
        self.customize_data
            .as_ref()
            .context("customization page has not been prepared")
    }

    pub fn preferences(&self) -> Option<&CustomizeSettings> {
        if self.page == Page::Customize
            || (self.checkpoint.is_none() && self.page == Page::Slots(Mode::Load))
        {
            Some(&self.customize.draft)
        } else {
            self.checkpoint
                .as_ref()
                .map(|c| &c.progress().party.settings.preferences)
        }
    }
    pub(super) fn open_customize(&mut self) {
        self.customize = Customize::opening(self.party().settings.preferences.clone());
        if let Some(library) = self.resources.as_ref().and_then(|r| r.files.library()) {
            self.customize
                .set_languages(library.languages(), library.audio_languages());
        }
        self.entering = Some(Page::Customize);
    }
    pub(super) fn step_customize_preview(&mut self) {
        let Some(data) = &self.customize_data else {
            return;
        };
        let state = &mut self.customize;
        if state.row != 0 {
            return;
        }
        state.preview_opacity = 255 - state.transition.page_fade;
        let speed = state.draft.message_speed;
        if speed == 0 {
            return;
        }
        let count = data
            .document
            .option_description(0)
            .chars()
            .filter(|c| !c.is_control())
            .count();
        if usize::from(state.preview_shown) >= count {
            if state.preview_wait >= 60 {
                state.preview_opacity = (u16::from(state.preview_opacity)
                    * u16::from(75 - state.preview_wait)
                    / 15) as u8;
            }
            state.preview_wait += 1;
            if state.preview_wait == 75 {
                state.preview_wait = 0;
                state.preview_shown = 0;
            }
        } else {
            state.preview_wait += 1;
            if state.preview_wait >= speed {
                state.preview_wait = 0;
                state.preview_shown += 1;
            }
        }
    }
    pub(super) fn step_customize(&mut self, input: Input) -> Option<ServiceCue> {
        use MenuAction::*;
        if self.customize.capture.is_some() {
            return None;
        }
        let [left, right, up, down, page_up, page_down] =
            [Left, Right, Up, Down, PageUp, PageDown].map(|action| input == Some(action));
        let data = match self
            .customize_data
            .as_ref()
            .context("customization page has not been prepared")
        {
            Ok(data) => data,
            Err(error) => {
                self.report_failure("Customization is unavailable", error);
                return Some(ServiceCue::Error);
            }
        };
        let state = &mut self.customize;
        state.scroll = (state.scroll + state.scroll.signum()) % 5;
        state.color_scroll = (state.color_scroll + state.color_scroll.signum()) % 20;
        if state.transition.animating() || state.scroll != 0 || state.color_scroll != 0 {
            return None;
        }
        if input == Some(Cancel) {
            if matches!(state.focus, Focus::DisplayConfirmation { .. }) {
                state.revert_display_change();
            } else if state.focus == Focus::Options {
                if state.forget_confirmation_key().is_some() {
                    state.focus = Focus::ForgetArtes { yes: false };
                    return Some(ServiceCue::Confirm);
                }
                self.close_customize();
            } else {
                if matches!(state.focus, Focus::ForgetArtes { .. }) {
                    state.cancel_forgetting();
                }
                state.focus = Focus::Options;
            }
            return Some(ServiceCue::Cancel);
        }
        let horizontal = left || right;
        let vertical = up || down;
        match state.focus {
            Focus::Options => {
                let count = state.option_count();
                if vertical {
                    let old = state.row;
                    state.row = cycle(state.row, up, count + 1);
                    if old == count {
                        state.first = if up { count - VISIBLE_OPTIONS } else { 0 };
                    } else if state.row < count {
                        let first = state.first;
                        state.first = state
                            .first
                            .min(state.row)
                            .max(state.row.saturating_sub(VISIBLE_OPTIONS - 1));
                        state.scroll = (state.first as i32 - first as i32).signum() as i8;
                    }
                    return Some(ServiceCue::Navigate);
                }
                if page_up || page_down {
                    let first = if page_up { 0 } else { count - VISIBLE_OPTIONS };
                    if first == state.first {
                        return None;
                    }
                    state.first = first;
                    if page_up {
                        if state.row > VISIBLE_OPTIONS && state.row != count {
                            state.row = VISIBLE_OPTIONS - 1;
                        }
                    } else if state.row < first {
                        state.row = first;
                    }
                    return Some(ServiceCue::Page);
                }
                if state.row == count {
                    if horizontal {
                        state.defaults = !state.defaults;
                        return Some(ServiceCue::Navigate);
                    }
                    if input == Some(Confirm) {
                        let previous_display = state.display_state();
                        state.display_mode_override = None;
                        state.draft = if state.defaults {
                            data.defaults.clone()
                        } else {
                            state.original.clone()
                        };
                        state.normalize_anti_aliasing();
                        if state.defaults {
                            state.text_languages.check_default(
                                &mut state.draft.text_language,
                                &state.original.text_language,
                            );
                            state.audio_languages.check_default(
                                &mut state.draft.audio_language,
                                &state.original.audio_language,
                            );
                            state.draft.graphics_backend =
                                state.backend_choice(state.draft.graphics_backend);
                        }
                        state.preview_display_change(previous_display);
                        return Some(ServiceCue::Confirm);
                    }
                } else if input == Some(Confirm) {
                    state.focus = match state.row {
                        4 => {
                            state.component = 0;
                            Focus::Colors
                        }
                        GRAPHICS_BACKEND_OPTION => Focus::GraphicsBackend {
                            choice: state.backend_choice(state.draft.graphics_backend),
                        },
                        ANTI_ALIASING_OPTION => Focus::AntiAliasing {
                            choice: state.draft.anti_aliasing,
                        },
                        RESOLUTION_OPTION => {
                            // The current config/CLI size is a choice even without a preset.
                            let current = state.draft.resolution;
                            let mut choices = state.resolution_choices().to_vec();
                            choices.push(current);
                            state.set_resolution_choices(choices, state.native_resolution);
                            Focus::Resolution { choice: current }
                        }
                        5 => Focus::Volume,
                        6 => {
                            state.button = 0;
                            state.button_first = 0;
                            Focus::Controls
                        }
                        _ => return None,
                    };
                    return Some(ServiceCue::Confirm);
                } else if horizontal {
                    if state.display_input_blocked && state.row == DISPLAY_MODE_OPTION {
                        return None;
                    }
                    let previous_display = state.display_state();
                    if state.row == DISPLAY_MODE_OPTION {
                        state.draft.display_mode = state.display_mode();
                        state.display_mode_override = None;
                    }
                    let option = state.option_id(state.row);
                    let draft = &mut state.draft;
                    match option {
                        0 => {
                            let old = draft.message_speed;
                            draft.message_speed = step(old, left, 9);
                            return (old != draft.message_speed).then_some(ServiceCue::Navigate);
                        }
                        1 => {
                            draft.battle_rank = cycle(usize::from(draft.battle_rank), left, 2) as u8
                        }
                        2 => {
                            draft.window = cycle(usize::from(draft.window), left, 3) as u8;
                            draft.background = 5;
                            draft.colors = data.document.themes
                                [options::WINDOWS[usize::from(draft.window)]]
                            .clone();
                        }
                        3 => draft.background = cycle(usize::from(draft.background), left, 6) as u8,
                        7 => draft.battle_voiceover = left,
                        8 => draft.event_voiceover = left,
                        9 => draft.skit_notifications = left,
                        10 => draft.movie_subtitles = left,
                        11 => draft.battle_auto_zoom = left,
                        12 => draft.rumble = left,
                        VSYNC_OPTION => draft.vsync = left,
                        EXPERIMENTAL_HIGH_FPS_OPTION => draft.experimental_high_fps = left,
                        TEXT_LANGUAGE_OPTION => {
                            state.text_languages.cycle(&mut draft.text_language, left)
                        }
                        AUDIO_LANGUAGE_OPTION => {
                            state.audio_languages.cycle(&mut draft.audio_language, left)
                        }
                        DISPLAY_MODE_OPTION => {
                            let current = DisplayMode::ALL
                                .iter()
                                .position(|m| *m == draft.display_mode)
                                .unwrap();
                            draft.display_mode =
                                DisplayMode::ALL[cycle(current, left, DisplayMode::ALL.len())];
                        }
                        FLEXIBLE_BATTLE_PARTY_OPTION => draft.flexible_battle_party = left,
                        COMBINED_BATTLES_OPTION => draft.combined_battles = left,
                        LEARN_ELEMENTAL_ARTES_OPTION => draft.learn_elemental_artes = left,
                        LEARN_BOTH_ARTE_PATHS_OPTION => draft.learn_both_arte_paths = left,
                        _ => return None,
                    }
                    state.preview_display_change(previous_display);
                    return Some(ServiceCue::Navigate);
                }
            }
            Focus::DisplayConfirmation { keep, .. } => {
                if up && !keep || down && keep {
                    if let Focus::DisplayConfirmation { keep, .. } = &mut state.focus {
                        *keep = up;
                    }
                    return Some(ServiceCue::Navigate);
                }
                if input == Some(Confirm) {
                    if keep {
                        state.focus = Focus::Options;
                        state.display_input_blocked = true;
                    } else {
                        state.revert_display_change();
                    }
                    return Some(if keep {
                        ServiceCue::Confirm
                    } else {
                        ServiceCue::Cancel
                    });
                }
            }
            Focus::Resolution { choice } => {
                if vertical {
                    let choices = state.resolution_choices();
                    let selected = choices
                        .iter()
                        .position(|value| *value == choice)
                        .unwrap_or(0);
                    state.focus = Focus::Resolution {
                        choice: choices[cycle(selected, up, choices.len())],
                    };
                    return Some(ServiceCue::Navigate);
                }
                if input == Some(Confirm) {
                    let previous = state.display_state();
                    state.draft.resolution = choice;
                    state.focus = Focus::Options;
                    state.preview_display_change(previous);
                    return Some(ServiceCue::Confirm);
                }
            }
            Focus::GraphicsBackend { choice } => {
                if vertical {
                    let choices = state.backend_choices();
                    let selected = choices
                        .iter()
                        .position(|value| *value == choice)
                        .unwrap_or(0);
                    state.focus = Focus::GraphicsBackend {
                        choice: choices[cycle(selected, up, choices.len())],
                    };
                    return Some(ServiceCue::Navigate);
                }
                if input == Some(Confirm) {
                    state.draft.graphics_backend = choice;
                    state.focus = Focus::Options;
                    return Some(ServiceCue::Confirm);
                }
            }
            Focus::AntiAliasing { choice } => {
                if vertical {
                    let choices = state.anti_aliasing_choices();
                    let selected = choices
                        .iter()
                        .position(|value| *value == choice)
                        .unwrap_or(0);
                    state.focus = Focus::AntiAliasing {
                        choice: choices[cycle(selected, up, choices.len())],
                    };
                    return Some(ServiceCue::Navigate);
                }
                if input == Some(Confirm) {
                    state.draft.anti_aliasing = choice;
                    state.focus = Focus::Options;
                    return Some(ServiceCue::Confirm);
                }
            }
            Focus::Colors => {
                if input == Some(Confirm) {
                    state.component = usize::from(state.component == 0);
                    return Some(ServiceCue::Confirm);
                }
                if vertical {
                    state.component = cycle(state.component, up, 5);
                    return Some(ServiceCue::Navigate);
                }
                if input == Some(PreviousTab)
                    || input == Some(NextTab)
                    || horizontal && state.component == 0
                {
                    let previous = left || input == Some(PreviousTab);
                    state.color_group = cycle(state.color_group, previous, 7);
                    state.color_scroll = if previous { -1 } else { 1 };
                    return Some(ServiceCue::Navigate);
                }
                if horizontal {
                    let value =
                        &mut state.draft.colors.group_mut(state.color_group)[state.component - 1];
                    let old = *value;
                    *value = if left {
                        value.div_ceil(8).saturating_sub(1) * 8
                    } else {
                        (u16::from(*value).div_ceil(8) * 8 + 8).min(255) as u8
                    };
                    return (old != *value).then_some(ServiceCue::Navigate);
                }
            }
            Focus::Volume => {
                if vertical {
                    state.channel = cycle(state.channel, up, 6);
                    return Some(ServiceCue::Navigate);
                }
                if horizontal {
                    if state.channel == 5 {
                        state.draft.stereo = !state.draft.stereo;
                        return Some(ServiceCue::Navigate);
                    }
                    let value = state.draft.volumes.channel_mut(state.channel);
                    *value = if left {
                        if *value == 127 {
                            120
                        } else {
                            value.saturating_sub(8)
                        }
                    } else {
                        (*value + 8).min(127)
                    };
                }
            }
            Focus::Controls => {
                use resonance_content::input::StandardAction;
                if vertical {
                    state.button = cycle(state.button, up, StandardAction::ALL.len());
                    state.button_first = state.keymap_first();
                    state.binding_message = None;
                    return Some(ServiceCue::Navigate);
                }
                if input == Some(Confirm) {
                    state.capture = Some(super::input_capture::Capture::after_opening(
                        resonance_content::input::Keymap::default()
                            .get(StandardAction::Confirm)
                            .iter()
                            .cloned(),
                    ));
                    state.binding_message = None;
                    return Some(ServiceCue::Confirm);
                }
                if input == Some(Alternate) {
                    let result = state.draft.keymap.clear(StandardAction::ALL[state.button]);
                    state.binding_message = result
                        .err()
                        .and_then(|key| data.document.labels.get(key).cloned());
                    self.notice.clone_from(&state.binding_message);
                    return Some(if result.is_ok() {
                        ServiceCue::Navigate
                    } else {
                        ServiceCue::Error
                    });
                }
                if input == Some(Menu) {
                    state.draft.keymap = Default::default();
                    state.binding_message = data.document.labels.get("keymap_reset").cloned();
                    return Some(ServiceCue::Confirm);
                }
            }
            Focus::ForgetArtes { yes } => {
                if horizontal || vertical {
                    state.focus = Focus::ForgetArtes { yes: !yes };
                    return Some(ServiceCue::Navigate);
                }
                if input == Some(Confirm) {
                    if yes {
                        self.close_customize();
                    } else {
                        state.cancel_forgetting();
                    }
                    return Some(ServiceCue::Confirm);
                }
            }
        }
        None
    }

    fn close_customize(&mut self) {
        if let Some(checkpoint) = &mut self.checkpoint {
            let party = &mut checkpoint.progress_mut().party;
            if self.customize.original.learn_elemental_artes
                && !self.customize.draft.learn_elemental_artes
            {
                party.forget_elemental_artes();
            }
            if self.customize.original.learn_both_arte_paths
                && !self.customize.draft.learn_both_arte_paths
            {
                party.forget_opposite_path_artes();
            }
            party.settings.preferences = self.customize.draft.clone();
            self.party_changed = true;
        }
        self.customize.focus = Focus::Options;
        self.customize.transition.page_closing = true;
        self.select_main(Page::System);
    }
}
fn cycle(value: usize, previous: bool, count: usize) -> usize {
    (value + if previous { count - 1 } else { 1 }) % count
}
fn step(value: u8, previous: bool, maximum: u8) -> u8 {
    if previous {
        value.saturating_sub(1)
    } else {
        (value + 1).min(maximum)
    }
}
