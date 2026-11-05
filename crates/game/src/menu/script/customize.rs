//! Settings are edited as a draft. The script owns focus, choice indices,
//! scrolling, message timing and confirmation policy. The host validates and applies
//! each edit, including the display host's timed rollback.
use super::*;
use crate::menu::customize::Customize;
use resonance_content::menu_data::{
    ANTI_ALIASING_OPTION, AUDIO_LANGUAGE_OPTION, CustomizeSettings, DisplayMode,
    GRAPHICS_BACKEND_OPTION, RESOLUTION_OPTION, TEXT_LANGUAGE_OPTION,
};
use resonance_content::{input::StandardAction, options};
use symphonia_script::stdlib::TextStore;

menu_enum!(
    FINISH,
    "game::customize::Finish",
    Finish {
        KeepDisplay,
        RevertDisplay,
        RestoreArtes,
        ForgetAndCommit,
        Commit,
    }
);
menu_enum!(
    BINDING,
    "game::customize::Binding",
    Binding {
        Record,
        Clear,
        Reset,
        Dismiss
    }
);

// Name each switch once for both directions of the settings transfer.
macro_rules! switches {
    ($($name:ident),+ $(,)?) => {
        const SWITCHES: Type = record!("game::customize::Switches", $($name: Bool),+);
        fn switches(d: &CustomizeSettings) -> [bool; SWITCHES.slots()] {
            [$(d.$name),+]
        }
        fn set_switches(d: &mut CustomizeSettings, values: &[i32]) {
            let [$($name),+] = values else { unreachable!() };
            $(d.$name = *$name != 0;)+
        }
    };
}
switches! {
    battle_voiceover, event_voiceover, skit_notifications, movie_subtitles, battle_auto_zoom,
    rumble, vsync, experimental_high_fps, flexible_battle_party, combined_battles,
    learn_elemental_artes, learn_both_arte_paths,
}

const COLOR: Type = array(&I32, 4);
const PALETTE: Type = array(&COLOR, options::COLOR_GROUPS.len());
menu_record! {
    SETTINGS = customize::Settings;
    fn settings(s: &Customize) {
        let d = &s.draft;
        let [text, audio] = s.languages();
        let language = |choices: &[resonance_content::localization::TextLanguage], id: &str| {
            choices.iter().position(|l| l.id == id).map_or(-1, |i| i as i32)
        };
    } -> {
        message_speed = d.message_speed, battle_rank = d.battle_rank,
        window = d.window, background = d.background,
        display_mode = s.display_mode() as i32,
        text_language = language(text, &d.text_language),
        audio_language = language(audio, &d.audio_language),
        width = d.resolution[0] as i32, height = d.resolution[1] as i32,
        anti_aliasing = d.anti_aliasing as i32, graphics_backend = d.graphics_backend as i32,
        stereo: Bool = d.stereo, volumes: [I32; 5] = d.volumes.channels(),
        colors: PALETTE = d.colors.groups(), switches: SWITCHES = switches(d),
    }
}

menu_record! {
    DISPLAY = customize::Display;
    fn display(s: &Customize, data: &options::Document, t: &mut TextStore) {
        let d = &s.draft;
        let mut caption = |key| t.insert(paint::menu_label(&data.labels, key).script()?);
    } -> {
        mode: TEXT = caption(s.display_mode().label_key())?,
        native: Bool = s.native_resolution() == Some(d.resolution),
        antialiasing: TEXT = caption(d.anti_aliasing.label_key())?,
        backend: TEXT = caption(d.graphics_backend.label_key())?,
        available: Bool = s.backend_choices().contains(&d.graphics_backend),
        active: TEXT = s.active_backend.map_or(Ok(-1), |backend| caption(backend.label_key()))?,
        overridden: Bool = s.backend_override,
    }
}

