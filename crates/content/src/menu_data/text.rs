use super::*;
use crate::Required;
use crate::text::{Document, MENU};

#[cfg(test)]
mod tests;

/// Menu prose with explicit line breaks, palette colors and controller icons.
#[derive(Debug, Clone, PartialEq, Eq, symphonia_script::AssetSchema)]
#[asset_schema(as = "Document")]
pub struct MenuText {
    pub lines: Vec<Vec<MenuSpan>>,
}

impl Default for MenuText {
    fn default() -> Self {
        Self {
            lines: vec![Vec::new()],
        }
    }
}

pub use crate::font::TextSpan as MenuSpan;

// Names describe the visible palette roles and glyphs, not input bindings.
pub(crate) use crate::input_prompts::BUTTONS;

/// Resolve a visible controller glyph independently of its input assignment.
pub fn button_sprite(name: &str) -> Result<u8> {
    BUTTONS
        .iter()
        .position(|&value| value == name)
        .map(|id| id as u8)
        .with_context(|| format!("unknown menu button glyph {name}"))
}

impl Serialize for MenuText {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.validate().map_err(serde::ser::Error::custom)?;
        MENU.write(&self.lines, serializer)
    }
}

impl<'de> Deserialize<'de> for MenuText {
    fn deserialize<D: serde::Deserializer<'de>>(reader: D) -> Result<Self, D::Error> {
        let mut lines = Vec::new();
        let mut line = Vec::new();
        for span in MENU.read(reader)? {
            if let MenuSpan::Text { text, color } = span {
                for (i, word) in text.split('\n').enumerate() {
                    if i > 0 {
                        lines.push(std::mem::take(&mut line));
                    }
                    if !word.is_empty() {
                        line.push(MenuSpan::Text {
                            text: word.into(),
                            color,
                        });
                    }
                }
            } else {
                line.push(span);
            }
        }
        lines.push(line);
        let result = Self { lines };
        result.validate().map_err(serde::de::Error::custom)?;
        Ok(result)
    }
}

impl MenuText {
    pub(super) fn is_empty(&self) -> bool {
        matches!(&self.lines[..], [line] if line.is_empty())
    }

    pub fn validate(&self) -> Result<()> {
        (!self.lines.is_empty()).require("menu text has no lines")?;
        for span in self.lines.iter().flatten() {
            (match span {
                MenuSpan::Text { text, color } => {
                    !text.is_empty() && *color <= 10 && text.chars().all(|c| !c.is_control())
                }
                MenuSpan::Button { sprite } => *sprite < 32,
            })
            .require("invalid menu text span")?;
        }
        Ok(())
    }

    pub fn single_line(&self) -> Result<&[MenuSpan]> {
        self.validate()?;
        let [line] = self.lines.as_slice() else {
            anyhow::bail!("menu prompt must have one line");
        };
        (!line.is_empty()).require("menu prompt has no spans")?;
        Ok(line)
    }

    pub fn texts(&self) -> impl Iterator<Item = &str> {
        self.lines.iter().flatten().filter_map(|s| match s {
            MenuSpan::Text { text, .. } => Some(text.as_str()),
            MenuSpan::Button { .. } => None,
        })
    }
}
