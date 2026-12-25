//! Pack native artwork into the menu's named drawing roles.
mod casino;
mod sheet;
use crate::{menu_labels, menu_settings, output, package::Package, pe, source::Source, ui_images};
use anyhow::{Context, Result, ensure};
use image::{
    RgbaImage,
    imageops::{self, FilterType},
};
use resonance_content::{
    font::SelectionArt,
    items::Icon,
    menu::{
        Sprite,
        document::{self, Definition, EDGES, IMAGES, Image, STYLES, Window},
        sprites::{BARS, COLORS, Gradient, NUMBER_COLORS, Rectangles, SpriteDocument},
    },
};
use sheet::Sheet;
use std::{collections::BTreeMap, path::Path};

/// Native BUTTONTEX frame for each shared menu glyph.
pub(super) const BUTTON_FRAMES: [usize; 32] = [
    0, 1, 2, 3, 4, 11, 12, 17, 18, 15, 16, 13, 14, 19, 20, 25, 26, 31, 32, 35, 36, 37, 29, 30, 24,
    28, 22, 10, 5, 6, 7, 8,
];

fn image_bank(source: &Source, name: &str) -> Result<Vec<RgbaImage>> {
    let bytes = source.require(name)?;
    let package = Package::parse(&bytes)?;
    (0..package.len())
        .map(|i| ui_images::read(source, package.reference(i)?.context("missing menu image")?))
        .collect()
}

/// These 1x sprites share an atlas with 2x artwork. Repeat their texels exactly.
fn double_cell(pixels: &RgbaImage) -> RgbaImage {
    imageops::resize(
        pixels,
        pixels.width() * 2,
        pixels.height() * 2,
        FilterType::Nearest,
    )
}

fn centered(pixels: &RgbaImage, width: u32, height: u32) -> Result<RgbaImage> {
    ensure!(
        pixels.width() <= width && pixels.height() <= height,
        "menu artwork exceeds its padded cell"
    );
    let mut canvas = RgbaImage::new(width, height);
    imageops::replace(
        &mut canvas,
        pixels,
        i64::from(width - pixels.width()) / 2,
        i64::from(height - pixels.height()) / 2,
    );
    Ok(canvas)
}

const ICONS: &str = "ui/menu/icons.ktx2";

/// Menus, item records and recipes use one set of authored coordinates.
pub(crate) struct Atlas {
    pub(crate) pixels: RgbaImage,
    rects: BTreeMap<Sprite, Rectangles>,
    icons: BTreeMap<Sprite, Vec<[u32; 4]>>,
    panels: [RgbaImage; 3],
    arrows: [RgbaImage; 2],
}

impl Atlas {
    fn image(&self) -> Image {
        Image {
            image: ICONS.into(),
            size: [self.pixels.width() / 2, self.pixels.height() / 2],
            repeat: false,
            opaque: false,
        }
    }

    pub(crate) fn icon(&self, role: Sprite, index: usize) -> Result<Icon> {
        let rect = match self.rects.get(&role) {
            Some(Rectangles::Single(cell)) => (index == 0).then_some(cell),
            Some(Rectangles::Named(cells)) => resonance_content::menu::sprites::roles(role)
                .get(index)
                .and_then(|name| cells.get(name)),
            None => self.icons.get(&role).and_then(|cells| cells.get(index)),
        }
        .with_context(|| format!("missing native menu sprite {role:?}[{index}]"))?;
        let Image { image, size, .. } = self.image();
        Ok(Icon {
            image,
            size,
            rect: *rect,
        })
    }
}

