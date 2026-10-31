//! Original texture handles select named, editable image banks.
use crate::{dol, ending, native_archive, output, text, title_screen, world_texture};
use anyhow::{Context, Result, ensure};
use resonance_content::skit::document::portraits::{self, Bindings};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

/// Images published by another category. Everything else belongs to this bank.
fn borrowed_image(id: u32, image: usize, portraits: &Bindings) -> Option<String> {
    let fixed = match (id, image) {
        (35, 1) => Some("ui/title/continue-alternate.ktx2"),
        (35, 14) => Some("ui/game-over/background.ktx2"),
        (38, 0) => Some("ui/location-titles/iselia-japanese.ktx2"),
        (49, 0) => Some("ui/ending/party-with-kratos.ktx2"),
        (50, 0) => Some("ui/ending/party-with-zelos.ktx2"),
        (68611, 0) => Some("effects/overlays/radial-burst.ktx2"),
        (68614, 0) => Some("effects/overlays/ornate-ring.ktx2"),
        (68864..=68872 | 68874..=68887, 0) => Some("ui/location-titles/frame-line.ktx2"),
        _ => None,
    };
    if let Some(path) = fixed {
        return Some(path.to_owned());
    }
    match id {
        35 => title_screen::IMAGES
            .iter()
            .find(|(index, _)| *index == image)
            .map(|(_, name)| format!("ui/title/{name}.ktx2")),
        51 => ending::FIN.get(image).map(|path| (*path).to_owned()),
        _ => portraits
            .portraits
            .target(id)
            .ok()
            .and_then(|key| portraits.copies.get(key))
            .and_then(|source| source.images.get(image))
            .cloned(),
    }
}

fn bank_name(id: u32, portraits: &Bindings) -> String {
    match id {
        35 => "title".into(),
        36 | 39 => "iselia-japanese-caption".into(),
        37 => "iselia-japanese-plaque".into(),
        38 => "iselia-japanese".into(),
        49 => "ending-with-kratos".into(),
        50 => "ending-with-zelos".into(),
        51 => "fin".into(),
        68611 => "radial-burst".into(),
        68614 => "ornate-ring".into(),
        68864..=68887 => format!("japanese-location-title-{:02}", id - 68863),
        _ => portraits
            .portraits
            .target(id)
            .ok()
            .map(|key| {
                format!(
                    "skit-portraits/{}",
                    key.as_str().strip_prefix("portraits/").unwrap()
                )
            })
            .unwrap_or_else(|| format!("unidentified-bank-{id}")),
    }
}

/// Publish additional native artwork without a global metadata prerequisite.
pub fn cook_extra_artwork(extracted: &Path, library: &Path) -> Result<()> {
    for (source, directory) in [
        ("change_disc.tpl", "ui/disc-change"),
        ("end_roll_wall.tpl", "ui/credits"),
    ] {
        let tpl = native_archive::read_named(&extracted.join("disc1/files"), source)?;
        for index in 0..dol::u32(&tpl, 4)? as usize {
            let descriptor = dol::u32(&tpl, dol::u32(&tpl, 8)? as usize + index * 8)? as usize;
            world_texture::sampler(&tpl, descriptor)?;
            let (ktx, _) = world_texture::tpl_interface_texture(&tpl, index)?;
            if source == "change_disc.tpl" && index == 3 {
                let path = "ui/title/lloyd-in-a-field.ktx2".to_owned();
                ensure!(
                    library.join(&path).is_file(),
                    "missing shared artwork {path}"
                );
            } else {
                let path = format!("{directory}/background-{}.ktx2", index + 1);
                output::write(&library.join(&path), &ktx)?;
            }
        }
    }
    Ok(())
}

