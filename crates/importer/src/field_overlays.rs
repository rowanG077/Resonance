//! Global and local picture resources use the ordinary shared overlay texture catalogue.
use crate::{authoring, field_scene::global_overlay_path, output::resource as write_resource};
use crate::{
    field_core::Field, field_directory, output, package::Package, source::Source, ui_images,
};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    TextureWrap, effect::OverlayArt, physical_scene::TextureImage, resources::Key,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

fn local_banks(
    source: &Source,
    package: &Package<'_>,
) -> Result<BTreeMap<usize, Vec<Option<String>>>> {
    let mut banks = BTreeMap::new();
    for slot in 16..package.len() {
        let Some(name) = package.reference(slot)? else {
            continue;
        };
        let lower = name.to_ascii_lowercase();
        let names = if lower.ends_with(".totexb_d") {
            vec![Some(name.to_owned())]
        } else if lower.ends_with(".pac") {
            let bank = source.package(name)?;
            let names = (0..bank.len())
                .map(|index| Ok(bank.reference(index)?.map(str::to_owned)))
                .collect::<Result<Vec<_>>>()?;
            if !names
                .iter()
                .flatten()
                .any(|name| name.to_ascii_lowercase().ends_with(".totexb_d"))
                || !names
                    .iter()
                    .flatten()
                    .all(|name| name.to_ascii_lowercase().ends_with(".totexb_d"))
            {
                continue;
            }
            names
        } else {
            continue;
        };
        banks.insert(slot, names);
    }
    Ok(banks)
}

fn local_key(root: &str, slot: usize) -> Result<Key<OverlayArt>> {
    Key::new(format!("overlays/{root}/local-{:02}", slot - 16))
}

/// Steam stores place names as pictures. Keep the field and sampler bindings
/// shared, but use each translation's native width for the overlay coordinates.
pub(crate) fn localized(source: &Source, english: &Path, stage: &Path) -> Result<()> {
    for (id, field) in field_directory::bindings(english)?.iter() {
        let bytes = field_directory::archive(source, id)?;
        let package = Package::parse(bytes.as_ref())?;
        for (slot, names) in local_banks(source, &package)? {
            if !names
                .iter()
                .flatten()
                .any(|name| source.has_localized(name))
            {
                continue;
            }
            let owner = local_key(field.as_str(), slot)?;
            let mut art: OverlayArt = authoring::read_json(english, &owner.entry_path())?;
            art.validate()?;
            ensure!(
                names.len() == art.textures.len(),
                "changed picture count for {owner}"
            );
            for (name, texture) in names.iter().zip(&mut art.textures) {
                let Some(name) = name.as_ref().filter(|name| source.has_localized(name)) else {
                    continue;
                };
                let texture = texture
                    .as_mut()
                    .context("missing localized overlay binding")?;
                let [path] = texture.images.as_slice() else {
                    anyhow::bail!("expected one image for localized overlay {name}");
                };
                let image = ui_images::cook(source, stage, name, path, false)?;
                texture.size = Some([image.width, image.height]);
            }
            write_resource(stage, &owner, &art)?;
        }
    }
    Ok(())
}