pub(crate) fn sprites(source: &Source) -> Result<Atlas> {
    let mut sheet = Sheet::new(4096, 2);
    let mut rects = BTreeMap::new();
    let mut icons = BTreeMap::new();
    let bank = |name| image_bank(source, name);
    let buttons = bank("BUTTONTEX.PAC")?;
    ensure!(buttons.len() > 37, "missing native menu buttons");
    let symbols = bank("OTHERTEX.PAC")?;
    ensure!(symbols.len() >= 14, "missing native menu symbols");

    // Pack groups in the published sprite order. Item and recipe rectangles
    // belong to their gameplay records, all other cells have named UI roles.
    // 0x52e4e0 maps device buttons to script glyphs, including blink pairs.
    let frames = BUTTON_FRAMES.iter().map(|&id| &buttons[id]);
    rects.insert(Sprite::Buttons, sheet.named(Sprite::Buttons, frames)?);

    let item = |id| ui_images::read(source, &format!("MN_ITEMTEXDAT_PIC{id:03}_PIC000.TOTEXB_D"));
    let mut items = Vec::new();
    for id in 0..531 {
        let mut pixels = item(id)?;
        match id {
            158 => imageops::overlay(&mut pixels, &item(544)?, 0, 0),
            154 => imageops::overlay(&mut pixels, &item(236)?, 0, 0),
            _ => {}
        }
        items.push(sheet.add(&pixels)?);
    }
    icons.insert(Sprite::ItemImages, items);
    let recipes = bank("COOKTEX.PAC")?;
    ensure!(recipes.len() == 24, "incomplete recipe icon bank");
    icons.insert(
        Sprite::Recipes,
        recipes
            .iter()
            .map(|image| sheet.add(image))
            .collect::<Result<_>>()?,
    );

    let mut named = |role, images: &[RgbaImage]| -> Result<()> {
        rects.insert(role, sheet.named(role, images.iter())?);
        Ok(())
    };
    named(Sprite::CookingStars, &symbols[11..13])?;
    named(Sprite::ItemTabs, &bank("SORTICONTEX.PAC")?)?;
    named(
        Sprite::TechRanks,
        &[double_cell(&symbols[0]), double_cell(&symbols[1])],
    )?;
    let doubled = |name| -> Result<Vec<_>> { Ok(bank(name)?.iter().map(double_cell).collect()) };
    named(Sprite::Elements, &doubled("ATTRIBUTETEX.PAC")?)?;
    named(Sprite::Items, &bank("ITEMKINDICONTEX.PAC")?)?;
    let mut portraits = bank("FACETEX.PAC")?;
    named(Sprite::Portraits, &portraits)?;
    for pixels in &mut portraits {
        for pixel in pixels.pixels_mut() {
            pixel[1] = pixel[0];
            pixel[2] = pixel[0];
        }
    }
    named(Sprite::PetrifiedPortraits, &portraits)?;
    named(Sprite::ConditionIcons, &bank("STATUSMARKTEX.PAC")?)?;
    let mut equipment: Vec<_> = symbols[4..11].iter().map(double_cell).collect();
    let (latin, slots) = crate::dialogue_font::latin(source)?;
    let index = slots[&'E'];
    equipment.push(imageops::crop_imm(&latin, index % 16 * 48, index / 16 * 48, 48, 48).to_image());
    named(Sprite::EquipmentMarkers, &equipment)?;

    let mut strategy = bank("MINIFACETEX.PAC")?;
    let cell = strategy.get_mut(6).context("missing strategy portrait")?;
    *cell = centered(cell, 80, 64)?;
    named(Sprite::StrategyCharacters, &strategy)?;
    named(Sprite::Technique, &doubled("TSGAGETEX.PAC")?)?;
    let numbers = ui_images::read(source, "NUMERALFONTTEX_PIC000.TOTEXB_D")?;
    rects.insert(Sprite::Numbers, Rectangles::Single(sheet.add(&numbers)?));
    rects.insert(
        Sprite::Leader,
        Rectangles::Single(sheet.add(&double_cell(&symbols[13]))?),
    );
    let mut hud = bank("NAVITEX.PAC")?;
    let compass = hud.get_mut(1).context("missing map compass")?;
    *compass = centered(compass, 112, 112)?;
    rects.insert(Sprite::WorldHud, sheet.named(Sprite::WorldHud, hud.iter())?);
    Ok(Atlas {
        pixels: sheet.finish(1)?,
        rects,
        icons,
        panels: [35, 37, 36].map(|id| buttons[id].clone()),
        arrows: [2, 3].map(|id| symbols[id].clone()),
    })
}

