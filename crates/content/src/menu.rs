//! Prepared menu artwork; slots themselves belong to the persistence service.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
pub mod casino;
pub mod document;
pub mod sprites;

/// Captions for engine features without a corresponding native string.
/// The two maps belong to ui/menu.jsonc and game/menu/presentation.jsonc.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EngineLabels {
    pub ui: BTreeMap<String, String>,
    pub presentation: BTreeMap<String, String>,
}

pub fn engine() -> &'static EngineLabels {
    static LABELS: std::sync::LazyLock<EngineLabels> = std::sync::LazyLock::new(|| {
        serde_json::from_str(include_str!("menu/english.json")).expect("invalid engine menu labels")
    });
    &LABELS
}

/// A malformed prompt should not hide the rest of the menu. In tolerant
/// mode report the bad translation and use the original prompt for that key.
pub(crate) fn prepare_labels(
    mut labels: BTreeMap<String, String>,
    defaults: &BTreeMap<String, String>,
    diagnostics: &crate::diagnostics::Diagnostics,
) -> Result<BTreeMap<String, String>> {
    for (key, template) in defaults {
        let text = labels
            .entry(key.clone())
            .or_insert_with(|| template.clone());
        for token in ["%s", "{arte}", "{name}"] {
            if template.contains(token) && text.matches(token).count() != 1 {
                diagnostics.attempt::<()>(
                    &format!("menu label {key}"),
                    Err(anyhow::anyhow!("expected one {token} placeholder")),
                )?;
                *text = template.clone();
                break;
            }
        }
    }
    Ok(labels)
}

/// Optional label catalogues retain healthy entries and diagnose rejected text.
pub(crate) fn decode_labels(
    value: serde_json::Value,
    diagnostics: &crate::diagnostics::Diagnostics,
    scope: &str,
) -> Result<BTreeMap<String, String>> {
    let rows = diagnostics
        .attempt(
            scope,
            serde_json::from_value::<BTreeMap<String, serde_json::Value>>(value)
                .context("decode labels"),
        )?
        .unwrap_or_default();
    let mut labels = BTreeMap::new();
    for (key, value) in rows {
        if let Some(text) = diagnostics.attempt(
            &format!("{scope} {key}"),
            serde_json::from_value::<String>(value).context("decode label text"),
        )? {
            labels.insert(key, text);
        }
    }
    Ok(labels)
}

pub(crate) trait Captioned: crate::resources::Resource {
    type Caption: serde::de::DeserializeOwned;
    const CAPTION_KIND: &'static str;
    const NAME_KIND: &'static str = Self::CAPTION_KIND;
    fn text(&self) -> &serde_json::Value;
}

impl<T: crate::resources::Resource> crate::resources::Catalogue<T> {
    pub(crate) fn captions(
        &self,
        diagnostics: &crate::diagnostics::Diagnostics,
    ) -> Result<BTreeMap<crate::resources::Key<T>, Option<T::Caption>>>
    where
        T: Captioned,
    {
        self.iter()
            .map(|(key, entry)| {
                let caption = if entry.text().is_null() {
                    None
                } else {
                    diagnostics.attempt(
                        &format!("{} caption {key}", T::CAPTION_KIND),
                        T::Caption::deserialize(entry.text()).map_err(Into::into),
                    )?
                };
                Ok((key.clone(), caption))
            })
            .collect()
    }

    /// The name remains usable when another field of an optional caption is malformed.
    pub(crate) fn names(
        &self,
        diagnostics: &crate::diagnostics::Diagnostics,
    ) -> Result<BTreeMap<crate::resources::Key<T>, String>>
    where
        T: Captioned,
    {
        let mut names = BTreeMap::new();
        for (key, entry) in self.iter() {
            if !entry.text().is_null()
                && let Some(name) = diagnostics.attempt(
                    &format!("{} name {key}", T::NAME_KIND),
                    String::deserialize(&entry.text()["name"]).map_err(Into::into),
                )?
            {
                names.insert(key.clone(), name);
            }
        }
        Ok(names)
    }
}

