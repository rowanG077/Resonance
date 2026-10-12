//! Named menu options and reset defaults; saved preferences keep their own values.
use crate::input::{Keymap, StandardAction};
use crate::menu_data::{
    AUDIO_LANGUAGE_OPTION, AntiAliasing, CUSTOMIZE_OPTIONS, CustomizeOption, CustomizeSettings,
    DisplayMode, GraphicsBackend, TEXT_LANGUAGE_OPTION, Volumes, WindowColors,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc};

pub const PATH: &str = "game/options.jsonc";

/// Text for engine features absent from the native menus. Both importers publish
/// it in the ordinary options document. Older documents can omit the extra labels.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EngineOptions {
    pub options: BTreeMap<String, CustomizeOption>,
    pub confirmations: BTreeMap<String, String>,
    pub labels: BTreeMap<String, String>,
    pub delay_spell: String,
    pub audio_output: String,
}

pub fn engine() -> &'static EngineOptions {
    static ENGINE: std::sync::LazyLock<EngineOptions> = std::sync::LazyLock::new(|| {
        serde_json::from_str(include_str!("options-engine.json")).expect("invalid engine options")
    });
    &ENGINE
}

/// Fixed engine meanings and menu order.
pub const OPTIONS: [&str; CUSTOMIZE_OPTIONS] = [
    "message_speed",
    "difficulty",
    "window",
    "background",
    "colors",
    "volume",
    "controls",
    "battle_voiceover",
    "event_voiceover",
    "skit_notifications",
    "movie_subtitles",
    "battle_auto_zoom",
    "rumble",
    "display_mode",
    "resolution",
    "anti_aliasing",
    "graphics_backend",
    "vsync",
    "experimental_high_fps",
    "flexible_battle_party",
    "combined_battles",
    "learn_elemental_artes",
    "learn_both_arte_paths",
];
pub const DIFFICULTIES: [&str; 3] = ["normal", "hard", "mania"];
pub const WINDOWS: [&str; 3] = ["plain", "ornate", "gold"];
pub const BACKGROUNDS: [&str; 6] = [
    "cracked-stone",
    "rough-stone",
    "fine-grain",
    "speckled",
    "small-stones",
    "window-fill",
];
pub const BUTTONS: [&str; 7] = ["a", "b", "x", "y", "l", "r", "z"];
pub const ACTIONS: [&str; StandardAction::BATTLE.len()] = [
    "attack",
    "techniques",
    "defend",
    "menu",
    "delay_spell",
    "target_change",
    "unison_attack",
];
pub const COLOR_GROUPS: [&str; 7] = [
    "menu",
    "dialogue",
    "choice",
    "popup",
    "shade_top",
    "shade_bottom",
    "selection",
];
pub const VOLUME_CHANNELS: [&str; 6] = [
    "music",
    "effects",
    "voice",
    "battle_effects",
    "battle_voice",
    "output",
];
pub const CONFIRMATIONS: [&str; 3] = [
    "forget_elemental_artes",
    "forget_arte_paths",
    "forget_artes",
];

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Document {
    pub options: BTreeMap<String, CustomizeOption>,
    pub difficulties: BTreeMap<String, String>,
    pub actions: BTreeMap<String, String>,
    pub color_groups: BTreeMap<String, String>,
    pub volume_channels: BTreeMap<String, String>,
    pub themes: BTreeMap<String, WindowColors>,
    pub defaults: Defaults,
    pub labels: BTreeMap<String, String>,
    pub confirmations: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Defaults {
    #[serde(
        default = "crate::localization::english",
        skip_serializing_if = "crate::localization::is_english"
    )]
    pub text_language: String,
    #[serde(
        default = "crate::localization::english",
        skip_serializing_if = "crate::localization::is_english"
    )]
    pub audio_language: String,
    /// Updates per character, zero means immediate.
    pub message_speed: u8,
    pub difficulty: String,
    pub window: String,
    pub background: String,
    /// Omitted colors come from the selected window theme.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colors: Option<WindowColors>,
    pub volumes: Volumes,
    pub stereo: bool,
    /// Button name to action name; each action must occur exactly once.
    pub controls: BTreeMap<String, String>,
    pub battle_voiceover: bool,
    pub event_voiceover: bool,
    pub skit_notifications: bool,
    pub movie_subtitles: bool,
    pub battle_auto_zoom: bool,
    pub rumble: bool,
    pub flexible_battle_party: bool,
    pub combined_battles: bool,
    pub learn_elemental_artes: bool,
    pub learn_both_arte_paths: bool,
    pub graphics_backend: GraphicsBackend,
    pub anti_aliasing: AntiAliasing,
    pub vsync: bool,
    pub experimental_high_fps: bool,
    pub display_mode: DisplayMode,
    pub resolution: [u32; 2],
}

