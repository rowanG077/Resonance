use super::*;
use Step::*;
use action::Action::{self, *};
use resonance_content::{
    localization::{Language, TextLanguage},
    menu_data::*,
    options,
};
use resonance_game::menu::Menu;

fn data() -> options::Document {
    resonance_content::test_support::options(["Normal", "Hard", "Mania"])
}
fn audio_choices() -> [TextLanguage; 2] {
    [
        Language::English.into(),
        TextLanguage {
            id: "japanese".into(),
            label: "Japanese".into(),
        },
    ]
}
// Keep all physical controls on the same animation clock. Row selection is
// the only shortcut. Resizing and resetting still use the real menu prompts.
#[derive(Clone, Copy)]
enum Step {
    Button(Action),
    Row(usize),
    Size([u32; 2]),
    Keep,
    Reset(bool),
}
impl From<Action> for Step {
    fn from(key: Action) -> Self {
        Button(key)
    }
}

#[track_caller]
fn drive(menu: &mut Menu, step: impl Into<Step>) {
    match step.into() {
        Button(action) => {
            action::press_for(menu, action, 40);
        }
        Row(row) => menu_fixture::customize_row(menu, row),
        Keep => {
            assert!(menu.customize.display_preview.is_some());
            drive(menu, Accept);
            assert!(menu.customize.display_preview.is_none());
        }
        Reset(defaults) => {
            select_reset(menu);
            menu.ui
                .set_instance("menu::customize_state::defaults", defaults.into());
            drive(menu, Accept);
        }
        Size(value) => {
            drive(menu, Accept);
            for _ in 0..menu.customize.resolution_choices().len() {
                if selected_resolution(menu) == value {
                    break;
                }
                drive(menu, Down);
            }
            assert_eq!(selected_resolution(menu), value);
            let previous = menu.customize.display_state();
            drive(menu, Accept);
            assert_eq!(menu.customize.draft.resolution, value);
            if value == previous.resolution {
                assert!(menu.customize.display_preview.is_none());
            } else {
                let preview = menu.customize.display_preview.unwrap();
                assert_eq!(preview.previous, previous);
                assert_eq!(preview.remaining_secs, 15);
            }
        }
    }
}

fn open(settings: CustomizeSettings) -> Result<Menu> {
    let mut menu = Menu::title_customize(settings, data())?;
    drive(&mut menu, Idle);
    Ok(menu)
}

const AA_CHOICES: [AntiAliasing; 3] = [
    AntiAliasing::Off,
    AntiAliasing::SmaaUltra,
    AntiAliasing::Msaa4,
];

fn select_reset(menu: &mut Menu) -> usize {
    drive(menu, Row(0));
    drive(menu, Up);
    menu.ui.get("menu::customize_state::row", -1) as usize
}

fn selected_resolution(menu: &Menu) -> [u32; 2] {
    [
        menu.ui.get("menu::customize_state::choice", 0) as u32,
        menu.ui.get("menu::customize_state::height", 0) as u32,
    ]
}

#[test]
fn resolution_preview_preserves_the_session_override_and_saved_mode() -> Result<()> {
    let original = CustomizeSettings {
        display_mode: DisplayMode::Fullscreen,
        ..Default::default()
    };
    let mut menu = open(original.clone())?;
    menu.customize.display_mode_override = Some(DisplayMode::Windowed);
    run_steps!(|key| drive(&mut menu, key);
        [Row(RESOLUTION_OPTION), Size([800, 600])]
            menu.customize.display_mode() => DisplayMode::Windowed;
        [] menu.customize.draft.display_mode => DisplayMode::Fullscreen;
        [Cancel] menu.customize.draft => original;
        [] menu.customize.display_mode() => DisplayMode::Windowed;
        [Cancel] menu.closed;
        [] menu.customize.draft => original;
    );
    Ok(())
}

#[test]
fn only_kept_display_choices_adopt_the_session_mode() -> Result<()> {
    use DisplayMode::{Borderless, Fullscreen, Windowed};
    // Resets offer the windowed default, direct edits advance to fullscreen.
    for (open_preview, mode) in [
        (&[Row(DISPLAY_MODE_OPTION), Button(Right)][..], Fullscreen),
        (&[Reset(false)], Windowed),
        (&[Reset(true)], Windowed),
    ] {
        for close in [&[Cancel][..], &[Down, Accept], &[Accept]] {
            let original = CustomizeSettings::default();
            let mut menu = open(original.clone())?;
            menu.customize.display_mode_override = Some(Borderless);
            for step in open_preview {
                drive(&mut menu, *step);
            }
            assert!(menu.customize.display_preview.is_some());
            for &key in close {
                drive(&mut menu, key);
            }
            assert!(menu.customize.display_preview.is_none());
            if matches!(close, [Accept]) {
                assert_eq!(menu.customize.display_mode_override, None);
                assert_eq!(menu.customize.draft.display_mode, mode);
            } else {
                run_steps!(|key| drive(&mut menu, key);
                    [] menu.customize.draft => original;
                    [] menu.customize.display_mode_override => Some(Borderless);
                    [Cancel] menu.closed;
                    [] menu.customize.draft => original;
                );
            }
        }
    }
    Ok(())
}

