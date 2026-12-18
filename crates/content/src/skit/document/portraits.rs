//! Named portrait artwork with explicit native-copy adapters.
use super::*;
use crate::{
    font::UiTexture,
    resources::{Catalogue, NativeBindings, Resource},
};
mod copy;
pub use copy::{
    NativeCopy, PixelRun, TileRun, copy_named_tiles, copy_tiles, initial_tiles, pixel_runs,
};
pub const PATH: &str = "bindings/portraits.jsonc";
pub const TRACKS: &str = "bindings/portrait-tracks.jsonc";
pub const COPIES: &str = "bindings/portrait-copies.jsonc";
pub type Key = crate::resources::Key<Document>;

#[derive(symphonia_script::AssetSchema, Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Document {
    States {
        size: [u32; 2],
        initial: String,
        states: BTreeMap<String, String>,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        tracks: BTreeMap<String, NamedTrack>,
    },
    Layered {
        base: String,
        images: BTreeMap<String, UiTexture>,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        tracks: BTreeMap<String, NamedTrack>,
    },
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
    pub action: Option<Action>,
}
#[derive(symphonia_script::AssetSchema, Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    State(String),
    Layer { image: String, position: [i16; 2] },
}
impl Resource for Document {
    const FAMILY: &'static str = "portrait";
    const ROOT: &'static str = "portraits";
    const ENTRY: &'static str = "portrait.jsonc";
    fn validate(&self) -> Result<()> {
        let valid_name = |name: &str| !name.is_empty() && !name.chars().any(char::is_control);
        let (size, tracks) = match self {
            Self::States {
                size,
                initial,
                states,
                tracks,
            } => {
                ensure!(
                    !states.is_empty()
                        && states.contains_key(initial)
                        && states.keys().all(|name| valid_name(name)),
                    "portrait initial state is absent"
                );
                for path in states.values() {
                    crate::validate_asset_path(path)?;
                }
                (*size, tracks)
            }
            Self::Layered {
                base,
                images,
                tracks,
            } => {
                let image = images.get(base).context("portrait base layer is absent")?;
                ensure!(
                    images.keys().all(|name| valid_name(name)),
                    "invalid portrait layer name"
                );
                for image in images.values() {
                    image.validate()?;
                    ensure!(
                        image.width % TILE_SIZE == 0 && image.height % TILE_SIZE == 0,
                        "portrait layer dimensions must use the tile grid"
                    );
                }
                ([image.width, image.height], tracks)
            }
        };
        ensure!(
            size.iter().all(|&v| v > 0 && v <= 1024),
            "invalid portrait logical size"
        );
        ensure!(
            tracks.keys().all(|name| valid_name(name)),
            "invalid portrait track name"
        );
        for track in tracks.values() {
            ensure!(!track.frames.is_empty(), "portrait track is empty");
            for frame in &track.frames {
                ensure!(
                    (1..=i32::MAX as u32).contains(&frame.duration_ticks),
                    "invalid portrait frame duration"
                );
                match (&frame.action, self) {
                    (Some(Action::State(name)), Self::States { states, .. }) => {
                        ensure!(states.contains_key(name), "unknown portrait state {name}")
                    }
                    (Some(Action::Layer { image, position }), Self::Layered { images, .. }) => {
                        ensure!(images.contains_key(image), "unknown portrait layer {image}");
                        ensure!(
                            position
                                .iter()
                                .all(|v| i32::from(*v) % TILE_SIZE as i32 == 0),
                            "portrait layer position must use the tile grid"
                        );
                    }
                    (None, _) => {}
                    _ => anyhow::bail!(
                        "portrait track action is incompatible with its representation"
                    ),
                }
            }
        }
        Ok(())
    }
}

/// Only this adapter contains original image/recipe selectors. Native cutouts
/// remain a complete declared representation for arbitrary valid native calls;
/// full images override explicitly mapped known structural states.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Bindings {
    #[serde(skip)]
    pub portraits: Arc<NativeBindings<Document>>,
    #[serde(rename = "portrait_recipes")]
    pub recipes: Arc<BTreeMap<u16, PortraitRecipe>>,
    #[serde(skip)]
    pub copies: Arc<BTreeMap<Key, CopySource>>,
}
#[derive(symphonia_script::AssetSchema, Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CopySource {
    pub images: Vec<String>,
    pub copy: NativeCopy,
}

fn image(
    path: &str,
    size: [u32; 2],
    read: &mut impl FnMut(&str, usize) -> Result<Option<Arc<[u8]>>>,
) -> Result<(
    PortraitImage,
    [u32; 2],
    resonance_asset_writer::ktx2::Format,
)> {
    crate::validate_asset_path(path)?;
    let bytes = required(read, path, 64 << 20)?;
    let physical = resonance_asset_writer::texture::dimensions(&bytes)?;
    ensure!(
        physical.iter().all(|&v| v > 0),
        "empty portrait image {path}"
    );
    let format = resonance_asset_writer::gpu::upload_format(&bytes, true)?;
    Ok((
        PortraitImage {
            texture: path.into(),
            size,
        },
        physical,
        format,
    ))
}