// Validate the whole replacement before changing either the draft or its preview.
// Preserve hidden languages, unavailable backends and session overrides on unrelated edits.
fn apply(s: &mut Customize, values: &[i32]) -> Result<(), String> {
    let (&[speed, rank, window, background], rest) = values.split_first_chunk().unwrap();
    let (&[mode, text, audio], rest) = rest.split_first_chunk().unwrap();
    let (&[w, h, aa, backend, stereo], rest) = rest.split_first_chunk().unwrap();
    let byte = |v| u8::try_from(v).map_err(|_| "invalid settings value");
    let previous = s.display_state();
    let mut next = s.draft.clone();
    next.message_speed = byte(speed)?;
    next.battle_rank = byte(rank)?;
    next.window = byte(window)?;
    next.background = byte(background)?;
    next.stereo = stereo != 0;
    let (levels, rest) = rest.split_at(next.volumes.channels().len());
    for (i, &v) in levels.iter().enumerate() {
        *next.volumes.channel_mut(i) = byte(v)?;
    }
    let (colors, flags) = rest.split_at(options::COLOR_GROUPS.len() * 4);
    for (i, &v) in colors.iter().enumerate() {
        next.colors.group_mut(i / 4)[i % 4] = byte(v)?;
    }
    set_switches(&mut next, flags);
    let [texts, voices] = s.languages();
    for (choices, index, id) in [
        (texts, text, &mut next.text_language),
        (voices, audio, &mut next.audio_language),
    ] {
        if index != -1 {
            let language = choices.get(index as usize).ok_or("invalid language")?;
            if choices.len() == 1 && *id != language.id {
                return Err("unavailable language selector".into());
            }
            id.clone_from(&language.id);
        }
    }
    if aa != next.anti_aliasing as i32 {
        next.anti_aliasing = *s
            .anti_aliasing_choices()
            .iter()
            .find(|v| **v as i32 == aa)
            .ok_or("invalid AA")?;
    }
    if backend != next.graphics_backend as i32 {
        next.graphics_backend = *s
            .backend_choices()
            .iter()
            .find(|v| **v as i32 == backend)
            .ok_or("invalid backend")?;
    }
    let resolution = [w as u32, h as u32];
    if resolution != next.resolution && !s.resolution_choices().contains(&resolution) {
        return Err("unavailable resolution".into());
    }
    next.resolution = resolution;
    let change_mode = mode != s.display_mode() as i32;
    if change_mode {
        if s.display_input_blocked {
            return Err("display input blocked".into());
        }
        next.display_mode = *DisplayMode::ALL
            .get(mode as usize)
            .ok_or("invalid display mode")?;
    }
    next.validate().script()?;
    if change_mode {
        s.display_mode_override = None;
    }
    s.draft = next;
    s.preview_display_change(previous);
    Ok(())
}

fn edit(h: &Host<'_>) -> Result<(), String> {
    h.require_update()?;
    let s = &h.menu.customize;
    h.require_page(
        h.menu.page() == Page::Customize
            && !s.committed
            && !h.menu.needs_physical_capture()
            && s.display_preview.is_none()
            && h.menu.optional.customize_data.is_some(),
    )
}

fn finish(h: &mut Host<'_>, command: i32) -> Result<(), String> {
    h.require_update()?;
    h.require_page(h.menu.page() == Page::Customize)?;
    let s = &mut h.menu.customize;
    if s.display_preview.is_some() {
        if command == Finish::KeepDisplay as i32 {
            s.display_preview = None;
            s.display_input_blocked = true;
        } else if command == Finish::RevertDisplay as i32 {
            s.revert_display_change();
        } else {
            return Err("display confirmation required".into());
        }
        return Ok(());
    }
    edit(h)?;
    let forget = h.menu.customize.forget_confirmation_key().is_some();
    if forget && command == Finish::RestoreArtes as i32 {
        h.menu.customize.cancel_forgetting();
    } else if (forget && command == Finish::ForgetAndCommit as i32)
        || (!forget && command == Finish::Commit as i32)
    {
        if h.menu.checkpoint.is_some() {
            h.stage_party()?;
        }
        h.menu.commit_customize();
    } else {
        return Err("invalid settings confirmation".into());
    }
    Ok(())
}

fn binding(menu: &mut Menu, command: i32, index: usize) -> Result<bool, String> {
    let action = *StandardAction::ALL
        .get(index)
        .ok_or("invalid control action")?;
    let s = &mut menu.customize;
    let data = menu
        .optional
        .customize_data
        .as_ref()
        .ok_or("missing options")?;
    if command == Binding::Record as i32 {
        s.record_binding(menu.scripts.drafts_mut(), action);
    } else if command == Binding::Clear as i32 {
        let cleared = s.clear_binding(data, action);
        menu.notice.clone_from(&s.binding_message);
        return Ok(cleared);
    } else if command == Binding::Reset as i32 {
        s.reset_bindings(data);
    } else if command == Binding::Dismiss as i32 {
        s.binding_message = None;
    } else {
        return Err("invalid keymap operation".into());
    }
    Ok(true)
}