#[test]
fn desktop_menu_edits_restore_reset_and_exit_with_committed_choices() -> Result<()> {
    let mut data = data();
    data.defaults.display_mode = DisplayMode::Fullscreen;
    data.defaults.resolution = [1920, 1080];
    data.defaults.vsync = true;
    data.defaults.experimental_high_fps = true;
    data.defaults.text_language = "dutch".into();
    data.defaults.audio_language = "japanese".into();
    let original = CustomizeSettings {
        resolution: [1279, 719],
        ..Default::default()
    };
    let mut menu = Menu::title_customize(original.clone(), data.clone())?;
    drive(&mut menu, Idle);
    assert_eq!(select_reset(&mut menu), CUSTOMIZE_OPTIONS);
    let mut languages = Language::ALL.map(TextLanguage::from).to_vec();
    languages.push(TextLanguage {
        id: "dutch".into(),
        label: "Nederlands".into(),
    });
    menu.customize.set_languages(&languages, &audio_choices());
    run_steps!(|key| drive(&mut menu, key);
        [Row(VSYNC_OPTION), Left] menu.customize.display_preview.is_none();
        [Row(EXPERIMENTAL_HIGH_FPS_OPTION), Left] menu.customize.display_preview.is_none();
        [] menu.customize.draft.vsync;
        [] menu.customize.draft.experimental_high_fps;
        [Row(DISPLAY_MODE_OPTION)];
    );
    for expected in [
        DisplayMode::Borderless,
        DisplayMode::Fullscreen,
        DisplayMode::Windowed,
    ] {
        drive(&mut menu, Right);
        assert_eq!(menu.customize.draft.display_mode, expected);
        drive(&mut menu, Keep);
    }
    drive(&mut menu, Row(ANTI_ALIASING_OPTION));
    menu.customize.draft.anti_aliasing = AntiAliasing::SmaaS2x;
    for expected in AntiAliasing::ALL {
        run_steps!(|key| drive(&mut menu, key);
            [Accept, Down, Accept] menu.customize.draft.anti_aliasing => expected;
        );
    }
    run_steps!(|key| drive(&mut menu, key);
        [Row(RESOLUTION_OPTION), Size([1280, 720]), Keep, Row(TEXT_LANGUAGE_OPTION)];
    );
    for language in &languages {
        assert_eq!(menu.customize.draft.text_language, language.id);
        assert_eq!(menu.customize.text_language_label(), language.label);
        drive(&mut menu, Right);
    }
    run_steps!(|key| drive(&mut menu, key);
        [] menu.customize.draft.text_language => "english";
        [Left] menu.customize.draft.text_language => "dutch";
        [] menu.customize.draft.audio_language => "english";
        [Down, Right] menu.customize.draft.audio_language => "japanese";
        [] menu.customize.audio_language_label() => "Japanese";
        [] menu.customize.draft.text_language => "dutch";
        [Reset(false)] menu.customize.draft => original;
        [Keep, Reset(true)] menu.customize.draft => data.validated_defaults()?;
        [Keep, Cancel] menu.closed;
        [] menu.customize.draft.display_mode => DisplayMode::Fullscreen;
        [] menu.customize.draft.resolution => [1920, 1080];
    );
    let saved = menu.preferences().unwrap();
    observe!("saved desktop settings";
        saved.vsync;
        saved.experimental_high_fps;
        saved.text_language => "dutch";
        saved.audio_language => "japanese";
    );
    Ok(())
}

