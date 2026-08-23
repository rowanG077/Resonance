//! Native collection entries reuse converted NPC bodies and shared preview parts.
use crate::{model, package::Package, pe, preview_model, resources::Resources, source::Source};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    figurine::{self, Figurine},
    menu_data::FIGURINES_PATH,
    model_preview::{self, ModelPreview},
    resources::NativeBindings,
};
use resonance_importer::{figurine_media, output};
use std::{
    collections::{BTreeMap, BTreeSet, btree_map::Entry},
    path::Path,
};
use symphonia_constants::FigurineId;

fn count(image: &pe::Image) -> Result<usize> {
    ensure!(
        image.slice(0x56d3b1, 2)? == [0x81, 0xfe],
        "unsupported figurine bound"
    );
    let count = pe::word(image.slice(0x56d3b3, 4)?, 0)? as usize;
    ensure!(
        count == COUNT,
        "unsupported figurine count {count}, expected {COUNT}"
    );
    Ok(count)
}

/// Nine additional costumes precede the rest of the shared catalogue.
const COSTUMES: [&str; 9] = [
    "lloyd-ancient-swordsman",
    "colette-lloyd",
    "genis-snowboarder",
    "raine-bunny",
    "sheena-biker",
    "zelos-biker",
    "presea-snowboarder",
    "regal-president",
    "kratos-ancient-swordsman",
];
pub(crate) const COUNT: usize = FigurineId::ALL.len() + COSTUMES.len();

pub(crate) fn identity(id: u16) -> Result<(&'static str, Option<FigurineId>)> {
    let original = if id >= 35 {
        if let Some(&name) = COSTUMES.get(usize::from(id - 35)) {
            return Ok((name, None));
        }
        id - COSTUMES.len() as u16
    } else {
        id
    };
    let original = FigurineId::try_from(original)?;
    Ok((
        original.resource_name().context("unnamed figurine")?,
        Some(original),
    ))
}

fn preview_key(name: &str) -> Result<model_preview::Key> {
    model_preview::Key::new(format!("models/previews/figurines/{name}"))
}

pub(crate) fn catalogue(source: &Source, library: &Path) -> Result<()> {
    let menu = source.menu()?;
    let captions = menu.directory(0x8b9628)?;
    let mut bindings = Vec::new();
    for id in 0..u16::try_from(count(menu.image)?)? {
        let row = menu.image.slice(0x8b9640 + u32::from(id) * 80, 80)?;
        let (symbol, _) = identity(id)?;
        let key = figurine::Key::new(format!("figurines/{symbol}"))?;
        let record = Figurine {
            number: id + 1,
            name: menu.caption(captions, pe::word(row, 0)?)?,
            preview: preview_key(symbol)?,
        };
        output::resource(library, &key, &record)?;
        bindings.push((u32::from(id), key));
    }
    let title = menu.caption(menu.directory(0x8b943c)?, 4)?;
    output::json(
        &library.join(figurine::BINDINGS),
        &NativeBindings::new(bindings)?,
    )?;
    output::json(&library.join(FIGURINES_PATH), &figurine::Labels { title })
}

