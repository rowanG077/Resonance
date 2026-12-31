#[path = "common/action.rs"]
mod action;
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
fn press(menu: &mut Menu, action: Action) {
    menu.step(action.input());
    for _ in 0..40 {
        menu.step(Default::default());
    }
}
fn sequence(menu: &mut Menu, actions: &[Action]) {
    for &action in actions {
        press(menu, action);
    }
}

fn select_reset(menu: &mut Menu) -> usize {
    select_row(menu, 0);
    press(menu, Up);
    menu.ui.get("menu::customize_state::row", -1) as usize
}

fn reset(menu: &mut Menu, defaults: bool) {
    select_reset(menu);
    menu.ui
        .set_instance("menu::customize_state::defaults", defaults.into());
    press(menu, Accept);
}

fn assert_no_preview(menu: &Menu) {
    assert!(menu.customize.display_preview.is_none());
}

fn keep_display(menu: &mut Menu) {
    assert!(menu.customize.display_preview.is_some());
    press(menu, Accept);
    assert_no_preview(menu);
}

fn selected_resolution(menu: &Menu) -> [u32; 2] {
    [
        menu.ui.get("menu::customize_state::choice", 0) as u32,
        menu.ui.get("menu::customize_state::height", 0) as u32,
    ]
}

fn select_resolution(menu: &mut Menu, value: [u32; 2]) {
    press(menu, Accept);
    for _ in 0..menu.customize.resolution_choices().len() {
        if selected_resolution(menu) == value {
            break;
        }
        press(menu, Down);
    }
    assert_eq!(selected_resolution(menu), value);
    let previous = menu.customize.display_state();
    press(menu, Accept);
    assert_eq!(menu.customize.draft.resolution, value);
    if value == previous.resolution {
        assert_no_preview(menu);
    } else {
        let preview = menu.customize.display_preview.unwrap();
        assert_eq!(preview.previous, previous);
        assert_eq!(preview.remaining_secs, 15);
    }
}

fn select_row(menu: &mut Menu, row: usize) {
    menu.ui
        .set_instance("menu::customize_state::row", row as i32);
    menu.ui
        .set_instance("menu::customize_state::first", row.saturating_sub(8) as i32);
}

#[test]
fn resolution_preview_preserves_the_session_override_and_saved_mode() -> anyhow::Result<()> {
    let original = CustomizeSettings {
        display_mode: DisplayMode::Fullscreen,
        ..Default::default()
    };
    let mut menu = Menu::title_customize(original.clone(), data())?;
    press(&mut menu, Idle);
    menu.customize.display_mode_override = Some(DisplayMode::Windowed);
    select_row(&mut menu, RESOLUTION_OPTION);
    select_resolution(&mut menu, [800, 600]);
    assert_eq!(menu.customize.display_mode(), DisplayMode::Windowed);
    assert_eq!(menu.customize.draft.display_mode, DisplayMode::Fullscreen);
    press(&mut menu, Cancel);
    assert_eq!(menu.customize.draft, original);
    assert_eq!(menu.customize.display_mode(), DisplayMode::Windowed);
    press(&mut menu, Cancel);
    assert!(menu.closed);
    assert_eq!(menu.customize.draft, original);
    Ok(())
}

#[test]
fn only_kept_display_choices_adopt_the_session_mode() -> anyhow::Result<()> {
    for defaults in [None, Some(false), Some(true)] {
        for close in [&[Cancel][..], &[Down, Accept], &[Accept]] {
            let original = CustomizeSettings::default();
            let mut menu = Menu::title_customize(original.clone(), data())?;
            press(&mut menu, Idle);
            menu.customize.display_mode_override = Some(DisplayMode::Borderless);
            if let Some(defaults) = defaults {
                reset(&mut menu, defaults);
            } else {
                select_row(&mut menu, DISPLAY_MODE_OPTION);
                press(&mut menu, Right);
            }
            assert!(menu.customize.display_preview.is_some());
            sequence(&mut menu, close);
            assert_no_preview(&menu);
            if matches!(close, [Accept]) {
                let mode = if defaults.is_some() {
                    DisplayMode::Windowed
                } else {
                    DisplayMode::Fullscreen
                };
                assert_eq!(menu.customize.display_mode_override, None);
                assert_eq!(menu.customize.draft.display_mode, mode);
            } else {
                assert_eq!(menu.customize.draft, original);
                assert_eq!(
                    menu.customize.display_mode_override,
                    Some(DisplayMode::Borderless)
                );
                press(&mut menu, Cancel);
                assert!(menu.closed);
                assert_eq!(menu.customize.draft, original);
            }
        }
    }
    Ok(())
}

