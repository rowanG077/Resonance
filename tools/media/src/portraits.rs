use super::*;
use resonance_content::skit::PortraitTile;
use resonance_content::{
    library::Library,
    skit::document::portraits::{Bindings, Document},
};
use resonance_importer::{Destination, PortraitSource, compose_portrait, decode_portrait_sources};
use serde::Serialize;
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
};
use xxhash_rust::xxh64::xxh64;

#[derive(clap::Args)]
pub struct Args {
    #[arg(long)]
    library: PathBuf,
    #[arg(long)]
    archive: PathBuf,
    #[arg(long)]
    artwork: PathBuf,
    /// Dedicated texture-only mod directory, regenerated after validation.
    #[arg(long)]
    output: PathBuf,
    /// Separate disposable review directory.
    #[arg(long)]
    review: PathBuf,
    #[arg(long, value_enum, default_value_t = Format::default())]
    format: Format,
    #[arg(long, value_enum)]
    transfer: Transfer,
    #[arg(long, value_enum, default_value = "reject")]
    cropped: Crop,
}
#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Crop {
    Reject,
    Transparent,
}
#[derive(Serialize)]
pub struct Row {
    pub owner: String,
    pub state: String,
    pub target: String,
    pub size: [u32; 2],
    pub images: String,
    pub source: Option<String>,
    pub source_size: Option<[u32; 2]>,
    pub cropped: bool,
    pub different_pixels: Option<usize>,
}
#[derive(Serialize)]
struct Conflict {
    owner: String,
    image: u16,
    block: u32,
    scale: u32,
    states: Vec<String>,
}
struct Artwork {
    path: String,
    levels: Vec<Pixels>,
}
struct Family<'a> {
    owner: &'a str,
    size: [u32; 2],
    sources: Vec<PortraitSource>,
    states: Vec<State<'a>>,
}
struct State<'a> {
    name: String,
    target: &'a str,
    tiles: Vec<PortraitTile>,
    replacement: Option<Canvas<'a>>,
}
struct Canvas<'a> {
    art: &'a Artwork,
    levels: Cow<'a, [Pixels]>,
    scale: u32,
}
fn images(root: &Path, path: &Path, result: &mut BTreeMap<String, Artwork>) -> Result<()> {
    regular(path)?;
    if path.is_dir() {
        let mut entries = fs::read_dir(path)?
            .map(|e| Ok(e?.path()))
            .collect::<Result<Vec<_>>>()?;
        entries.sort();
        for entry in entries {
            images(root, &entry, result)?;
        }
    } else if path
        .extension()
        .and_then(|x| x.to_str())
        .is_some_and(|x| matches!(x.to_ascii_lowercase().as_str(), "png" | "dds" | "ktx2"))
    {
        let identity = path
            .file_stem()
            .and_then(|x| x.to_str())
            .context("invalid artwork filename")?
            .to_ascii_lowercase();
        ensure!(
            identity.starts_with("tex1_") && identity.ends_with("_14"),
            "expected native CMPR texture name: {}",
            path.display()
        );
        let artwork = Artwork {
            path: path
                .strip_prefix(root)?
                .to_string_lossy()
                .replace('\\', "/"),
            levels: load(path)?,
        };
        ensure!(
            result.insert(identity, artwork).is_none(),
            "duplicate artwork identity"
        );
    }
    Ok(())
}
fn identity(size: [u32; 2], tiles: &[PortraitTile], sources: &[PortraitSource]) -> Result<String> {
    let mut raw = Vec::with_capacity(tiles.len() * 32);
    for tile in tiles {
        let source = sources
            .get(usize::from(tile.image))
            .and_then(|s| s.cmpr.as_ref())
            .context("native portrait identity requires CMPR source")?;
        let start = tile.block as usize * 32;
        raw.extend_from_slice(
            source
                .get(start..start + 32)
                .context("CMPR tile exceeds source")?,
        );
    }
    Ok(format!(
        "tex1_{}x{}_{:016x}_14",
        size[0],
        size[1],
        xxh64(&raw, 0)
    ))
}
fn canvas(art: &Artwork, logical: [u32; 2], crop: Crop) -> Result<Canvas<'_>> {
    let source = &art.levels;
    let first = &source[0];
    ensure!(
        first.width.is_multiple_of(logical[0]),
        "artwork width must have an integer logical scale"
    );
    let scale = first.width / logical[0];
    let canvas_height = logical[1] * scale;
    ensure!(
        scale > 0 && first.height <= canvas_height,
        "artwork exceeds its logical canvas"
    );
    let cropped = first.height < canvas_height;
    ensure!(
        !cropped || crop == Crop::Transparent,
        "short artwork needs --cropped transparent"
    );
    let levels = if cropped {
        texture::validate_mip_layout(first.width, canvas_height, source.len())?;
        Cow::Owned(
            source
                .iter()
                .enumerate()
                .map(|(mip, p)| {
                    let height = (canvas_height >> mip).max(1);
                    let mut rgba = p.rgba.clone();
                    rgba.resize((p.width * height * 4) as usize, 0);
                    Pixels {
                        width: p.width,
                        height,
                        rgba,
                    }
                })
                .collect::<Vec<_>>(),
        )
    } else {
        Cow::Borrowed(source.as_slice())
    };
    texture::validate_levels(&levels)?;
    Ok(Canvas { art, levels, scale })
}
fn difference(a: &Pixels, b: &Pixels) -> Result<(Pixels, usize)> {
    ensure!(
        [a.width, a.height] == [b.width, b.height],
        "difference image dimensions disagree"
    );
    let mut count = 0;
    let mut rgba = Vec::with_capacity(a.rgba.len());
    for (a, b) in a
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .zip(b.rgba.as_chunks::<4>().0)
    {
        let error = (0..4).map(|i| a[i].abs_diff(b[i])).max().unwrap();
        count += usize::from(error != 0);
        rgba.extend_from_slice(&[error, error, error, 255]);
    }
    Ok((
        Pixels {
            width: a.width,
            height: a.height,
            rgba,
        },
        count,
    ))
}
fn png(root: &Path, path: &str, pixels: &Pixels) -> Result<()> {
    write(&root.join(path), &pixels.png()?)
}

