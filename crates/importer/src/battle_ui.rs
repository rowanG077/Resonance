//! Native HUD art in the shared 640 × 480 battle layout.
use crate::{effect_atlas, prelude::*, ui_images};
use image::{RgbaImage, imageops};
use resonance_content::{
    battle_ui::{Art, Captions, document},
    characters::NATIVE_PARTY_NAMES,
    font::{BitmapFont, Glyph, Key},
};

mod atlas;
mod layout;

/// All media is authored by this owner; no source-edition UI branches reach runtime.
pub(crate) fn cook(source: &Source, library: &Path) -> Result<()> {
    let directory = effect_atlas::Directory::read(&source.executable)?;
    let (mut atlas, portraits) = hud(source, &directory)?;
    let font = font(source, library, &atlas.page(0)?)?;
    library.publish(&Key::from_entry_path(document::FONT)?, &font)?;
    let mut art = layout::read(&source.executable, &mut atlas, library)?;
    atlas.commands(library, &mut art.commands)?;
    let portraits = source.package(&portraits)?;
    requirements!("battle portrait count changed" => portraits.len() == art.portraits.len());
    for (index, name) in NATIVE_PARTY_NAMES.iter().enumerate() {
        let pixels = ui_images::read(source, portraits.name(index, "missing battle portrait")?)?;
        let pixels = portrait_expressions(&pixels)?;
        let path = format!("ui/battle/portraits/{name}.ktx2");
        art.portraits[index] = Some(ui_images::write_sized(library, &path, &pixels, (64, 256))?);
    }
    labels(source, library, art, font)?;
    eprintln!("  Battle UI: shared HUD, battle font and nine portraits");
    Ok(())
}

fn hud<'a>(
    source: &Source,
    directory: &'a effect_atlas::Directory,
) -> Result<(atlas::Atlas<'a>, String)> {
    let usual = source.battle()?;
    let images = usual.nested(4, "missing resident battle images")?;
    let name = images.name(3, "missing battle HUD atlas")?;
    let portraits = images.name(2, "missing battle portrait directory")?;
    let atlas = atlas::Atlas::new(ui_images::read(source, name)?, directory.get(name))?;
    Ok((atlas, portraits.to_owned()))
}

/// The controller labels at (480, 240) are the only localized cells in the
/// HUD sheet. Shared-target markers sample them from the battle font page.
pub(crate) fn localized(source: &Source, english: &Path, stage: &Path) -> Result<()> {
    let directory = effect_atlas::Directory::read(&source.executable)?;
    let (atlas, _) = hud(source, &directory)?;
    let font = font(source, stage, &atlas.page(0)?)?;
    let art = english.load(document::PATH)?;
    labels(source, stage, art, font)
}

fn labels(source: &Source, library: &Path, mut art: Art<String>, font: BitmapFont) -> Result<()> {
    let menu = source.menu()?;
    let slot = menu.slot;
    let text = |address| {
        menu.bank
            .plain(menu.word(address)?, encoding_rs::WINDOWS_1252)
    };
    for (index, name) in art.commands.names.iter_mut().enumerate() {
        *name = text(0x7c5db4 + (slot - 1) * 32 + index as u32 * 4)?;
    }
    art.commands.cancel_escape = text(0x7c5e6c + (slot - 1) * 24)?;
    art.commands.selector_labels = [
        text(0x7c5e74 + (slot - 1) * 24)?,
        text(0x7c5e78 + (slot - 1) * 24)?,
    ];
    art.feedback.item_label = text(0x7db13c + (slot - 1) * 60)?;
    art.feedback.unison_ready = text(0x7db12c + (slot - 1) * 60)?;
    art.notices.escaped = text(0x7300c8 + (slot - 1) * 8)?;
    art.notices.defeated = text(0x7300cc + (slot - 1) * 8)?;
    // Preserve the existing English result wording and stat abbreviations.
    if source.language == crate::Language::English {
        art.captions.voice_subtitles = voice_subtitles(&menu)?;
    } else {
        art.captions = captions(&menu)?;
    }
    let validation = art.clone().with_font(font);
    validation.validate()?;
    validation.validate_required_dialogue(&validation.font)?;
    library.save(document::PATH, &art)
}

