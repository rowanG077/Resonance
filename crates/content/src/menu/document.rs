//! Drawing roles and direct images; numbered GPU bindings are prepared in memory.
use super::*;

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

#[symphonia_script::asset(sparse(repeat, opaque), strict, PartialEq)]
pub struct Image {
    #[asset_schema(as = "crate::media::links::ImageFile")]
    #[serde(rename = "image")]
    pub path: String,
    pub size: [u32; 2],
    pub repeat: bool,
    /// Window patterns take opacity from their vertex color.
    pub opaque: bool,
}
#[symphonia_script::asset(sparse, strict, symphonia_script::TryMap)]
#[serde(bound(deserialize = "T: Deserialize<'de>"))]
pub struct Window<T = Image> {
    #[required]
    pub fill: T,
    /// Normally all styles use the shared background choices.
    pub patterns: Option<[T; 5]>,
    pub frame: Option<[T; 11]>,
    pub heading: Option<T>,
    pub cursor: Option<T>,
    #[required]
    pub cursor_motion: [f32; 2],
    /// Opacity at the cursor end of the trail, before fading over eight steps.
    #[initial(128)]
    pub cursor_trail_alpha: u8,
    #[required]
    pub outset: u8,
    /// Distance from the upper-left corner to the ornament's origin.
    pub flourish_outset: [u8; 2],
    /// Distance inward from the lower-right corner to the ornament's origin.
    pub right_flourish_inset: [u8; 2],
    pub foot_outset: u8,
    pub left_joins: [u8; 2],
    pub left_strip: [u8; 2],
}

const BACKGROUNDS: [usize; 5] = [45, 46, 47, 48, 49];

impl Window<usize> {
    pub fn patterns(&self) -> [usize; 6] {
        let [a, b, c, d, e] = self.patterns.unwrap_or(BACKGROUNDS);
        [a, b, c, d, e, self.fill]
    }
}

impl Window {
    /// Bind one slot for each image, in the declaration order of Window.
    /// Slots remain stable when a different style or optional role is absent.
    fn bind(self, style: usize, textures: &mut BTreeMap<usize, MenuTexture>) -> WindowArt {
        let edge = [53, 1, 32][style];
        let first = 64 + style * BACKGROUNDS.len();
        let mut slots = std::iter::once([30, 0, 31][style])
            .chain(
                (self.patterns.is_some())
                    .then_some(first..first + 5)
                    .into_iter()
                    .flatten(),
            )
            .chain(
                (self.frame.is_some())
                    .then_some(edge..edge + EDGES.len())
                    .into_iter()
                    .flatten(),
            )
            .chain(self.heading.is_some().then_some([52, 12, 43][style]))
            .chain(self.cursor.is_some().then_some([50, 51, 44][style]));
        self.try_map(|image| {
            let slot = slots.next().expect("unbound window image");
            textures.insert(slot, image);
            Ok::<_, std::convert::Infallible>(slot)
        })
        .unwrap()
    }
}

#[symphonia_script::asset(strict)]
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
            diagnostics.section("menu background patterns", raw.patterns)?;
        check_pattern_count(patterns.len(), diagnostics)?;
        let mut slots = Vec::new();
        let mut images = Vec::new();
        for (slot, value) in patterns.into_iter().take(5).enumerate() {
            if let Some(image) =
                diagnostics.decode(&format!("menu background {}", slot + 1), value)?
            {
                slots.push(slot);
                images.push(image);
            }
        }
        let definition = Definition {
            fill: raw.fill,
            popup_fill: raw.popup_fill,
            shade: raw.shade,
            palette: raw.palette,
            images: diagnostics.art_rows("menu image", raw.images)?,
            patterns: images,
            windows: diagnostics.art_rows("menu window", raw.windows)?,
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
                textures.insert(casino::FIRST_TEXTURE + index, image);
                continue;
            }
            if let Some(index) = diagnostics.attempt(
                &format!("menu image {name}"),
                IMAGES
                    .iter()
                    .position(|&role| role == name)
                    .context("unknown menu image role"),
            )? {
                textures.insert(index + 13, image);
            }
        }
        for (slot, image) in pattern_slots.into_iter().zip(source.patterns) {
            textures.insert(BACKGROUNDS[slot], image);
        }
        let mut windows = BTreeMap::new();
        for (name, window) in source.windows {
            let style = STYLES
                .iter()
                .position(|&style| style == name)
                .context("unknown window style");
            if let Some(index) = diagnostics.attempt(&format!("menu window {name}"), style)? {
                windows.insert(index, window.bind(index, &mut textures));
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
            Some(library.entry(&crate::font::Key::from_entry_path(Self::FONT_PATH)?)?)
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
        for texture in self.textures.values_mut() {
            let result = (|| {
                crate::validate_asset_path(&texture.path)?;
                (!texture.size.contains(&0)).require("empty menu image coordinates")?;
                resonance_formats::texture::dimensions(read(&texture.path)?.as_ref())
            })();
            // Selection validates the image. An unused broken portrait must not
            // prevent another page from opening, even in strict diagnostic mode.
            if result.is_err() {
                texture.size = [0; 2];
            }
        }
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
                    .entry(texture.size)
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
                        size,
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
                        texture
                            .contains(rect)
                            .require_with(|| format!("invalid portrait region: {path}"))?;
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
}

pub fn validate_labels(labels: &BTreeMap<String, String>) -> Result<()> {
    labels
        .values()
        .all(|text| {
            !text.is_empty()
                && text.len() <= 4096
                && text.chars().all(|c| !c.is_control() || c == '\n')
        })
        .require("invalid menu artwork label")
}

fn check_pattern_count(count: usize, diagnostics: &Diagnostics) -> Result<()> {
    diagnostics.attempt(
        "menu background patterns",
        (|| (count == 5).require("expected five menu background choices"))(),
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