fn require_names<T, const N: usize>(rows: &BTreeMap<String, T>, names: [&str; N]) -> Result<()> {
    for name in names {
        ensure!(rows.contains_key(name), "missing option entry {name}");
    }
    ensure!(
        rows.len() == N,
        "expected {N} named option entries, got {}",
        rows.len()
    );
    Ok(())
}
fn index(name: &str, names: &[&str]) -> Result<u8> {
    names
        .iter()
        .position(|&value| value == name)
        .map(|index| index as u8)
        .with_context(|| format!("unknown option choice {name}"))
}
impl Defaults {
    pub fn prepare(&self, themes: &BTreeMap<String, WindowColors>) -> Result<CustomizeSettings> {
        require_names(&self.controls, BUTTONS)?;
        let mut keymap = Keymap::default();
        let defaults = StandardAction::BATTLE
            .map(|action| std::mem::take(&mut keymap.bindings[action as usize]));
        for (name, bindings) in BUTTONS.into_iter().zip(defaults) {
            let action = &self.controls[name];
            let target = StandardAction::BATTLE[usize::from(index(action, &ACTIONS)?)];
            let slot = &mut keymap.bindings[target as usize];
            ensure!(slot.is_empty(), "duplicate control action {action}");
            *slot = bindings;
        }
        let settings = CustomizeSettings {
            text_language: self.text_language.clone(),
            audio_language: self.audio_language.clone(),
            message_speed: self.message_speed,
            battle_rank: index(&self.difficulty, &DIFFICULTIES)?,
            window: index(&self.window, &WINDOWS)?,
            background: index(&self.background, &BACKGROUNDS)?,
            colors: self.colors.clone().unwrap_or(
                themes
                    .get(&self.window)
                    .context("missing default window theme")?
                    .clone(),
            ),
            volumes: self.volumes,
            stereo: self.stereo,
            keymap,
            battle_voiceover: self.battle_voiceover,
            event_voiceover: self.event_voiceover,
            skit_notifications: self.skit_notifications,
            movie_subtitles: self.movie_subtitles,
            battle_auto_zoom: self.battle_auto_zoom,
            rumble: self.rumble,
            flexible_battle_party: self.flexible_battle_party,
            combined_battles: self.combined_battles,
            learn_elemental_artes: self.learn_elemental_artes,
            learn_both_arte_paths: self.learn_both_arte_paths,
            graphics_backend: self.graphics_backend,
            anti_aliasing: self.anti_aliasing,
            vsync: self.vsync,
            experimental_high_fps: self.experimental_high_fps,
            display_mode: self.display_mode,
            resolution: self.resolution,
        };
        settings.validate()?;
        Ok(settings)
    }
    pub fn from_settings(
        settings: &CustomizeSettings,
        themes: &[WindowColors; 3],
        controls: BTreeMap<String, String>,
    ) -> Result<Self> {
        settings.validate()?;
        Ok(Self {
            text_language: settings.text_language.clone(),
            audio_language: settings.audio_language.clone(),
            message_speed: settings.message_speed,
            difficulty: DIFFICULTIES[usize::from(settings.battle_rank)].into(),
            window: WINDOWS[usize::from(settings.window)].into(),
            background: BACKGROUNDS[usize::from(settings.background)].into(),
            colors: (settings.colors != themes[usize::from(settings.window)])
                .then(|| settings.colors.clone()),
            volumes: settings.volumes,
            stereo: settings.stereo,
            controls,
            battle_voiceover: settings.battle_voiceover,
            event_voiceover: settings.event_voiceover,
            skit_notifications: settings.skit_notifications,
            movie_subtitles: settings.movie_subtitles,
            battle_auto_zoom: settings.battle_auto_zoom,
            rumble: settings.rumble,
            flexible_battle_party: settings.flexible_battle_party,
            combined_battles: settings.combined_battles,
            learn_elemental_artes: settings.learn_elemental_artes,
            learn_both_arte_paths: settings.learn_both_arte_paths,
            graphics_backend: settings.graphics_backend,
            anti_aliasing: settings.anti_aliasing,
            vsync: settings.vsync,
            experimental_high_fps: settings.experimental_high_fps,
            display_mode: settings.display_mode,
            resolution: settings.resolution,
        })
    }
}

