//! Native player-menu artwork directly into named KTX2 images and `ui/menu.jsonc`.
use crate::{compression, dol, menu_sprites, menu_ui_labels, text};
use anyhow::{Result, ensure};
use resonance_content::menu::{
    NamedSprite, Sprite,
    document::{Definition, EDGES, IMAGES, Image, STYLES, Window},
    sprites::{BARS, COLORS, Gradient, NUMBER_COLORS, Rectangles, SpriteDocument, roles},
};
use std::{collections::BTreeMap, fs, path::Path};
use symphonia_constants::{ItemId, RecipeId};

#[derive(Clone, Copy, PartialEq)]
enum Opacity {
    Texture,
    Vertex,
    Background,
}

struct ImageBank<'a> {
    bytes: &'a [u8],
}

impl<'a> ImageBank<'a> {
    fn new(bytes: &'a [u8]) -> Result<Self> {
        ensure!(dol::u32(bytes, 0)? == 0x0020_af30, "invalid menu TPL");
        Ok(Self { bytes })
    }

    fn count(&self) -> Result<usize> {
        Ok(dol::u32(self.bytes, 4)? as usize)
    }

    fn at(exe: &'a [u8], address: u32, length: usize) -> Result<Self> {
        Self::new(dol::slice(exe, address, length)?)
    }
}

#[derive(Default)]
struct Images {
    files: BTreeMap<String, Vec<u8>>,
}

impl Images {
    fn extract(
        &mut self,
        bank: &ImageBank,
        index: usize,
        name: &str,
        opacity: Opacity,
    ) -> Result<Image> {
        ensure!(index < bank.count()?, "missing native menu image");
        let (width, height, mut rgba) = menu_sprites::decode_image(bank.bytes, index)?;
        if opacity == Opacity::Background {
            for pixel in rgba.chunks_exact_mut(4) {
                pixel[3] = 255;
            }
        }
        let table = dol::u32(bank.bytes, 8)? as usize;
        let descriptor = dol::u32(bank.bytes, table + index * 8)? as usize;
        let wrap = dol::u32(bank.bytes, descriptor + 12)?;
        ensure!(
            wrap == dol::u32(bank.bytes, descriptor + 16)?,
            "mixed menu image wrap"
        );
        ensure!(wrap <= 1, "unsupported menu image wrap");
        let path = format!("{name}.ktx2");
        let bytes = resonance_asset_writer::gpu::encode_rgba8(width, height, &rgba)?;
        if let Some(existing) = self.files.get(&path) {
            ensure!(existing == &bytes, "conflicting shared menu image {path}");
        } else {
            self.files.insert(path.clone(), bytes);
        }
        Ok(Image {
            image: path,
            size: [width, height],
            repeat: wrap == 1,
            opaque: opacity != Opacity::Texture,
        })
    }

    fn frame(&mut self, bank: &ImageBank, style: &str) -> Result<BTreeMap<String, Image>> {
        EDGES
            .into_iter()
            .enumerate()
            .map(|(i, edge)| {
                let path = format!("ui/windows/{style}-{}", edge.replace('_', "-"));
                Ok((
                    edge.to_owned(),
                    self.extract(bank, 1 + i, &path, Opacity::Texture)?,
                ))
            })
            .collect()
    }
}