#[derive(Debug, Clone, symphonia_script::AssetSchema)]
#[asset_schema(as = "document::Definition")]
pub struct MenuArt {
    pub textures: BTreeMap<usize, MenuTexture>,
    /// Optional glyph artwork. The language's dialogue font still owns layout.
    pub font: Option<(usize, std::sync::Arc<crate::font::BitmapFont>)>,
    pub windows: BTreeMap<usize, WindowArt>,
    pub fill: [u8; 4],
    pub popup_fill: [u8; 4],
    pub shade: [[u8; 4]; 2],
    pub palette: Vec<[u8; 4]>,
    pub labels: BTreeMap<String, String>,
    pub sprites: MenuSprites,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindowArt {
    pub patterns: [usize; 6],
    pub heading: Option<usize>,
    pub cursor: Option<usize>,
    pub cursor_motion: [f32; 2],
    pub cursor_trail_alpha: u8,
    /// A plain beveled window has no decorative slices.
    pub slices: Option<[usize; 12]>,
    pub outset: u8,
    pub flourish_outset: [u8; 2],
    pub right_flourish_inset: [u8; 2],
    pub foot_outset: u8,
    pub left_joins: [u8; 2],
    pub left_strip: [u8; 2],
}
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Sprite {
    Buttons,
    ItemImages,
    Recipes,
    CookingStars,
    ItemTabs,
    TechRanks,
    Elements,
    Items,
    Portraits,
    PetrifiedPortraits,
    ConditionIcons,
    EquipmentMarkers,
    StrategyCharacters,
    Technique,
    Numbers,
    Leader,
    WorldHud,
    Blackjack,
    Slots,
    CasinoPortraits,
    CasinoLabels,
}
#[derive(Debug, Clone, Default)]
pub struct MenuSprites {
    pub rects: BTreeMap<Sprite, Vec<[u32; 4]>>,
    /// Neutral form tile or item icon, shared by wearer badges and EX Skills.
    pub doll_portraits: BTreeMap<crate::items::Key, ([u32; 4], usize)>,
    /// Natural menu size when item category icons use denser atlas cells.
    pub item_category_size: Option<[u32; 2]>,
    pub number_colors: Vec<[[u8; 4]; 2]>,
    pub bar_colors: Vec<[[u8; 4]; 4]>,
    pub names: Vec<String>,
    pub name_overrides: BTreeMap<String, String>,
    pub(crate) texture_slots: BTreeMap<(Sprite, usize), usize>,
    /// Atlas regions can share a binding when their logical dimensions match.
    image_slots: BTreeMap<String, BTreeMap<[u32; 2], usize>>,
}
impl MenuSprites {
    pub fn group(&self, group: Sprite) -> Result<&[[u32; 4]]> {
        self.rects
            .get(&group)
            .map(Vec::as_slice)
            .with_context(|| format!("menu sprites {group:?} were not prepared"))
    }
}

fn decode_art_group<T: serde::de::DeserializeOwned + Default>(
    value: serde_json::Value,
    diagnostics: &crate::diagnostics::Diagnostics,
    scope: &str,
) -> Result<T> {
    if value.is_null() {
        return Ok(T::default());
    }
    Ok(diagnostics
        .attempt(
            scope,
            serde_json::from_value(value).map_err(anyhow::Error::from),
        )?
        .unwrap_or_default())
}
fn decode_art_rows<K: serde::de::DeserializeOwned + Ord, V: serde::de::DeserializeOwned>(
    value: serde_json::Value,
    diagnostics: &crate::diagnostics::Diagnostics,
    scope: &str,
) -> Result<BTreeMap<K, V>> {
    let rows: BTreeMap<String, serde_json::Value> = decode_art_group(value, diagnostics, scope)?;
    let mut accepted = BTreeMap::new();
    for (key, value) in rows {
        let row = serde_json::Value::Object([(key.clone(), value)].into_iter().collect());
        if let Some(row) = diagnostics.attempt(
            &format!("{scope} {key}"),
            serde_json::from_value::<BTreeMap<K, V>>(row).map_err(anyhow::Error::from),
        )? {
            accepted.extend(row);
        }
    }
    Ok(accepted)
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MenuTexture {
    pub path: String,
    pub width: u32,
    pub height: u32,
    pub repeat: bool,
    /// Window patterns take opacity from their vertex color, not the image.
    pub opaque: bool,
}

impl MenuTexture {
    fn contains(&self, rect: [u32; 4]) -> bool {
        crate::contains_rect([self.width, self.height], rect)
    }
}
impl MenuArt {
    pub const FONT_PATH: &str = "fonts/menu/font.jsonc";
    pub const ATLAS_TEXTURE: usize = 18;
    pub const PORTRAIT_TEXTURES: std::ops::Range<usize> = 19..28;
    pub const WORLD_MAP_TEXTURES: std::ops::Range<usize> = 28..30;

    pub fn validate(
        &self,
        item_count: usize,
        recipe_count: usize,
        character_count: usize,
    ) -> Result<()> {
        self.validate_layout(item_count, recipe_count, character_count)?;
        document::validate_labels(&self.labels)
    }

    /// Shared drawing invariants; page-specific resources are checked when selected.
    pub fn validate_structure(&self) -> Result<()> {
        ensure!(self.palette.len() == 11, "unsupported menu artwork");
        Ok(())
    }

    fn validate_window(&self, index: usize, background: usize) -> Result<()> {
        let window = self
            .windows
            .get(&index)
            .context("missing menu window style")?;
        let pattern = window
            .patterns
            .get(background)
            .context("invalid menu background selection")?;
        for &index in std::iter::once(pattern)
            .chain(window.slices.iter().flatten())
            .chain(&window.heading)
            .chain(&window.cursor)
        {
            self.texture(index)?;
        }
        Ok(())
    }

    pub fn texture(&self, index: usize) -> Result<&MenuTexture> {
        let texture = self
            .textures
            .get(&index)
            .context("missing selected menu texture")?;
        crate::validate_asset_path(&texture.path)?;
        ensure!(
            texture.width > 0 && texture.height > 0,
            "unavailable menu image dimensions: {}",
            texture.path
        );
        Ok(texture)
    }

    /// Resolve a screen image against the current language's prepared artwork.
    pub fn image_texture(&self, image: &crate::items::Icon) -> Result<usize> {
        let &index = self
            .sprites
            .image_slots
            .get(&image.image)
            .and_then(|sizes| sizes.get(&image.size))
            .with_context(|| format!("unprepared menu image: {}", image.image))?;
        ensure!(
            self.texture(index)?.contains(image.rect),
            "invalid menu image region: {}",
            image.image
        );
        Ok(index)
    }

    pub fn sprite(&self, group: Sprite, index: usize) -> Result<[u32; 4]> {
        self.sprite_with_texture(group, index)?
            .map(|(rect, _)| rect)
            .with_context(|| format!("missing menu sprite {group:?}[{index}]"))
    }

    /// Only item and recipe icons may be omitted. A supplied icon keeps its
    /// texture binding even when loading its image failed.
    pub fn sprite_with_texture(
        &self,
        group: Sprite,
        index: usize,
    ) -> Result<Option<([u32; 4], usize)>> {
        let rect = self
            .sprites
            .group(group)?
            .get(index)
            .copied()
            .with_context(|| format!("menu sprite {group:?}[{index}] was not prepared"))?;
        let texture = match group {
            Sprite::ItemImages | Sprite::Recipes => {
                let Some(&texture) = self.sprites.texture_slots.get(&(group, index)) else {
                    return Ok(None);
                };
                texture
            }
            _ => casino::SHEETS
                .iter()
                .position(|(_, role)| *role == group)
                .map_or(Self::ATLAS_TEXTURE, |index| casino::FIRST_TEXTURE + index),
        };
        ensure!(
            self.texture(texture)?.contains(rect),
            "invalid menu sprite {group:?}[{index}]"
        );
        Ok(Some((rect, texture)))
    }

    pub fn validate_layout(
        &self,
        item_count: usize,
        recipe_count: usize,
        character_count: usize,
    ) -> Result<()> {
        self.validate_structure()?;
        for (&index, window) in &self.windows {
            for background in 0..window.patterns.len() {
                self.validate_window(index, background)?;
            }
        }
        for &index in self.textures.keys() {
            self.texture(index)?;
        }
        for index in Self::PORTRAIT_TEXTURES.chain(Self::WORLD_MAP_TEXTURES) {
            self.texture(index)?;
        }
        for (group, count) in [
            (
                Sprite::ItemImages,
                item_count
                    .checked_add(1)
                    .context("item icon table overflow")?,
            ),
            (Sprite::ItemTabs, 9),
            (Sprite::Buttons, 32),
            (Sprite::TechRanks, 2),
            (Sprite::Elements, 8),
            (Sprite::Recipes, recipe_count),
            (Sprite::CookingStars, 2),
            (Sprite::Portraits, 9),
            (Sprite::PetrifiedPortraits, 9),
            (Sprite::ConditionIcons, 14),
            (Sprite::EquipmentMarkers, 8),
            (Sprite::StrategyCharacters, 9),
            (Sprite::Technique, 13),
            (Sprite::Numbers, 1),
            (Sprite::Leader, 1),
            (Sprite::WorldHud, 7),
        ] {
            ensure!(
                self.sprites.group(group)?.len() == count,
                "invalid menu sprite group {group:?}"
            );
        }
        for (&group, rects) in &self.sprites.rects {
            for index in 0..rects.len() {
                self.sprite_with_texture(group, index)?;
            }
        }
        ensure!(
            self.sprites.number_colors.len() == 18
                && self.sprites.bar_colors.len() == 3
                && self.sprites.names.len() == character_count
                && self.sprites.names.iter().all(|name| !name.is_empty()),
            "incomplete menu glyph styles"
        );
        Ok(())
    }
}
