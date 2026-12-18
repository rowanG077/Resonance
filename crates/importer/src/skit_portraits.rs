//! Native skit portrait archive and executable pose tracks into named KTX2.
use crate::{dol, output, text, world_texture};
use anyhow::{Context, Result, ensure};
use resonance_asset_writer::texture::Pixels;
use resonance_content::{
    resources::NativeBindings,
    skit::{
        PortraitFrame, PortraitRecipe, PortraitTile,
        document::portraits::{self, CopySource, Document, Key, NativeCopy},
    },
};
use std::{collections::BTreeMap, fs, path::Path};
use symphonia_constants::PortraitId;

const GROUPS: u32 = 0x801f86b8;
const RECIPES: u32 = 0x8020f49c;
const RECIPE_COUNT: u16 = 230;

fn archive(root: &Path, exe: &[u8]) -> Result<Vec<u8>> {
    let name = text::pointer(exe, GROUPS + 12 * 12)?;
    ensure!(
        !name.is_empty() && !name.contains(['/', '\\']),
        "invalid native skit portrait archive name"
    );
    Ok(fs::read(
        root.join("disc1/files").join(name.to_ascii_lowercase()),
    )?)
}

fn recipe(exe: &[u8], id: u16) -> Result<PortraitRecipe> {
    let pointer = dol::u32(dol::slice(exe, RECIPES + u32::from(id) * 4, 4)?, 0)?;
    if pointer == 0 {
        return Ok(PortraitRecipe::default());
    }
    let mut result = PortraitRecipe::default();
    let mut seen = [false; 3];
    let mut at = pointer + 4; // Native flags and reserved word.
    loop {
        let header = dol::slice(exe, at, 4)?;
        at += 4;
        let tag = dol::u32(header, 0)?;
        if tag == 0xfefefefe {
            break;
        }
        let channel = match dol::u16(header, 0)? {
            0x7000 => 0,
            0x7003 => 1,
            0x7006 => 2,
            tag => anyhow::bail!("unknown portrait channel {tag:#x}"),
        };
        ensure!(!seen[channel], "duplicate portrait channel");
        seen[channel] = true;
        loop {
            let row = dol::slice(exe, at, 8)?;
            at += 8;
            let image = dol::u16(row, 6)? as i16;
            ensure!(image >= -1, "invalid portrait image {image}");
            let image = (image != -1).then_some(image as u16);
            match dol::u16(row, 4)? as i16 {
                0xfd => {
                    result.repeat[channel] = true;
                    break;
                }
                0xfe => break,
                ticks => result.tracks[channel].push(PortraitFrame {
                    ticks,
                    image,
                    position: [dol::u16(row, 0)? as i16, dol::u16(row, 2)? as i16],
                }),
            }
        }
    }
    Ok(result)
}

/// Original pixels and CMPR blocks from one native source image.
pub struct PortraitSource {
    pub levels: Vec<Pixels>,
    pub cmpr: Option<Vec<u8>>,
}

pub fn decode_portrait_sources(archive: &[u8], index: u16) -> Result<Vec<PortraitSource>> {
    let tpl = crate::native_archive::group_member(archive, usize::from(index))?
        .context("portrait archive member is absent")?;
    let count = dol::u32(tpl, 4)? as usize;
    ensure!((1..=256).contains(&count), "invalid portrait source count");
    (0..count)
        .map(|image| {
            let levels = world_texture::tpl_pixels(tpl, image, 0, false, true)?;
            let descriptor = dol::u32(tpl, dol::u32(tpl, 8)? as usize + image * 8)? as usize;
            let cmpr = if dol::u32(tpl, descriptor + 4)? == 14 {
                let start = dol::u32(tpl, descriptor + 8)? as usize;
                let count =
                    (levels[0].width.div_ceil(8) * levels[0].height.div_ceil(8)) as usize * 32;
                Some(
                    tpl.get(start..start + count)
                        .context("truncated portrait CMPR blocks")?
                        .to_vec(),
                )
            } else {
                None
            };
            Ok(PortraitSource { levels, cmpr })
        })
        .collect()
}

