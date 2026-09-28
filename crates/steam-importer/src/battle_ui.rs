//! Native HUD art in the shared 640 × 480 battle layout.
use crate::{effect_atlas, output, package::Package, source::Source, text::Menu, ui_images};
use anyhow::{Context, Result, ensure};
use image::{RgbaImage, imageops};
use resonance_content::{
    battle_ui::{Art, Captions, document},
    font::{BitmapFont, Glyph, Key},
};
use std::{collections::BTreeMap, path::Path};

mod atlas;

/// All media is authored by this owner; no source-edition UI branches reach runtime.
pub(crate) fn cook(source: &Source, library: &Path) -> Result<()> {
    let mut art: Art<String> = serde_json::from_str(include_str!("battle_ui/layout.json"))?;
    let directory = effect_atlas::Directory::read(&source.executable)?;
    let (mut atlas, portraits) = hud(source, &directory)?;
    let font = font(source, library, &atlas.page(0)?)?;
    resonance_importer::output::resource(library, &Key::from_entry_path(document::FONT)?, &font)?;
    atlas.sequence(library, &mut art.targets, 16)?;
    art.stun = atlas.publish(library, 62)?;
    art.notices.frame = atlas.notice_border(library)?;
    art.notices.fill = art.notices.frame.clone();
    atlas.sequence(library, &mut art.notices.icons, 82)?;
    atlas.sequence(library, &mut art.notices.faces, 32)?;
    for (image, palette) in art
        .stat_icons
        .iter_mut()
        .zip([94, 93, 91, 87, 89, 90, 42, 43, 88, 92])
    {
        *image = atlas.publish(library, palette)?;
    }
    atlas.sequence(library, &mut art.feedback.scan_icons, 48)?;
    art.feedback.unison_frame = atlas.publish(library, 27)?;
    atlas.sequence(library, &mut art.feedback.escape, 29)?;
    atlas.commands(library, &mut art.commands)?;
    let bytes = source.require(&portraits)?;
    let portraits = Package::parse(&bytes)?;
    ensure!(portraits.len() == 9, "battle portrait count changed");
    for (index, portrait) in art.portraits.iter_mut().enumerate() {
        let pixels = ui_images::read(
            source,
            portraits
                .reference(index)?
                .context("missing battle portrait")?,
        )?;
        let pixels = portrait_expressions(&pixels)?;
        let binding = portrait
            .as_mut()
            .context("missing portrait output binding")?;
        *binding = ui_images::write_sized(library, &binding.path, &pixels, (64, 256))?;
    }
    labels(source, library, art, font)?;
    eprintln!("  Battle UI: shared HUD, battle font and nine portraits");
    Ok(())
}

fn hud<'a>(
    source: &Source,
    directory: &'a effect_atlas::Directory,
) -> Result<(atlas::Atlas<'a>, String)> {
    let bytes = source.require("BTLusual.pac")?;
    let usual = Package::parse(&bytes)?;
    let images = Package::parse(usual.member(4)?.context("missing resident battle images")?)?;
    let name = images.reference(3)?.context("missing battle HUD atlas")?;
    let portraits = images
        .reference(2)?
        .context("missing battle portrait directory")?;
    let atlas = atlas::Atlas::new(ui_images::read(source, name)?, directory.get(name))?;
    Ok((atlas, portraits.to_owned()))
}

/// The controller labels at (480, 240) are the only localized cells in the
/// HUD sheet. Shared-target markers sample them from the battle font page.
pub(crate) fn localized(source: &Source, english: &Path, stage: &Path) -> Result<()> {
    let directory = effect_atlas::Directory::read(&source.executable)?;
    let (atlas, _) = hud(source, &directory)?;
    let font = font(source, stage, &atlas.page(0)?)?;
    let art = resonance_importer::authoring::read_json(english, document::PATH)?;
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
    output::json(&library.join(document::PATH), &art)
}

