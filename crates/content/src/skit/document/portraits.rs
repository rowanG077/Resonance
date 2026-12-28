//! A pose is an ordered set of textures. The first is the base canvas.
use super::*;

mod copy;
pub use copy::{PixelRun, copy_named_tiles, copy_tiles, initial_tiles, pixel_runs};

pub const PATH: &str = "bindings/portraits.jsonc";
pub const TRACKS: &str = "bindings/portrait-tracks.jsonc";
pub type Key = crate::resources::Key<Document>;

#[derive(symphonia_script::AssetSchema, Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Document {
    /// Native timelines index these directly. Authored tracks use their names.
    pub images: Vec<Cutout>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub tracks: BTreeMap<String, NamedTrack>,
}

#[derive(symphonia_script::AssetSchema, Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cutout {
    pub name: String,
    #[asset_schema(as = "crate::media::links::ImageFile")]
    pub image: String,
    pub size: [u32; 2],
}

#[derive(symphonia_script::AssetSchema, Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NamedTrack {
    #[serde(default)]
    pub repeat: bool,
    pub frames: Vec<NamedFrame>,
}

#[derive(symphonia_script::AssetSchema, Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NamedFrame {
    pub duration_ticks: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer: Option<Layer>,
}

#[derive(symphonia_script::AssetSchema, Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layer {
    pub image: String,
    pub position: [i16; 2],
}

impl Resource for Document {
    const FAMILY: &'static str = "portrait";
    const ROOT: &'static str = "portraits";
    const ENTRY: &'static str = "portrait.jsonc";
    fn validate(&self) -> Result<()> {
        let base = self.images.first().context("portrait needs a base image")?;
        let mut images = BTreeMap::new();
        for cutout in &self.images {
            ensure!(
                !cutout.name.is_empty() && images.insert(&cutout.name, cutout.size).is_none(),
                "empty or duplicate portrait layer name {:?}",
                cutout.name
            );
            ensure!(
                cutout
                    .size
                    .iter()
                    .all(|&v| (1..=1024).contains(&v) && v % TILE_SIZE == 0),
                "invalid portrait tile dimensions for {}",
                cutout.image
            );
        }
        for (name, track) in &self.tracks {
            ensure!(
                !name.is_empty() && !track.frames.is_empty(),
                "empty portrait track {name}"
            );
            for frame in &track.frames {
                ensure!(frame.duration_ticks > 0, "invalid portrait frame duration");
                if let Some(layer) = &frame.layer {
                    let shape = images
                        .get(&layer.image)
                        .with_context(|| format!("unknown portrait layer {}", layer.image))?;
                    copy::check_position(base.size, *shape, layer.position)?;
                }
            }
        }
        Ok(())
    }
}

impl Document {
    pub(super) fn prepare(
        self,
        snapshot: &mut Snapshot,
        cancelled: &impl Fn() -> bool,
    ) -> Result<PortraitAsset> {
        // Tile copies on the GPU require the same format and pixel density.
        let mut layout = None;
        for cutout in &self.images {
            ensure!(!cancelled(), "skit preparation cancelled");
            let bytes = snapshot.read(&cutout.image, 64 << 20)?;
            let physical = resonance_asset_writer::texture::dimensions(&bytes)?;
            let format = resonance_asset_writer::gpu::upload_format(&bytes, true)?;
            let scale = [physical[0] / cutout.size[0], physical[1] / cutout.size[1]];
            ensure!(
                !scale.contains(&0)
                    && [cutout.size[0] * scale[0], cutout.size[1] * scale[1]] == physical
                    && *layout.get_or_insert((scale, format)) == (scale, format),
                "{} must match the portrait's texture format and whole-number scale",
                cutout.image
            );
        }
        let (scale, _) = layout.context("portrait needs a base image")?;
        Ok(PortraitAsset {
            size: self.images[0].size,
            scale,
            images: self.images,
            tracks: self.tracks,
        })
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Bindings {
    #[serde(skip)]
    pub portraits: Arc<NativeBindings<Document>>,
    #[serde(rename = "portrait_recipes")]
    pub recipes: Arc<BTreeMap<u16, PortraitRecipe>>,
}

impl Bindings {
    /// Imported poses use their own selector as the default timeline. A new
    /// pose or one shared by several selectors has no unambiguous default.
    pub fn default_timeline(&self, key: &Key) -> Option<u16> {
        let selector = self.portraits.original(key).ok()?;
        let timeline = u16::try_from(selector.checked_sub(13 << 16)?).ok()?;
        self.recipes.contains_key(&timeline).then_some(timeline)
    }

    pub fn capture(snapshot: &mut Snapshot) -> Result<Self> {
        Ok(Self {
            portraits: captured_document(snapshot, PATH)?,
            recipes: captured_document(snapshot, TRACKS)?,
        })
    }
    pub fn read(files: &Files) -> Result<Self> {
        Ok(Self {
            portraits: resident_document(files, PATH)?,
            recipes: resident_document(files, TRACKS)?,
        })
    }
}

/// Targeted inspection can afford to prepare a pose with its siblings. A
/// texture alone cannot establish that its scale matches the other cutouts.
#[cfg(feature = "media-export")]
pub(crate) fn check_selected(
    library: &crate::library::Library,
    target: &str,
    consumers: &[String],
) -> Result<()> {
    if !matches!(target, PATH | TRACKS)
        && !target.ends_with(Document::ENTRY)
        && !consumers.iter().any(|path| path.ends_with(Document::ENTRY))
    {
        return Ok(());
    }
    let mut snapshot = library.snapshot();
    let bindings = Bindings::capture(&mut snapshot)?;
    for (key, doc) in library.catalogue::<Document>()?.iter() {
        let path = key.entry_path();
        if target == path || consumers.contains(&path) {
            doc.clone()
                .prepare(&mut snapshot, &|| false)
                .with_context(|| key.to_string())?;
        } else if !matches!(target, PATH | TRACKS) {
            continue;
        }
        if let Some(id) = bindings.default_timeline(key) {
            let size = doc.images[0].size;
            let mut tiles = initial_tiles(size);
            for frame in bindings.recipes[&id].tracks.iter().flatten() {
                copy_tiles(size, &doc.images, &mut tiles, frame).with_context(|| {
                    format!(
                        "{key} timeline {id}, image {:?} at {:?}",
                        frame.image, frame.position
                    )
                })?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