/// Run after the ordinary artwork owners, reusing their physical images.
pub fn cook(extracted: &Path, library: &Path) -> Result<()> {
    let exe = fs::read(extracted.join("disc1/sys/main.dol"))?;
    let files = extracted.join("disc1/files");
    let available = fs::read_dir(&files)?
        .map(|entry| Ok(entry?.file_name().to_string_lossy().to_ascii_lowercase()))
        .collect::<std::io::Result<BTreeSet<_>>>()?;
    let portraits = Bindings {
        portraits: crate::authoring::read_json(library, portraits::PATH)?,
        copies: crate::authoring::read_json(library, portraits::COPIES)?,
        ..Default::default()
    };
    let mut native = BTreeMap::new();
    let mut alias_targets = BTreeSet::new();
    for id in 0..53 {
        let pointer = dol::u32(dol::slice(&exe, 0x801f85e4 + id * 4, 4)?, 0)?;
        if pointer == 0 {
            continue;
        }
        let name = text::string(&exe, pointer)?;
        if name.to_ascii_lowercase().ends_with(".tpl")
            && available.contains(&name.to_ascii_lowercase())
        {
            native.insert(id, native_archive::read_named(&files, &name)?);
        }
    }
    for group in [1, 13] {
        let name = text::pointer(&exe, 0x801f86b8 + (group - 1) * 12)?;
        let bank = native_archive::read_named(&files, &name)?;
        let count = dol::u32(&bank, 0)? as usize;
        for index in 0..count {
            let Some(bytes) = native_archive::group_member(&bank, index)? else {
                if group == 13 {
                    alias_targets.insert(group << 16);
                }
                continue;
            };
            if bytes.starts_with(&0x0020af30u32.to_be_bytes()) {
                native.insert(group << 16 | index as u32, bytes.to_vec());
            }
        }
    }
    // The executable names pic000.tpl (36) and pic003.tpl (39) separately.
    // This declared alias has one owner, rather than whichever bank runs last.
    if let Some(alias) = native.remove(&39) {
        ensure!(
            native.get(&36) == Some(&alias),
            "declared native texture alias 39 -> 36 differs"
        );
    }
    for target in alias_targets {
        ensure!(
            native.contains_key(&target),
            "native texture alias target {target} missing"
        );
    }
    for (id, tpl) in native {
        ensure!(
            dol::u32(&tpl, 0)? == 0x0020af30,
            "invalid texture bank {id}"
        );
        let name = bank_name(id, &portraits);
        for index in 0..dol::u32(&tpl, 4)? as usize {
            let owner = borrowed_image(id, index, &portraits);
            let write_image = owner.is_none();
            let path = owner.unwrap_or_else(|| match (id, index) {
                (35, 16 | 17) => format!("ui/title/disc-{}.ktx2", index - 15),
                (36, 0) => "ui/location-titles/iselia-japanese-caption.ktx2".into(),
                (37, 0) => "ui/location-titles/iselia-japanese-plaque.ktx2".into(),
                (68864, 2) => "ui/location-titles/japanese/transparent-caption.ktx2".into(),
                (68864..=68887, 0) => format!(
                    "ui/location-titles/japanese/title-{:02}-frame-line.ktx2",
                    id - 68863
                ),
                (68864, 1) => "ui/location-titles/japanese/frame-ornaments.ktx2".into(),
                (68864..=68887, 1) => format!(
                    "ui/location-titles/japanese/title-{:02}-frame-ornaments.ktx2",
                    id - 68863
                ),
                (68864..=68887, _) => format!(
                    "ui/location-titles/japanese/title-{:02}-glyph-{index:02}.ktx2",
                    id - 68863
                ),
                _ => format!("textures/{name}-image-{index}.ktx2"),
            });
            ensure!(
                write_image || library.join(&path).is_file(),
                "missing declared artwork {path}"
            );
            world_texture::sampler(
                &tpl,
                dol::u32(&tpl, dol::u32(&tpl, 8)? as usize + index * 8)? as usize,
            )?;
            // Reuse other categories' artwork and images emitted in this pass.
            // Bank-owned images always replace output from an earlier cook.
            let (ktx, _) =
                world_texture::tpl_interface_texture(&tpl, index).with_context(|| path.clone())?;
            if write_image {
                output::write(&library.join(&path), &ktx)?;
            }
        }
    }
    cook_extra_artwork(extracted, library)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(bytes: &mut [u8], at: usize, value: u32) {
        bytes[at..at + 4].copy_from_slice(&value.to_be_bytes());
    }

    fn image(red: u8) -> Vec<u8> {
        let mut tpl = vec![0; 128];
        for (at, value) in [
            (0, 0x0020_af30),
            (4, 1),
            (8, 12),
            (12, 20),
            (24, 6),
            (28, 64),
        ] {
            word(&mut tpl, at, value);
        }
        // One clamped 4x4 RGBA8 image in the console's tiled channel layout.
        tpl[20..24].copy_from_slice(&[0, 4, 0, 4]);
        for pixel in 0..16 {
            tpl[64 + pixel * 2] = if pixel % 3 == 0 { 0 } else { 255 };
            tpl[65 + pixel * 2] = red;
            tpl[96 + pixel * 2] = 80;
            tpl[97 + pixel * 2] = 40;
        }
        tpl
    }

    #[test]
    fn recook_overwrites_bank_images_and_preserves_shared_artwork() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let extracted = directory.path().join("extracted");
        let files = extracted.join("disc1/files");
        let library = directory.path().join("library");
        fs::create_dir_all(&files)?;
        fs::create_dir_all(extracted.join("disc1/sys"))?;
        output::json(
            &library.join(portraits::PATH),
            &Bindings::default().portraits,
        )?;
        output::json(
            &library.join(portraits::COPIES),
            &Bindings::default().copies,
        )?;

        // Identical unaliased banks stay independent. Only the declared 39 -> 36
        // caption alias shares an owner; bank 38 borrows ordinary artwork.
        let base = 0x801f_8000;
        let mut exe = vec![0; 0x1100];
        word(&mut exe, 0, 0x100);
        word(&mut exe, 0x48, base);
        word(&mut exe, 0x90, 0x1000);
        for (pointer, address, name) in [
            (0x801f_85e4, 0x801f_8800, "owned.tpl"),
            (0x801f_85e8, 0x801f_8820, "duplicate.tpl"),
            (0x801f_8674, 0x801f_8840, "caption.tpl"),
            (0x801f_8678, 0x801f_8860, "plaque.tpl"),
            (0x801f_867c, 0x801f_8880, "shared.tpl"),
            (0x801f_8680, 0x801f_88a0, "caption-alias.tpl"),
            (0x801f_86b8, 0x801f_88c0, "group1.bin"),
            (0x801f_8748, 0x801f_88e0, "group13.bin"),
        ] {
            word(&mut exe, 0x100 + (pointer - base) as usize, address);
            let at = 0x100 + (address - base) as usize;
            exe[at..at + name.len()].copy_from_slice(name.as_bytes());
        }
        fs::write(extracted.join("disc1/sys/main.dol"), exe)?;
        for name in ["owned.tpl", "duplicate.tpl"] {
            fs::write(files.join(name), image(200))?;
        }
        fs::write(files.join("shared.tpl"), image(100))?;
        for name in ["caption.tpl", "caption-alias.tpl", "plaque.tpl"] {
            fs::write(files.join(name), image(120))?;
        }
        // Three native image slots share this fixture descriptor. Slot 2 is
        // bank-owned even though the English location-title cooker omits it.
        let mut tpl = vec![0; 192];
        word(&mut tpl, 0, 0x0020_af30);
        word(&mut tpl, 4, 3);
        word(&mut tpl, 8, 12);
        for index in 0..3 {
            word(&mut tpl, 12 + index * 8, 40);
        }
        tpl[40..44].copy_from_slice(&[0, 4, 0, 4]);
        word(&mut tpl, 44, 6);
        word(&mut tpl, 48, 128);
        tpl[128..].copy_from_slice(&image(80)[64..]);
        let mut group = vec![0; 4 + 3329 * 8];
        word(&mut group, 0, 3329);
        let start = group.len();
        word(&mut group, 4 + 3328 * 8, start as u32);
        word(&mut group, 8 + 3328 * 8, tpl.len() as u32);
        group.extend(tpl);
        fs::write(files.join("group1.bin"), group)?;
        fs::write(files.join("group13.bin"), 0u32.to_be_bytes())?;
        for name in ["change_disc.tpl", "end_roll_wall.tpl"] {
            fs::write(files.join(name), image(160))?;
        }
        let shared = library.join("ui/location-titles/iselia-japanese.ktx2");
        output::write(&shared, b"artwork from another category")?;
        output::write(
            &library.join("ui/location-titles/frame-line.ktx2"),
            b"ordinary frame line",
        )?;
        let cook = || cook(&extracted, &library);
        cook()?;
        let texture = library.join("textures/unidentified-bank-0-image-0.ktx2");
        let expected = fs::read(&texture)?;
        assert!(resonance_asset_writer::gpu::is_native_compressed(
            &expected
        )?);
        let duplicate = library.join("textures/unidentified-bank-1-image-0.ktx2");
        assert_ne!(texture, duplicate);
        assert_eq!(fs::read(&duplicate)?, expected);
        assert!(!library.join("textures/banks.jsonc").exists());
        assert!(!library.join("textures/mappings.jsonc").exists());
        let focused = directory.path().join("focused");
        cook_extra_artwork(&extracted, &focused)?;
        for path in [
            "ui/disc-change/background-1.ktx2",
            "ui/credits/background-1.ktx2",
        ] {
            assert_eq!(fs::read(focused.join(path))?, fs::read(library.join(path))?);
        }
        assert!(!focused.join("textures").exists());
        let owned = [
            "ui/location-titles/iselia-japanese-caption.ktx2",
            "ui/location-titles/iselia-japanese-plaque.ktx2",
            "ui/location-titles/japanese/transparent-caption.ktx2",
            "ui/disc-change/background-1.ktx2",
            "ui/credits/background-1.ktx2",
        ]
        .map(|path| Ok((library.join(path), fs::read(library.join(path))?)))
        .into_iter()
        .collect::<Result<Vec<_>>>()?;
        for (path, _) in &owned {
            fs::write(path, b"stale owned artwork")?;
        }
        fs::write(&texture, b"stale output")?;
        assert_eq!(fs::read(&duplicate)?, expected);
        cook()?;
        assert_eq!(fs::read(texture)?, expected);
        for (path, bytes) in owned {
            assert_eq!(fs::read(path)?, bytes);
        }
        assert_eq!(fs::read(shared)?, b"artwork from another category");
        fs::remove_file(library.join("ui/location-titles/iselia-japanese.ktx2"))?;
        assert!(format!("{:#}", cook().unwrap_err()).contains("missing declared artwork"));
        assert!(
            !library
                .join("ui/location-titles/iselia-japanese.ktx2")
                .exists()
        );
        fs::write(files.join("caption-alias.tpl"), image(121))?;
        assert!(format!("{:#}", cook().unwrap_err()).contains("declared native texture alias"));
        Ok(())
    }
}