fn tile_scale(physical: [u32; 2], logical: [u32; 2]) -> Result<[u32; 2]> {
    let scale = [physical[0] / logical[0], physical[1] / logical[1]];
    ensure!(
        scale.iter().all(|&v| v > 0) && physical == [logical[0] * scale[0], logical[1] * scale[1]],
        "portrait tile sources need a whole-number physical scale"
    );
    Ok(scale)
}

impl Bindings {
    pub fn capture(snapshot: &mut Snapshot) -> Result<Self> {
        Ok(Self {
            portraits: captured_document(snapshot, PATH)?,
            recipes: captured_document(snapshot, TRACKS)?,
            copies: captured_document(snapshot, COPIES)?,
        })
    }
    pub fn read(files: &Files) -> Result<Self> {
        Ok(Self {
            portraits: resident_document(files, PATH)?,
            recipes: resident_document(files, TRACKS)?,
            copies: resident_document(files, COPIES)?,
        })
    }
    pub fn prepare_selected<'a>(
        &self,
        catalogue: &Catalogue<Document>,
        selected: impl IntoIterator<Item = &'a Key>,
        read: &mut impl FnMut(&str, usize) -> Result<Option<Arc<[u8]>>>,
    ) -> Result<BTreeMap<u32, PortraitAsset>> {
        for (_, key) in self.portraits.iter() {
            catalogue.get(key)?;
            ensure!(
                self.copies.contains_key(key),
                "native portrait {key} needs declared copy sources"
            );
        }
        for key in self.copies.keys() {
            catalogue.get(key)?;
        }
        let mut portraits = BTreeMap::new();
        for key in selected {
            let index = catalogue.resolve(key)?;
            let (_, document) = catalogue.entry(index)?;
            document.validate()?;
            let (size, initial, tracks) = match document {
                Document::States {
                    size,
                    initial,
                    tracks,
                    ..
                } => (*size, initial, tracks),
                Document::Layered {
                    base,
                    images,
                    tracks,
                } => ([images[base].width, images[base].height], base, tracks),
            };
            let mut asset = PortraitAsset {
                size,
                initial: initial.clone(),
                tracks: tracks.clone(),
                scale: [1; 2],
                states: BTreeMap::new(),
                images: Vec::new(),
                native_states: BTreeMap::new(),
                layers: BTreeMap::new(),
            };
            if let Document::States { states, .. } = document {
                for (name, path) in states {
                    asset
                        .states
                        .insert(name.clone(), image(path, size, read)?.0);
                }
            }
            let mut layout = None;
            let mut add_source = |path: &str, size| -> Result<usize> {
                let (image, physical, format) = image(path, size, read)?;
                let scale = tile_scale(physical, size)?;
                ensure!(
                    *layout.get_or_insert((scale, format)) == (scale, format),
                    "portrait {key} tile sources need matching formats/scales"
                );
                let index = asset.images.len();
                asset.images.push(image);
                asset.scale = scale;
                Ok(index)
            };
            if let Document::Layered { base, images, .. } = document {
                ensure!(
                    !self.copies.contains_key(key),
                    "native copy adapter requires full-state portrait"
                );
                for (name, source) in std::iter::once((base, &images[base]))
                    .chain(images.iter().filter(|(name, _)| *name != base))
                {
                    let index = add_source(&source.path, [source.width, source.height])?;
                    asset.layers.insert(name.clone(), u16::try_from(index)?);
                }
            } else if let Some(source) = self.copies.get(key) {
                asset.native_states = source.copy.tile_states(size)?;
                ensure!(
                    source.images.len() == source.copy.images.len(),
                    "native portrait source paths/shapes differ"
                );
                for (path, size) in source.images.iter().zip(&source.copy.images) {
                    add_source(path, *size)?;
                }
                for name in asset.native_states.values() {
                    ensure!(
                        asset.states.contains_key(name),
                        "native portrait {key} full state {name} is absent"
                    );
                }
            }
            let shapes: Vec<_> = asset.images.iter().map(|image| image.size).collect();
            for track in asset.tracks.values() {
                for frame in &track.frames {
                    if let Some(Action::Layer { image, position }) = &frame.action {
                        let mut tiles = initial_tiles(asset.size);
                        copy_named_tiles(
                            asset.size,
                            &shapes,
                            &mut tiles,
                            &PortraitFrame {
                                image: Some(asset.layers[image]),
                                position: *position,
                                ticks: 0,
                            },
                        )?;
                    }
                }
            }
            portraits.insert(u32::try_from(index)?, asset);
        }
        Ok(portraits)
    }
}

#[cfg(test)]
mod tests;
