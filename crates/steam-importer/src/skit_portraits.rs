//! Double-density DDS artwork and executable tracks into named portrait states.
use crate::{package::Package, pe, resources::Resources, source::Source, texture};
use anyhow::{Context, Result, ensure};
use resonance_asset_writer::gpu;
use resonance_content::{
    resources::NativeBindings,
    skit::{
        PortraitFrame, PortraitRecipe, TILE_SIZE,
        document::portraits::{self, CopySource, Document, Key, NativeCopy},
    },
};
use resonance_importer::{
    authoring, output, skit_assets::PortraitRequests, skit_portraits::compose_scaled,
};
use std::{collections::BTreeMap, path::Path};
use symphonia_constants::PortraitId;

const SCALE: u32 = 2;

pub(crate) fn cook(
    source: &Source,
    library: &Path,
    requested: &BTreeMap<u32, PortraitRequests>,
) -> Result<()> {
    let image = source.executable.as_ref();
    let recipes = (0..230u16)
        .map(|id| Ok((id, recipe(image, id)?)))
        .collect::<Result<BTreeMap<_, _>>>()?;
    let mut copies = BTreeMap::new();
    let mut original = BTreeMap::new();
    for (id, filename) in Resources::read(source)?.entries {
        let Some(filename) = filename else { continue };
        if id >> 16 != 13 {
            continue;
        }
        let key: Key = authoring::source_key(PortraitId::try_from(id)?)?;
        ensure!(!copies.contains_key(&key), "duplicate portrait owner {key}");
        let sources =
            read_images(source, &filename).with_context(|| format!("read portrait {key}"))?;
        let mut images = Vec::new();
        let mut pixels = Vec::new();
        for source in &sources {
            let frame = source
                .levels
                .first()
                .context("portrait source has no pixels")?;
            images.push([frame.width / SCALE, frame.height / SCALE]);
            pixels.push(frame);
        }
        let size = *images
            .first()
            .context("native portrait has no source images")?;
        let requests = requested.get(&id);
        let timelines = requests
            .into_iter()
            .flat_map(|request| &request.timelines)
            .map(|id| {
                recipes
                    .get(id)
                    .with_context(|| format!("unknown original portrait recipe {id}"))
            })
            .collect::<Result<Vec<_>>>()?;
        let copy = NativeCopy::build(size, images, timelines)
            .with_context(|| format!("portrait {key}"))?;
        let mut opening_tiles = portraits::initial_tiles(size);
        if let Some(timeline) = requests.and_then(|request| request.first_creation) {
            for channel in PortraitRecipe::COPY_ORDER {
                if let Some(frame) = recipes[&timeline].tracks[channel].first() {
                    portraits::copy_tiles(size, &copy.images, &mut opening_tiles, frame)?;
                }
            }
        }
        let opening = NativeCopy::runs(&opening_tiles);
        let initial = copy
            .states
            .iter()
            .find_map(|(state, runs)| (runs == &opening).then(|| state.clone()))
            .context("native portrait opening frame has no published state")?;

        // Preserve the full mip chain for script-driven tile copies. Each editable
        // state also gets its own double-density image with no alpha blending.
        let mut native_paths = Vec::new();
        for (index, source) in sources.iter().enumerate() {
            let path = format!("{key}/native/source-{index:04}.ktx2");
            output::write(&library.join(&path), &gpu::encode(&source.levels)?)?;
            native_paths.push(path);
        }
        let mut states = BTreeMap::new();
        for name in copy.states.keys() {
            let path = format!("{key}/states/{name}.ktx2");
            let frame = compose_scaled(size, &copy.tiles(name)?, &pixels, SCALE)?;
            output::write(&library.join(&path), &gpu::encode(&[frame])?)?;
            states.insert(name.clone(), path);
        }
        output::resource(
            library,
            &key,
            &Document::States {
                size,
                initial,
                states,
                tracks: BTreeMap::new(),
            },
        )?;
        original.insert(id, key.clone());
        copies.insert(
            key,
            CopySource {
                images: native_paths,
                copy,
            },
        );
    }
    output::json(
        &library.join(portraits::PATH),
        &NativeBindings::new(original)?,
    )?;
    output::json(&library.join(portraits::TRACKS), &recipes)?;
    output::json(&library.join(portraits::COPIES), &copies)
}

fn read_images(source: &Source, filename: &str) -> Result<Vec<texture::Decoded>> {
    let bytes = source.require(filename)?;
    let package = Package::parse(&bytes)?;
    (0..package.len())
        .map(|index| {
            let name = package
                .reference(index)?
                .context("missing portrait image")?;
            let descriptor = texture::Descriptor::read(&source.require(name)?)?;
            ensure!(
                [descriptor.width, descriptor.height]
                    .iter()
                    .all(|&n| n <= 1024 * SCALE && n.is_multiple_of(TILE_SIZE * SCALE)),
                "invalid portrait dimensions for {name}"
            );
            descriptor.decode(&source.require(&descriptor.payload)?)
        })
        .collect()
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
