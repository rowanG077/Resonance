use super::*;
use serde::Deserialize;

/// Most descriptions are plain strings; only a description that suppresses
/// another needs an object. Text stays independently diagnosable.
#[symphonia_script::asset]
#[serde(untagged)]
pub enum Description {
    Suppressing(SuppressingDescription),
    Text(Value),
}

#[symphonia_script::asset(strict)]
pub struct SuppressingDescription {
    pub text: Value,
    pub suppresses: Vec<DescriptionKey>,
}

impl Description {
    pub fn new(text: String, suppresses: Vec<DescriptionKey>) -> Self {
        if suppresses.is_empty() {
            Self::Text(text.into())
        } else {
            Self::Suppressing(SuppressingDescription {
                text: text.into(),
                suppresses,
            })
        }
    }

    pub fn suppresses(&self) -> &[DescriptionKey] {
        match self {
            Self::Suppressing(rule) => &rule.suppresses,
            Self::Text(_) => &[],
        }
    }

    pub(crate) fn text(&self) -> &Value {
        match self {
            Self::Suppressing(rule) => &rule.text,
            Self::Text(value) => value,
        }
    }
}

impl crate::resources::Catalogue<Description> {
    pub(crate) fn validate_descriptions(&self, diagnostics: &Diagnostics) -> Result<()> {
        for (name, description) in self.iter() {
            if !description.text().is_string() {
                diagnostics.attempt(
                    &format!("equipment description {name}"),
                    String::deserialize(description.text()).map_err(Into::into),
                )?;
            }
        }
        Ok(())
    }
}