// Steam pairs the sorted BTLSTR row numbers with a language-specific TXB
// directory. Each dub uses the same sound key.
fn voice_subtitles(menu: &Menu<'_>) -> Result<BTreeMap<resonance_content::sound::Key, String>> {
    let directory = menu.directory(0x8e97f0)?;
    read_table(0..235, |index| {
        let row = menu.word(0x7eaff0 + index * 4)?;
        let key = crate::audio_streams::speech_key("btlstr", row.try_into()?)?;
        Ok((key, menu.caption(directory, index)?))
    })
}

fn captions(menu: &Menu<'_>) -> Result<Captions> {
    let language = menu.slot - 1;
    let id = |address| menu.word(address);
    let plain = |index| menu.bank.plain(index, encoding_rs::WINDOWS_1252);
    let text = |address| plain(id(address)?);
    let pair = |address| -> Result<_> { Ok([text(address)?, text(address + 4)?]) };
    let hud = |index: u32| text(0x7db108 + language * 60 + index * 4);
    let control = |index: u32| text(0x7daef8 + language * 12 + index * 4);
    let smash = |index: u32| text(0x7db018 + language * 36 + index * 4);
    let status = |index: u32| pair(0x7e49c0 + language * 112 + index * 8);
    let result = |index: u32| text(0x7aa390 + language * 112 + index * 4);
    // Drain and summon announcements share the attack message bank. Their two
    // lines have language-dependent word order and must stay together.
    let attack = id(0x86a394 + language * 8)?;
    let announcement = |offset: i32| -> Result<_> {
        let start = attack
            .checked_add_signed(offset)
            .context("invalid attack message bank")?;
        Ok([
            plain(start)?,
            plain(
                start
                    .checked_add(1)
                    .context("invalid attack message pair")?,
            )?,
        ])
    };
    let maximum_combo = match result(14)?.as_str() {
        "%s  %4d %s" => [result(12)?, result(13)?],
        "%s%4d" => [result(12)?.trim_end().into(), String::new()],
        _ => bail!("unsupported battle result combo format"),
    };
    let decimal_separator = match result(20)?.as_str() {
        "%s   +%2d.%d%d" => ".",
        "%s   +%2d,%d%d" => ",",
        _ => bail!("unsupported battle result grade format"),
    };
    let voice_subtitles = voice_subtitles(menu)?;
    let unknown = |index| menu.caption(menu.directory(crate::monsters::CATEGORY_NAMES)?, index);
    let stolen = |at| -> Result<_> { Ok(text(at)?.trim_end().to_owned()) };
    Ok(crate::battle_party_native::columns! { Captions {
        read hud => { formation_default: 0, formation_reverse: 1, reserve: 4, target: 6 };
        read unknown => { unknown_enemy: 0 };
        read hud => { cancel_orders: 7 };
        read text => {
            acquired_skill: 0x7e4db0 + language * 8, acquired_spell: 0x7e4db4 + language * 8,
        };
        read stolen => { stole: 0x7d28b0 + language * 20 };
        read text => {
            stolen_gald: 0x7d28ac + language * 20, compound_attack: 0x7bdb5c + language * 8,
        };
        read hud => { damage: 10, hits: 11, technical_smash: 14 };
        read control => { manual: 0, semi_auto: 1, auto: 2 };
        read text => { tp: 0x7dafcc + language * 8 };
        read smash => {
            no_damage: 1, aerial: 3, summon: 4, high_speed: 5, consecutive: 6, counter: 7, skill: 8,
        };
        read pair => { over_limit: 0x7e4c10 + language * 40 };
        read status => {
            guard_break: 0, status_effect: 1, level_up: 5, item_effect: 6, ex_skill: 7,
            status_down: 10,
        };
        read pair => { status_cancel: 0x7e4c1c + language * 40 };
        read status => { new_ex_skill: 11, magic_effect: 12 };
        read pair => {
            ability_failed: 0x7a5810 + language * 12, revival_effect: 0x869f74 + language * 8,
        };
        read announcement => {
            drain_hp: -22, drain_tp: -20, recover_down: -18, attack_up: 0, defense_up: 6,
            speed_up: 21, accuracy_up: 27, status_set: 30, magic_attack_up: 33,
            magic_defense_up: 39, status_up: 42,
            // The original English summon labels use shorter stat names.
            summon_accuracy_up: 27, summon_magic_up: 33,
        };
        read result => {
            max_hp: 0, max_tp: 1, bonus_experience: 2, bonus_gald: 3, learned_technique: 4,
            earned_title: 5, compound_ex: 6, cook_prompt: 7, experience: 8, bonus: 10,
            gald: 15, time: 17, grade: 19, items_found: 22, cooking: 23, info: 25,
            cooked: 26, cooking_failed: 27,
        };
    } with {
        voice_subtitles, maximum_combo, decimal_separator: decimal_separator.into(),
    } })
}

