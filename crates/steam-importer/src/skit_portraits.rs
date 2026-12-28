//! Skit tracks address each pose's cutouts in native package order.
use crate::{package::Package, pe, resources::Resources, source::Source, ui_images};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    resources::NativeBindings,
    skit::{
        PortraitFrame, PortraitRecipe,
        document::portraits::{self, Cutout, Document, Key},
    },
};
use resonance_importer::{authoring, output};
use std::{collections::BTreeMap, path::Path};
use symphonia_constants::PortraitId;

pub(crate) fn cook(source: &Source, library: &Path) -> Result<()> {
    let mut owners = BTreeMap::new();
    for (id, filename) in Resources::read(source)?.entries {
        let Some(filename) = filename else { continue };
        if id >> 16 != 13 {
            continue;
        }
        let key: Key = authoring::source_key(PortraitId::try_from(id)?)?;
        ensure!(
            owners.insert(key.clone(), id).is_none(),
            "duplicate portrait owner {key}"
        );
        let bytes = source.require(&filename)?;
        let package = Package::parse(&bytes)?;
        let mut images = Vec::with_capacity(package.len());
        for index in 0..package.len() {
            let reference = package
                .reference(index)?
                .context("missing portrait image")?;
            let name = if index == 0 {
                "base".to_owned()
            } else {
                format!("cutout-{index:04}")
            };
            let path = format!("{key}/{name}.ktx2");
            let texture = ui_images::cook(source, library, reference, &path, true)?;
            images.push(Cutout {
                name,
                image: texture.path,
                size: [texture.width, texture.height],
            });
        }
        output::resource(
            library,
            &key,
            &Document {
                images,
                tracks: BTreeMap::new(),
            },
        )?;
    }
    let bindings = NativeBindings::new(owners.into_iter().map(|(key, id)| (id, key)))?;
    output::json(&library.join(portraits::PATH), &bindings)?;
    let recipes = (0..230u16)
        .map(|id| Ok((id, recipe(&source.executable, id)?)))
        .collect::<Result<BTreeMap<_, _>>>()?;
    output::json(&library.join(portraits::TRACKS), &recipes)
}

fn recipe(image: &pe::Image, id: u16) -> Result<PortraitRecipe> {
    let pointer = pe::word(image.slice(0x8b3908 + u32::from(id) * 4, 4)?, 0)?;
    let mut recipe = PortraitRecipe::default();
    if pointer == 0 {
        return Ok(recipe);
    }
    let mut at = pointer + 4;
    let mut seen = [false; 3];
    for _ in 0..4 {
        let header = image.slice(at, 4)?;
        at += 4;
        if pe::word(header, 0)? == 0xfefefefe {
            return Ok(recipe);
        }
        let channel = match pe::half(header, 0)? {
            0x7000 => 0,
            0x7003 => 1,
            0x7006 => 2,
            tag => anyhow::bail!("unknown portrait channel {tag:#x}"),
        };
        ensure!(!seen[channel], "duplicate portrait track");
        seen[channel] = true;
        loop {
            let row = image.slice(at, 8)?;
            at += 8;
            let duration = pe::half(row, 4)? as i16;
            match duration {
                253 => {
                    recipe.repeat[channel] = true;
                    break;
                }
                254 => break,
                _ => {}
            }
            let index = pe::half(row, 6)? as i16;
            ensure!(
                duration >= 0 && index >= -1 && recipe.tracks[channel].len() < 255,
                "invalid portrait frame"
            );
            recipe.tracks[channel].push(PortraitFrame {
                ticks: duration,
                image: (index != -1).then_some(index as u16),
                position: [pe::half(row, 0)? as i16, pe::half(row, 2)? as i16],
            });
        }
    }
    anyhow::bail!("unterminated portrait recipe")
}