fn windows(exe: &[u8], files: &mut Images, ornate: &ImageBank) -> Result<BTreeMap<String, Window>> {
    use Opacity::{Texture, Vertex};
    let gold = ImageBank::at(exe, 0x8023_6e80, 0x2500)?;
    let white = ImageBank::at(exe, 0x8023_1720, 0x240)?;
    let hand = ImageBank::at(exe, 0x8024_9500, 0x280)?;
    let motion = dol::slice(exe, 0x8035_d8a8, 16)?;
    let float = |at| -> Result<f32> {
        let value = f32::from_bits(dol::u32(motion, at)?);
        ensure!(value.is_finite(), "invalid native cursor motion");
        Ok(value)
    };
    let scale = float(0)?;
    let divisor = float(4)?;
    ensure!(divisor != 0., "zero cursor divisor");
    let motion = |mode: usize| -> Result<[f32; 2]> {
        Ok([
            float(if mode == 0 { 8 } else { 12 })?,
            scale * if mode == 0 { 2. } else { 1. } / divisor,
        ])
    };
    let window = |fill, mode, outset| -> Result<Window> {
        Ok(Window {
            fill,
            patterns: None,
            frame: None,
            heading: None,
            cursor: None,
            cursor_motion: motion(mode)?,
            outset,
            flourish_outset: [0; 2],
            foot_outset: 0,
            left_joins: [0; 2],
            left_strip: [0; 2],
        })
    };
    Ok(STYLES
        .into_iter()
        .map(str::to_owned)
        .zip([
            Window {
                cursor: Some(files.extract(&hand, 0, "ui/cursors/hand", Texture)?),
                ..window(
                    files.extract(&white, 0, "ui/windows/white-fill", Vertex)?,
                    0,
                    4,
                )?
            },
            Window {
                frame: Some(files.frame(ornate, "ornate")?),
                heading: Some(files.extract(ornate, 12, "ui/windows/ornate-heading", Texture)?),
                flourish_outset: [7, 17],
                foot_outset: 3,
                left_joins: [49, 37],
                left_strip: [55, 37],
                ..window(
                    files.extract(ornate, 0, "ui/windows/frame-fill", Vertex)?,
                    1,
                    3,
                )?
            },
            Window {
                frame: Some(files.frame(&gold, "gold")?),
                heading: Some(files.extract(&gold, 12, "ui/windows/gold-heading", Texture)?),
                cursor: Some(files.extract(&gold, 13, "ui/cursors/gold-blade", Texture)?),
                flourish_outset: [8, 4],
                foot_outset: 8,
                left_joins: [48, 32],
                left_strip: [68, 24],
                ..window(
                    files.extract(&gold, 0, "ui/windows/frame-fill", Vertex)?,
                    1,
                    4,
                )?
            },
        ])
        .collect())
}

fn color_rows<const ROWS: usize, const COLUMNS: usize>(
    exe: &[u8],
    address: u32,
) -> Result<Vec<[[u8; 4]; COLUMNS]>> {
    let bytes = dol::slice(exe, address, ROWS * COLUMNS * 4)?;
    Ok((0..ROWS)
        .map(|row| {
            std::array::from_fn(|column| {
                let at = (row * COLUMNS + column) * 4;
                bytes[at..at + 4].try_into().unwrap()
            })
        })
        .collect())
}

pub fn cook(extracted: &Path, library: &Path) -> Result<()> {
    cook_with_menu(extracted, library, menu_sprites::read(extracted)?)
}