/// Rows select expressions. The second column is a grayscale copy of the
/// first; the shared HUD already applies petrification when drawing.
fn portrait_expressions(sheet: &RgbaImage) -> Result<RgbaImage> {
    requirements!("unexpected battle portrait sheet" => sheet.dimensions() == (256, 512));
    Ok(imageops::crop_imm(sheet, 0, 0, 128, 512).to_image())
}

/// Use the battle sheet's fixed cells wherever it supplies a glyph. The
/// separate Latin font fills gaps in the HUD alphabet and Western accents.
fn font(source: &Source, library: &Path, hud: &RgbaImage) -> Result<BitmapFont> {
    let (latin, slots) = crate::dialogue_font::latin(source)?;
    let mut atlas = RgbaImage::new(1024, 2752);
    imageops::replace(&mut atlas, hud, 0, 0);
    imageops::replace(&mut atlas, &latin, 0, 1024);
    let mut glyphs = BTreeMap::new();
    let tile = |index: u32| Glyph {
        rect: [index % 16 * 24, 512 + index / 16 * 24, 24, 24],
        advance: 13,
    };
    for (character, index) in slots {
        glyphs.insert(character, tile(index));
    }
    for byte in b'!'..=b'Z' {
        let position = match byte {
            b'+' => [64, 48],
            b'*' => [80, 48],
            b'.' => [96, 48],
            b'\'' => [112, 48],
            b'"' => [128, 48],
            b'-' => [144, 48],
            b'!' => [160, 48],
            b'/' => [176, 48],
            b'%' => [208, 48],
            b'0'..=b'9' => [u32::from(byte - b'0') * 16, 0],
            b'A'..=b'F' => [160 + u32::from(byte - b'A') * 16, 0],
            b'G'..=b'V' => [u32::from(byte - b'G') * 16, 24],
            b'W'..=b'Z' => [u32::from(byte - b'W') * 16, 48],
            _ => continue,
        };
        let glyph = Glyph {
            rect: [position[0], position[1], 16, 23],
            advance: 13,
        };
        glyphs.insert(char::from(byte), glyph.clone());
        if byte.is_ascii_uppercase() {
            glyphs.insert(char::from(byte.to_ascii_lowercase()), glyph);
        }
    }
    let font = BitmapFont {
        texture: "fonts/battle/atlas.ktx2".into(),
        width: atlas.width() / 2,
        height: atlas.height() / 2,
        line_height: 24,
        glyphs,
    };
    font.validate()?;
    ui_images::write(library, &font.texture, &atlas)?;
    Ok(font)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_expression_fills_the_portrait_with_the_normal_art() -> Result<()> {
        let colors = [
            [255, 0, 0, 255],
            [0, 255, 0, 255],
            [0, 0, 255, 255],
            [255, 255, 0, 255],
        ];
        let sheet = RgbaImage::from_fn(256, 512, |x, y| {
            image::Rgba(if x < 128 {
                colors[(y / 128) as usize]
            } else {
                [128, 128, 128, 255]
            })
        });
        let portrait = portrait_expressions(&sheet)?;
        assert_eq!(portrait.dimensions(), (128, 512));
        for (row, color) in colors.iter().enumerate() {
            for x in [0, 63, 127] {
                assert_eq!(&portrait.get_pixel(x, row as u32 * 128 + 64).0, color);
            }
        }
        Ok(())
    }
}