/// Compose exact native tile pixels, including transparent RGB; never blend or rescale.
pub fn compose_portrait(
    size: [u32; 2],
    tiles: &[PortraitTile],
    sources: &[PortraitSource],
) -> Result<Pixels> {
    let [width, height] = size;
    let runs = portraits::pixel_runs(
        size,
        tiles,
        |i| {
            let source = sources.get(i)?.levels.first()?;
            Some([source.width, source.height])
        },
        [1; 2],
        [1; 2],
    )?;
    let mut rgba = vec![0; (width * height * 4) as usize];
    for run in runs {
        let source = &sources[run.image].levels[0];
        for y in 0..run.size[1] {
            let length = run.size[0] as usize * 4;
            let from = (((run.from[1] + y) * source.width + run.from[0]) * 4) as usize;
            let to = (((run.to[1] + y) * width + run.to[0]) * 4) as usize;
            rgba[to..to + length].copy_from_slice(
                source
                    .rgba
                    .get(from..from + length)
                    .context("portrait source tile exceeds image")?,
            );
        }
    }
    Ok(Pixels {
        width,
        height,
        rgba,
    })
}

fn cook(root: &Path, library: &Path, selected: Option<u32>) -> Result<()> {
    let scope = match selected {
        Some(id) => format!(
            "portraits/{}",
            PortraitId::try_from(id)
                .ok()
                .and_then(PortraitId::resource_name)
                .context("unnamed skit portrait")?
        ),
        None => "portraits".into(),
    };
    let destination = crate::Destination::new(&library.join(scope), &[root])?;
    let exe = output::read(&root.join("disc1/sys/main.dol"))?;
    let archive = archive(root, &exe)?;
    let recipes = (0..RECIPE_COUNT)
        .map(|id| Ok((id, recipe(&exe, id)?)))
        .collect::<Result<BTreeMap<_, _>>>()?;
    let requested = crate::skit_assets::portrait_requests(root)?;
    destination.clear()?;
    let mut copies = BTreeMap::new();
    let mut original = BTreeMap::new();
    for portrait in PortraitId::ALL {
        let id = portrait.raw();
        if selected.is_some_and(|selected| selected != id) {
            continue;
        }
        let name = portrait.resource_name().context("unnamed skit portrait")?;
        let key = Key::new(format!("portraits/{name}"))?;
        let index = u16::try_from(id.checked_sub(0xd0000).context("invalid portrait ID")?)?;
        let sources = decode_portrait_sources(&archive, index)?;
        let images = sources
            .iter()
            .map(|source| [source.levels[0].width, source.levels[0].height])
            .collect::<Vec<_>>();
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
        let copy = NativeCopy::build(size, images, timelines)?;
        let native_paths = sources
            .iter()
            .enumerate()
            .map(|(index, _)| format!("{key}/native/source-{index:04}.ktx2"))
            .collect::<Vec<_>>();
        let states = copy
            .states
            .keys()
            .map(|name| (name.clone(), format!("{key}/states/{name}.ktx2")))
            .collect::<BTreeMap<_, _>>();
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
        for (path, source) in native_paths.iter().zip(&sources) {
            output::write(
                &library.join(path),
                &resonance_asset_writer::gpu::encode(&source.levels)?,
            )?;
        }
        for (name, path) in &states {
            let pixels = compose_portrait(size, &copy.tiles(name)?, &sources)?;
            output::write(
                &library.join(path),
                &resonance_asset_writer::gpu::encode(&[pixels])?,
            )?;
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
        if selected.is_some() {
            return Ok(());
        }
        original.insert(id, key.clone());
        copies.insert(
            key,
            CopySource {
                images: native_paths,
                copy,
            },
        );
    }
    let portraits = NativeBindings::new(original)?;
    output::json(&library.join(portraits::PATH), &portraits)?;
    output::json(&library.join(portraits::TRACKS), &recipes)?;
    output::json(&library.join(portraits::COPIES), &copies)
}

pub fn cook_skit_portrait(root: &Path, library: &Path, id: u32) -> Result<()> {
    cook(root, library, Some(id))
}
pub fn cook_skit_portraits(root: &Path, library: &Path) -> Result<()> {
    cook(root, library, None)
}