#[test]
fn desktop_menu_edits_restore_reset_and_exit_with_committed_choices() -> anyhow::Result<()> {
    let mut data = data();
    data.defaults.display_mode = DisplayMode::Fullscreen;
    data.defaults.resolution = [1920, 1080];
    data.defaults.frame_pacing = FramePacing::SmartVsync;
    data.defaults.text_language = "dutch".into();
    data.defaults.audio_language = "japanese".into();
    let original = CustomizeSettings {
        resolution: [1279, 719],
        ..Default::default()
    };
    let mut menu = Menu::title_customize(original.clone(), data.clone())?;
    press(&mut menu, Idle);
    assert_eq!(select_reset(&mut menu), CUSTOMIZE_OPTIONS);
    let mut languages = Language::ALL.map(TextLanguage::from).to_vec();
    languages.push(TextLanguage {
        id: "dutch".into(),
        label: "Nederlands".into(),
    });
    menu.customize.set_languages(&languages, &audio_choices());
    select_row(&mut menu, FRAME_PACING_OPTION);
    for (action, expected) in [
        (Right, FramePacing::Vsync),
        (Right, FramePacing::SmartVsync),
        (Right, FramePacing::Off),
        (Left, FramePacing::SmartVsync),
    ] {
        press(&mut menu, action);
        assert_eq!(menu.customize.draft.frame_pacing, expected);
        assert_no_preview(&menu);
    }
    press(&mut menu, Down);
    assert_eq!(
        menu.ui.get("menu::customize_state::row", -1) as usize,
        FLEXIBLE_BATTLE_PARTY_OPTION
    );
    select_row(&mut menu, DISPLAY_MODE_OPTION);
    for expected in [
        DisplayMode::Borderless,
        DisplayMode::Fullscreen,
        DisplayMode::Windowed,
    ] {
        press(&mut menu, Right);
        assert_eq!(menu.customize.draft.display_mode, expected);
        keep_display(&mut menu);
    }
    select_row(&mut menu, ANTI_ALIASING_OPTION);
    menu.customize.draft.anti_aliasing = AntiAliasing::SmaaS2x;
    for expected in AntiAliasing::ALL {
        sequence(&mut menu, &[Accept, Down, Accept]);
        assert_eq!(menu.customize.draft.anti_aliasing, expected);
    }
    select_row(&mut menu, RESOLUTION_OPTION);
    select_resolution(&mut menu, [1280, 720]);
    keep_display(&mut menu);
    select_row(&mut menu, TEXT_LANGUAGE_OPTION);
    for language in &languages {
        assert_eq!(menu.customize.draft.text_language, language.id);
        assert_eq!(menu.customize.text_language_label(), language.label);
        press(&mut menu, Right);
    }
    assert_eq!(menu.customize.draft.text_language, "english");
    press(&mut menu, Left);
    assert_eq!(menu.customize.draft.text_language, "dutch");
    assert_eq!(menu.customize.draft.audio_language, "english");
    sequence(&mut menu, &[Down, Right]);
    assert_eq!(menu.customize.draft.audio_language, "japanese");
    assert_eq!(menu.customize.audio_language_label(), "Japanese");
    assert_eq!(menu.customize.draft.text_language, "dutch");
    reset(&mut menu, false);
    assert_eq!(menu.customize.draft, original);
    keep_display(&mut menu);
    reset(&mut menu, true);
    assert_eq!(menu.customize.draft, data.validated_defaults()?);
    keep_display(&mut menu);
    press(&mut menu, Cancel);
    assert!(menu.closed);
    assert_eq!(menu.customize.draft.display_mode, DisplayMode::Fullscreen);
    assert_eq!(menu.customize.draft.resolution, [1920, 1080]);
    assert_eq!(
        menu.preferences().unwrap().frame_pacing,
        FramePacing::SmartVsync
    );
    assert_eq!(menu.preferences().unwrap().text_language, "dutch");
    assert_eq!(menu.preferences().unwrap().audio_language, "japanese");
    Ok(())
}

