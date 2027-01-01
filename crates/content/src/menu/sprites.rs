use super::*;
use crate::{Required, diagnostics::Diagnostics, ui_art};
use serde_json::Value;
#[cfg(test)]
mod tests;

pub const COLORS: &[&str] = &[
    "black",
    "blue",
    "red",
    "magenta",
    "green",
    "cyan",
    "yellow",
    "disabled",
    "gold",
    "white",
    "pale_green",
];
pub const NUMBER_COLORS: &[&str] = &[
    "black",
    "blue",
    "red",
    "magenta",
    "green",
    "cyan",
    "yellow",
    "disabled",
    "gold",
    "white",
    "pale_green",
    "separator",
    "normal",
    "unassigned_13",
    "low",
    "zero",
    "unassigned_16",
    "shadow",
];
pub const BARS: &[&str] = &["hp", "tp", "shadow"];

impl Sprite {
    /// Cell order is the same in the authored atlas, the renderer and menu scripts.
    /// Items and recipes supply their own rectangles through their catalogues.
    pub fn cell_count(self) -> usize {
        match self {
            Self::Buttons => crate::input_prompts::FIELD_GLYPHS,
            Self::Portraits | Self::PetrifiedPortraits | Self::StrategyCharacters => {
                crate::characters::NATIVE_PARTY_NAMES.len()
            }
            Self::Elements | Self::EquipmentMarkers => 8,
            Self::ItemTabs | Self::CasinoLabels => 9,
            Self::TechRanks | Self::CookingStars => 2,
            Self::ConditionIcons => 14,
            Self::Technique => 13,
            Self::WorldHud => 7,
            Self::Items => 49,
            Self::Leader | Self::Numbers => 1,
            Self::ItemImages | Self::Recipes => 0,
            Self::Blackjack => casino::RANK + 13,
            Self::Slots => casino::BUTTON_WELL + 1,
            Self::CasinoPortraits => casino::FEATHER + 2,
        }
    }

    pub fn check_cells(self, cells: &[[u32; 4]]) -> Result<()> {
        (cells.len() == self.cell_count()).require_with(|| {
            format!(
                "sprite group {self:?} needs {} cells, got {}",
                self.cell_count(),
                cells.len()
            )
        })
    }
}

