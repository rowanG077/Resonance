//! Global and local picture resources use the ordinary shared overlay texture catalogue.
use crate::prelude::*;
use crate::{field_core::Field, field_directory, ui_images};
use crate::{field_scene::global_overlay_path, output::resource as write_resource};
use resonance_content::{
    TextureWrap, effect::OverlayArt, physical_scene::TextureImage, resources::Key,
};

// Slots after the fixed MAP header are shared by camera, picture and
// actor selectors. Classify them together while the directory is resident.
#[derive(Default)]
pub(crate) struct Extras<'a> {
    pub cameras: Vec<(u32, &'a str)>,
    pub actors: BTreeMap<u32, String>,
    art: BTreeMap<usize, Vec<Option<String>>>,
}

pub(crate) fn extras<'a>(source: &Source, package: &'a Package<'_>) -> Result<Extras<'a>> {
    let mut extra = Extras::default();
    for entry in package.references(16) {
        let (slot, name) = entry?;
        let selector = resonance_content::field::LOCAL_MODEL_RESOURCES.start + (slot - 16) as u32;
        if extension(name, "cam") {
            extra.cameras.push((selector, name));
            continue;
        }
        // Including picture slots here prevents script declarations with the
        // same ID from falling through to a global actor.
        extra.actors.insert(selector, name.into());
        let names = if extension(name, "totexb_d") {
            vec![Some(name.to_owned())]
        } else if extension(name, "pac") {
            let bank = source.package(name)?;
            let names = read_rows(0..bank.len(), |index| {
                Ok(bank.reference(index)?.map(str::to_owned))
            })?;
            let mut members = names.iter().flatten().peekable();
            if members.peek().is_none() || !members.all(|name| extension(name, "totexb_d")) {
                continue;
            }
            names
        } else {
            continue;
        };
        extra.art.insert(slot, names);
    }
    Ok(extra)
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
        for (slot, names) in extras(source, &package)?.art {
            if !names
                .iter()
                .flatten()
                .any(|name| source.has_localized(name))
            {
                continue;
            }
            let owner = local_key(field.as_str(), slot)?;
            let mut art: OverlayArt = english.entry(&owner)?;
            art.validate()?;
            requirements!("changed picture count for {owner}" => names.len() == art.textures.len());
            for (name, texture) in names.iter().zip(&mut art.textures) {
                let Some(name) = name.as_ref().filter(|name| source.has_localized(name)) else {
                    continue;
                };
                let texture = texture
                    .as_mut()
                    .context("missing localized overlay binding")?;
                let [path] = texture.images.as_slice() else {
                    bail!("expected one image for localized overlay {name}");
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
    models: &crate::field_models::Models,
    field: &Field,
    extras: Extras<'_>,
) -> Result<BTreeMap<i32, String>> {
    let (source, library) = (models.source, models.library);
    let root = field.key.as_str();
    let mut overlays = shared(source, library, field, &models.resources)?;
    for (slot, names) in extras.art {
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
            let repeat = matches!((field.id, slot), (171, 23) | (511..=518, 22));
            art.textures
                .push(Some(picture(path, [image.width, image.height], repeat)));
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
        library.save_bytes(
            &path,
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
    let art = OverlayArt {
        textures: vec![Some(picture(image, size, repeat))],
    };
    art.validate()?;
    library.save(document, &art)
}

/// Resolve script-selected shared pictures and the independently cooked ending art.
fn shared(
    source: &Source,
    library: &Path,
    field: &Field,
    resources: &crate::resources::Resources,
) -> Result<BTreeMap<i32, String>> {
    let mut overlays = BTreeMap::new();
    // Low IDs in a field bank shadow the independent ending pictures.
    let declared = &field.declared;
    for id in [49, 50, 51] {
        if declared.contains(&id) && !field.actors.local_resources.contains(&id) {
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
        native!(name = resources.loaded(id)? =>
            name.eq_ignore_ascii_case(expected), "shared {stem} source changed");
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

fn picture(path: String, size: [u32; 2], repeat: bool) -> TextureImage {
    let mut image = image(path, size);
    if repeat {
        image.sampler.wrap = [TextureWrap::Repeat; 2];
    }
    image
}

/// An overlay's coordinate space stays independent of its stored image size.
pub fn image(path: impl Into<String>, size: [u32; 2]) -> TextureImage {
    TextureImage {
        sampler: OverlayArt::default_sampler(),
        images: vec![path.into()],
        size: Some(size),
    }
}