#[test]
fn a_single_language_selector_preserves_the_hidden_preference() -> anyhow::Result<()> {
    let text = Language::ALL.map(TextLanguage::from);
    let audio = audio_choices();
    let original = CustomizeSettings {
        text_language: "french".into(),
        audio_language: "japanese".into(),
        ..Default::default()
    };
    for option in [TEXT_LANGUAGE_OPTION, AUDIO_LANGUAGE_OPTION] {
        let mut menu = Menu::title_customize(original.clone(), data())?;
        let mut expected = original.clone();
        if option == TEXT_LANGUAGE_OPTION {
            menu.customize.set_languages(&text, &audio[..1]);
            expected.text_language = "english".into();
        } else {
            menu.customize.set_languages(&text[..1], &audio);
            expected.audio_language = "english".into();
        }
        press(&mut menu, Idle);
        assert_eq!(select_reset(&mut menu), CUSTOMIZE_OPTIONS + 1);
        select_row(&mut menu, CUSTOMIZE_OPTIONS);
        press(&mut menu, Left);
        assert_eq!(menu.customize.draft, expected);
        press(&mut menu, Right);
        assert_eq!(menu.customize.draft, original);
        sequence(&mut menu, &[Down, Right, Accept]);
        assert_eq!(menu.customize.draft, expected);
    }
    Ok(())
}

#[test]
fn accepting_the_current_custom_resolution_does_not_resize_or_open_confirmation()
-> anyhow::Result<()> {
    let settings = CustomizeSettings {
        resolution: [1279, 719],
        ..Default::default()
    };
    let mut menu = Menu::title_customize(settings, data())?;
    press(&mut menu, Idle);
    select_row(&mut menu, RESOLUTION_OPTION);
    select_resolution(&mut menu, [1279, 719]);
    assert!(menu.customize.resolution_choices().contains(&[1279, 719]));
    select_resolution(&mut menu, [1280, 720]);
    press(&mut menu, Cancel);
    assert_eq!(menu.customize.draft.resolution, [1279, 719]);
    Ok(())
}

#[test]
fn resolution_changes_require_confirmation_and_revert_to_the_last_kept_size() -> anyhow::Result<()>
{
    let mut menu = Menu::title_customize(CustomizeSettings::default(), data())?;
    press(&mut menu, Idle);
    select_row(&mut menu, RESOLUTION_OPTION);
    sequence(&mut menu, &[Accept, Down]);
    assert_eq!(selected_resolution(&menu), [800, 600]);
    assert_eq!(
        menu.customize.draft.resolution,
        [640, 480],
        "highlighting must not apply"
    );
    press(&mut menu, Cancel);
    assert_no_preview(&menu);
    assert_eq!(menu.customize.draft.resolution, [640, 480]);
    select_resolution(&mut menu, [800, 600]);
    sequence(&mut menu, &[Down, Accept]);
    assert_eq!(menu.customize.draft.resolution, [640, 480]);
    select_resolution(&mut menu, [800, 600]);
    keep_display(&mut menu);
    select_resolution(&mut menu, [960, 720]);
    press(&mut menu, Cancel);
    assert_eq!(menu.customize.draft.resolution, [800, 600]);
    Ok(())
}

