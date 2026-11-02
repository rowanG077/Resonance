//! Four native startup logos and their editable playback sequence.
use crate::menu_sprites;
use anyhow::{Result, ensure};
use resonance_content::{BootAssets, startup::boot::Logo};
use std::{fs, path::Path};

const IMAGES: [&str; 4] = [
    "ui/boot/namco.ktx2",
    "ui/boot/namco-tales-studio.ktx2",
    "ui/boot/adx.ktx2",
    "ui/boot/licensed-by-nintendo.ktx2",
];

pub fn cook(extracted: &Path, library: &Path) -> Result<()> {
    let source = fs::read(extracted.join("disc1/files/boot.tpl"))?;
    ensure!(
        crate::dol::u32(&source, 4)? == 4,
        "unexpected startup logo count"
    );
    let mut images = Vec::new();
    let mut backgrounds = [[0; 3]; 4];
    let mut sizes = [[0; 2]; 4];
    for (index, path) in IMAGES.into_iter().enumerate() {
        let (width, height, rgba) = menu_sprites::decode_image(&source, index)?;
        backgrounds[index].copy_from_slice(&rgba[..3]);
        sizes[index] = [width, height];
        images.push((
            path,
            resonance_asset_writer::gpu::encode_rgba8(width, height, &rgba)?,
        ));
    }
    let sequence = BootAssets(
        [
            (3, 180, None),
            (0, 240, Some(120)),
            (1, 180, None),
            (2, 120, None),
        ]
        .into_iter()
        .map(|(index, fade_out_at, skip_after)| Logo {
            image: IMAGES[index].into(),
            size: sizes[index],
            fade_out_at,
            fade_ticks: 64,
            skip_after,
            background: backgrounds[index],
        })
        .collect(),
    );
    sequence.duration()?;
    images.push((
        "ui/boot/sequence.jsonc",
        resonance_asset_writer::json::encode(&sequence)?,
    ));
    crate::output::clear_scopes(
        library,
        &[extracted],
        &[crate::output::Scope::Tree("ui/boot")],
    )?;
    crate::output::write_files(library, images)
}
