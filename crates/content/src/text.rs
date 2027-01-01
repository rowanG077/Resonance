//! One stream of literal text, palette changes and input glyphs. Notices keep
//! embedded line breaks. The menu exposes line boundaries to layout scripts.
use crate::{
    font::TextSpan,
    menu_data::{BUTTONS, button_sprite},
};
use serde::{Deserialize, Serialize};

#[derive(Deserialize, symphonia_script::AssetSchema)]
#[serde(untagged)]
pub(crate) enum Document {
    Text(String),
    Parts(Vec<Part>),
}

#[derive(Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(untagged)]
pub(crate) enum Part {
    Text(String),
    Control(Control),
}

#[derive(Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Control {
    Color(String),
    Button(String),
}

pub(crate) struct Palette {
    names: &'static [&'static str],
    white: u8,
}

pub(crate) const MENU: Palette = Palette {
    names: &[
        "black",
        "blue",
        "red",
        "purple",
        "green",
        "cyan",
        "yellow",
        "gray",
        "gold",
        "white",
        "pale_green",
    ],
    white: 9,
};
pub(crate) const NOTICE: Palette = Palette {
    names: &["white", "blue", "red", "purple", "green", "cyan", "yellow"],
    white: 0,
};

fn append(parts: &mut Vec<Part>, text: &str) {
    if let Some(Part::Text(previous)) = parts.last_mut() {
        previous.push_str(text);
    } else if !text.is_empty() {
        parts.push(Part::Text(text.into()));
    }
}

impl Palette {
    pub fn write<S: serde::Serializer>(
        &self,
        lines: &[Vec<TextSpan>],
        writer: S,
    ) -> Result<S::Ok, S::Error> {
        let mut parts = Vec::new();
        let mut color = self.white;
        for (i, line) in lines.iter().enumerate() {
            if i > 0 {
                append(&mut parts, "\n");
            }
            for span in line {
                match span {
                    TextSpan::Text { text, color: next } => {
                        if color != *next {
                            color = *next;
                            parts.push(Part::Control(Control::Color(
                                self.names[usize::from(color)].into(),
                            )));
                        }
                        append(&mut parts, text);
                    }
                    TextSpan::Button { sprite } => parts.push(Part::Control(Control::Button(
                        BUTTONS[usize::from(*sprite)].into(),
                    ))),
                }
            }
        }
        match parts.as_slice() {
            [] => writer.serialize_str(""),
            [Part::Text(text)] => writer.serialize_str(text),
            _ => parts.serialize(writer),
        }
    }

    pub fn read<'de, D: serde::Deserializer<'de>>(
        &self,
        reader: D,
    ) -> Result<Vec<TextSpan>, D::Error> {
        use serde::de::Error;
        let mut color = self.white;
        let mut spans = Vec::new();
        let parts = match Document::deserialize(reader)? {
            Document::Text(text) => vec![Part::Text(text)],
            Document::Parts(parts) => parts,
        };
        for part in parts {
            match part {
                Part::Control(Control::Color(name)) => {
                    color = self
                        .names
                        .iter()
                        .position(|&n| n == name)
                        .ok_or_else(|| D::Error::custom(format!("unknown text color {name}")))?
                        as u8;
                }
                Part::Control(Control::Button(name)) => {
                    spans.push(TextSpan::Button {
                        sprite: button_sprite(&name).map_err(D::Error::custom)?,
                    });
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
        Ok(spans)
    }
}
