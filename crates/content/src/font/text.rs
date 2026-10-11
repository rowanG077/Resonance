//! System notices use dialogue colors and the same named input glyphs as menus.
use super::TextSpan;
use crate::menu_data::{BUTTONS, button_sprite};
use crate::text::{Document, Part, append, serialize_parts};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq, symphonia_script::AssetSchema)]
#[asset_schema(as = "Document<Control>")]
pub struct SystemText(pub Vec<TextSpan>);

#[derive(Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(rename_all = "snake_case")]
enum Color {
    White,
    Blue,
    Red,
    Purple,
    Green,
    Cyan,
    Yellow,
}
const COLORS: [Color; 7] = [
    Color::White,
    Color::Blue,
    Color::Red,
    Color::Purple,
    Color::Green,
    Color::Cyan,
    Color::Yellow,
];

#[derive(Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(rename_all = "snake_case")]
enum Control {
    Color(Color),
    Button(String),
}

impl Serialize for SystemText {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut parts = Vec::new();
        let mut color = 0;
        for span in &self.0 {
            span.validate_system().map_err(serde::ser::Error::custom)?;
            match span {
                TextSpan::Text { text, color: next } => {
                    if *next != color {
                        color = *next;
                        parts.push(Part::Control(Control::Color(COLORS[usize::from(color)])));
                    }
                    append(&mut parts, text);
                }
                TextSpan::Button { sprite } => parts.push(Part::Control(Control::Button(
                    BUTTONS[usize::from(*sprite)].into(),
                ))),
            }
        }
        serialize_parts(&parts, serializer)
    }
}

impl<'de> Deserialize<'de> for SystemText {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let parts = Document::<Control>::deserialize(deserializer)?.into_parts();
        let mut spans: Vec<TextSpan> = Vec::new();
        let mut color = 0;
        for part in parts {
            match part {
                Part::Control(Control::Color(next)) => color = next as u8,
                Part::Control(Control::Button(name)) => {
                    let sprite = button_sprite(&name).map_err(serde::de::Error::custom)?;
                    spans.push(TextSpan::Button { sprite });
                }
                Part::Text(text) if !text.is_empty() => {
                    if let Some(TextSpan::Text {
                        text: previous,
                        color: old,
                    }) = spans.last_mut()
                        && *old == color
                    {
                        previous.push_str(&text);
                    } else {
                        spans.push(TextSpan::Text { text, color });
                    }
                }
                _ => {}
            }
        }
        for span in &spans {
            span.validate_system().map_err(serde::de::Error::custom)?;
        }
        Ok(Self(spans))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literal_notices_keep_colors_line_breaks_and_empty_text() -> anyhow::Result<()> {
        let source =
            r#"["Press",{"color":"green"}," A Button",{"color":"white"}," to\ncontinue.\fNext"]"#;
        let text: SystemText = serde_json::from_str(source)?;
        assert_eq!(
            text.0,
            [
                ("Press", 0),
                (" A Button", 4),
                (" to\ncontinue.\u{c}Next", 0)
            ]
            .map(|(text, color)| TextSpan::Text {
                text: text.into(),
                color
            })
        );
        assert_eq!(serde_json::to_string(&text)?, source);
        let empty: SystemText = serde_json::from_str(r#""""#)?;
        assert!(empty.0.is_empty());
        assert_eq!(serde_json::to_string(&empty)?, r#""""#);
        for invalid in [
            r#"[{"color":"flashing"},"text"]"#,
            r#"[{"button":"panel_left"}]"#,
            r#"[{"number":12}]"#,
            r#"[{"color":"white","unknown":1}]"#,
        ] {
            assert!(serde_json::from_str::<SystemText>(invalid).is_err());
        }
        Ok(())
    }
}