pub fn run(args: Args) -> Result<()> {
    ensure!(
        matches!(args.transfer, Transfer::Linear),
        "native portraits require --transfer linear"
    );
    let output = Destination::new(
        &args.output,
        &[&args.library, &args.archive, &args.artwork, &args.review],
    )?;
    let review = Destination::new(
        &args.review,
        &[&args.library, &args.archive, &args.artwork, &args.output],
    )?;
    let library = Library::open(&args.library, &[])?;
    let mut snapshot = library.snapshot();
    let bindings = Bindings::capture(&mut snapshot)?;
    let catalogue = snapshot.catalogue::<Document>()?.clone();
    let archive = read(&args.archive)?;
    let mut supplied = BTreeMap::new();
    images(&args.artwork, &args.artwork, &mut supplied)?;
    ensure!(!supplied.is_empty(), "no artwork inputs");
    let mut families = Vec::new();
    let mut matched = BTreeSet::new();
    let mut targets = BTreeMap::new();
    for (original, key) in bindings.portraits.iter() {
        ensure!(original >> 16 == 13, "unexpected native portrait selector");
        let copy = bindings
            .copies
            .get(key)
            .context("native portrait has no copy source")?;
        let Document::States { size, states, .. } = catalogue.get(key)? else {
            anyhow::bail!("native portrait needs complete state files")
        };
        let sources = decode_portrait_sources(&archive, original as u16)?;
        ensure!(
            copy.copy.images
                == sources
                    .iter()
                    .map(|s| [s.levels[0].width, s.levels[0].height])
                    .collect::<Vec<_>>(),
            "native source shapes differ from bindings"
        );
        let mut prepared = Vec::new();
        for (tiles, state) in copy.copy.tile_states(*size)? {
            let identity = identity(*size, &tiles, &sources)?;
            let replacement = supplied
                .get(&identity)
                .map(|art| {
                    matched.insert(identity);
                    canvas(art, *size, args.cropped).with_context(|| art.path.clone())
                })
                .transpose()?;
            let target = states
                .get(&state)
                .context("native full state is absent from its resource")?;
            resonance_content::library::validate_path(target)?;
            ensure!(
                target.starts_with(&format!("{key}/states/")) && target.ends_with(".ktx2"),
                "full state image must be a KTX2 under its actual owner"
            );
            let artwork = replacement.as_ref().map(|canvas| canvas.art.path.as_str());
            ensure!(
                targets
                    .insert(target, artwork)
                    .is_none_or(|prior| prior == artwork),
                "states sharing {target} require different artwork"
            );
            prepared.push(State {
                name: state,
                target,
                tiles,
                replacement,
            });
        }
        families.push(Family {
            owner: key.as_str(),
            size: *size,
            sources,
            states: prepared,
        });
    }
    let unmatched = supplied
        .keys()
        .filter(|key| !matched.contains(*key))
        .collect::<Vec<_>>();
    ensure!(
        unmatched.is_empty(),
        "artwork has no proven native whole-state binding: {unmatched:?}"
    );
    output.clear()?;
    review.clear()?;
    let mut rows = Vec::new();
    let mut conflicts = Vec::new();
    let mut replaced = 0;
    for family in families {
        let size = family.size;
        let mut observations = BTreeMap::<(u16, u32, u32), BTreeMap<u64, BTreeSet<String>>>::new();
        for State {
            name: state,
            target,
            tiles,
            replacement,
        } in family.states
        {
            // State labels are arbitrary authored text. Use a generated path for previews.
            let image_dir = format!("images/{:04}", rows.len());
            let native = compose_portrait(size, &tiles, &family.sources)?;
            png(review.path(), &format!("{image_dir}/gamecube.png"), &native)?;
            let mut row = Row {
                owner: family.owner.to_owned(),
                state: state.clone(),
                target: target.to_owned(),
                size,
                images: image_dir.clone(),
                source: None,
                source_size: None,
                cropped: false,
                different_pixels: None,
            };
            let decoded = if let Some(Canvas { art, levels, scale }) = replacement {
                let encoded = encode(&levels, args.format, args.transfer)?;
                let decoded = texture::ktx2(&encoded)?;
                write(&output.path().join(target), &encoded)?;
                png(
                    review.path(),
                    &format!("{image_dir}/source.png"),
                    &art.levels[0],
                )?;
                png(
                    review.path(),
                    &format!("{image_dir}/canvas.png"),
                    &levels[0],
                )?;
                let (delta, count) = difference(&levels[0], &decoded[0])?;
                png(
                    review.path(),
                    &format!("{image_dir}/difference.png"),
                    &delta,
                )?;
                row.source = Some(art.path.clone());
                row.source_size = Some([art.levels[0].width, art.levels[0].height]);
                row.cropped = art.levels[0].height < levels[0].height;
                row.different_pixels = Some(count);
                for (destination, tile) in tiles.iter().enumerate() {
                    let x = destination as u32 % size[0].div_ceil(8) * 8 * scale;
                    let y = destination as u32 / size[0].div_ceil(8) * 8 * scale;
                    if x + 8 * scale > art.levels[0].width || y + 8 * scale > art.levels[0].height {
                        continue;
                    }
                    let mut sample = Vec::new();
                    for row in y..y + 8 * scale {
                        let start = ((row * art.levels[0].width + x) * 4) as usize;
                        sample.extend_from_slice(
                            &art.levels[0].rgba[start..start + (8 * scale * 4) as usize],
                        );
                    }
                    observations
                        .entry((tile.image, tile.block, scale))
                        .or_default()
                        .entry(xxh64(&sample, 0))
                        .or_default()
                        .insert(state.clone());
                }
                replaced += 1;
                decoded
            } else {
                texture::ktx2(&snapshot.read(target, texture::MAX_BYTES)?)?
            };
            png(
                review.path(),
                &format!("{image_dir}/decoded.png"),
                &decoded[0],
            )?;
            rows.push(row);
        }
        for ((image, block, scale), variants) in observations {
            if variants.len() > 1 {
                conflicts.push(Conflict {
                    owner: family.owner.to_owned(),
                    image,
                    block,
                    scale,
                    states: variants.into_values().flatten().collect(),
                });
            }
        }
    }
    rows.sort_by(|a, b| (&a.owner, &a.state).cmp(&(&b.owner, &b.state)));
    review::write(review.path(), &rows)?;
    write(
        &review.path().join("report.json"),
        &serde_json::to_vec_pretty(
            &serde_json::json!({"states":rows,"source_files":supplied.len(),"replaced_states":replaced,"shared_cutout_conflicts":conflicts}),
        )?,
    )?;
    write(&output.path().join("README.txt"),format!("Texture-only skit artwork for Resonance.\\n{replaced} complete state textures; no metadata, bindings or scripts.\\nMissing artwork inherits the base. Native copies outside the declared whole states retain the original native cutouts.\\nCropped inputs use the explicit top-left transparent canvas; original artwork belongs to its authors.\\n").replace("\\n","\n").as_bytes())?;
    println!(
        "{}",
        serde_json::json!({"replaced_states":replaced,"review":review.path().join("index.html")})
    );
    Ok(())
}