#[derive(Debug, Clone)]
pub struct Prepared {
    pub document: Arc<Document>,
    pub defaults: CustomizeSettings,
}

impl Prepared {
    pub fn new(document: impl Into<Arc<Document>>) -> Result<Self> {
        let mut document = document.into();
        let defaults = document.validated_defaults()?;
        // Older libraries and complete mod replacements predate these editor labels.
        // Fill only missing captions, retaining the shared Arc on current imports.
        for (key, value) in &engine().labels {
            if !document.labels.contains_key(key) {
                Arc::make_mut(&mut document)
                    .labels
                    .insert(key.clone(), value.clone());
            }
        }
        if document.options["controls"].description.is_empty() {
            Arc::make_mut(&mut document)
                .options
                .get_mut("controls")
                .unwrap()
                .description
                .clone_from(&engine().options["controls"].description);
        }
        Ok(Self { document, defaults })
    }
}

impl Document {
    pub fn validated_defaults(&self) -> Result<CustomizeSettings> {
        for (key, text) in &self.confirmations {
            ensure!(
                (key == "display" || CONFIRMATIONS.contains(&key.as_str()))
                    && !text.trim().is_empty(),
                "invalid option confirmation {key}"
            );
        }
        require_names(&self.options, OPTIONS)?;
        require_names(&self.difficulties, DIFFICULTIES)?;
        require_names(&self.actions, ACTIONS)?;
        require_names(&self.color_groups, COLOR_GROUPS)?;
        require_names(&self.volume_channels, VOLUME_CHANNELS)?;
        require_names(&self.themes, WINDOWS)?;
        let defaults = self.defaults.prepare(&self.themes)?;
        for key in CONFIRMATIONS {
            ensure!(
                self.confirmations.contains_key(key),
                "missing option confirmation {key}"
            );
        }
        for key in [
            "cancel",
            "default",
            "cancel_help",
            "default_help",
            "on",
            "off",
            "stereo",
            "mono",
            "color",
            "volume",
        ] {
            ensure!(
                self.labels.get(key).is_some_and(|s| !s.is_empty()),
                "missing customization label {key}"
            );
        }
        Ok(defaults)
    }

    // Raw documents can be queried before preparation, including older files
    // without the two optional language rows.
    fn language_caption(&self, key: &'static str) -> &str {
        self.labels
            .get(key)
            .or_else(|| engine().labels.get(key))
            .map_or(key, String::as_str)
    }

    pub fn option_name(&self, row: usize) -> &str {
        match row {
            TEXT_LANGUAGE_OPTION => self.language_caption("text_language"),
            AUDIO_LANGUAGE_OPTION => self.language_caption("audio_language"),
            _ => &self.options[OPTIONS[row]].name,
        }
    }

    pub fn option_description(&self, row: usize) -> &str {
        match row {
            TEXT_LANGUAGE_OPTION => self.language_caption("text_language_help"),
            AUDIO_LANGUAGE_OPTION => self.language_caption("audio_language_help"),
            _ => &self.options[OPTIONS[row]].description,
        }
    }

    pub fn confirmation(&self, key: &str) -> Result<&str> {
        self.confirmations
            .get(key)
            .or_else(|| engine().confirmations.get(key))
            .map(String::as_str)
            .with_context(|| format!("missing option confirmation {key}"))
    }
}

pub fn load(files: &crate::prepared::Files) -> Result<Prepared> {
    let document = if files.library().is_some() {
        files.document_arc::<Document>(PATH)?
    } else {
        Arc::new(files.json(PATH)?)
    };
    Prepared::new(document)
}