#[test]
fn a_single_language_selector_preserves_the_hidden_preference() -> Result<()> {
    let text = Language::ALL.map(TextLanguage::from);
    let audio = audio_choices();
    let original = CustomizeSettings {
        text_language: "french".into(),
        audio_language: "japanese".into(),
        ..Default::default()
    };
    for (languages, voices) in [(&text[..], &audio[..1]), (&text[..1], &audio[..])] {
        let mut menu = Menu::title_customize(original.clone(), data())?;
        menu.customize.set_languages(languages, voices);
        let mut expected = original.clone();
        if languages.len() > 1 {
            expected.text_language = "english".into();
        } else {
            expected.audio_language = "english".into();
        }
        drive(&mut menu, Idle);
        assert_eq!(select_reset(&mut menu), CUSTOMIZE_OPTIONS + 1);
        run_steps!(|key| drive(&mut menu, key);
            [Row(CUSTOMIZE_OPTIONS), Left] menu.customize.draft => expected;
            [Right] menu.customize.draft => original;
            [Down, Right, Accept] menu.customize.draft => expected;
        );
    }
    Ok(())
}

#[test]
fn accepting_the_current_custom_resolution_does_not_resize_or_open_confirmation() -> Result<()> {
    let settings = CustomizeSettings {
        resolution: [1279, 719],
        ..Default::default()
    };
    let mut menu = open(settings)?;
    run_steps!(|key| drive(&mut menu, key);
        [Row(RESOLUTION_OPTION), Size([1279, 719])]
            menu.customize.resolution_choices().contains(&[1279, 719]);
        [Size([1280, 720]), Cancel] menu.customize.draft.resolution => [1279, 719];
    );
    Ok(())
}

#[test]
fn resolution_changes_require_confirmation_and_revert_to_the_last_kept_size() -> Result<()> {
    let mut menu = open(CustomizeSettings::default())?;
    run_steps!(|key| drive(&mut menu, key);
        [Row(RESOLUTION_OPTION), Accept, Down] selected_resolution(&menu) => [800, 600];
        [] menu.customize.draft.resolution => [640, 480], "highlighting must not apply";
        [Cancel] menu.customize.display_preview.is_none();
        [] menu.customize.draft.resolution => [640, 480];
        [Size([800, 600]), Down, Accept] menu.customize.draft.resolution => [640, 480];
        [Size([800, 600]), Keep, Size([960, 720]), Cancel]
            menu.customize.draft.resolution => [800, 600];
    );
    Ok(())
}

#[test]
fn native_and_monitor_resolutions_join_the_presets_and_keep_confirmation() -> Result<()> {
    let original = CustomizeSettings {
        display_mode: DisplayMode::Fullscreen,
        resolution: [2001, 1301],
        ..Default::default()
    };
    let mut menu = open(original.clone())?;
    let native = [3024, 1964];
    let mut choices = DISPLAY_RESOLUTIONS.to_vec();
    choices.extend([native, [1512, 982], native, [1920, 1080]]);
    menu.customize.set_resolution_choices(choices, Some(native));
    observe!("native resolution";
        menu.customize.native_resolution() => Some(native);
        menu.customize.draft => original, "discovery must not alter settings";
    );
    let choices = menu.customize.resolution_choices();
    assert_eq!(choices.len(), DISPLAY_RESOLUTIONS.len() + 2);
    assert!(choices.windows(2).all(|pair| pair[0] < pair[1]));
    drive(&mut menu, Row(RESOLUTION_OPTION));
    menu.customize.draft.resolution = [2560, 1600];
    run_steps!(|key| drive(&mut menu, key);
        [Size(native), Cancel] menu.customize.draft.resolution => [2560, 1600];
        [Size(native), Keep, Size([3440, 1440]), Cancel] menu.customize.draft.resolution => native;
    );
    // Changing monitors does not resize or silently replace a kept selection.
    drive(&mut menu, Accept);
    menu.customize
        .set_resolution_choices(DISPLAY_RESOLUTIONS.to_vec(), Some([1920, 1080]));
    assert_eq!(menu.customize.draft.resolution, native);
    assert_eq!(menu.customize.native_resolution(), Some([1920, 1080]));
    // The next controller tick reconciles the highlighted size.
    menu.step(Idle.input());
    assert_eq!(selected_resolution(&menu), [3440, 1440]);
    drive(&mut menu, Cancel);
    assert_eq!(menu.customize.draft.resolution, native);
    Ok(())
}