// Steam pairs the sorted BTLSTR row numbers with a language-specific TXB
// directory. Dub selection redirects the recording behind the English key.
fn voice_subtitles(menu: &Menu<'_>) -> Result<BTreeMap<resonance_content::sound::Key, String>> {
    let directory = menu.directory(0x8e97f0)?;
    (0..235)
        .map(|index| {
            let row = menu.word(0x7eaff0 + index * 4)?;
            let key = crate::audio_streams::speech_key("english", "btlstr", row.try_into()?)?;
            Ok((key, menu.caption(directory, index)?))
        })
        .collect()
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
        _ => anyhow::bail!("unsupported battle result combo format"),
    };
    let decimal_separator = match result(20)?.as_str() {
        "%s   +%2d.%d%d" => ".",
        "%s   +%2d,%d%d" => ",",
        _ => anyhow::bail!("unsupported battle result grade format"),
    };
    Ok(Captions {
        voice_subtitles: voice_subtitles(menu)?,
        formation_default: hud(0)?,
        formation_reverse: hud(1)?,
        reserve: hud(4)?,
        target: hud(6)?,
        unknown_enemy: menu.caption(menu.directory(crate::monsters::CATEGORY_NAMES)?, 0)?,
        cancel_orders: hud(7)?,
        acquired_skill: text(0x7e4db0 + language * 8)?,
        acquired_spell: text(0x7e4db4 + language * 8)?,
        toss_hammer: text(0x86bdcc + language * 12)?,
        stole: text(0x7d28b0 + language * 20)?.trim_end().into(),
        stolen_gald: text(0x7d28ac + language * 20)?,
        compound_attack: text(0x7bdb5c + language * 8)?,
        damage: hud(10)?,
        hits: hud(11)?,
        technical_smash: hud(14)?,
        manual: control(0)?,
        semi_auto: control(1)?,
        auto: control(2)?,
        tp: text(0x7dafcc + language * 8)?,
        no_damage: smash(1)?,
        aerial: smash(3)?,
        summon: smash(4)?,
        high_speed: smash(5)?,
        consecutive: smash(6)?,
        counter: smash(7)?,
        skill: smash(8)?,
        over_limit: pair(0x7e4c10 + language * 40)?,
        guard_break: status(0)?,
        status_effect: status(1)?,
        level_up: status(5)?,
        item_effect: status(6)?,
        ex_skill: status(7)?,
        status_down: status(10)?,
        status_cancel: pair(0x7e4c1c + language * 40)?,
        new_ex_skill: status(11)?,
        magic_effect: status(12)?,
        ability_failed: pair(0x7a5810 + language * 12)?,
        revival_effect: pair(0x869f74 + language * 8)?,
        drain_hp: announcement(-22)?,
        drain_tp: announcement(-20)?,
        recover_down: announcement(-18)?,
        attack_up: announcement(0)?,
        defense_up: announcement(6)?,
        speed_up: announcement(21)?,
        accuracy_up: announcement(27)?,
        status_set: announcement(30)?,
        magic_attack_up: announcement(33)?,
        magic_defense_up: announcement(39)?,
        status_up: announcement(42)?,
        // The original English summon labels use shorter stat names.
        summon_accuracy_up: announcement(27)?,
        summon_magic_up: announcement(33)?,
        max_hp: result(0)?,
        max_tp: result(1)?,
        bonus_experience: result(2)?,
        bonus_gald: result(3)?,
        learned_technique: result(4)?,
        earned_title: result(5)?,
        compound_ex: result(6)?,
        cook_prompt: result(7)?,
        experience: result(8)?,
        bonus: result(10)?,
        maximum_combo,
        gald: result(15)?,
        time: result(17)?,
        grade: result(19)?,
        decimal_separator: decimal_separator.into(),
        items_found: result(22)?,
        cooking: result(23)?,
        info: result(25)?,
        cooked: result(26)?,
        cooking_failed: result(27)?,
    })
}

/// Rows select expressions. The second column is a grayscale copy of the
/// first; the shared HUD already applies petrification when drawing.
fn portrait_expressions(sheet: &RgbaImage) -> Result<RgbaImage> {
    ensure!(
        sheet.dimensions() == (256, 512),
        "unexpected battle portrait sheet"
    );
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

    #[test]
    fn gc_layout_uses_the_current_named_art_schema() -> Result<()> {
        let art: Art<String> = serde_json::from_str(include_str!("battle_ui/layout.json"))?;
        assert_eq!(art.portraits.iter().flatten().count(), 9);
        assert_eq!(
            art.commands.icons.iter().map(Vec::len).collect::<Vec<_>>(),
            [3, 5, 4, 2, 3, 1]
        );
        assert_eq!(art.font, document::FONT);
        Ok(())
    }
}