fn write_image(
    output: &Path,
    name: &str,
    pixels: &RgbaImage,
    (width, height): (u32, u32),
) -> Result<Image> {
    let path = format!("{name}.ktx2");
    ui_images::write(output, &path, pixels)?;
    Ok(Image {
        image: path,
        size: [width, height],
        opaque: false,
        repeat: false,
    })
}

/// Round Steam's 720-line menu offsets to the nearest pixel on the 480-line canvas.
fn scale(pixels: u8) -> u8 {
    ((2 * u16::from(pixels) + 1) / 3) as u8
}

fn cursor_motion(exe: &pe::Image) -> Result<[f32; 2]> {
    Ok([
        exe.double_as_float(0x882e18)? * 2. / 3.,
        pe::word(exe.slice(0x535a72, 4)?, 0)? as f32
            * exe.double_as_float(0x882d00)?
            * exe.double_as_float(0x883140)?,
    ])
}

pub(super) fn selection(exe: &pe::Image) -> Result<SelectionArt> {
    // The highlight expands at both ends of each row. Steam initializes
    // the nine offsets with two four-byte writes and one final byte.
    let mut rows = [0; 9];
    rows[..4].copy_from_slice(exe.slice(0x5356bd, 4)?);
    rows[4..8].copy_from_slice(exe.slice(0x5356c4, 4)?);
    rows[8] = exe.byte(0x5356cb)?;
    let (themes, mode) = menu_settings::window_themes(exe)?;
    let [bob_amplitude, bob_step] = cursor_motion(exe)?;
    Ok(SelectionArt {
        mode,
        color: themes[usize::from(mode)].selection,
        row_offsets: rows.map(|pixels| scale(pixels) as i8),
        bob_amplitude,
        bob_step,
    })
}

fn windows(source: &Source, output: &Path, white: Image) -> Result<BTreeMap<String, Window>> {
    let exe = &source.executable;
    let distance = |addr| -> Result<u8> { Ok(scale((exe.byte(addr)? as i8).unsigned_abs())) };
    let ornate = image_bank(source, "MENUSTYLE1TEX.PAC")?;
    let gold = image_bank(source, "MENUSTYLE2TEX.PAC")?;
    ensure!(
        ornate.len() == 14 && gold.len() == 14,
        "unsupported menu frame bank"
    );
    ensure!(ornate[0] == gold[0], "conflicting menu frame fills");
    let hand = ui_images::read(source, "CURSORTOETEX_PIC000.TOTEXB_D")?;
    let half = |pixels: &RgbaImage| (pixels.width() / 2, pixels.height() / 2);
    let fill = Image {
        repeat: true,
        opaque: true,
        ..write_image(
            output,
            "ui/windows/frame-fill",
            &ornate[0],
            half(&ornate[0]),
        )?
    };
    let frame = |style: &str, cells: &[RgbaImage]| -> Result<_> {
        let mut edges = BTreeMap::new();
        for (i, role) in EDGES.into_iter().enumerate() {
            let name = format!("ui/windows/{style}-{}", role.replace('_', "-"));
            let pixels = &cells[i + 1];
            let mut image = write_image(output, &name, pixels, half(pixels))?;
            image.repeat = i < 4;
            edges.insert(role.to_owned(), image);
        }
        let heading = write_image(
            output,
            &format!("ui/windows/{style}-heading"),
            &cells[12],
            half(&cells[12]),
        )?;
        Ok((edges, heading))
    };
    let (ornate_frame, ornate_heading) = frame("ornate", &ornate)?;
    let (gold_frame, gold_heading) = frame("gold", &gold)?;
    // The hand bobs twice as fast as the blades and travels half as far.
    // The GameCube trail fades seven copies from 112 to 16.
    let blade_motion = [4.0, std::f32::consts::TAU / 48.0];
    let cursor_trail_alpha = Some(128);
    let (width, height) = half(&gold[13]);
    let windows = [
        Window {
            fill: white,
            patterns: None,
            frame: None,
            heading: None,
            cursor: Some(write_image(
                output,
                "ui/cursors/hand",
                &hand,
                hand.dimensions(),
            )?),
            cursor_motion: [2.0, std::f32::consts::TAU / 24.0],
            cursor_trail_alpha,
            outset: distance(0x53514b)?,
            flourish_outset: [0; 2],
            right_flourish_inset: [0; 2],
            foot_outset: 0,
            left_joins: [0; 2],
            left_strip: [0; 2],
        },
        Window {
            fill: fill.clone(),
            patterns: None,
            frame: Some(ornate_frame),
            heading: Some(ornate_heading),
            cursor: Some(write_image(
                output,
                "ui/cursors/ornate-blade",
                &ornate[13],
                half(&ornate[13]),
            )?),
            cursor_motion: blade_motion,
            cursor_trail_alpha,
            // Fit the left strip between both ornaments on the 480-line grid.
            outset: 3,
            flourish_outset: [7, 17],
            right_flourish_inset: [25, 37],
            foot_outset: 3,
            left_joins: [49, 37],
            left_strip: [55, 37],
        },
        Window {
            fill,
            patterns: None,
            frame: Some(gold_frame),
            heading: Some(gold_heading),
            cursor: Some(Image {
                image: "ui/cursors/gold-blade.ktx2".into(),
                size: [width, height],
                repeat: false,
                opaque: false,
            }),
            cursor_motion: blade_motion,
            cursor_trail_alpha,
            outset: distance(0x534e57)?,
            flourish_outset: [8, 4],
            // Five transparent columns beside the ornament meet the gold border.
            right_flourish_inset: [23, 36],
            foot_outset: distance(0x534f59)?,
            left_joins: [distance(0x534e2d)?, distance(0x534e78)?],
            left_strip: [68, 24],
        },
    ];
    Ok(STYLES.map(String::from).into_iter().zip(windows).collect())
}

