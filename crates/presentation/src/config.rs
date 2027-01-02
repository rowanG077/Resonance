//! Shared preferences mirrored into the active party for gameplay and rendering.
use crate::new_game::Session;
use anyhow::{Context as ContextExt, Result};
use bevy::{ecs::system::SystemParam, prelude::*};
use resonance_content::{library::Library, menu_data::CustomizeSettings, options};
use std::{
    fs,
    io::ErrorKind,
    path::PathBuf,
    time::{Duration, Instant},
};

#[derive(Resource)]
pub(crate) struct Preferences {
    /// At the title, battle_rank is the default difficulty for New Game.
    pub settings: CustomizeSettings,
    file: Option<PathBuf>,
    /// Once the library is open, Customize can request a translation that
    /// hasn't loaded yet. All writes, including retries, use this working pair.
    applied_languages: Option<(String, String)>,
    retry_at: Option<Instant>,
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
            applied_languages: None,
            retry_at: None,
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
            applied_languages: None,
            retry_at: None,
            implicit,
        })
    }

    /// A missing config starts with the same gameplay defaults as Customize.
    /// The library has already selected its languages. Graphics changes must
    /// still go through the player's display and backend controls.
    pub(super) fn use_library_defaults(&mut self, library: &Library) -> Result<()> {
        self.remember_languages();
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
                enhanced_lighting: self.settings.enhanced_lighting,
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
        self.persist()
    }

    fn remember_languages(&mut self) {
        self.applied_languages = Some((
            self.settings.text_language.clone(),
            self.settings.audio_language.clone(),
        ));
    }

    pub(super) fn accept_languages(&mut self, current: &Library) -> Result<()> {
        crate::language::restore_choices(&mut self.settings, current);
        self.remember_languages();
        if self.retry_at.is_some() {
            // The original commit has already reported a disk failure.
            return Ok(());
        }
        self.persist()
    }

    pub(super) fn reject_languages(&mut self, current: &Library) {
        crate::language::restore_choices(&mut self.settings, current);
    }

    fn persist(&mut self) -> Result<()> {
        let Some(file) = &self.file else {
            return Ok(());
        };
        let mut settings = self.settings.clone();
        if let Some((text, audio)) = &self.applied_languages {
            settings.text_language.clone_from(text);
            settings.audio_language.clone_from(audio);
        }
        let result = toml::to_string_pretty(&settings)
            .context("serialize config.toml")
            .and_then(|text| {
                resonance_formats::save::replace_file(file, text.as_bytes())
                    .context("write config.toml")
            });
        self.retry_at = result
            .is_err()
            .then(|| Instant::now() + Duration::from_secs(30));
        result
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
            let restored = session.events.world.party.as_ref().filter(|_| !new_game);
            self.settings.learn_both_arte_paths = restored.map_or(defaults.both_paths, |party| {
                party.settings.preferences.learn_both_arte_paths
            });
            self.settings.learn_elemental_artes = restored.map_or(defaults.elemental, |party| {
                party.settings.preferences.learn_elemental_artes || {
                    let rules = &session.data().rules;
                    party
                        .members
                        .iter()
                        .flat_map(|m| &m.training.techniques)
                        .any(|id| rules.techniques[id].menu.elemental_base.is_some())
                }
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
        if let Some(party) = &mut session.events.world.party {
            apply(party);
        }
        if let Some(menu) = session.menu_mut()
            && let Some(checkpoint) = &mut menu.checkpoint
        {
            apply(&mut checkpoint.progress_mut().party);
        }
    }
}

/// Preview the visible menu's draft. Launch overrides never become saved settings.
#[derive(SystemParam)]
pub(crate) struct Graphics<'w> {
    session: Option<Res<'w, Session>>,
    title: Option<Res<'w, crate::saves::title::TitleMenu>>,
    preferences: Option<Res<'w, Preferences>>,
    options: Option<Res<'w, crate::RunOptions>>,
}

impl Graphics<'_> {
    fn settings(&self) -> Option<&CustomizeSettings> {
        crate::input::active_menu(
            self.session.as_ref().and_then(|session| session.menu()),
            self.title.as_ref().map(|title| &title.0),
        )
        .and_then(|(_, menu)| menu.preferences())
        .or_else(|| self.preferences.as_ref().map(|p| &p.settings))
        .or_else(|| {
            let party = self.session.as_ref()?.events.world.party.as_ref()?;
            Some(&party.settings.preferences)
        })
    }

    pub fn enhanced_lighting(&self) -> bool {
        !self.options.as_ref().is_some_and(|o| o.classic_lighting)
            && self.settings().is_none_or(|s| s.enhanced_lighting)
    }

    pub fn speculative_smoothing(&self) -> bool {
        self.options.as_ref().is_some_and(|o| {
            (o.speculative || self.settings().is_some_and(|s| s.experimental_high_fps))
                && !o.headless()
                && o.replay.is_none()
                && o.capture_at.is_none()
        })
    }
}

