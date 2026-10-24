use super::*;

/// Most descriptions are plain strings; only a description that suppresses
/// another needs an object. Text stays independently diagnosable.
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(untagged)]
pub enum Description {
    Suppressing(SuppressingDescription),
    Text(Value),
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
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

    pub(super) fn parts(&self) -> Result<(&[DescriptionKey], &Value)> {
        match self {
            Self::Suppressing(rule) => Ok((&rule.suppresses, &rule.text)),
            Self::Text(text) => {
                ensure!(
                    !text.is_object(),
                    "equipment description object needs text and suppresses"
                );
                Ok((&[], text))
            }
        }
    }
}

impl Prepared {
    pub fn description_text(
        &self,
        diagnostics: &Diagnostics,
    ) -> Result<BTreeMap<DescriptionKey, String>> {
        let mut text = BTreeMap::new();
        for (name, description) in self.descriptions.iter() {
            let (_, value) = description.parts()?;
            if let Some(value) = diagnostics.attempt(
                &format!("equipment description {name}"),
                String::deserialize(value).map_err(Into::into),
            )? {
                text.insert(name.clone(), value);
            }
        }
        Ok(text)
    }
}