fn rgba(channels: [u8; 4]) -> [u8; 4] {
    channels.map(|value| value.saturating_mul(2))
}

/// The digit and gauge renderers initialize local RGBA arrays with a
/// sequence of MOV [ebp + displacement], imm32 instructions.
fn stack_colors(image: &pe::Image, mut address: u32) -> impl FnMut() -> Result<[u8; 4]> {
    move || {
        let instruction = image.slice(address, 10)?;
        let offset = match instruction[..2] {
            [0xc7, 0x45] => 3,
            [0xc7, 0x85] => 6,
            _ => anyhow::bail!("unexpected menu color initializer at {address:#x}"),
        };
        address += offset as u32 + 4;
        Ok(rgba(instruction[offset..offset + 4].try_into().unwrap()))
    }
}

fn labels(source: &Source) -> Result<BTreeMap<String, String>> {
    let labels = menu_labels::read(source)?;
    document::validate_labels(&labels)?;
    Ok(labels)
}

pub(crate) fn localized(source: &Source, english: &Path, stage: &Path, atlas: Atlas) -> Result<()> {
    let mut art: Definition = resonance_importer::authoring::read_json(english, "ui/menu.jsonc")?;
    art.labels = labels(source)?;
    // The technique gauges are the only translated cells in the packed atlas.
    // German shares the English images.
    if [1, 3]
        .into_iter()
        .any(|index| source.has_localized(&format!("TSGAGETEX_PIC{index:03}.TOTEXB_D")))
    {
        ui_images::write(stage, ICONS, &atlas.pixels)?;
        art.images.insert("icons".into(), atlas.image());
        art.sprites.rects.extend(atlas.rects);
    }
    casino::localized(source, stage, &mut art)?;
    output::json(&stage.join("ui/menu.jsonc"), &art)
}

