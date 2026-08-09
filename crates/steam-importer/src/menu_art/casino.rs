//! Altamira cards, machine parts and portraits are shared. Only the result
//! lettering and the labelled buttons need a different sheet per language.
use super::{Definition, RgbaImage, Sheet, Source, Sprite, imageops, ui_images, write_image};
use crate::Language;
use anyhow::{Result, ensure};
use resonance_content::menu::casino::SHEETS;
use std::path::Path;

fn sheet(
    output: &Path,
    art: &mut Definition,
    group: Sprite,
    side: u32,
    images: Vec<RgbaImage>,
) -> Result<()> {
    let mut atlas = Sheet::new(side, 1);
    let rects = atlas.named(group, images.iter())?;
    // Keep sheets GPU-compressed on adapters that require complete BC7 blocks.
    let pixels = atlas.finish(4)?;
    let &(role, _) = SHEETS.iter().find(|(_, sprite)| *sprite == group).unwrap();
    let path = format!("ui/menu/{}", role.replace('_', "-"));
    art.images.insert(
        role.into(),
        write_image(output, &path, &pixels, pixels.dimensions())?,
    );
    art.sprites.rects.insert(group, rects);
    Ok(())
}

fn picture(source: &Source, bank: &str, group: usize, index: usize) -> Result<RgbaImage> {
    ui_images::read(
        source,
        &format!("tos_{bank}_PIC{group:03}_PIC{index:03}.TOTEXB_D"),
    )
}

pub(super) fn cook(source: &Source, output: &Path, art: &mut Definition) -> Result<()> {
    let blackjack = |group, index| picture(source, "bj", group, index);
    let mut cards = Vec::new();
    for id in (47..=98).chain([46, 99, 100]) {
        // The rightmost 58 columns of every 256-square card are empty.
        let image = blackjack(id, 0)?;
        ensure!(image.dimensions() == (256, 256), "unexpected card size");
        cards.push(imageops::crop_imm(&image, 0, 0, 198, 256).to_image());
    }
    for (group, count) in [(105, 1), (101, 1), (103, 5), (104, 8), (45, 13)] {
        for index in 0..count {
            cards.push(blackjack(group, index)?);
        }
    }
    sheet(output, art, Sprite::Blackjack, 2560, cards)?;

    let mut machine = Vec::new();
    for group in 45..=53 {
        let count = match group {
            45 => 7,
            46 => 4,
            _ => 2,
        };
        for index in 0..count {
            machine.push(picture(source, "slot", group, index)?);
        }
    }
    // The slot cabinet, case trim and line lamps are material layers in
    // tos_slot_obj.pac. The two sides have independent off/on artwork.
    for (group, index) in [(0, 1), (0, 3)]
        .into_iter()
        .chain((7..=26).map(|id| (id, 0)))
        .chain([(0, 2), (0, 5), (0, 6), (0, 7), (5, 1)])
    {
        machine.push(picture(source, "slot_obj", group, index)?);
    }
    sheet(output, art, Sprite::Slots, 2048, machine)?;
    sheet(
        output,
        art,
        Sprite::CasinoPortraits,
        3072,
        portraits(source)?,
    )?;
    localized(source, output, art)
}

// The two games use identical portraits. Native drawing routine 0x546a40
// supplies the eyes and mouth origins for each expression. A zero eye origin
// means that the eyes are already painted in the base.
#[rustfmt::skip]
const FACES: [(usize, [[i64; 4]; 4]); 10] = [
    ( 3, [[56, 96,88,136], [ 0,0,80,136], [56,104,80,145], [56,112,88,160]]), // dealer
    ( 7, [[64,128,88,176], [ 0,0,80,168], [64,136,88,176], [ 0,0,88,208]]), // Lloyd
    (15, [[64,136,88,184], [ 0,0,88,184], [56,136,88,176], [ 0,0,88,192]]), // Colette
    (11, [[56,144,80,184], [ 0,0,80,184], [56,144,80,184], [ 0,0,88,216]]), // Genis
    (19, [[64,136,88,176], [64,136,88,176], [56,136,88,176], [ 0,0,88,200]]), // Raine
    (23, [[56,136,88,176], [ 0,0,88,176], [56,144,88,184], [ 0,0,88,208]]), // Sheena
    (39, [[56,120,80,168], [ 0,0,80,168], [56,120,80,160], [ 0,0,80,192]]), // Zelos
    (27, [[56,144,88,184], [64,144,88,184], [56,152,88,184], [56,144,88,184]]), // Presea
    (35, [[56,104,80,160], [ 0,0,80,160], [56,104,80,160], [ 0,0,88,168]]), // Regal
    (31, [[56,120,80,160], [64,120,88,168], [56,120,64,168], [ 0,0,88,176]]), // Kratos
];

fn portraits(source: &Source) -> Result<Vec<RgbaImage>> {
    let mut images = Vec::new();
    for (start, poses) in FACES {
        for (pose, [ex, ey, mx, my]) in poses.into_iter().enumerate() {
            let frame = |index| picture(source, "bj", start + pose, index);
            let mut rest = frame(0)?;
            let mouth = if ex == 0 { 1 } else { 3 };
            imageops::replace(&mut rest, &frame(mouth)?, mx, my);
            let mut blink = rest.clone();
            if ex != 0 {
                imageops::replace(&mut rest, &frame(1)?, ex, ey);
                imageops::replace(&mut blink, &frame(2)?, ex, ey);
            }
            let mut talk = rest.clone();
            imageops::replace(&mut talk, &frame(mouth + 1)?, mx, my);
            images.extend([rest, blink, talk]);
        }
    }
    for id in [43, 44] {
        images.push(picture(source, "bj", id, 0)?);
    }
    Ok(images)
}

pub(super) fn localized(source: &Source, output: &Path, art: &mut Definition) -> Result<()> {
    // The result bank is a consecutive row of letters with a variable
    // number of sprites in each word. Expose one named cell per result.
    let counts = match source.language {
        Language::English => [3, 4, 4],
        Language::French => [8, 7, 7],
        Language::Spanish => [8, 7, 6],
        Language::German => [8, 8, 13],
        Language::Italian => [5, 5, 8],
    };
    let mut labels = Vec::new();
    let mut start = 0;
    for count in counts {
        let letters = (start..start + count)
            .map(|index| picture(source, "bj", 102, index))
            .collect::<Result<Vec<_>>>()?;
        let width = letters.iter().map(RgbaImage::width).sum();
        let mut word = RgbaImage::new(width, letters[0].height());
        let mut x = 0;
        for letter in letters {
            imageops::replace(&mut word, &letter, x, 0);
            x += i64::from(letter.width());
        }
        labels.push(word);
        start += count;
    }
    for group in 1..=6 {
        labels.push(picture(source, "slot_obj", group, usize::from(group <= 2))?);
    }
    sheet(output, art, Sprite::CasinoLabels, 2048, labels)
}
