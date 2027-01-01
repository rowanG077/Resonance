//! Prepared menu artwork; slots themselves belong to the persistence service.
use crate::prelude::*;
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

/// Decode the optional part of a resource once. A malformed translation is
/// still available to dialogue for name substitution and to diagnostics.
#[derive(Debug, Clone, serde::Serialize, Deserialize)]
#[serde(untagged)]
pub enum Caption<T> {
    Ready(T),
    Unavailable(serde_json::Value),
}

impl<T: symphonia_script::schema::AssetSchema> symphonia_script::schema::AssetSchema
    for Caption<T>
{
    fn register(graph: &mut symphonia_script::schema::Graph) -> symphonia_script::schema::TypeId {
        graph.declare::<Self>(|graph| {
            symphonia_script::schema::Shape::Json(Some(graph.register::<Option<T>>()))
        })
    }
}

impl<T> Default for Caption<T> {
    fn default() -> Self {
        Self::Unavailable(serde_json::Value::Null)
    }
}

impl<T> Caption<T> {
    pub fn as_ref(&self) -> Option<&T> {
        match self {
            Self::Ready(text) => Some(text),
            Self::Unavailable(_) => None,
        }
    }

    pub fn as_mut(&mut self) -> Option<&mut T> {
        match self {
            Self::Ready(text) => Some(text),
            Self::Unavailable(_) => None,
        }
    }

    pub(crate) fn missing(&self) -> bool {
        matches!(self, Self::Unavailable(serde_json::Value::Null))
    }
}

pub trait Captioned: crate::resources::Resource {
    type Text: serde::de::DeserializeOwned;
    const NAME_KIND: &'static str;
    fn text(&self) -> &Caption<Self::Text>;
    fn display_name(&self) -> Option<&str>;
}

macro_rules! captioned {
    ($($entry:ty => $text:ty, $kind:literal;)+) => {$(
        impl Captioned for $entry {
            type Text = $text;
            const NAME_KIND: &'static str = $kind;

            fn text(&self) -> &Caption<Self::Text> { &self.text }

            fn display_name(&self) -> Option<&str> {
                match &self.text {
                    Caption::Ready(text) => Some(&text.name),
                    Caption::Unavailable(raw) => raw.get("name")?.as_str(),
                }
            }
        }
    )+};
}

captioned! {
    crate::items::Entry => crate::menu_data::ItemText, "item";
    crate::titles::Entry => crate::menu_data::NamedText, "title";
    crate::arte::document::Entry => crate::menu_data::NamedText, "technique";
    crate::cooking::Recipe => crate::menu_data::NamedText, "recipe";
    crate::ex_skills::Skill => crate::menu_data::ExCaption, "EX skill";
}

impl crate::library::Library {
    // Only re-decode rejected text. A caption may combine fields from several mods.
    pub(crate) fn check_caption<T: Captioned>(
        &self,
        key: &crate::resources::Key<T>,
        raw: &serde_json::Value,
    ) -> Result<()> {
        T::Text::deserialize(raw)
            .map(drop)
            .with_context(|| self.property_context(&key.entry_path(), r#"$["text"]"#))
    }
}

impl<T: Captioned> crate::resources::Catalogue<T> {
    pub(super) fn caption(&self, key: &crate::resources::Key<T>) -> Result<&T::Text> {
        self.get(key)?
            .text()
            .as_ref()
            .with_context(|| format!("unknown {} caption", T::FAMILY))
    }

    pub(super) fn captions(&self) -> impl Iterator<Item = &T::Text> {
        self.values().filter_map(|entry| entry.text().as_ref())
    }

    pub(super) fn unavailable(
        &self,
    ) -> impl Iterator<Item = (&crate::resources::Key<T>, &serde_json::Value)> {
        self.iter().filter_map(|(key, entry)| match entry.text() {
            Caption::Ready(_) => None,
            Caption::Unavailable(raw) => Some((key, raw)),
        })
    }

    pub(crate) fn validate_captions(
        &self,
        library: &crate::library::Library,
        diagnostics: &crate::diagnostics::Diagnostics,
    ) -> Result<()> {
        for (key, raw) in self.unavailable() {
            if !raw.is_null() {
                diagnostics.attempt(
                    &format!("{} caption {key}", T::FAMILY),
                    library.check_caption(key, raw),
                )?;
            }
        }
        Ok(())
    }

    fn validate_names(&self, diagnostics: &crate::diagnostics::Diagnostics) -> Result<()> {
        for (key, raw) in self.unavailable() {
            if !raw.is_null() && !raw["name"].is_string() {
                diagnostics.attempt(
                    &format!("{} name {key}", T::NAME_KIND),
                    String::deserialize(&raw["name"]).map_err(Into::into),
                )?;
            }
        }
        Ok(())
    }
}

impl crate::library::Library {
    /// Check optional dialogue substitutions before play. Character names are
    /// required strings in their catalogue, even for non-playable companions.
    pub fn validate_message_names(
        &self,
        diagnostics: &crate::diagnostics::Diagnostics,
    ) -> Result<()> {
        self.catalogue::<crate::characters::Entry>()?;
        self.catalogue::<crate::items::Entry>()?
            .validate_names(diagnostics)?;
        self.catalogue::<crate::titles::Entry>()?
            .validate_names(diagnostics)?;
        self.catalogue::<crate::arte::document::Entry>()?
            .validate_names(diagnostics)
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
pub type WindowArt = document::Window<usize>;
asset_choices! {
    script;
    #[derive(PartialOrd, Ord)]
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

pub use document::Image as MenuTexture;

impl MenuTexture {
    fn contains(&self, rect: [u32; 4]) -> bool {
        crate::contains_rect(self.size, rect)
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
        (self.palette.len() == 11).require("unsupported menu artwork")
    }

    fn validate_window(&self, index: usize, background: usize) -> Result<()> {
        let window = self
            .windows
            .get(&index)
            .context("missing menu window style")?;
        let pattern = *window
            .patterns()
            .get(background)
            .context("invalid menu background selection")?;
        for &index in std::iter::once(&pattern)
            .chain(window.frame.as_ref().map(|_| &window.fill))
            .chain(window.frame.iter().flatten())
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
        (!texture.size.contains(&0))
            .require_with(|| format!("unavailable menu image dimensions: {}", texture.path))?;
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
        self.texture(index)?
            .contains(image.rect)
            .require_with(|| format!("invalid menu image region: {}", image.image))?;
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
        self.texture(texture)?
            .contains(rect)
            .require_with(|| format!("invalid menu sprite {group:?}[{index}]"))?;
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
            for background in 0..window.patterns().len() {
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
            (self.sprites.group(group)?.len() == count)
                .require_with(|| format!("invalid menu sprite group {group:?}"))?;
        }
        for (&group, rects) in &self.sprites.rects {
            for index in 0..rects.len() {
                self.sprite_with_texture(group, index)?;
            }
        }
        (self.sprites.number_colors.len() == 18
            && self.sprites.bar_colors.len() == 3
            && self.sprites.names.len() == character_count
            && self.sprites.names.iter().all(|name| !name.is_empty()))
        .require("incomplete menu glyph styles")
    }
}
