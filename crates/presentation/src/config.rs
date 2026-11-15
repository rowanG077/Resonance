//! Shared preferences mirrored into the active party for gameplay and rendering.
use crate::new_game::Session;
use anyhow::{Context as ContextExt, Result};
use bevy::prelude::*;
use resonance_content::{library::Library, menu_data::CustomizeSettings, options};
use std::{fs, io::ErrorKind, path::PathBuf};

#[derive(Resource)]
pub(crate) struct Preferences {
    /// At the title, battle_rank is the default difficulty for New Game.
    pub settings: CustomizeSettings,
    file: Option<PathBuf>,
    /// Until the player saves preferences, loading a slot can temporarily
    /// override New Game's learning options.
    implicit: Option<LearningDefaults>,
}

#[derive(Default)]
struct LearningDefaults {
    both_paths: bool,
    elemental: bool,
}

// A replay has no config file, but starts with the same library defaults
// as a player who hasn't saved preferences yet.
impl Default for Preferences {
    fn default() -> Self {
        Self {
            settings: CustomizeSettings::default(),
            file: None,
            implicit: Some(LearningDefaults::default()),
        }
    }
}

impl Preferences {
    pub fn load(file: PathBuf) -> Result<Self> {
        let load_error = || format!("Cannot load {}", file.display());
        let (settings, implicit) = match fs::read_to_string(&file) {
            Ok(text) => (toml::from_str(&text).with_context(load_error)?, None),
            Err(error) if error.kind() == ErrorKind::NotFound => (
                CustomizeSettings::default(),
                Some(LearningDefaults::default()),
            ),
            Err(error) => return Err(error).with_context(load_error),
        };
        settings.validate().with_context(load_error)?;
        Ok(Self {
            settings,
            file: Some(file),
            implicit,
        })
    }

    /// A missing config starts with the same gameplay defaults as Customize.
    /// The library has already selected its languages. Graphics changes must
    /// still go through the player's display and backend controls.
    pub(super) fn use_library_defaults(&mut self, library: &Library) -> Result<()> {
        if let Some(learning) = &mut self.implicit
            && library.contains_key(options::PATH)
        {
            let defaults = library
                .document::<options::Document>(options::PATH)?
                .validated_defaults()?;
            learning.both_paths = defaults.learn_both_arte_paths;
            learning.elemental = defaults.learn_elemental_artes;
            self.settings = CustomizeSettings {
                text_language: self.settings.text_language.clone(),
                audio_language: self.settings.audio_language.clone(),
                graphics_backend: self.settings.graphics_backend,
                anti_aliasing: self.settings.anti_aliasing,
                vsync: self.settings.vsync,
                experimental_high_fps: self.settings.experimental_high_fps,
                display_mode: self.settings.display_mode,
                resolution: self.settings.resolution,
                ..defaults
            };
        }
        Ok(())
    }

    pub fn commit(&mut self, settings: CustomizeSettings) -> Result<()> {
        settings.validate()?;
        // Keep the applied settings for this session even if the disk is unavailable.
        self.settings = settings;
        self.implicit = None;
        if let Some(file) = &self.file {
            fs::create_dir_all(file.parent().unwrap())?;
            fs::write(file, toml::to_string_pretty(&self.settings)?)
                .context("write config.toml")?;
        }
        Ok(())
    }

    fn global_settings(&self, settings: &CustomizeSettings) -> CustomizeSettings {
        CustomizeSettings {
            battle_rank: self.settings.battle_rank,
            ..settings.clone()
        }
    }