#[test]
fn held_directions_cannot_restart_a_display_preview_until_released() -> Result<()> {
    // A held direction accompanies every answer except the wall-clock timeout.
    for direction in [Left, Right] {
        for (close, answer, revert) in [
            ("timeout", None, true),
            ("cancel", Some(Cancel), true),
            ("revert", Some(Accept), true),
            ("keep", Some(Accept), false),
        ] {
            let mut menu = open(CustomizeSettings::default())?;
            drive(&mut menu, Row(DISPLAY_MODE_OPTION));
            let previous = menu.customize.display_state();
            for _ in 0..60 {
                menu.step(direction.input());
            }
            let candidate = menu.customize.display_state();
            assert_ne!(candidate, previous);
            if let Some(action) = answer {
                if matches!(action, Accept) && revert {
                    menu.ui.set_instance("menu::customize_state::keep", 0);
                }
                let mut input = action.input();
                input.direction = direction.input().direction;
                menu.step(input);
            } else {
                menu.customize.revert_display_change();
            }
            let expected = if revert { previous } else { candidate };
            for _ in 0..60 {
                menu.step(direction.input());
                assert_eq!(menu.customize.display_state(), expected, "close {close}");
                assert!(menu.customize.display_preview.is_none());
            }
            // A neutral sample releases the lock, even when it arrives
            // while the fresh preview is still open, before timeout.
            for released_before_close in [false, true] {
                menu.step(Idle.input());
                if released_before_close {
                    menu.customize.revert_display_change();
                }
                let previous = if released_before_close {
                    menu.customize.display_state()
                } else {
                    expected
                };
                menu.step(direction.input());
                assert_ne!(
                    menu.customize.display_state(),
                    previous,
                    "{close} fresh press"
                );
                assert!(menu.customize.display_preview.is_some());
            }
        }
    }
    Ok(())
}

#[test]
fn display_defaults_validate_before_the_menu_can_open() -> Result<()> {
    let doc = data();
    for resolution in [[0, 480], [640, 0], [8193, 480]] {
        let mut invalid = doc.clone();
        invalid.defaults.resolution = resolution;
        assert!(invalid.validated_defaults().is_err());
    }
    let mut missing = doc;
    missing.options.remove("resolution");
    assert!(
        missing.validated_defaults().is_err(),
        "every engine option must be authored"
    );
    Ok(())
}

#[test]
fn aa_dropdown_filters_choices_and_cancel_keeps_the_draft() -> Result<()> {
    let mut menu = open(CustomizeSettings::default())?;
    drive(&mut menu, Row(ANTI_ALIASING_OPTION));
    menu.customize.set_anti_aliasing_choices(&AA_CHOICES);
    run_steps!(|key| drive(&mut menu, key);
        [Accept, Down, Down] menu.customize.draft.anti_aliasing => AntiAliasing::Msaa4;
        [Cancel] menu.customize.display_preview.is_none();
        [] menu.customize.draft.anti_aliasing => AntiAliasing::Msaa4;
        [Accept, Up, Accept] menu.customize.display_preview.is_none();
        [] menu.customize.draft.anti_aliasing => AntiAliasing::SmaaUltra;
    );
    Ok(())
}

#[test]
fn unavailable_aa_is_normalized_on_open_reset_and_cancel_without_another_frame() -> Result<()> {
    let mut data = data();
    data.defaults.anti_aliasing = AntiAliasing::SmaaS2x;
    let settings = CustomizeSettings {
        anti_aliasing: AntiAliasing::Msaa8,
        ..Default::default()
    };
    let mut menu = Menu::title_customize(settings, data)?;
    menu.customize.set_anti_aliasing_choices(&AA_CHOICES);
    run_steps!(|key| drive(&mut menu, key);
        [] menu.customize.draft.anti_aliasing => AntiAliasing::Msaa4;
        [Idle, Reset(true)] menu.customize.draft.anti_aliasing => AntiAliasing::SmaaUltra;
        [Reset(false)] menu.customize.draft.anti_aliasing => AntiAliasing::Msaa4;
    );
    Ok(())
}

#[test]
fn backend_dropdown_selects_without_a_countdown_and_applies_on_restart() -> Result<()> {
    use GraphicsBackend::*;
    let mut menu = open(CustomizeSettings::default())?;
    menu.customize
        .set_backend_choices(&[Automatic, Dx12, Vulkan], Dx12, false);
    run_steps!(|key| drive(&mut menu, key);
        [Row(GRAPHICS_BACKEND_OPTION), Accept, Down]
            menu.customize.draft.graphics_backend => Automatic;
        [Cancel] menu.customize.draft.graphics_backend => Automatic;
        [Accept, Down, Accept] menu.customize.display_preview.is_none();
        [] menu.customize.draft.graphics_backend => Dx12;
        [Accept, Down, Accept] menu.customize.display_preview.is_none();
        [] menu.customize.draft.graphics_backend => Vulkan;
        [] menu.customize.active_backend => Some(Dx12);
        [] serde_json::to_value(&menu.customize.draft)?["graphics_backend"] => "vulkan";
        // Display previews still need confirmation and never undo the next-launch backend.
        [Row(RESOLUTION_OPTION), Size([800, 600]), Cancel]
            menu.customize.draft.resolution => [640, 480];
        [] menu.customize.draft.graphics_backend => Vulkan;
        [Cancel] menu.customize.draft.graphics_backend => Vulkan;
    );
    Ok(())
}