fn document(menu: &Menu) -> Result<&options::Document, String> {
    Ok(&menu.customize_data().script()?.document)
}

menu_record! {
    CHOICE = customize::Choice;
    fn choice(menu: &Menu, id: usize, index: usize, t: &mut TextStore) {
        let s = &menu.customize;
        let mut label = |key| t.insert(paint::menu_label(&document(menu)?.labels, key).script()?);
        let (value, height, native, label) = match id {
            RESOLUTION_OPTION => {
                let size = *s.resolution_choices().get(index).ok_or("invalid size")?;
                (size[0] as i32, size[1] as i32, s.native_resolution() == Some(size), -1)
            }
            ANTI_ALIASING_OPTION => {
                let aa = *s.anti_aliasing_choices().get(index).ok_or("invalid AA")?;
                (aa as i32, 0, false, label(aa.label_key())?)
            }
            GRAPHICS_BACKEND_OPTION => {
                let backend = *s.backend_choices().get(index).ok_or("invalid backend")?;
                (backend as i32, 0, false, label(backend.label_key())?)
            }
            _ => return Err("invalid graphics option".into()),
        };
    } -> {
        value, height, native: Bool, label: TEXT,
    }
}

fn captions<const N: usize>(
    t: &mut TextStore,
    table: &std::collections::BTreeMap<String, String>,
    keys: [&str; N],
) -> Result<[i32; N], String> {
    map_array(keys, |key| {
        t.insert(paint::menu_label(table, key).script()?)
    })
}

menu_reads! {
    customize::draft() => |h| {
        let menu = h.page(Page::Customize)?;
        let s = &menu.customize;
        let [text, audio] = s.languages();
    } -> Draft {
        actions = StandardAction::ALL.len() as i32,
        preview_seconds = s.display_preview.map_or(0, |p| p.remaining_secs),
        forget: Bool = s.forget_confirmation_key().is_some(),
        recording: Bool = menu.drafts().key_capture.is_some(),
        display_blocked: Bool = s.display_input_blocked,
        text_languages = text.len() as i32, audio_languages = audio.len() as i32,
        settings: SETTINGS = settings(s)?,
    };
    customize::graphics(option_id: usize, value, height) => |h| {
        let s = &h.page(Page::Customize)?.customize;
        let (count, applied) = s
            .graphics_options(option_id)
            .ok_or("invalid graphics option")?;
        let index = s.graphics_index(option_id, value, height).unwrap_or(0);
    } -> Graphics {
        count = count as i32,
        applied = applied.map_or(-1, |i| i as i32),
        index = index as i32,
    };
    customize::choice(option_id: usize, index: usize) -> CHOICE => |h, t| {
        values(choice(h.page(Page::Customize)?, option_id, index, t)?)
    };
    customize::theme(window: usize) -> PALETTE => |h| {
        let data = document(h.page(Page::Customize)?)?;
        let key = options::WINDOWS.get(window).ok_or("invalid window theme")?;
        Ok(data.themes[*key].groups().result())
    };
    customize::option(option_id: usize) => |h, t| {
        let menu = h.page(Page::Customize)?;
        let data = document(menu)?;
        let s = &menu.customize;
        let language = match option_id {
            TEXT_LANGUAGE_OPTION => Some((s.text_language_label(), &s.draft.text_language)),
            AUDIO_LANGUAGE_OPTION => Some((s.audio_language_label(), &s.draft.audio_language)),
            0..TEXT_LANGUAGE_OPTION => None,
            _ => return Err("invalid option".into()),
        };
        // A language may supply its own font only after the switch.
        let language = if let Some((name, fallback)) = language {
            if h.font().is_some_and(|font| !name.chars().all(|ch| font.covers(ch))) {
                static WARNING: std::sync::Once = std::sync::Once::new();
                WARNING.call_once(|| eprintln!("Cannot draw language name {name:?} with the current font."));
                t.insert(fallback)?
            } else {
                t.insert(name)?
            }
        } else {
            -1
        };
        let description = data.option_description(option_id);
        let length = description.chars().filter(|ch| !ch.is_control())
            .take(usize::from(u16::MAX)).count();
    } -> Option {
        name: TEXT = t.insert(data.option_name(option_id))?,
        description: TEXT = t.insert(description)?,
        length = length as i32, language: TEXT,
    };
    customize::labels() => |h, t| {
        let menu = h.page(Page::Customize)?;
        let data = document(menu)?;
        let s = &menu.customize;
    } -> Labels {
        display: DISPLAY = display(s, data, t)?,
        difficulties: [TEXT; options::DIFFICULTIES.len()] =
            captions(t, &data.difficulties, options::DIFFICULTIES)?,
        channels: [TEXT; options::VOLUME_CHANNELS.len()] =
            captions(t, &data.volume_channels, options::VOLUME_CHANNELS)?,
        colors: [TEXT; options::COLOR_GROUPS.len()] =
            captions(t, &data.color_groups, options::COLOR_GROUPS)?,
        confirmation: TEXT = match s.forget_confirmation_key() {
            Some(key) => t.insert(data.confirmation(key).script()?)?,
            None => -1,
        },
    };
    customize::controls() => |h, t| {
        let menu = h.page(Page::Customize)?;
        let data = document(menu)?;
    } -> Controls {
        actions: [TEXT; StandardAction::ALL.len()] =
            captions(t, &data.labels, StandardAction::ALL.map(StandardAction::label_key))?,
        message: TEXT = menu.customize.binding_message.as_ref().map_or(Ok(-1), |message| t.insert(message))?,
    };
}

