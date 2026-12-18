//! Native customization choices and defaults to `game/options.jsonc`.
use crate::{dol, text};
use anyhow::{Result, ensure};
use resonance_content::{
    menu_data::{CustomizeOption, CustomizeSettings, Volumes, WindowColors, button_sprite},
    options::{self, Document},
};
use std::{collections::BTreeMap, fs, path::Path};

pub fn cook(extracted: &Path, library: &Path) -> Result<()> {
    let exe = fs::read(extracted.join("disc1/sys/main.dol"))?;
    let document = convert(&exe)?;
    crate::output::json(&library.join(options::PATH), &document)
}

fn colors(row: &[u8]) -> WindowColors {
    let rgba = |start| row[start..start + 4].try_into().unwrap();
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

fn convert(exe: &[u8]) -> Result<Document> {
    #[derive(serde::Deserialize)]
    struct EngineOptions {
        options: BTreeMap<String, CustomizeOption>,
        confirmations: BTreeMap<String, String>,
    }
    let mut engine: EngineOptions = serde_json::from_str(include_str!("options-engine.json"))?;
    let names = text::table::<14>(exe, 0x80219cc0)?;
    let help = text::table::<14>(exe, 0x8019ac94)?;
    // The fourteenth native row is the reset action.
    for ((key, name), description) in options::OPTIONS.into_iter().zip(names).zip(help).take(13) {
        engine
            .options
            .insert(key.into(), CustomizeOption { name, description });
    }
    let mut labels = BTreeMap::new();
    for (name, address) in [
        ("cancel_help", 0x8019aa40),
        ("default_help", 0x8019aa44),
        ("cancel", 0x8019aa48),
        ("default", 0x8019aa4c),
        ("on", 0x8035ca7c),
        ("off", 0x8035ca80),
        ("stereo", 0x8035cae4),
        ("mono", 0x8035cae8),
    ] {
        labels.insert(name.into(), text::pointer(exe, address)?);
    }
    for (name, address) in [("color", 0x8035cbd4), ("volume", 0x8035cbd8)] {
        labels.insert(name.into(), text::string(exe, address)?);
    }
    let theme_colors = dol::slice(exe, 0x8019ad10, 84)?;
    let original = dol::slice(exe, 0x80219cf8, 48)?;
    let enabled = |mask| original[1] & mask != 0;
    let defaults = CustomizeSettings {
        message_speed: original[0],
        battle_rank: original[15],
        window: (original[7] >> 4) & 3,
        background: original[7] & 15,
        colors: colors(&original[16..44]),
        volumes: Volumes {
            music: original[2],
            effects: original[3],
            voice: original[4],
            battle_effects: original[5],
            battle_voice: original[6],
        },
        stereo: enabled(2),
        battle_voiceover: enabled(128),
        event_voiceover: enabled(64),
        skit_notifications: enabled(32),
        movie_subtitles: enabled(16),
        battle_auto_zoom: enabled(8),
        rumble: enabled(4),
        ..Default::default()
    };
    let themes: [_; 3] = std::array::from_fn(|i| colors(&theme_colors[i * 28..]));
    let controls = options::BUTTONS
        .into_iter()
        .zip(&original[8..15])
        .map(|(button, &index)| {
            let action = options::ACTIONS
                .get(usize::from(index))
                .ok_or_else(|| anyhow::anyhow!("unknown action {index} for button {button}"))?;
            Ok((button.into(), (*action).into()))
        })
        .collect::<Result<_>>()?;
    let document = Document {
        options: engine.options,
        difficulties: named(options::DIFFICULTIES, text::table(exe, 0x8019aa18)?),
        actions: named(options::ACTIONS, text::table(exe, 0x8019aa24)?),
        color_groups: named(options::COLOR_GROUPS, text::table(exe, 0x8019adcc)?),
        volume_channels: named(options::VOLUME_CHANNELS, text::table(exe, 0x8019ae48)?),
        defaults: options::Defaults::from_settings(&defaults, &themes, controls)?,
        themes: named(options::WINDOWS, themes),
        labels,
        confirmations: engine.confirmations,
    };
    document.validated_defaults()?;
    for (&glyph, button) in dol::slice(exe, 0x8035caec, 7)?.iter().zip(options::BUTTONS) {
        ensure!(
            glyph == button_sprite(&format!("{button}_pressed"))?,
            "unsupported control button glyph roles"
        );
    }
    Ok(document)
}

fn named<T, const N: usize>(names: [&str; N], values: [T; N]) -> BTreeMap<String, T> {
    names.map(String::from).into_iter().zip(values).collect()
}
