//! Native collection entries reuse converted NPC bodies and shared preview parts.
use crate::prelude::*;
use crate::{model, resources::Resources};
use resonance_content::{
    figurine::{self, Figurine},
    menu_data::FIGURINES_PATH,
    model_preview::{self, ModelPreview},
};
use std::collections::btree_map::Entry;
use symphonia_constants::FigurineId;

fn count(image: &PeImage) -> Result<usize> {
    image
        .matches(0x56d3b1, &[0x81, 0xfe])?
        .require("unsupported figurine bound")?;
    native!(pe image; count: offset @ 0x56d3b3 =>
        count == COUNT, "unsupported figurine count {count}, expected {COUNT}");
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

pub(crate) fn catalogue(job: Import<'_>) -> Result<()> {
    let menu = job.source.menu()?;
    let captions = menu.directory(0x8b9628)?;
    let bindings = read_rows(0..u16::try_from(count(menu.image)?)?, |id| {
        let row = menu.image.slice(0x8b9640 + u32::from(id) * 80, 80)?;
        let (symbol, _) = identity(id)?;
        let key = figurine::Key::new(format!("figurines/{symbol}"))?;
        let record = Figurine {
            number: id + 1,
            name: menu.caption(captions, word(row, 0)?)?,
            preview: preview_key(symbol)?,
        };
        job.output.publish(&key, &record)?;
        Ok((u32::from(id), key))
    })?;
    let title = menu.caption(menu.directory(0x8b943c)?, 4)?;
    job.output
        .save(figurine::BINDINGS, &NativeBindings::new(bindings)?)?;
    job.output.save(FIGURINES_PATH, &figurine::Labels { title })
}

struct Converted {
    preview: ModelPreview,
    materials: model::Materials,
    appearance: Option<(u32, Vec<[f32; 4]>)>,
}
pub(crate) fn models(job: Import<'_>, resources: &Resources) -> Result<()> {
    let image = job.source.image();
    // The preview hides this family before applying each figurine's overrides.
    native!(pe image; accessory_prefix: pointer @ 0x511997 =>
        accessory_prefix == "kk", "unknown figurine accessory prefix");
    let mut converted = BTreeMap::<&str, Converted>::new();
    for id in 0..count(image)? {
        let row = image.slice(0x8b9640 + id as u32 * 80, 80)?;
        let (symbol, original) = identity(id as u16)?;
        let owner = format!("meshes/figurines/{symbol}");
        eprintln!("  Figurine model: {owner} ({id})");
        native!(le row; resource: u32 @ 8 => (resource as i32) >= 0, "figurine {id} has no model");
        let name = resources
            .loaded(resource)
            .with_context(|| format!("figurine {id} model {resource:#x}"))?;
        let base = match converted.entry(name) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                let package = job.source.package(name)?;
                (package.len() >= 3).require("figurine model has no idle directory")?;
                let body = package.name(0, "figurine has no body")?;
                let outline = package.reference(1)?.unwrap_or("");
                let idle = read_rows(2..package.len() - 1, |slot| package.reference(slot))?
                    .into_iter()
                    .flatten()
                    .next();
                let motion = idle.map(|name| (0, name));
                let (mut preview, native) = job
                    .model(&owner)
                    .preview([body, outline], motion.as_slice())?;
                preview.hidden_geometry = native.rig.hidden_geometry(Some(accessory_prefix));
                entry.insert(Converted {
                    preview,
                    materials: native.materials,
                    appearance: None,
                })
            }
        };
        let mut preview = base.preview.clone();
        let appearance = word(row, 12)?;
        if appearance != 0 {
            if base.appearance.is_none() {
                base.appearance = Some(appearance_offsets(&base.materials, &base.preview)?);
            }
            let (rows, offsets) = base.appearance.as_ref().unwrap();
            if *rows > 1 {
                (appearance < *rows)
                    .require_with(|| format!("figurine {id} appearance exceeds atlas"))?;
                preview.parts[0].uv_offsets =
                    map_rows(offsets, |uv| uv.map(|v| v * appearance as f32));
            }
        }
        let mut hidden: BTreeSet<_> = preview.hidden_geometry.into_iter().collect();
        for pointer in row[16..].chunks_exact(4) {
            let pointer = word(pointer, 0)?;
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
        if let Some(id) = original {
            preview.behavior = crate::preview_model::Subject::Figurine(id).behavior()?;
        }
        crate::corrections::Owner::Figurine(id as u16).preview(&mut preview);
        job.output.publish(&preview_key(symbol)?, &preview)?;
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
    let sizes = map_rows(&materials.textures, |t| t.size);
    if selected.is_empty() {
        selected.extend(
            sizes
                .iter()
                .enumerate()
                .filter_map(|(i, &size)| (size == [256, 512]).then_some(i)),
        );
    }
    // Bodies without vertical variants need no appearance binding.
    (selected.len() == 1).require("ambiguous figurine body atlas")?;
    let selected = *selected.first().unwrap();
    let [width, height] = sizes[selected];
    (width == 256 && matches!(height, 256 | 512 | 1024))
        .require("unsupported figurine body atlas")?;
    let rows = height / 256;
    let offsets = map_rows(&body.materials, |material| {
        let shift = |binding: &Option<resonance_content::TextureBinding>| {
            if binding.as_ref().is_some_and(|b| b.texture == selected) {
                1. / rows as f32
            } else {
                0.
            }
        };
        [0., shift(&material.color), 0., shift(&material.multiply)]
    });
    Ok((rows, offsets))
}