menu_api! {
    customize::edit(settings: [SETTINGS]) => |h| {
        edit(h)?;
        apply(&mut h.menu.customize, settings)?;
        Ok(DONE)
    };
    customize::begin_choice(option_id: usize) -> CHOICE => |h| {
        edit(h)?;
        let s = &mut h.menu.customize;
        if option_id == RESOLUTION_OPTION {
            s.include_draft_resolution();
        }
        let (_, applied) = s.graphics_options(option_id).ok_or("invalid graphics option")?;
        values(choice(h.menu, option_id, applied.unwrap_or(0), &mut h.texts)?)
    };
    customize::finish(command: FINISH) => |h| {
        finish(h, command)?;
        Ok(DONE)
    };
    customize::binding(command: BINDING, action_index: usize) -> Bool => |h| {
        edit(h)?;
        scalar(binding(h.menu, command, action_index)?)
    };
    customize::reset(defaults: Bool) => |h| {
        edit(h)?;
        let data = h.menu.optional.customize_data.as_ref().ok_or("missing options")?;
        h.menu.customize.reset_draft(data, defaults);
        Ok(DONE)
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use resonance_content::menu_data::{
        CustomizeSettings, DISPLAY_MODE_OPTION, DisplayMode, LEARN_ELEMENTAL_ARTES_OPTION,
    };
    use resonance_events::input::Button::{Accept, Cancel, Down, Left, Right, Up};

    fn editor(row: usize) -> anyhow::Result<Menu> {
        editor_with(row, Catalog::stock()?)
    }

    fn editor_with(row: usize, scripts: Arc<Catalog>) -> anyhow::Result<Menu> {
        let document = resonance_content::test_support::options(["Normal", "Hard", "Mania"]);
        let mut menu = Menu::title_customize(
            CustomizeSettings {
                learn_elemental_artes: true,
                ..Default::default()
            },
            document,
        )?;
        menu.install_scripts(scripts)?;
        menu.ui
            .set_instance("menu::customize_state::row", row as i32);
        menu.ui
            .set_instance("menu::customize_state::first", row.saturating_sub(8) as i32);
        menu.prime_page()?;
        for _ in 0..11 {
            assert_eq!(menu.step(Default::default()), None);
            assert!(
                menu.script_frame()
                    .is_some_and(|frame| frame.managed && frame.paint.is_some())
            );
            assert_eq!(menu.ui.get("menu::customize_state::row", 0), row as i32);
        }
        Ok(menu)
    }

    #[test]
    fn failed_customize_layout_rolls_back_title_commit_and_field_settings() -> anyhow::Result<()> {
        use crate::{Checkpoint, field::FieldCheckpoint};

        let scripts = Arc::new(test_controller(
            "customize",
            "page::paint();",
            r#"page::paint();
               if customize_state::closing {
                   game::paint::frame(0.0, 0.0, -1.0, 32.0, false, false, game::paint::WindowStyle::Normal);
               }"#,
        )?);
        for field in [false, true] {
            let mut menu = editor_with(0, scripts.clone())?;
            let original = menu.customize.draft.clone();
            if field {
                let mut checkpoint = FieldCheckpoint::fixture();
                checkpoint.progress.party.settings.preferences = original.clone();
                menu.checkpoint = Some(Checkpoint::Field(checkpoint));
                menu.direct = false;
            }
            tap(&mut menu, Right, Some(ServiceCue::Navigate.raw()));
            assert_ne!(menu.customize.draft, original);
            let cancel = press(Cancel);
            assert_eq!(menu.step(cancel), Some(ServiceCue::Error.raw()));
            let error = menu.take_failure().expect("invalid window");
            assert!(
                format!("{error:#}").contains("menu dimensions"),
                "{error:#}"
            );
            assert!(!menu.customize.committed);
            if field {
                assert_eq!(menu.party().settings.preferences, original);
                assert!(menu.take_party_changes().is_none());
            }
        }
        Ok(())
    }

    #[test]
    fn invalid_volume_rejects_the_whole_settings_edit() -> anyhow::Result<()> {
        let scripts = test_controller(
            "customize",
            "s.message_speed = speed;",
            "s.message_speed = speed; s.display_mode = 1; s.volumes[0] = 128;",
        )?;
        let mut menu = editor_with(0, Arc::new(scripts))?;
        menu.customize.display_mode_override = Some(DisplayMode::Fullscreen);
        let original = menu.customize.draft.clone();
        assert_eq!(menu.step(press(Right)), Some(ServiceCue::Error.raw()));
        let error = menu.take_failure().expect("invalid volume");
        assert!(format!("{error:#}").contains("invalid customization settings"));
        assert_eq!(menu.customize.draft, original);
        assert_eq!(menu.customize.display_mode(), DisplayMode::Fullscreen);
        assert!(menu.customize.display_preview.is_none());
        Ok(())
    }

    #[test]
    fn slider_edits_preserve_other_color_and_audio_channels() -> anyhow::Result<()> {
        let mut menu = editor(4)?;
        menu.customize.draft.colors.menu[0] = 252;
        let mut expected = menu.customize.draft.clone();
        tap(&mut menu, Accept, Some(2));
        tap(&mut menu, Down, Some(1));
        tap(&mut menu, Right, Some(1));
        expected.colors.menu[0] = 255;
        assert_eq!(menu.customize.draft, expected);

        let mut menu = editor(5)?;
        menu.customize.draft.volumes.music = 127;
        let mut expected = menu.customize.draft.clone();
        tap(&mut menu, Accept, Some(2));
        tap(&mut menu, Left, None);
        tap(&mut menu, Up, Some(1));
        tap(&mut menu, Right, Some(1));
        expected.volumes.music = 120;
        expected.stereo = !expected.stereo;
        assert_eq!(menu.customize.draft, expected);
        Ok(())
    }

    #[test]
    fn settings_confirm_display_and_arte_changes_explicitly() -> anyhow::Result<()> {
        let mut menu = editor(DISPLAY_MODE_OPTION)?;
        tap(&mut menu, Right, Some(1));
        assert_eq!(menu.customize.display_mode(), DisplayMode::Borderless);
        tap(&mut menu, Down, Some(1));
        tap(&mut menu, Accept, Some(3));
        assert_eq!(menu.customize.display_mode(), DisplayMode::Windowed);

        let mut menu = editor(LEARN_ELEMENTAL_ARTES_OPTION)?;
        tap(&mut menu, Right, Some(1));
        tap(&mut menu, Cancel, Some(2));
        assert_eq!(menu.ui.get("menu::customize_state::panel", 0), -1);
        assert_eq!(menu.ui.get("menu::customize_state::yes", 1), 0);
        tap(&mut menu, Accept, Some(2));
        assert!(menu.customize.draft.learn_elemental_artes);
        tap(&mut menu, Right, Some(1));
        tap(&mut menu, Cancel, Some(2));
        tap(&mut menu, Up, Some(1));
        tap(&mut menu, Accept, Some(2));
        assert!(!menu.customize.draft.learn_elemental_artes);
        assert_eq!(menu.ui.get("menu::customize_state::closing", 0), 1);
        assert!(menu.customize.committed);
        Ok(())
    }
}
