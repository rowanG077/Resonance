use super::*;
use resonance_content::input::StandardAction;
use resonance_content::localization::TextLanguage;
use resonance_content::menu_data::{
    ANTI_ALIASING_OPTION, AntiAliasing, CustomizeSettings, DISPLAY_RESOLUTIONS, DisplayMode,
    GRAPHICS_BACKEND_OPTION, GraphicsBackend, RESOLUTION_OPTION,
};
use resonance_content::options;

pub const DISPLAY_CONFIRMATION_SECONDS: u8 = 15;

/// Display settings and the session override captured together for preview rollback.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct DisplayState {
    pub mode: DisplayMode,
    pub resolution: [u32; 2],
    pub mode_override: Option<DisplayMode>,
}

/// Wall-clock transaction owned by the display host. The menu may dismiss
/// it early, but a timeout must roll back even if no menu tick runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DisplayPreview {
    pub previous: DisplayState,
    pub remaining_secs: u8,
    pub revision: u64,
}

#[derive(Clone, Debug, Default)]
pub struct Customize {
    pub draft: CustomizeSettings,
    text_languages: LanguageChoices,
    audio_languages: LanguageChoices,
    /// Session-only host shortcut, shown and cycled without changing saved settings.
    pub display_mode_override: Option<DisplayMode>,
    anti_aliasing_choices: Vec<AntiAliasing>,
    backend_choices: Vec<GraphicsBackend>,
    pub active_backend: Option<GraphicsBackend>,
    pub backend_override: bool,
    resolution_choices: Vec<[u32; 2]>,
    native_resolution: Option<[u32; 2]>,
    original: CustomizeSettings,
    display_revision: u64,
    pub(super) display_input_blocked: bool,
    pub display_preview: Option<DisplayPreview>,
    pub binding_message: Option<String>,
    /// Signal to persist the title's draft after the transaction succeeds.
    pub committed: bool,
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

