use super::*;
use crate::{diagnostics::Diagnostics, ui_art};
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
const BUTTONS: &[&str] = &[
    "stick_neutral",
    "stick_up",
    "stick_down",
    "stick_right",
    "stick_left",
    "a_raised",
    "a_pressed",
    "b_raised",
    "b_pressed",
    "x_side",
    "x_front",
    "y_side",
    "y_front",
    "l_raised",
    "l_pressed",
    "r_raised",
    "r_pressed",
    "round_button_raised",
    "round_button_pressed",
    "window_left",
    "window_middle",
    "window_right",
    "z_raised",
    "z_pressed",
    "c_stick_neutral",
    "c_stick_up",
    "c_stick_down",
    "d_pad_neutral",
    "d_pad_up",
    "d_pad_down",
    "d_pad_right",
    "d_pad_left",
];

pub fn roles(group: Sprite) -> Vec<String> {
    let names = match group {
        Sprite::Buttons => BUTTONS,
        Sprite::Portraits | Sprite::PetrifiedPortraits | Sprite::StrategyCharacters => {
            ui_art::characters::NAMES
        }
        Sprite::Elements => &ui_art::scan::NAMES[1..9],
        Sprite::ItemTabs => &[
            "all",
            "consumables",
            "weapons",
            "body",
            "head",
            "arms",
            "accessories",
            "ingredients",
            "key_items",
        ],
        Sprite::TechRanks => &["intermediate", "advanced"],
        Sprite::CookingStars => &["earned", "available"],
        Sprite::ConditionIcons => &[
            "poison_1",
            "poison_2",
            "poison_3",
            "poison_4",
            "unassigned_4",
            "unassigned_5",
            "unassigned_6",
            "unassigned_7",
            "paralysis_left_1",
            "paralysis_right_1",
            "paralysis_left_2",
            "paralysis_right_2",
            "curse",
            "curse_glow",
        ],
        Sprite::EquipmentMarkers => &[
            "improvement_1",
            "improvement_2",
            "improvement_3",
            "reduction_1",
            "reduction_2",
            "reduction_3",
            "unchanged",
            "equipped",
        ],
        Sprite::Technique => &[
            "center",
            "right_active",
            "left_inactive",
            "right_inactive",
            "left_active",
            "right_low",
            "right_medium",
            "right_high",
            "right_empty",
            "left_low",
            "left_medium",
            "left_high",
            "left_empty",
        ],
        Sprite::WorldHud => &[
            "map_frame",
            "compass_center",
            "compass_direction",
            "north",
            "east",
            "west",
            "south",
        ],
        Sprite::Items => {
            return (1u8..=49)
                .map(|id| {
                    if id == 49 {
                        return "greens".into();
                    }
                    crate::items::Category::try_from(id)
                        .map(String::from)
                        .unwrap_or_else(|_| format!("unassigned_{id}"))
                })
                .collect();
        }
        Sprite::Leader | Sprite::Numbers | Sprite::ItemImages | Sprite::Recipes => &[],
    };
    names.iter().map(|name| (*name).into()).collect()
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(untagged, deny_unknown_fields)]
pub enum NamedSprite {
    Rect([u32; 4]),
    Image {
        image: String,
        size: [u32; 2],
        rect: [u32; 4],
    },
}
impl NamedSprite {
    pub fn image(&self) -> Option<crate::font::UiTexture> {
        match self {
            Self::Rect(_) => None,
            Self::Image { image, size, .. } => Some(crate::font::UiTexture {
                path: image.clone(),
                width: size[0],
                height: size[1],
            }),
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Source {
    rects: Value,
    number_colors: Value,
    bar_colors: Value,
    names: Value,
}

/// One atlas rectangle or a set of named sprites whose slots depend on the group.
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(untagged)]
pub enum Rectangles {
    Single([u32; 4]),
    Named(BTreeMap<String, NamedSprite>),
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(default, deny_unknown_fields)]
pub struct SpriteDocument {
    pub rects: BTreeMap<Sprite, Rectangles>,
    pub number_colors: BTreeMap<String, Gradient>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub bar_colors: BTreeMap<String, [[u8; 4]; 4]>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub names: BTreeMap<String, String>,
}

impl SpriteDocument {
    pub(super) fn tolerant(value: Value, diagnostics: &Diagnostics) -> Result<Self> {
        let source: Source = decode_art_group(value, diagnostics, "menu sprite groups")?;
        let mut rects = BTreeMap::new();
        for (group, value) in
            decode_art_rows::<Sprite, Value>(source.rects, diagnostics, "menu sprites")?
        {
            let result = if matches!(group, Sprite::ItemImages | Sprite::Recipes) {
                (|| -> Result<_> {
                    let rows: BTreeMap<String, Value> = serde_json::from_value(value)?;
                    let mut named = BTreeMap::new();
                    for (name, row) in rows {
                        if let Some(sprite) = diagnostics.attempt(
                            &format!("menu catalogue sprite {name}"),
                            serde_json::from_value(row).map_err(Into::into),
                        )? {
                            named.insert(name, sprite);
                        }
                    }
                    Ok(Rectangles::Named(named))
                })()
            } else {
                serde_json::from_value(value).map_err(Into::into)
            };
            if let Some(group_value) = diagnostics.attempt("menu sprite group", result)? {
                rects.insert(group, group_value);
            }
        }
        Ok(Self {
            rects,
            number_colors: decode_art_rows(
                source.number_colors,
                diagnostics,
                "menu number colors",
            )?,
            bar_colors: decode_art_group(source.bar_colors, diagnostics, "menu bar colors")?,
            names: decode_art_group(source.names, diagnostics, "menu party names")?,
        })
    }

    pub(super) fn prepare(
        self,
        palette: &[[u8; 4]],
        diagnostics: &Diagnostics,
    ) -> Result<MenuSprites> {
        let mut result = MenuSprites::default();
        for (group, rows) in self.rects {
            let decoded = (|| -> Result<_> {
                if matches!(group, Sprite::Leader | Sprite::Numbers) {
                    let Rectangles::Single(rect) = rows else {
                        anyhow::bail!("expected one menu sprite rectangle");
                    };
                    return Ok(vec![rect]);
                }
                let Rectangles::Named(mut rows) = rows else {
                    anyhow::bail!("expected named menu sprite roles");
                };
                if matches!(group, Sprite::ItemImages | Sprite::Recipes) {
                    let mut named = BTreeMap::new();
                    for (name, sprite) in rows {
                        if diagnostics
                            .attempt(
                                &format!("menu catalogue sprite {name}"),
                                sprite.image().map_or(Ok(()), |image| image.validate()),
                            )?
                            .is_some()
                        {
                            named.insert(name, sprite);
                        }
                    }
                    result.named.insert(group, named);
                    return Ok(Vec::new());
                }
                let values = roles(group)
                    .into_iter()
                    .map(|role| match rows.remove(&role) {
                        None => Ok([0; 4]),
                        Some(NamedSprite::Rect(rect)) => Ok(rect),
                        Some(NamedSprite::Image { .. }) => {
                            anyhow::bail!("expected menu atlas rectangle")
                        }
                    })
                    .collect::<Result<_>>()?;
                ensure!(rows.is_empty(), "unknown menu sprite role");
                Ok(values)
            })();
            if let Some(values) = diagnostics.attempt("menu sprite group", decoded)? {
                result.rects.insert(group, values);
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
        ensure!(
            result
                .name_overrides
                .keys()
                .all(|name| crate::characters::Key::new(name).is_ok()),
            "unknown menu character name"
        );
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
            if let Some(icon) = &item.icon {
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