#[test]
fn native_and_monitor_resolutions_join_the_presets_and_keep_confirmation() -> anyhow::Result<()> {
    let original = CustomizeSettings {
        display_mode: DisplayMode::Fullscreen,
        resolution: [2001, 1301],
        ..Default::default()
    };
    let mut menu = Menu::title_customize(original.clone(), data())?;
    press(&mut menu, Idle);
    let native = [3024, 1964];
    let mut choices = DISPLAY_RESOLUTIONS.to_vec();
    choices.extend([native, [1512, 982], native, [1920, 1080]]);
    menu.customize.set_resolution_choices(choices, Some(native));
    assert_eq!(menu.customize.native_resolution(), Some(native));
    assert_eq!(
        menu.customize.draft, original,
        "discovery must not alter settings"
    );
    let choices = menu.customize.resolution_choices();
    assert_eq!(choices.len(), DISPLAY_RESOLUTIONS.len() + 2);
    assert!(choices.windows(2).all(|pair| pair[0] < pair[1]));
    select_row(&mut menu, RESOLUTION_OPTION);
    menu.customize.draft.resolution = [2560, 1600];
    select_resolution(&mut menu, native);
    press(&mut menu, Cancel);
    assert_eq!(menu.customize.draft.resolution, [2560, 1600]);
    select_resolution(&mut menu, native);
    keep_display(&mut menu);
    select_resolution(&mut menu, [3440, 1440]);
    press(&mut menu, Cancel);
    assert_eq!(menu.customize.draft.resolution, native);
    // Changing monitors does not resize or silently replace a kept selection.
    press(&mut menu, Accept);
    menu.customize
        .set_resolution_choices(DISPLAY_RESOLUTIONS.to_vec(), Some([1920, 1080]));
    assert_eq!(menu.customize.draft.resolution, native);
    assert_eq!(menu.customize.native_resolution(), Some([1920, 1080]));
    // The next controller tick reconciles the highlighted size.
    menu.step(Idle.input());
    assert_eq!(selected_resolution(&menu), [3440, 1440]);
    press(&mut menu, Cancel);
    assert_eq!(menu.customize.draft.resolution, native);
    Ok(())
}

#[test]
fn held_directions_cannot_restart_a_display_preview_until_released() -> anyhow::Result<()> {
    for direction in [Left, Right] {
        for close in ["timeout", "cancel", "revert", "keep"] {
            let mut menu = Menu::title_customize(CustomizeSettings::default(), data())?;
            press(&mut menu, Idle);
            select_row(&mut menu, DISPLAY_MODE_OPTION);
            let previous = menu.customize.display_state();
            for _ in 0..60 {
                menu.step(direction.input());
            }
            let candidate = menu.customize.display_state();
            assert_ne!(candidate, previous);
            if close == "timeout" {
                // The presentation host calls this on wall-clock expiry.
                menu.customize.revert_display_change();
            } else {
                if close == "revert" {
                    menu.ui.set_instance("menu::customize_state::keep", 0);
                }
                let mut input = if close == "cancel" { Cancel } else { Accept }.input();
                input.direction = direction.input().direction;
                menu.step(input);
            }
            let expected = if close == "keep" { candidate } else { previous };
            for _ in 0..60 {
                menu.step(direction.input());
                assert_eq!(menu.customize.display_state(), expected, "close {close}");
                assert_no_preview(&menu);
            }
            menu.step(Idle.input());
            menu.step(direction.input());
            assert_ne!(
                menu.customize.display_state(),
                expected,
                "a fresh press must work"
            );
            assert!(menu.customize.display_preview.is_some());
            // If neutral was already observed when the dialog closed, the
            // next fresh press works without requiring another idle tick.
            menu.step(Idle.input());
            menu.customize.revert_display_change();
            let restored = menu.customize.display_state();
            menu.step(direction.input());
            assert_ne!(menu.customize.display_state(), restored);
            assert!(menu.customize.display_preview.is_some());
        }
    }
    Ok(())
}

