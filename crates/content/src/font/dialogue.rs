//! Editable dialogue drawing roles with authored image coordinate sizes.
use super::*;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(rename_all = "snake_case")]
enum Style {
    Plain,
    Ornate,
    Gold,
}

#[derive(Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
struct Selection {
    color: [u8; 4],
    row_offsets: [i8; 9],
    bob_amplitude: f32,
    bob_radians_per_tick: f32,
}

#[derive(Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Definition {
    font: String,
    #[serde(default, skip_serializing_if = "default_layout")]
    layout: DialogueLayout,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[asset_schema(as = "BTreeMap<String, u16>")]
    glyph_widths: BTreeMap<char, u16>,
    symbols: UiTexture,
    shading: UiTexture,
    patterns: [UiTexture; 5],
    lined_fill: UiTexture,
    plain_fill: UiTexture,
    cursor: UiTexture,
    default_style: Style,
    selection: Selection,
}

fn default_layout(layout: &DialogueLayout) -> bool {
    *layout == DialogueLayout::default()
}

impl Serialize for DialogueArt {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        self.validate().map_err(serde::ser::Error::custom)?;
        Definition {
            font: self.font.clone(),
            layout: self.layout,
            glyph_widths: self.glyph_widths.clone(),
            symbols: self.textures[0].clone(),
            shading: self.textures[1].clone(),
            patterns: std::array::from_fn(|i| self.textures[i + 2].clone()),
            lined_fill: self.textures[7].clone(),
            plain_fill: self.textures[8].clone(),
            cursor: self.cursor.clone(),
            default_style: [Style::Plain, Style::Ornate, Style::Gold]
                [usize::from(self.selection.mode)],
            selection: Selection {
                color: self.selection.color,
                row_offsets: self.selection.row_offsets,
                bob_amplitude: self.selection.bob_amplitude,
                bob_radians_per_tick: self.selection.bob_step,
            },
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for DialogueArt {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        let definition = Definition::deserialize(deserializer)?;
        let art = Self {
            font: definition.font,
            layout: definition.layout,
            glyph_widths: definition.glyph_widths,
            textures: [definition.symbols, definition.shading]
                .into_iter()
                .chain(definition.patterns)
                .chain([definition.lined_fill, definition.plain_fill])
                .collect(),
            cursor: definition.cursor,
            selection: SelectionArt {
                mode: match definition.default_style {
                    Style::Plain => 0,
                    Style::Ornate => 1,
                    Style::Gold => 2,
                },
                color: definition.selection.color,
                row_offsets: definition.selection.row_offsets,
                bob_amplitude: definition.selection.bob_amplitude,
                bob_step: definition.selection.bob_radians_per_tick,
            },
        };
        art.validate().map_err(serde::de::Error::custom)?;
        Ok(art)
    }
}

impl DialogueArt {
    pub const PATH: &str = "ui/dialogue.jsonc";

    /// Script and battle snapshots may run headless without any UI assets.
    /// When present, use the same dialogue font the scene renderer selects.
    pub fn active_font(library: &crate::library::Library) -> Option<&BitmapFont> {
        Self::select(library, |_| Ok(())).ok().map(|(_, font)| font)
    }

    /// Select the same admitted metadata for CPU preparation and scene owners.
    pub fn select<B>(
        library: &crate::library::Library,
        mut read: impl FnMut(&str) -> Result<B>,
    ) -> Result<(std::sync::Arc<Self>, &BitmapFont)> {
        read(Self::PATH)?;
        let art = library.document_arc::<Self>(Self::PATH)?;
        read(&art.font)?;
        let font = library
            .catalogue::<BitmapFont>()?
            .get(&Key::from_entry_path(&art.font)?)?;
        Ok((art, font))
    }

    /// Capture required pixels while preserving this document's coordinates.
    pub fn prepare_images<B: AsRef<[u8]>>(
        &self,
        mut read: impl FnMut(&str) -> Result<B>,
    ) -> Result<()> {
        self.validate()?;
        for image in self.textures.iter().chain([&self.cursor]) {
            crate::ui_art::prepare_image(image, &mut read)?;
        }
        Ok(())
    }
}
