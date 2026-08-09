//! Localized training manual, name editor and customization documents.
use crate::{
    Language, menu_labels, output,
    source::Source,
    text::{self, Menu},
};
use anyhow::{Context, Result, ensure};
use resonance_content::{menu_data::*, options};
use std::{collections::BTreeMap, path::Path};

pub(crate) fn cook(source: &Source, library: &Path) -> Result<()> {
    let menu = source.menu()?;
    output::json(&library.join(MANUAL_PATH), &manual(&menu)?)?;
    output::json(&library.join(RENAME_PATH), &rename(&menu)?)?;
    let options = customize(&menu, source)?;
    options.validated_defaults()?;
    output::json(&library.join(options::PATH), &options)
}

fn manual(source: &Menu<'_>) -> Result<TrainingManual> {
    // 0x510b50 filters this nine-by-five grid using these counts and flags.
    let names = source.directory(0x8b95f8)?;
    let topics = source.directory(0x8b9610)?;
    let counts = source.image.slice(0x768e9c, MANUAL_CHAPTERS)?;
    let flags = source.image.slice(0x770a68, MANUAL_CHAPTERS * 5)?;
    let mut chapters = Vec::new();
    for (chapter, &count) in counts.iter().enumerate() {
        ensure!(
            (1..=5).contains(&count),
            "invalid Steam manual chapter length"
        );
        let mut entries = Vec::new();
        for topic in 0..usize::from(count) {
            let index = chapter * 5 + topic;
            let name = source.caption(topics, index as u32 * 2)?;
            let body = source.word(topics + index as u32 * 8 + 4)?;
            let paragraphs = source
                .bank
                .menu_paragraphs(body)?
                .iter()
                .map(|text| match index {
                    // Basic attacks, EX Skills, both combo topics and setting orders.
                    // The Unison diagrams retain their distinct A/B assignments.
                    1 | 5 | 10 | 11 | 21 => text::action_prompt(text),
                    _ => resonance_importer::decode_menu_text(text, 9),
                })
                .collect::<Result<_>>()?;
            entries.push(ManualTopic {
                name,
                learned_flag: u16::from(flags[index]),
                paragraphs,
            });
        }
        chapters.push(ManualChapter {
            name: source.caption(names, chapter as u32)?,
            topics: entries,
        });
    }
    let data = TrainingManual {
        title: source.caption(source.directory(0x8b943c)?, 3)?,
        chapters,
    };
    data.validate()?;
    Ok(data)
}

fn rename(source: &Menu<'_>) -> Result<RenameData> {
    // Labels: 0x50c538; default names: 0x50d4f6. The keyboard has its own
    // language directory, independent of the initial party-name directory.
    let labels = source.directory(0x8bfcf0)?;
    let label = |index| source.caption(labels, index);
    let names = source.directory(0x8bfcd8)?;
    let keyboard = source.directory(0x8bfcc0)?;
    let data = RenameData {
        defaults: (0..9)
            .map(|i| {
                Ok((
                    crate::characters::source_key(i + 1)?,
                    source.caption(names, i)?,
                ))
            })
            .collect::<Result<_>>()?,
        keyboard: source.caption(keyboard, 0)?,
        heading: label(0)?,
        delete: label(1)?,
        default: label(2)?,
        commands: [label(3)?, label(4)?, label(5)?],
    };
    data.validate()?;
    Ok(data)
}

fn named<T>(names: &[&str], values: impl IntoIterator<Item = T>) -> BTreeMap<String, T> {
    names.iter().map(|s| (*s).to_owned()).zip(values).collect()
}

fn colors(row: &[u8]) -> WindowColors {
    let rgba = |at| row[at..at + 4].try_into().unwrap();
    WindowColors {
        menu: rgba(0),
        dialogue: rgba(4),
        choice: rgba(8),
        popup: rgba(12),
        shade_top: rgba(16),
        shade_bottom: rgba(20),
        selection: rgba(24),
    }
}

pub(super) fn window_themes(image: &crate::pe::Image) -> Result<([WindowColors; 3], u8)> {
    let rows = image.slice(0x7838d4, 3 * 28)?;
    let window = (image.byte(0x8c5b0c + 0xaa)? >> 2) & 3;
    ensure!(window < 3, "invalid default window");
    Ok((std::array::from_fn(|i| colors(&rows[i * 28..])), window))
}