pub(crate) fn cook_with_menu(
    extracted: &Path,
    library: &Path,
    menu: menu_sprites::MenuSource,
) -> Result<()> {
    let menu_sprites::MenuSource {
        exe,
        rects,
        atlas,
        pixels,
    } = menu;
    let disc = extracted.join("disc1");
    let mut output = Images::default();
    let ornate = ImageBank::at(&exe, 0x8023_4260, 0x2c20)?;
    let symbols = ImageBank::at(&exe, 0x8024_9780, 0x16a0)?;
    let maps = ImageBank::at(&exe, 0x8024_e2a0, 0x1b0e0)?;
    let declaration = text::string(&exe, 0x8019_9dbc)?;
    let path = declaration.trim_start_matches('/');
    resonance_content::validate_asset_path(path)?;
    ensure!(
        path.eq_ignore_ascii_case("field/s.z"),
        "unknown menu portrait bank"
    );
    let portraits = compression::cabinet(&fs::read(disc.join("files/FIELD/s.z"))?)?;
    let bank = ImageBank::new(&portraits)?;
    ensure!(bank.count()? == 9, "unexpected status portrait count");
    let [width, height] = atlas.size;
    output.files.insert(
        atlas.image.clone(),
        resonance_asset_writer::gpu::encode_rgba8(width, height, &pixels)?,
    );
    let mut images = BTreeMap::from([("icons".to_owned(), atlas)]);
    for (bank, first, roles) in [
        (&ornate, 13, &IMAGES[..3]),
        (&symbols, 2, &IMAGES[3..5]),
        (&bank, 0, &IMAGES[6..15]),
        (&maps, 0, &IMAGES[15..]),
    ] {
        for (i, &role) in roles.iter().enumerate() {
            let name = format!("ui/menu/{}", role.replace('_', "-"));
            images.insert(
                role.to_owned(),
                output.extract(bank, first + i, &name, Opacity::Texture)?,
            );
        }
    }
    let backgrounds = ImageBank::at(&exe, 0x8023_1960, 0x2900)?;
    let mut patterns = Vec::new();
    for (i, name) in [
        "cracked-stone",
        "rough-stone",
        "fine-grain",
        "speckled",
        "small-stones",
    ]
    .into_iter()
    .enumerate()
    {
        patterns.push(output.extract(
            &backgrounds,
            i,
            &format!("ui/windows/{name}"),
            Opacity::Background,
        )?);
    }
    ensure!(
        rects[&Sprite::ItemImages].len() == ItemId::ALL.len()
            && rects[&Sprite::Recipes].len() == RecipeId::ALL.len(),
        "incomplete native menu icon banks"
    );
    let mut sprites = SpriteDocument::default();
    for (group, values) in rects {
        let rects = match group {
            Sprite::ItemImages | Sprite::Recipes => continue,
            Sprite::Leader | Sprite::Numbers => {
                let [rect] = values.as_slice() else {
                    anyhow::bail!("expected one {group:?} sprite")
                };
                Rectangles::Single(*rect)
            }
            _ => {
                let names = roles(group);
                ensure!(
                    names.len() == values.len(),
                    "incomplete menu sprite group {group:?}"
                );
                Rectangles::Named(
                    names
                        .into_iter()
                        .zip(values.into_iter().map(NamedSprite::Rect))
                        .collect(),
                )
            }
        };
        sprites.rects.insert(group, rects);
    }
    let original = dol::slice(&exe, 0x8021_9cf8, 48)?;
    let colors = &original[16..44];
    let rgba = |at| colors[at..at + 4].try_into().unwrap();
    let palette: BTreeMap<String, [u8; 4]> = COLORS
        .iter()
        .zip(dol::slice(&exe, 0x8026_bdd0, 44)?.chunks_exact(4))
        .map(|(&name, row)| (name.into(), row.try_into().unwrap()))
        .collect();
    for (&name, gradient) in NUMBER_COLORS
        .iter()
        .zip(color_rows::<18, 2>(&exe, 0x801a_bf74)?)
    {
        if palette
            .get(name)
            .is_none_or(|color| gradient != [*color; 2])
        {
            sprites
                .number_colors
                .insert(name.into(), Gradient::from(gradient));
        }
    }
    sprites.bar_colors = BARS
        .iter()
        .zip(color_rows::<3, 4>(&exe, 0x801a_bf44)?)
        .map(|(&role, color)| (role.into(), color))
        .collect();
    let art = Definition {
        images,
        patterns,
        windows: windows(&exe, &mut output, &ornate)?,
        fill: rgba(0),
        popup_fill: rgba(12),
        shade: [rgba(16), rgba(20)],
        palette,
        labels: menu_ui_labels::menu_labels(&exe)?,
        sprites,
    };
    resonance_content::menu::document::validate_labels(&art.labels)?;
    for (relative, bytes) in output.files {
        crate::output::write(&library.join(relative), &bytes)?;
    }
    crate::output::json(&library.join("ui/menu.jsonc"), &art)
}