pub(crate) fn cook(
    source: &Source,
    library: &Path,
    package: &Package<'_>,
    field: &Field,
) -> Result<BTreeMap<i32, String>> {
    let root = field.key.as_str();
    let mut overlays = shared(source, library, package, &field.declared)?;
    for (slot, names) in local_banks(source, package)? {
        let resource = 0xffee0000u32 + (slot - 16) as u32;
        let owner = local_key(root, slot)?;
        let mut art = OverlayArt::default();
        for (index, name) in names.into_iter().enumerate() {
            let Some(name) = name else {
                art.textures.push(None);
                continue;
            };
            let path = format!("{owner}/texture-{index}.ktx2");
            // Field picture coordinates address native texels.
            let image = ui_images::cook(source, library, &name, &path, false)?;
            let mut sampler = OverlayArt::default_sampler();
            if (field.id == 171 && slot == 23) || ((511..=518).contains(&field.id) && slot == 22) {
                sampler.wrap = [TextureWrap::Repeat; 2];
            }
            art.textures.push(Some(TextureImage {
                sampler,
                images: vec![path],
                size: Some([image.width, image.height]),
            }));
        }
        write_resource(library, &owner, &art)?;
        overlays.insert(resource as i32, owner.entry_path());
    }
    // Steam omits the old night-title lettering texture but still creates its
    // overlay handle. The shared startup UI owns that lettering in both imports.
    if field.id == 531 {
        let resource = 0xffee0003u32 as i32;
        ensure!(
            !overlays.contains_key(&resource),
            "night title menu unexpectedly has artwork"
        );
        let owner = Key::<OverlayArt>::new(format!("overlays/{root}/local-03"))?;
        let path = format!("{owner}/transparent.ktx2");
        output::write(
            &library.join(&path),
            &resonance_formats::ktx2::encode_rgba8(1, 1, &[0; 4])?,
        )?;
        let document = owner.entry_path();
        write_single(library, &document, path, [640, 480], false)?;
        overlays.insert(resource, document);
    }
    Ok(overlays)
}

pub(crate) fn write_single(
    library: &Path,
    document: &str,
    image: String,
    size: [u32; 2],
    repeat: bool,
) -> Result<()> {
    let mut sampler = OverlayArt::default_sampler();
    if repeat {
        sampler.wrap = [TextureWrap::Repeat; 2];
    }
    let art = OverlayArt {
        textures: vec![Some(TextureImage {
            sampler,
            images: vec![image],
            size: Some(size),
        })],
    };
    art.validate()?;
    output::json(&library.join(document), &art)
}

/// Resolve script-selected shared pictures and the independently cooked ending art.
fn shared(
    source: &Source,
    library: &Path,
    package: &Package<'_>,
    declared: &BTreeSet<u32>,
) -> Result<BTreeMap<i32, String>> {
    let mut overlays = BTreeMap::new();
    // Low IDs in a field bank shadow the independent ending pictures.
    let local = if (49..=51).any(|id| declared.contains(&id))
        && let Some(bank) = package.reference(7)?
        && bank.to_ascii_lowercase().ends_with(".pac")
    {
        crate::field_actors::bank_entries(source, bank)?
    } else {
        BTreeMap::new()
    };
    for id in [49, 50, 51] {
        if declared.contains(&id) && !local.contains_key(&id) {
            let path = global_overlay_path(id).context("unnamed ending picture")?;
            overlays.insert(id as i32, path.to_owned());
        }
    }
    for (id, expected, stem, repeat) in [
        (68611, "d_PIC019_PIC000.TOTEXB_D", "radial-burst", false),
        (68614, "d_PIC022_PIC000.TOTEXB_D", "ornate-ring", true),
    ] {
        if !declared.contains(&id) {
            continue;
        }
        let resources = crate::resources::Resources::read(source)?;
        let name = resources.loaded(id)?;
        ensure!(
            name.eq_ignore_ascii_case(expected),
            "shared {stem} source changed"
        );
        let path = format!("effects/overlays/{stem}.ktx2");
        let image = ui_images::cook(source, library, name, &path, false)?;
        let document = format!("effects/overlays/{stem}.jsonc");
        write_single(
            library,
            &document,
            path,
            [image.width, image.height],
            repeat,
        )?;
        overlays.insert(id as i32, document);
    }
    Ok(overlays)
}

/// An overlay's coordinate space stays independent of its stored image size.
pub fn image(path: impl Into<String>, size: [u32; 2]) -> TextureImage {
    TextureImage {
        sampler: OverlayArt::default_sampler(),
        images: vec![path.into()],
        size: Some(size),
    }
}