    pub fn apply(&mut self, session: &mut Session, new_game: bool) {
        // Keep replay edits local to the session. Implicit settings below
        // preserve the checkpoint's difficulty and learned artes on restore.
        if !new_game && self.file.is_none() && self.implicit.is_none() {
            return;
        }
        if let Some(defaults) = &self.implicit {
            // Mirror the save in memory so update() sees no edit on load. The save
            // stores the T/S choice, but only the learned variants reveal elemental
            // learning. Recompute for each slot and use the defaults for New Game.
            let restored = session.events().world.party.as_ref().filter(|_| !new_game);
            self.settings.learn_both_arte_paths = restored.map_or(defaults.both_paths, |party| {
                party.settings.preferences.learn_both_arte_paths
            });
            self.settings.learn_elemental_artes = restored.map_or(defaults.elemental, |party| {
                party.settings.preferences.learn_elemental_artes
                    || session.data().rules.as_ref().is_some_and(|rules| {
                        party
                            .members
                            .iter()
                            .flat_map(|m| &m.techniques)
                            .any(|id| rules.techniques[id].elemental)
                    })
            });
        }
        let apply = |party: &mut resonance_events::party::Party| {
            let settings = &mut party.settings.preferences;
            let forget_opposite_path =
                settings.learn_both_arte_paths && !self.settings.learn_both_arte_paths;
            let rank = if new_game {
                self.settings.battle_rank
            } else {
                settings.battle_rank
            };
            *settings = self.settings.clone();
            settings.battle_rank = rank;
            if self.implicit.is_some() && !new_game {
                return;
            }
            if !settings.learn_elemental_artes {
                party.forget_elemental_artes();
            }
            if forget_opposite_path {
                party.forget_opposite_path_artes();
            }
        };
        if let Some(party) = &mut session.events_mut().world.party {
            apply(party);
        }
        if let Some(menu) = session.menu_mut()
            && let Some(checkpoint) = &mut menu.checkpoint
        {
            apply(&mut checkpoint.progress_mut().party);
        }
    }
}

/// Runs before save loading and session retirement. Customize commits its draft
/// on exit, after any destructive changes have been confirmed.
pub(crate) fn update(world: &mut World) {
    let Some(preferences) = world.get_resource::<Preferences>() else {
        return;
    };
    let Some(settings) = world
        .get_resource::<Session>()
        .and_then(|session| session.events().world.party.as_ref())
        .map(|party| preferences.global_settings(&party.settings.preferences))
    else {
        return;
    };
    if settings == preferences.settings {
        return;
    }
    let result = world.resource_mut::<Preferences>().commit(settings);
    if let Err(error) = result {
        crate::saves::report(
            world,
            Err(error.context("Settings applied, but config.toml could not be saved")),
        );
    }
}

pub(crate) fn restore(world: &mut World) {
    if world.contains_resource::<Preferences>() && world.contains_resource::<Session>() {
        world.resource_scope(|world, mut preferences: Mut<Preferences>| {
            preferences.apply(&mut world.resource_mut::<Session>(), false);
        });
    }
}

#[cfg(test)]
mod input_tests {
    use super::*;
    use resonance_content::input::{AxisDirection, PhysicalInput, StandardAction};
    #[test]
    fn desktop_settings_persist() -> Result<()> {
        use resonance_content::menu_data::{DisplayMode, GraphicsBackend};
        let root = tempfile::tempdir()?;
        let path = root.path().join("config.toml");
        let mut preferences = Preferences::load(path.clone())?;
        assert_eq!(preferences.settings.text_language, "english");
        assert_eq!(preferences.settings.audio_language, "english");
        assert_eq!(preferences.settings.display_mode, DisplayMode::Windowed);
        assert_eq!(preferences.settings.resolution, [640, 480]);
        assert!(!preferences.settings.vsync);
        assert!(!preferences.settings.experimental_high_fps);
        assert_eq!(
            preferences.settings.graphics_backend,
            GraphicsBackend::Automatic
        );
        for (index, anti_aliasing) in resonance_content::menu_data::AntiAliasing::ALL
            .into_iter()
            .enumerate()
        {
            let settings = CustomizeSettings {
                text_language: ["english", "french", "dutch"][index % 3].into(),
                audio_language: ["english", "japanese"][index % 2].into(),
                display_mode: DisplayMode::ALL[index % DisplayMode::ALL.len()],
                graphics_backend: [
                    GraphicsBackend::Automatic,
                    GraphicsBackend::Dx12,
                    GraphicsBackend::Vulkan,
                    GraphicsBackend::Metal,
                ][index % 4],
                anti_aliasing,
                vsync: index % 2 == 0,
                experimental_high_fps: index % 2 == 0,
                resolution: [1920, 1080],
                ..preferences.settings.clone()
            };
            preferences.commit(settings.clone())?;
            assert_eq!(Preferences::load(path.clone())?.settings, settings);
        }
        Ok(())
    }

    #[test]
    fn physical_keymap_survives_config_toml() -> Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("config.toml");
        let mut config = Preferences::load(path.clone())?;
        let mut settings = config.settings.clone();
        settings
            .keymap
            .assign(StandardAction::Confirm, PhysicalInput::Key("KeyJ".into()));
        settings.keymap.assign(
            StandardAction::Skit,
            PhysicalInput::Axis(AxisDirection::RightRight),
        );
        config.commit(settings.clone())?;
        assert_eq!(Preferences::load(path)?.settings, settings);
        Ok(())
    }
}
