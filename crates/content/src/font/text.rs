//! System notices use dialogue colors and the same named input glyphs as menus.
use super::TextSpan;
use crate::text::{Document, NOTICE};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq, symphonia_script::AssetSchema)]
#[asset_schema(as = "Document")]
pub struct SystemText(pub Vec<TextSpan>);

impl Serialize for SystemText {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        for span in &self.0 {
            span.validate_system().map_err(serde::ser::Error::custom)?;
        }
        NOTICE.write(std::slice::from_ref(&self.0), serializer)
    }
}

impl<'de> Deserialize<'de> for SystemText {
    fn deserialize<D: serde::Deserializer<'de>>(reader: D) -> Result<Self, D::Error> {
        let spans = NOTICE.read(reader)?;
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
        crate::observe!(empty.0.is_empty(), serde_json::to_string(&empty)? => r#""""#);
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