    pub(super) fn languages(&self) -> [&[TextLanguage]; 2] {
        [&self.text_languages.0, &self.audio_languages.0]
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

    pub(super) fn preview_display_change(&mut self, previous: DisplayState) {
        if previous != self.display_state() {
            self.display_revision = self.display_revision.wrapping_add(1);
            self.display_preview = Some(DisplayPreview {
                previous,
                remaining_secs: DISPLAY_CONFIRMATION_SECONDS,
                revision: self.display_revision,
            });
        }
    }

    /// Also called by the host's wall-clock timeout, independently of game ticks.
    pub fn revert_display_change(&mut self) {
        if let Some(DisplayPreview { previous, .. }) = self.display_preview.take() {
            self.draft.display_mode = previous.mode;
            self.draft.resolution = previous.resolution;
            self.display_mode_override = previous.mode_override;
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
    }

    pub(super) fn include_draft_resolution(&mut self) {
        // A custom config/CLI size is valid even when it isn't a preset.
        if !self.resolution_choices().contains(&self.draft.resolution) {
            let mut choices = self.resolution_choices().to_vec();
            choices.push(self.draft.resolution);
            self.set_resolution_choices(choices, self.native_resolution);
        }
    }

    /// The script holds actual values across ticks. Resolve them against
    /// the current device capabilities after e.g. a change of monitor.
    pub fn graphics_index(&self, option: usize, value: i32, height: i32) -> Option<usize> {
        match option {
            RESOLUTION_OPTION => {
                let sizes = self.resolution_choices();
                let size = [value as u32, height as u32];
                Some(sizes.partition_point(|s| *s < size).min(sizes.len() - 1))
            }
            ANTI_ALIASING_OPTION => {
                let choices = self.anti_aliasing_choices();
                let aa = AntiAliasing::ALL
                    .get(value as usize)?
                    .supported_or_fallback(choices);
                choices.iter().position(|v| *v == aa)
            }
            GRAPHICS_BACKEND_OPTION => {
                let choices = self.backend_choices();
                choices.iter().position(|v| *v as i32 == value).or_else(|| {
                    choices
                        .iter()
                        .position(|v| *v == GraphicsBackend::Automatic)
                })
            }
            _ => None,
        }
    }

    pub(super) fn graphics_options(&self, option: usize) -> Option<(usize, Option<usize>)> {
        fn options<T: PartialEq>(choices: &[T], applied: T) -> (usize, Option<usize>) {
            (
                choices.len(),
                choices.iter().position(|choice| *choice == applied),
            )
        }
        Some(match option {
            RESOLUTION_OPTION => options(self.resolution_choices(), self.draft.resolution),
            ANTI_ALIASING_OPTION => options(self.anti_aliasing_choices(), self.draft.anti_aliasing),
            GRAPHICS_BACKEND_OPTION => options(self.backend_choices(), self.draft.graphics_backend),
            _ => return None,
        })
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
    }

    /// Returns true while physical input belongs to the recorder.
    pub(super) fn capture_input(
        &mut self,
        drafts: &mut Drafts,
        held: &std::collections::BTreeSet<resonance_content::input::PhysicalInput>,
        labels: &std::collections::BTreeMap<String, String>,
    ) -> bool {
        let Some((action, capture)) = &mut drafts.key_capture else {
            return false;
        };
        if let Some(chord) = capture.sample(held) {
            let action = *action;
            let result = if chord.0.len() != 1 {
                Err("keymap_single")
            } else if chord.validate_shape().is_err() {
                Err("keymap_unsupported")
            } else {
                self.draft.keymap.can_assign(action, &chord.0[0])
            };
            if let Err(key) = result {
                self.binding_message = labels.get(key).cloned();
                drafts.binding_error.clone_from(&self.binding_message);
            } else {
                self.draft.keymap.assign(action, chord.0[0].clone());
                self.binding_message = labels.get("keymap_assigned").cloned();
            }
            drafts.key_capture = None;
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

    pub(super) fn cancel_forgetting(&mut self) {
        self.draft.learn_elemental_artes |= self.original.learn_elemental_artes;
        self.draft.learn_both_arte_paths |= self.original.learn_both_arte_paths;
    }

    fn opening(preferences: CustomizeSettings) -> Self {
        Self {
            original: preferences.clone(),
            draft: preferences,
            anti_aliasing_choices: AntiAliasing::ALL.to_vec(),
            ..Default::default()
        }
    }

    /// Draft mutations shared with the script host. Monitor capabilities and
    /// rollback state stay together even if the script changes the controls.
    pub(super) fn reset_draft(&mut self, data: &options::Prepared, defaults: bool) {
        let previous_display = self.display_state();
        self.display_mode_override = None;
        self.draft = if defaults {
            data.defaults.clone()
        } else {
            self.original.clone()
        };
        self.normalize_anti_aliasing();
        if defaults {
            self.text_languages
                .check_default(&mut self.draft.text_language, &self.original.text_language);
            self.audio_languages.check_default(
                &mut self.draft.audio_language,
                &self.original.audio_language,
            );
            self.draft.graphics_backend = self.backend_choice(self.draft.graphics_backend);
        }
        self.preview_display_change(previous_display);
    }

    pub(super) fn record_binding(&mut self, drafts: &mut Drafts, action: StandardAction) {
        use resonance_content::input::{Keymap, StandardAction};
        drafts.key_capture = Some((
            action,
            super::input_capture::Capture::after_opening(
                Keymap::default()
                    .get(StandardAction::Confirm)
                    .iter()
                    .cloned(),
            ),
        ));
        self.binding_message = None;
    }

    pub(super) fn clear_binding(
        &mut self,
        data: &options::Prepared,
        action: StandardAction,
    ) -> bool {
        let result = self.draft.keymap.clear(action);
        self.binding_message = result
            .err()
            .and_then(|key| data.document.labels.get(key).cloned());
        result.is_ok()
    }

    pub(super) fn reset_bindings(&mut self, data: &options::Prepared) {
        self.draft.keymap = Default::default();
        self.binding_message = data.document.labels.get("keymap_reset").cloned();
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
        if self.page() == Page::Customize
            || (self.checkpoint.is_none() && self.page() == Page::Slots(Mode::Load))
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
    }
    pub(super) fn commit_customize(&mut self) {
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
        self.customize.committed = true;
    }
}
