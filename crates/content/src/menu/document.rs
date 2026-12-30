//! Drawing roles and direct images; numbered GPU bindings are prepared in memory.
use super::*;
use crate::diagnostics::Diagnostics;

#[cfg(test)]
mod tests;

pub const IMAGES: [&str; 17] = [
    "panel_left",
    "panel_right",
    "panel_middle",
    "scroll_down",
    "scroll_up",
    "icons",
    "lloyd_portrait",
    "colette_portrait",
    "genis_portrait",
    "raine_portrait",
    "sheena_portrait",
    "zelos_portrait",
    "presea_portrait",
    "regal_portrait",
    "kratos_portrait",
    "sylvarant_map",
    "tethealla_map",
];
pub const STYLES: [&str; 3] = ["plain", "ornate", "gold"];
pub const EDGES: [&str; 11] = [
    "top",
    "bottom",
    "left",
    "right",
    "top_left",
    "top_right",
    "bottom_left",
    "bottom_right",
    "bottom_right_flourish",
    "top_left_flourish",
    "bottom_left_flourish",
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Image {
    #[asset_schema(as = "crate::media::links::ImageFile")]
    pub image: String,
    pub size: [u32; 2],
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub repeat: bool,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub opaque: bool,
}
impl From<Image> for MenuTexture {
    fn from(value: Image) -> Self {
        Self {
            path: value.image,
            width: value.size[0],
            height: value.size[1],
            repeat: value.repeat,
            opaque: value.opaque,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Window {
    pub fill: Image,
    /// Normally all styles use the shared background choices.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub patterns: Option<[Image; 5]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<BTreeMap<String, Image>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading: Option<Image>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<Image>,
    pub cursor_motion: [f32; 2],
    /// Opacity at the cursor end of the trail, before fading over eight steps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor_trail_alpha: Option<u8>,
    pub outset: u8,
    /// Distance from the upper-left corner to the ornament's origin.
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub flourish_outset: [u8; 2],
    /// Distance inward from the lower-right corner to the ornament's origin.
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub right_flourish_inset: [u8; 2],
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub foot_outset: u8,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub left_joins: [u8; 2],
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub left_strip: [u8; 2],
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub fill: [u8; 4],
    pub popup_fill: [u8; 4],
    pub shade: [[u8; 4]; 2],
    pub palette: BTreeMap<String, [u8; 4]>,
    #[serde(default)]
    pub images: BTreeMap<String, Image>,
    pub patterns: Vec<Image>,
    #[serde(default)]
    pub windows: BTreeMap<String, Window>,
    pub labels: BTreeMap<String, String>,
    #[serde(default)]
    pub sprites: sprites::SpriteDocument,
}

/// Optional rows are decoded individually when a caller requests tolerant diagnostics.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    fill: [u8; 4],
    popup_fill: [u8; 4],
    shade: [[u8; 4]; 2],
    palette: BTreeMap<String, [u8; 4]>,
    #[serde(default)]
    images: serde_json::Value,
    #[serde(default)]
    patterns: serde_json::Value,
    #[serde(default)]
    windows: serde_json::Value,
    #[serde(default)]
    labels: serde_json::Value,
    #[serde(default)]
    sprites: serde_json::Value,
}

impl MenuArt {
    // Keep catalogue bindings distinct from the menu's fixed slots, including absent sheets.
    const FIRST_CATALOGUE_TEXTURE: usize = casino::FIRST_TEXTURE + casino::SHEETS.len();

    /// Status portraits, casino and catalogue art are checked when their page is
    /// drawn. Never drop window, atlas or world map bindings with a doll.
    pub fn optional_image(slot: usize) -> bool {
        Self::PORTRAIT_TEXTURES.contains(&slot) || slot >= casino::FIRST_TEXTURE
    }

    pub fn decode(bytes: &[u8], diagnostics: &Diagnostics) -> Result<Self> {
        let raw: Source = serde_json::from_slice(bytes)?;
        let patterns: Vec<serde_json::Value> =
            decode_art_group(raw.patterns, diagnostics, "menu background patterns")?;
        check_pattern_count(patterns.len(), diagnostics)?;
        let mut slots = Vec::new();
        let mut images = Vec::new();
        for (slot, value) in patterns.into_iter().take(5).enumerate() {
            if let Some(image) = diagnostics.attempt(
                &format!("menu background {}", slot + 1),
                serde_json::from_value::<Image>(value).map_err(Into::into),
            )? {
                slots.push(slot);
                images.push(image);
            }
        }
        let definition = Definition {
            fill: raw.fill,
            popup_fill: raw.popup_fill,
            shade: raw.shade,
            palette: raw.palette,
            images: decode_art_rows(raw.images, diagnostics, "menu image")?,
            patterns: images,
            windows: decode_art_rows(raw.windows, diagnostics, "menu window")?,
            sprites: sprites::SpriteDocument::tolerant(raw.sprites, diagnostics)?,
            labels: decode_labels(raw.labels, diagnostics, "menu artwork label")?,
        };
        Self::prepare(definition, slots, diagnostics)
    }

    /// Readers can supply an explicit document alongside a library of gameplay catalogues.
    pub fn selected(
        bytes: Vec<u8>,
        library: &crate::library::Library,
        diagnostics: &Diagnostics,
    ) -> Result<Self> {
        let bytes = std::sync::Arc::<[u8]>::from(bytes);
        if library.admitted_metadata("ui/menu.jsonc", &bytes) {
            return library.document::<Self>("ui/menu.jsonc").cloned();
        }
        Self::decode(&bytes, diagnostics)
    }

    fn prepare(
        source: Definition,
        pattern_slots: impl IntoIterator<Item = usize>,
        diagnostics: &Diagnostics,
    ) -> Result<Self> {
        let palette = crate::ui_art::ordered(source.palette, super::sprites::COLORS)?;
        let sprites = source.sprites.prepare(&palette, diagnostics)?;
        let mut textures = BTreeMap::new();
        for (name, image) in source.images {
            if let Some(index) = casino::SHEETS.iter().position(|(role, _)| *role == name) {
                textures.insert(casino::FIRST_TEXTURE + index, image.into());
                continue;
            }
            if let Some(index) = diagnostics.attempt(
                &format!("menu image {name}"),
                IMAGES
                    .iter()
                    .position(|&role| role == name)
                    .context("unknown menu image role"),
            )? {
                textures.insert(index + 13, image.into());
            }
        }
        for (slot, image) in pattern_slots.into_iter().zip(source.patterns) {
            textures.insert(45 + slot, image.into());
        }
        let mut windows = BTreeMap::new();
        for (name, window) in source.windows {
            let result = (|| {
                let index = STYLES
                    .iter()
                    .position(|&style| style == name)
                    .context("unknown window style")?;
                let mut images = BTreeMap::new();
                let fill = [30, 0, 31][index];
                images.insert(fill, window.fill.into());
                let mut patterns = [45, 46, 47, 48, 49, fill];
                if let Some(overrides) = window.patterns {
                    for (i, image) in overrides.into_iter().enumerate() {
                        let slot = 64 + index * 5 + i;
                        patterns[i] = slot;
                        images.insert(slot, image.into());
                    }
                }
                let slices = window
                    .frame
                    .map(|mut frame| -> Result<_> {
                        let mut slices = [fill; 12];
                        for (i, name) in EDGES.into_iter().enumerate() {
                            let image = frame
                                .remove(name)
                                .with_context(|| format!("missing frame {name}"))?;
                            let slot = [53, 1, 32][index] + i;
                            images.insert(slot, image.into());
                            slices[i + 1] = slot;
                        }
                        ensure!(frame.is_empty(), "unknown frame piece");
                        Ok(slices)
                    })
                    .transpose()?;
                let heading = window.heading.map(|image| {
                    let slot = [52, 12, 43][index];
                    images.insert(slot, image.into());
                    slot
                });
                let cursor = window.cursor.map(|image| {
                    let slot = [50, 51, 44][index];
                    images.insert(slot, image.into());
                    slot
                });
                Ok((
                    index,
                    WindowArt {
                        patterns,
                        slices,
                        heading,
                        cursor,
                        cursor_motion: window.cursor_motion,
                        cursor_trail_alpha: window.cursor_trail_alpha.unwrap_or(128),
                        outset: window.outset,
                        flourish_outset: window.flourish_outset,
                        right_flourish_inset: window.right_flourish_inset,
                        foot_outset: window.foot_outset,
                        left_joins: window.left_joins,
                        left_strip: window.left_strip,
                    },
                    images,
                ))
            })();
            if let Some((index, window, images)) =
                diagnostics.attempt(&format!("menu window {name}"), result)?
            {
                windows.insert(index, window);
                textures.extend(images);
            }
        }
        Ok(Self {
            fill: source.fill,
            font: None,
            popup_fill: source.popup_fill,
            shade: source.shade,
            palette,
            textures,
            windows,
            labels: prepare_labels(source.labels, &engine().ui, diagnostics)?,
            sprites,
        })
    }

    /// Validate selected images without changing authored sizes. Invalid
    /// optional images stay unavailable only to the pages which draw them.
    pub fn prepare_resources<B: AsRef<[u8]>>(
        &mut self,
        mut read: impl FnMut(&str) -> Result<B>,
        library: &crate::library::Library,
    ) -> Result<()> {
        self.textures
            .retain(|slot, _| *slot < Self::FIRST_CATALOGUE_TEXTURE);
        self.sprites.doll_portraits.clear();
        let images = self.sprites.prepare_catalogues(library)?;
        let screens = library.catalogue::<crate::menu_screen::Screen>()?;
        let font = if library.contains_key(Self::FONT_PATH) {
            Some(
                library
                    .catalogue::<crate::font::BitmapFont>()?
                    .get(&crate::font::Key::from_entry_path(Self::FONT_PATH)?)?,
            )
        } else {
            None
        };
        self.bind_catalogue_images(
            images,
            screens.values().flat_map(|screen| screen.images.values()),
            font,
        );
        self.prepare_images(&mut read);
        if self
            .font
            .as_ref()
            .is_some_and(|(slot, _)| self.texture(*slot).is_err())
        {
            self.font = None;
        }
        Ok(())
    }
    /// Independent image verification requires no gameplay catalogue.
    pub fn prepare_images<B: AsRef<[u8]>>(&mut self, mut read: impl FnMut(&str) -> Result<B>) {
        self.validate_images(&mut read);
    }
    fn bind_catalogue_images<'a>(
        &mut self,
        images: BTreeMap<(Sprite, usize), crate::font::UiTexture>,
        screen_images: impl Iterator<Item = &'a crate::items::Icon>,
        font: Option<&crate::font::BitmapFont>,
    ) {
        let slots = &mut self.sprites.image_slots;
        slots.clear();
        for (&index, texture) in &self.textures {
            if !texture.repeat && !texture.opaque {
                slots
                    .entry(texture.path.clone())
                    .or_default()
                    .entry([texture.width, texture.height])
                    .or_insert(index);
            }
        }
        // Keep the stock bindings stable even when screens add new art.
        for (slot, image) in images {
            let index = self.bind_image(image.path, [image.width, image.height]);
            self.sprites.texture_slots.insert(slot, index);
        }
        for image in screen_images {
            self.bind_image(image.image.clone(), image.size);
        }
        self.font = font.map(|font| {
            let slot = self.bind_image(font.texture.clone(), [font.width, font.height]);
            (slot, std::sync::Arc::new(font.clone()))
        });
    }

    fn bind_image(&mut self, path: String, size: [u32; 2]) -> usize {
        *self
            .sprites
            .image_slots
            .entry(path.clone())
            .or_default()
            .entry(size)
            .or_insert_with(|| {
                let index = (self.textures.keys().next_back().copied().unwrap_or(0) + 1)
                    .max(Self::FIRST_CATALOGUE_TEXTURE);
                self.textures.insert(
                    index,
                    MenuTexture {
                        path,
                        width: size[0],
                        height: size[1],
                        repeat: false,
                        opaque: false,
                    },
                );
                index
            })
    }

    /// Prepare both menu uses of a doll. The inventory always draws its icon,
    /// even when the neutral face wins the badge. Share each decoded sheet
    /// across these uses, including after a language change.
    pub fn prepare_doll_portraits<'a>(
        &mut self,
        items: impl Iterator<Item = (&'a crate::items::Key, &'a crate::items::Entry)>,
        diagnostics: &Diagnostics,
        mut prepare: impl FnMut(&str) -> Result<()>,
    ) -> Result<()> {
        let mut sheets = BTreeMap::new();
        for (key, item) in items {
            let Some(form) = &item.properties.battle_form else {
                continue;
            };
            let scope = format!("doll portrait {key}");
            let portrait = if let Some(face) = &form.portrait
                && diagnostics
                    .attempt(&scope, crate::battle_ui::validate_portrait(face))?
                    .is_some()
            {
                Some((&face.path, [face.width, face.height], [0, 0, 64, 64]))
            } else {
                None
            };
            let icon = item
                .icon
                .as_ref()
                .map(|icon| (&icon.image, icon.size, icon.rect));
            let mut selected = None;
            for (path, size, rect) in portrait.into_iter().chain(icon) {
                let slot = self.bind_image(path.clone(), size);
                // The main atlas is already required to draw the wearer.
                if slot != Self::ATLAS_TEXTURE
                    && let Err(error) = sheets.entry(path.as_str()).or_insert_with(|| {
                        crate::validate_asset_path(path).and_then(|_| prepare(path))
                    })
                {
                    if selected.is_none() {
                        diagnostics.report(&scope, anyhow::anyhow!("{path}: {error:#}"))?;
                    }
                    continue;
                }
                if selected.is_none() {
                    let region = self.texture(slot).and_then(|texture| {
                        ensure!(texture.contains(rect), "invalid portrait region: {path}");
                        Ok((rect, slot))
                    });
                    selected = diagnostics.attempt(&scope, region)?;
                }
            }
            if let Some(tile) = selected {
                self.sprites.doll_portraits.insert(key.clone(), tile);
            }
        }
        // A failed decode affects every use of a file, even at different
        // logical sizes. A bad crop only affects the individual portrait.
        self.textures.retain(|slot, texture| {
            !Self::optional_image(*slot)
                || !sheets
                    .get(texture.path.as_str())
                    .is_some_and(Result::is_err)
        });
        self.font
            .take_if(|(slot, _)| !self.textures.contains_key(slot));
        Ok(())
    }

    fn validate_images<B: AsRef<[u8]>>(&mut self, read: &mut impl FnMut(&str) -> Result<B>) {
        for texture in self.textures.values_mut() {
            let result = (|| {
                crate::validate_asset_path(&texture.path)?;
                anyhow::ensure!(
                    texture.width > 0 && texture.height > 0,
                    "empty menu image coordinates"
                );
                resonance_asset_writer::texture::dimensions(read(&texture.path)?.as_ref())
            })();
            // Selection validates the image. An unused broken portrait must not
            // prevent another page from opening, even in strict diagnostic mode.
            if result.is_err() {
                texture.width = 0;
                texture.height = 0;
            }
        }
    }
}

pub fn validate_labels(labels: &BTreeMap<String, String>) -> Result<()> {
    ensure!(
        labels.values().all(|text| !text.is_empty()
            && text.len() <= 4096
            && text.chars().all(|c| !c.is_control() || c == '\n')),
        "invalid menu artwork label"
    );
    Ok(())
}

fn check_pattern_count(count: usize, diagnostics: &Diagnostics) -> Result<()> {
    diagnostics.attempt(
        "menu background patterns",
        (|| {
            ensure!(count == 5, "expected five menu background choices");
            Ok(())
        })(),
    )?;
    Ok(())
}
impl TryFrom<Definition> for MenuArt {
    type Error = anyhow::Error;
    fn try_from(source: Definition) -> Result<Self> {
        let diagnostics = Diagnostics::new(true);
        check_pattern_count(source.patterns.len(), &diagnostics)?;
        Self::prepare(source, 0..5, &diagnostics)
    }
}
impl<'de> Deserialize<'de> for MenuArt {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Definition::deserialize(deserializer)?
            .try_into()
            .map_err(serde::de::Error::custom)
    }
}