fn customize(source: &Menu<'_>, steam: &Source) -> Result<options::Document> {
    let mut engine = match steam.language {
        Language::English => options::engine().clone(),
        Language::French => serde_json::from_str(include_str!("menu_settings/french.json"))?,
        Language::Spanish => serde_json::from_str(include_str!("menu_settings/spanish.json"))?,
        Language::German => serde_json::from_str(include_str!("menu_settings/german.json"))?,
        Language::Italian => serde_json::from_str(include_str!("menu_settings/italian.json"))?,
    };
    let caption = menu_labels::localization(steam)?;
    // Steam's keyboard-only prompts don't describe our controller editor.
    // Reuse the matching native commands and the display preview question.
    for (key, source) in [
        ("keymap_back", "mn_custom_button_back"),
        ("action_cancel", "mn_custom_button_cancel"),
        ("action_menu", "mn_custom_button_menu"),
        ("action_move_left", "mn_custom_move_left"),
        ("action_move_right", "mn_custom_move_right"),
        ("action_walk", "mn_custom_button_walk"),
        ("display_fullscreen", "mn_custom_text_full_screen"),
    ] {
        engine.labels.insert(key.into(), caption(source)?);
    }
    // Graphics API and sampling technique names are shared across languages.
    for (key, value) in &options::engine().labels {
        engine
            .labels
            .entry(key.clone())
            .or_insert_with(|| value.clone());
    }
    engine.confirmations.insert(
        "display".into(),
        caption("mn_custom_text_ask_settings")?.replace('\u{a0}', " "),
    );
    engine
        .options
        .get_mut("resolution")
        .context("missing resolution option")?
        .name = caption("mn_custom_text_resolution")?;
    let names = source.directory(0x8c6550)?;
    let help = source.directory(0x8c6568)?;
    let labels = source.directory(0x8c6688)?;
    // Movie subtitles use the string eleven places after the first caption,
    // with no row in the language directory. The controls row keeps its engine text.
    for (index, &key) in (0..).zip(&options::OPTIONS[..13]) {
        let text = |table| match index {
            10 => source
                .bank
                .menu(source.word(table)? + 11, encoding_rs::WINDOWS_1252),
            11 | 12 => source.caption(table, index - 1),
            _ => source.caption(table, index),
        };
        engine.options.entry(key.into()).or_insert(CustomizeOption {
            name: text(names)?,
            description: text(help)?,
        });
    }
    let (themes, window) = window_themes(source.image)?;
    let native = source.image.slice(0x8c5b0c, 0x11c)?;
    let defaults = CustomizeSettings {
        message_speed: native[0],
        battle_rank: native[0xb9],
        window,
        background: native[0xaa] >> 4,
        colors: themes[usize::from(window)].clone(),
        volumes: Volumes {
            music: native[0xa5],
            effects: native[0xa6],
            voice: native[0xa7],
            battle_effects: native[0xa8],
            battle_voice: native[0xa9],
        },
        stereo: native[0xa4] & 1 != 0,
        battle_voiceover: native[1] & 1 != 0,
        event_voiceover: native[1] & 2 != 0,
        skit_notifications: native[1] & 4 != 0,
        movie_subtitles: native[1] & 8 != 0,
        battle_auto_zoom: native[1] & 16 != 0,
        rumble: native[1] & 32 != 0,
        ..Default::default()
    };
    let controls = named(&options::BUTTONS, options::ACTIONS.map(String::from));
    let mut captions = engine.labels;
    captions.extend([
        ("stereo".into(), "STEREO".into()),
        ("mono".into(), "MONO".into()),
        ("color".into(), "□".into()),
        ("volume".into(), "♪".into()),
    ]);
    for (directory, keys) in [
        (0x8c66a0, ["audio_english", "audio_japanese"]),
        (0x8c6640, ["cancel_help", "default_help"]),
        (0x8c6580, ["on", "off"]),
    ] {
        for (key, value) in keys.into_iter().zip(source.strings(directory, 2)?) {
            captions.insert(key.into(), value);
        }
    }
    captions.insert("cancel".into(), source.caption(labels, 13)?);
    captions.insert("default".into(), source.caption(labels, 14)?);
    let mut actions = source.strings(0x8c6628, 6)?;
    actions.insert(4, engine.delay_spell);
    let mut volumes = source.strings(0x8c6610, 5)?;
    volumes.push(engine.audio_output);
    Ok(options::Document {
        options: engine.options,
        difficulties: named(&options::DIFFICULTIES, source.strings(0x8c65b0, 3)?),
        actions: named(&options::ACTIONS, actions),
        color_groups: named(
            &options::COLOR_GROUPS,
            (1..=7)
                .map(|i| source.caption(labels, i))
                .collect::<Result<Vec<_>>>()?,
        ),
        volume_channels: named(&options::VOLUME_CHANNELS, volumes),
        defaults: options::Defaults::from_settings(&defaults, &themes, controls)?,
        themes: named(&options::WINDOWS, themes),
        labels: captions,
        confirmations: engine.confirmations,
    })
}
