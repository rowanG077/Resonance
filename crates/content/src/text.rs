//! Shared wire format for literal prose with domain-specific inline controls.
use serde::{Deserialize, Serialize, Serializer};

#[derive(Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(untagged)]
pub(crate) enum Part<C> {
    Text(String),
    Control(C),
}

#[derive(Deserialize, symphonia_script::AssetSchema)]
#[serde(untagged)]
pub(crate) enum Document<C> {
    Text(String),
    Parts(Vec<Part<C>>),
}

impl<C> Document<C> {
    pub(crate) fn into_parts(self) -> Vec<Part<C>> {
        match self {
            Self::Text(text) => vec![Part::Text(text)],
            Self::Parts(parts) => parts,
        }
    }
}

pub(crate) fn append<C>(parts: &mut Vec<Part<C>>, text: &str) {
    if let Some(Part::Text(previous)) = parts.last_mut() {
        previous.push_str(text);
    } else if !text.is_empty() {
        parts.push(Part::Text(text.into()));
    }
}

pub(crate) fn serialize_parts<C: Serialize, S: Serializer>(
    parts: &[Part<C>],
    serializer: S,
) -> Result<S::Ok, S::Error> {
    match parts {
        [] => serializer.serialize_str(""),
        [Part::Text(text)] => serializer.serialize_str(text),
        _ => parts.serialize(serializer),
    }
}