#[test]
fn graphics_options_require_named_rows_and_keep_declared_defaults() -> Result<()> {
    let doc = data();
    let defaults = doc.validated_defaults()?;
    assert_eq!(doc.options.len(), CUSTOMIZE_OPTIONS);
    assert_eq!(doc.option_name(GRAPHICS_BACKEND_OPTION), "graphics_backend");
    assert_eq!(doc.option_name(VSYNC_OPTION), "vsync");
    assert_eq!(defaults.graphics_backend, GraphicsBackend::Automatic);
    assert!(!defaults.vsync);
    for key in ["graphics_backend", "vsync"] {
        let mut incomplete = doc.clone();
        incomplete.options.remove(key);
        assert_eq!(
            incomplete.validated_defaults().unwrap_err().to_string(),
            format!("missing option entry {key}")
        );
    }
    for key in ["graphics_backend", "vsync", "experimental_high_fps"] {
        let mut defaults = serde_json::to_value(&doc.defaults)?;
        defaults.as_object_mut().unwrap().remove(key);
        assert!(serde_json::from_value::<options::Defaults>(defaults).is_err());
        let mut saved = serde_json::to_value(CustomizeSettings::default())?;
        saved.as_object_mut().unwrap().remove(key);
        assert!(serde_json::from_value::<CustomizeSettings>(saved).is_err());
    }
    Ok(())
}

#[test]
fn backend_choices_handle_moved_configs_and_default_and_cancel_actions() -> Result<()> {
    use GraphicsBackend::*;
    let mut data = data();
    data.defaults.graphics_backend = Metal;
    let settings = CustomizeSettings {
        graphics_backend: Dx12,
        ..Default::default()
    };
    let mut menu = Menu::title_customize(settings, data)?;
    drive(&mut menu, Idle);
    menu.customize
        .set_backend_choices(&[Automatic, Vulkan], Vulkan, true);
    run_steps!(|key| drive(&mut menu, key);
        [] menu.customize.draft.graphics_backend => Dx12;
        [] menu.customize.backend_override;
        [Row(GRAPHICS_BACKEND_OPTION), Accept, Cancel]
            menu.customize.draft.graphics_backend => Dx12;
        [Accept, Down, Accept] menu.customize.display_preview.is_none();
        // Reset only uses modes this host can support, even with modded defaults.
        [Reset(true)] menu.customize.draft.graphics_backend => Automatic;
        [] menu.customize.display_preview.is_none();
        [Row(GRAPHICS_BACKEND_OPTION), Accept, Down, Accept]
            menu.customize.draft.graphics_backend => Vulkan;
        // The top Cancel action restores the editor's original settings.
        [Reset(false)] menu.customize.draft.graphics_backend => Dx12;
        [] menu.customize.display_preview.is_none();
    );
    Ok(())
}

#[test]
fn empty_host_action_cannot_steal_confirm_but_can_record_a_free_function_key() -> Result<()> {
    use resonance_content::input::{
        PhysicalInput::Key,
        StandardAction::{Confirm, Fullscreen},
    };
    let mut settings = CustomizeSettings::default();
    settings.keymap.assign(Confirm, Key("F1".into()));
    settings.keymap.bindings[Fullscreen as usize].clear();
    let mut menu = open(settings)?;
    let key = |id: &str| Key(id.to_owned());
    drive(&mut menu, Row(6));
    drive(&mut menu, Accept);
    menu.ui
        .set_instance("menu::customize_state::button", Fullscreen as i32);
    let record = |menu: &mut Menu, id: &str| {
        drive(menu, Accept);
        menu_fixture::capture(menu, &[key(id)].into());
    };
    run_steps!(|id| record(&mut menu, id);
        ["F1"] menu.notice.as_ref().unwrap().contains("navigation");
        [] menu.customize.draft.keymap.get(Confirm).contains(&key("F1"));
        [] menu.customize.draft.keymap.get(Fullscreen).is_empty();
    );
    drive(&mut menu, Cancel);
    assert!(menu.notice.is_none());
    record(&mut menu, "F2");
    assert_eq!(menu.customize.draft.keymap.get(Fullscreen), &[key("F2")]);
    Ok(())
}