#[test]
fn display_defaults_validate_before_the_menu_can_open() -> anyhow::Result<()> {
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
fn aa_dropdown_filters_choices_and_cancel_keeps_the_draft() -> anyhow::Result<()> {
    let mut menu = Menu::title_customize(CustomizeSettings::default(), data())?;
    press(&mut menu, Idle);
    select_row(&mut menu, ANTI_ALIASING_OPTION);
    menu.customize.set_anti_aliasing_choices(&[
        AntiAliasing::Off,
        AntiAliasing::SmaaUltra,
        AntiAliasing::Msaa4,
    ]);
    sequence(&mut menu, &[Accept, Down, Down]);
    assert_eq!(menu.customize.draft.anti_aliasing, AntiAliasing::Msaa4);
    press(&mut menu, Cancel);
    assert_no_preview(&menu);
    assert_eq!(menu.customize.draft.anti_aliasing, AntiAliasing::Msaa4);
    sequence(&mut menu, &[Accept, Up, Accept]);
    assert_no_preview(&menu);
    assert_eq!(menu.customize.draft.anti_aliasing, AntiAliasing::SmaaUltra);
    Ok(())
}

#[test]
fn unavailable_aa_is_normalized_on_open_reset_and_cancel_without_another_frame()
-> anyhow::Result<()> {
    let mut data = data();
    data.defaults.anti_aliasing = AntiAliasing::SmaaS2x;
    let mut menu = Menu::title_customize(
        CustomizeSettings {
            anti_aliasing: AntiAliasing::Msaa8,
            ..Default::default()
        },
        data,
    )?;
    menu.customize.set_anti_aliasing_choices(&[
        AntiAliasing::Off,
        AntiAliasing::SmaaUltra,
        AntiAliasing::Msaa4,
    ]);
    assert_eq!(menu.customize.draft.anti_aliasing, AntiAliasing::Msaa4);
    press(&mut menu, Idle);
    reset(&mut menu, true);
    assert_eq!(menu.customize.draft.anti_aliasing, AntiAliasing::SmaaUltra);
    reset(&mut menu, false);
    assert_eq!(menu.customize.draft.anti_aliasing, AntiAliasing::Msaa4);
    Ok(())
}

#[test]
fn backend_dropdown_selects_without_a_countdown_and_applies_on_restart() -> anyhow::Result<()> {
    use GraphicsBackend::*;
    let mut menu = Menu::title_customize(CustomizeSettings::default(), data())?;
    press(&mut menu, Idle);
    menu.customize
        .set_backend_choices(&[Automatic, Dx12, Vulkan], Dx12, false);
    select_row(&mut menu, GRAPHICS_BACKEND_OPTION);
    sequence(&mut menu, &[Accept, Down]);
    assert_eq!(menu.customize.draft.graphics_backend, Automatic);
    press(&mut menu, Cancel);
    assert_eq!(menu.customize.draft.graphics_backend, Automatic);
    sequence(&mut menu, &[Accept, Down, Accept]);
    assert_no_preview(&menu);
    assert_eq!(menu.customize.draft.graphics_backend, Dx12);
    sequence(&mut menu, &[Accept, Down, Accept]);
    assert_no_preview(&menu);
    assert_eq!(menu.customize.draft.graphics_backend, Vulkan);
    assert_eq!(menu.customize.active_backend, Some(Dx12));
    assert_eq!(
        serde_json::to_value(&menu.customize.draft)?["graphics_backend"],
        "vulkan"
    );
    // Display previews still need confirmation and never undo the next-launch backend.
    select_row(&mut menu, RESOLUTION_OPTION);
    select_resolution(&mut menu, [800, 600]);
    press(&mut menu, Cancel);
    assert_eq!(menu.customize.draft.resolution, [640, 480]);
    assert_eq!(menu.customize.draft.graphics_backend, Vulkan);
    press(&mut menu, Cancel);
    assert_eq!(menu.customize.draft.graphics_backend, Vulkan);
    Ok(())
}

#[test]
fn graphics_options_require_named_rows_and_keep_declared_defaults() -> anyhow::Result<()> {
    let doc = data();
    let defaults = doc.validated_defaults()?;
    assert_eq!(doc.options.len(), CUSTOMIZE_OPTIONS);
    assert_eq!(doc.option_name(GRAPHICS_BACKEND_OPTION), "graphics_backend");
    assert_eq!(doc.option_name(FRAME_PACING_OPTION), "frame_pacing");
    assert_eq!(defaults.graphics_backend, GraphicsBackend::Automatic);
    assert_eq!(defaults.frame_pacing, FramePacing::Off);
    for key in ["graphics_backend", "frame_pacing"] {
        let mut incomplete = doc.clone();
        incomplete.options.remove(key);
        assert_eq!(
            incomplete.validated_defaults().unwrap_err().to_string(),
            format!("missing option entry {key}")
        );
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
fn backend_choices_handle_moved_configs_and_default_and_cancel_actions() -> anyhow::Result<()> {
    use GraphicsBackend::*;
    let mut data = data();
    data.defaults.graphics_backend = Metal;
    let mut menu = Menu::title_customize(
        CustomizeSettings {
            graphics_backend: Dx12,
            ..Default::default()
        },
        data,
    )?;
    press(&mut menu, Idle);
    menu.customize
        .set_backend_choices(&[Automatic, Vulkan], Vulkan, true);
    assert_eq!(menu.customize.draft.graphics_backend, Dx12);
    assert!(menu.customize.backend_override);
    select_row(&mut menu, GRAPHICS_BACKEND_OPTION);
    sequence(&mut menu, &[Accept, Cancel]);
    assert_eq!(menu.customize.draft.graphics_backend, Dx12);
    sequence(&mut menu, &[Accept, Down, Accept]);
    assert_no_preview(&menu);
    // Reset only uses modes this host can support, even with modded defaults.
    reset(&mut menu, true);
    assert_eq!(menu.customize.draft.graphics_backend, Automatic);
    assert_no_preview(&menu);
    select_row(&mut menu, GRAPHICS_BACKEND_OPTION);
    sequence(&mut menu, &[Accept, Down, Accept]);
    assert_eq!(menu.customize.draft.graphics_backend, Vulkan);
    // The top Cancel action restores the editor's original settings.
    reset(&mut menu, false);
    assert_eq!(menu.customize.draft.graphics_backend, Dx12);
    assert_no_preview(&menu);
    Ok(())
}

#[test]
fn empty_host_action_cannot_steal_confirm_but_can_record_a_free_function_key() -> anyhow::Result<()>
{
    use resonance_content::input::{PhysicalInput, StandardAction};
    let mut settings = CustomizeSettings::default();
    settings
        .keymap
        .assign(StandardAction::Confirm, PhysicalInput::Key("F1".into()));
    settings.keymap.bindings[StandardAction::Fullscreen as usize].clear();
    let mut menu = Menu::title_customize(settings, data())?;
    press(&mut menu, Idle);
    select_row(&mut menu, 6);
    press(&mut menu, Accept);
    menu.ui.set_instance(
        "menu::customize_state::button",
        StandardAction::Fullscreen as i32,
    );
    press(&mut menu, Accept);
    menu.capture_physical(&Default::default());
    menu.capture_physical(&[PhysicalInput::Key("F1".into())].into());
    menu.capture_physical(&Default::default());
    assert!(menu.notice.as_ref().unwrap().contains("navigation"));
    let map = &menu.customize.draft.keymap;
    assert!(
        map.get(StandardAction::Confirm)
            .contains(&PhysicalInput::Key("F1".into()))
    );
    assert!(map.get(StandardAction::Fullscreen).is_empty());
    press(&mut menu, Cancel);
    assert!(menu.notice.is_none());
    press(&mut menu, Accept);
    menu.capture_physical(&Default::default());
    menu.capture_physical(&[PhysicalInput::Key("F2".into())].into());
    menu.capture_physical(&Default::default());
    assert_eq!(
        menu.customize.draft.keymap.get(StandardAction::Fullscreen),
        &[PhysicalInput::Key("F2".into())]
    );
    Ok(())
}