#[symphonia_script::asset]
#[serde(untagged)]
pub enum Gradient {
    Solid([u8; 4]),
    Vertical([[u8; 4]; 2]),
}
impl Gradient {
    pub fn from(value: [[u8; 4]; 2]) -> Self {
        if value[0] == value[1] {
            Self::Solid(value[0])
        } else {
            Self::Vertical(value)
        }
    }
    fn colors(self) -> [[u8; 4]; 2] {
        match self {
            Self::Solid(value) => [value; 2],
            Self::Vertical(value) => value,
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Source {
    rects: Value,
    item_category_size: Option<[u32; 2]>,
    number_colors: Value,
    bar_colors: Value,
    names: Value,
}

#[symphonia_script::asset(sparse(item_category_size, bar_colors, names), Default)]
#[serde(default, deny_unknown_fields)]
pub struct SpriteDocument {
    pub rects: BTreeMap<Sprite, Vec<[u32; 4]>>,
    pub item_category_size: Option<[u32; 2]>,
    pub number_colors: BTreeMap<String, Gradient>,
    pub bar_colors: BTreeMap<String, [[u8; 4]; 4]>,
    pub names: BTreeMap<String, String>,
}

impl SpriteDocument {
    pub(super) fn tolerant(value: Value, diagnostics: &Diagnostics) -> Result<Self> {
        let source: Source = diagnostics.section("menu sprite groups", value)?;
        Ok(Self {
            rects: diagnostics.art_rows("menu sprites", source.rects)?,
            item_category_size: source.item_category_size,
            number_colors: diagnostics.art_rows("menu number colors", source.number_colors)?,
            bar_colors: diagnostics.section("menu bar colors", source.bar_colors)?,
            names: diagnostics.section("menu party names", source.names)?,
        })
    }

    pub(super) fn prepare(
        self,
        palette: &[[u8; 4]],
        diagnostics: &Diagnostics,
    ) -> Result<MenuSprites> {
        let mut result = MenuSprites::default();
        if let Some(size) = self.item_category_size {
            size.iter()
                .all(|n| (1..=4096).contains(n))
                .require("invalid item category icon size")?;
            result.item_category_size = Some(size);
        }
        for (group, cells) in self.rects {
            if diagnostics
                .attempt("menu sprite group", group.check_cells(&cells))?
                .is_some()
            {
                result.rects.insert(group, cells);
            }
        }
        result.number_colors = palette.iter().map(|color| [*color; 2]).collect();
        result
            .number_colors
            .resize(NUMBER_COLORS.len(), [[0; 4]; 2]);
        for (name, value) in self.number_colors {
            if let Some(index) = diagnostics.attempt(
                "menu number color role",
                NUMBER_COLORS
                    .iter()
                    .position(|role| *role == name)
                    .context("unknown menu number color"),
            )? {
                result.number_colors[index] = value.colors();
            }
        }
        if !self.bar_colors.is_empty() {
            result.bar_colors = diagnostics
                .attempt("menu bar colors", ui_art::ordered(self.bar_colors, BARS))?
                .unwrap_or_default();
        }
        result.name_overrides = self.names;
        result
            .name_overrides
            .keys()
            .all(|name| crate::characters::Key::new(name).is_ok())
            .require("unknown menu character name")?;
        Ok(result)
    }
}

impl MenuSprites {
    #[cfg(test)]
    fn decode(value: Value, palette: &[[u8; 4]], diagnostics: &Diagnostics) -> Result<Self> {
        SpriteDocument::tolerant(value, diagnostics)?.prepare(palette, diagnostics)
    }
    pub(super) fn prepare_catalogues(
        &mut self,
        library: &crate::library::Library,
    ) -> Result<BTreeMap<(Sprite, usize), crate::font::UiTexture>> {
        let mut images = BTreeMap::new();
        self.texture_slots.clear();
        let items = library.catalogue::<crate::items::Entry>()?;
        let recipes = library.catalogue::<crate::cooking::Recipe>()?;
        let mut item_rects = vec![
            [0; 4];
            items
                .len()
                .checked_add(1)
                .context("item icon table overflow")?
        ];
        let mut recipe_rects = vec![[0; 4]; recipes.len()];
        for (index, (_, item)) in items.iter().enumerate() {
            if let Some(icon) = item.resolved_icon(items)? {
                let slot = usize::from(crate::menu_data::ui_handle(index)?);
                item_rects[slot] = icon.rect;
                images.insert(
                    (Sprite::ItemImages, slot),
                    crate::font::UiTexture {
                        path: icon.image.clone(),
                        width: icon.size[0],
                        height: icon.size[1],
                    },
                );
            }
        }
        for (index, (_, recipe)) in recipes.iter().enumerate() {
            if let Some(icon) = &recipe.icon {
                recipe_rects[index] = icon.rect;
                images.insert(
                    (Sprite::Recipes, index),
                    crate::font::UiTexture {
                        path: icon.image.clone(),
                        width: icon.size[0],
                        height: icon.size[1],
                    },
                );
            }
        }
        self.rects.insert(Sprite::ItemImages, item_rects);
        self.rects.insert(Sprite::Recipes, recipe_rects);
        let characters = library.catalogue::<crate::characters::Entry>()?;
        for owner in self.name_overrides.keys() {
            characters.get(&crate::characters::Key::new(owner)?)?;
        }
        self.names = library
            .catalogue::<crate::characters::Entry>()?
            .iter()
            .map(|(key, entry)| {
                self.name_overrides
                    .get(key.as_str())
                    .cloned()
                    .unwrap_or_else(|| entry.name.clone())
            })
            .collect();
        Ok(images)
    }
}