/// Runs before save loading and session retirement. Customize commits its draft
/// on exit, after any destructive changes have been confirmed.
pub(crate) fn update(world: &mut World) {
    let Some(preferences) = world.get_resource::<Preferences>() else {
        return;
    };
    let settings = world
        .get_resource::<Session>()
        .and_then(|session| session.events.world.party.as_ref())
        .map(|party| preferences.global_settings(&party.settings.preferences))
        .filter(|settings| settings != &preferences.settings);
    if let Some(settings) = settings {
        if let Err(error) = world.resource_mut::<Preferences>().commit(settings) {
            crate::saves::report(
                world,
                Err(error.context("Settings applied, but config.toml could not be saved")),
            );
        }
    } else if preferences.retry_at.is_some_and(|at| Instant::now() >= at) {
        // The player saw the original error. Retry even at the title, where
        // no party exists, without reporting the same failure on every attempt.
        let _ = world.resource_mut::<Preferences>().persist();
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
        resonance_content::observe!(
            preferences.settings.enhanced_lighting,
            preferences.settings.text_language => "english",
            preferences.settings.audio_language => "english",
            preferences.settings.display_mode => DisplayMode::Windowed,
            preferences.settings.resolution => [640, 480],
            !preferences.settings.vsync,
            !preferences.settings.experimental_high_fps,
            preferences.settings.graphics_backend => GraphicsBackend::Automatic,
        );
        preferences.commit(preferences.settings.clone())?;
        let written: toml::Table = toml::from_str(&fs::read_to_string(&path)?)?;
        assert_eq!(written["enhanced_lighting"].as_bool(), Some(true));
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
                enhanced_lighting: false,
                resolution: [1920, 1080],
                ..preferences.settings.clone()
            };
            preferences.commit(settings.clone())?;
            assert_eq!(Preferences::load(path.clone())?.settings, settings);
        }
        Ok(())
    }

    #[test]
    fn pending_language_is_saved_only_after_application_and_retried_at_title() -> Result<()> {
        use std::io::Read;
        let assets = crate::test_support::Overlay::base()?;
        assets.write(
            "localization/french/language.jsonc",
            br#"{"label":"French"}"#,
        )?;
        let english = assets.library()?;
        let french = Library::open_with_languages(&assets.path(), &[], "french", "english")?;
        let root = tempfile::tempdir()?;
        let path = root.path().join("config.toml");
        let mut prefs = Preferences::load(path.clone())?;
        prefs.use_library_defaults(&english)?;
        let initial = prefs.settings.clone();
        prefs.commit(initial.clone())?;
        let mut reader = fs::File::open(&path)?;
        let changed = CustomizeSettings {
            text_language: "french".into(),
            message_speed: 7,
            ..initial.clone()
        };
        prefs.commit(changed.clone())?;
        // A reader already holding the previous file sees a complete old snapshot.
        let mut old = String::new();
        reader.read_to_string(&mut old)?;
        drop(reader);
        assert_eq!(toml::from_str::<CustomizeSettings>(&old)?, initial);
        let saved = Preferences::load(path.clone())?.settings;
        assert_eq!(saved.text_language, "english");
        assert_eq!(saved.message_speed, 7);
        prefs.reject_languages(&english);
        assert_eq!(prefs.settings, saved);

        prefs.commit(changed.clone())?;
        let backup = root.path().join("backup");
        fs::rename(&path, &backup)?;
        fs::create_dir(&path)?;
        assert!(prefs.accept_languages(&french).is_err());
        fs::remove_dir(&path)?;
        fs::rename(backup, &path)?;
        let mut world = World::new();
        world.insert_resource(prefs);
        update(&mut world);
        assert_eq!(Preferences::load(path.clone())?.settings, saved);
        assert!(world.resource::<Preferences>().retry_at.is_some());
        world.resource_mut::<Preferences>().retry_at = Some(Instant::now());
        update(&mut world);
        assert!(world.resource::<Preferences>().retry_at.is_none());
        assert_eq!(Preferences::load(path)?.settings, changed);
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
