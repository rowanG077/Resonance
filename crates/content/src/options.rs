//! Named menu options and reset defaults; saved preferences keep their own values.
use crate::input::{Keymap, StandardAction};
use crate::menu_data::{
    AntiAliasing, CUSTOMIZE_OPTIONS, CustomizeOption, CustomizeSettings, DisplayMode,
    GraphicsBackend, Volumes, WindowColors,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc};

pub const PATH: &str = "game/options.jsonc";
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
        let document = document.into();
        let defaults = document.validated_defaults()?;
        Ok(Self { document, defaults })
    }
}

impl Document {
    pub fn validated_defaults(&self) -> Result<CustomizeSettings> {
        require_names(&self.confirmations, CONFIRMATIONS)?;
        require_names(&self.options, OPTIONS)?;
        require_names(&self.difficulties, DIFFICULTIES)?;
        require_names(&self.actions, ACTIONS)?;
        require_names(&self.color_groups, COLOR_GROUPS)?;
        require_names(&self.volume_channels, VOLUME_CHANNELS)?;
        require_names(&self.themes, WINDOWS)?;
        let defaults = self.defaults.prepare(&self.themes)?;
        for key in CONFIRMATIONS {
            ensure!(
                self.confirmations.get(key).is_some_and(|s| !s.is_empty()),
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
    pub fn option_name(&self, row: usize) -> &str {
        if row == 6 {
            "Keymap"
        } else {
            &self.options[OPTIONS[row]].name
        }
    }
    pub fn option_description(&self, row: usize) -> &str {
        if row == 6 {
            "Map keyboard keys, controller buttons, D-pad and sticks to standard actions."
        } else {
            &self.options[OPTIONS[row]].description
        }
    }
    pub fn confirmation(&self, key: &str) -> Result<&str> {
        self.confirmations
            .get(key)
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