struct Converted {
    preview: ModelPreview,
    materials: model::Materials,
    appearance: Option<(u32, Vec<[f32; 4]>)>,
}
pub(crate) fn models(source: &Source, library: &Path, resources: &Resources) -> Result<()> {
    let image = source.executable.as_ref();
    // The preview hides this family before applying each figurine's overrides.
    let accessory_prefix = image.text(pe::word(image.slice(0x511997, 4)?, 0)?)?;
    ensure!(
        accessory_prefix == "kk",
        "unknown figurine accessory prefix"
    );
    let mut converted = BTreeMap::<&str, Converted>::new();
    for id in 0..count(image)? {
        let row = image.slice(0x8b9640 + id as u32 * 80, 80)?;
        let (symbol, original) = identity(id as u16)?;
        let owner = format!("meshes/figurines/{symbol}");
        eprintln!("  Figurine model: {owner} ({id})");
        let resource = pe::word(row, 8)?;
        ensure!((resource as i32) >= 0, "figurine {id} has no model");
        let name = resources
            .loaded(resource)
            .with_context(|| format!("figurine {id} model {resource:#x}"))?;
        let base = match converted.entry(name) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                let bytes = source.require(name)?;
                let package = Package::parse(&bytes)?;
                ensure!(package.len() >= 3, "figurine model has no idle directory");
                let body = package.reference(0)?.context("figurine has no body")?;
                let outline = package.reference(1)?.unwrap_or("");
                let idle = (2..package.len() - 1)
                    .map(|slot| package.reference(slot))
                    .collect::<Result<Vec<_>>>()?
                    .into_iter()
                    .flatten()
                    .next();
                let motions = idle
                    .map(|name| (0, name.to_owned()))
                    .into_iter()
                    .collect::<Vec<_>>();
                let (mut preview, native) =
                    preview_model::cook(source, library, [body, outline], &owner, &motions)?;
                preview.hidden_geometry = native.rig.hidden_geometry(Some(accessory_prefix));
                entry.insert(Converted {
                    preview,
                    materials: native.materials,
                    appearance: None,
                })
            }
        };
        let mut preview = base.preview.clone();
        let appearance = pe::word(row, 12)?;
        if appearance != 0 {
            if base.appearance.is_none() {
                base.appearance = Some(appearance_offsets(&base.materials, &base.preview)?);
            }
            let (rows, offsets) = base.appearance.as_ref().unwrap();
            if *rows > 1 {
                ensure!(appearance < *rows, "figurine {id} appearance exceeds atlas");
                preview.parts[0].uv_offsets = offsets
                    .iter()
                    .map(|uv| uv.map(|v| v * appearance as f32))
                    .collect();
            }
        }
        let mut hidden: BTreeSet<_> = preview.hidden_geometry.into_iter().collect();
        for pointer in row[16..].chunks_exact(4) {
            let pointer = pe::word(pointer, 0)?;
            if pointer == 0 {
                continue;
            }
            let rule = image.text(pointer)?;
            let prefix = rule.trim_start_matches('-').to_ascii_lowercase();
            for bone in preview.parts[0]
                .scene
                .bone_names
                .iter()
                .filter(|bone| bone.to_ascii_lowercase().starts_with(&prefix))
            {
                if rule.starts_with('-') {
                    hidden.insert(bone.clone());
                } else {
                    hidden.remove(bone);
                }
            }
        }
        preview.hidden_geometry = hidden.into_iter().collect();
        preview.behavior = original.and_then(figurine_media::preview_behavior);
        output::resource(library, &preview_key(symbol)?, &preview)?;
    }
    Ok(())
}
fn appearance_offsets(
    materials: &model::Materials,
    preview: &ModelPreview,
) -> Result<(u32, Vec<[f32; 4]>)> {
    let mut selected = BTreeSet::new();
    for material in &materials.records {
        if material.role == 3
            && let Some(texture) = material.textures.first()
        {
            selected.insert(usize::from(texture.texture));
        }
    }
    let body = &preview.parts[0].scene;
    let sizes = materials
        .textures
        .iter()
        .map(|t| t.size)
        .collect::<Vec<_>>();
    if selected.is_empty() {
        selected.extend(
            sizes
                .iter()
                .enumerate()
                .filter_map(|(i, &size)| (size == [256, 512]).then_some(i)),
        );
    }
    // Bodies without vertical variants need no appearance binding.
    ensure!(selected.len() == 1, "ambiguous figurine body atlas");
    let selected = *selected.first().unwrap();
    let [width, height] = sizes[selected];
    ensure!(
        width == 256 && matches!(height, 256 | 512 | 1024),
        "unsupported figurine body atlas"
    );
    let rows = height / 256;
    let offsets = body
        .materials
        .iter()
        .map(|material| {
            let shift = |binding: &Option<resonance_content::TextureBinding>| {
                if binding.as_ref().is_some_and(|b| b.texture == selected) {
                    1. / rows as f32
                } else {
                    0.
                }
            };
            [0., shift(&material.color), 0., shift(&material.multiply)]
        })
        .collect();
    Ok((rows, offsets))
}