pub(crate) fn cook(source: &Source, output: &Path, atlas: Atlas) -> Result<()> {
    resonance_importer::input_prompts::cook(output)?;
    let labels = labels(source)?;

    // Dialogue owns the shared background patterns, plain fill and gold cursor.
    let system = source.require("SYSTEM.PAC")?;
    let system = Package::parse(&system)?;
    let pattern = |index, name: &str, repeat| -> Result<Image> {
        let pixels = ui_images::read(
            source,
            system.reference(index)?.context("missing window pattern")?,
        )?;
        Ok(Image {
            image: format!("ui/windows/{name}.ktx2"),
            size: [pixels.width(), pixels.height()],
            opaque: true,
            repeat,
        })
    };
    let mut patterns = Vec::new();
    for (index, name) in resonance_content::options::BACKGROUNDS[..5]
        .iter()
        .enumerate()
    {
        patterns.push(pattern(index + 2, name, true)?);
    }
    let windows = windows(source, output, pattern(8, "white-fill", false)?)?;
    let mut images = BTreeMap::new();
    let mut insert = |role: &str, pixels: &RgbaImage, size| -> Result<()> {
        let name = format!("ui/menu/{}", role.replace('_', "-"));
        images.insert(role.to_owned(), write_image(output, &name, pixels, size)?);
        Ok(())
    };
    for (&role, pixels) in IMAGES[..3].iter().zip(&atlas.panels) {
        insert(role, pixels, (16, 24))?;
    }
    for (&role, pixels) in IMAGES[3..5].iter().zip(&atlas.arrows) {
        insert(role, pixels, pixels.dimensions())?;
    }
    let portraits = image_bank(source, "ST.PAC")?;
    ensure!(portraits.len() == 9, "missing status portraits");
    for (&role, pixels) in IMAGES[6..15].iter().zip(&portraits) {
        // The port extends the 2x canvas to the right of the status window.
        ensure!(
            pixels.width() >= 656 && pixels.height() == 960,
            "unsupported status portrait extent"
        );
        let portrait = imageops::crop_imm(pixels, 0, 0, 656, 960).to_image();
        insert(role, &portrait, (328, 480))?;
    }
    let maps = image_bank(source, "WORLDMAPTEX.PAC")?;
    ensure!(maps.len() == 2, "missing world map images");
    for (&role, pixels) in IMAGES[15..].iter().zip(&maps) {
        insert(role, pixels, pixels.dimensions())?;
    }
    ui_images::write(output, ICONS, &atlas.pixels)?;
    images.insert("icons".into(), atlas.image());
    let exe = &source.executable;
    // The text renderer indexes half-range RGBA entries.
    let palette = COLORS
        .iter()
        .zip(exe.slice(0x919a48, 4 * COLORS.len())?.as_chunks::<4>().0)
        .map(|(&name, color)| (name.to_owned(), rgba(*color)))
        .collect();
    // Let ordinary digits inherit the text palette. Use Steam's top color
    // across each digit for the separate HP and TP highlights.
    let mut digits = stack_colors(exe, 0x5330a0);
    let mut number_colors = BTreeMap::new();
    for &name in NUMBER_COLORS {
        let [top, _bottom] = [digits()?, digits()?];
        if !COLORS.contains(&name) {
            number_colors.insert(name.to_owned(), Gradient::Solid(top));
        }
    }
    let mut bars = stack_colors(exe, 0x532d70);
    let sprites = SpriteDocument {
        rects: atlas.rects,
        item_category_size: Some([24, 24]),
        number_colors,
        bar_colors: BARS
            .iter()
            .map(|&name| Ok((name.to_owned(), [bars()?, bars()?, bars()?, bars()?])))
            .collect::<Result<_>>()?,
        ..Default::default()
    };
    let mut art = Definition {
        images,
        windows,
        patterns,
        // Default to the GameCube window colors until the player selects a theme.
        fill: [48, 104, 120, 216],
        popup_fill: [24, 88, 80, 232],
        shade: [[24, 48, 48, 216], [32, 80, 88, 216]],
        palette,
        labels,
        sprites,
    };
    casino::cook(source, output, &mut art)?;
    output::json(&output.join("ui/menu.jsonc"), &art)
}
