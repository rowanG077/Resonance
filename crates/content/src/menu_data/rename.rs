use super::*;

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct RenameData {
    /// Native reset presets are independent of ordinary character names.
    pub defaults: BTreeMap<crate::characters::Key, String>,
    #[serde(with = "keyboard")]
    pub keyboard: String,
    pub heading: String,
    pub delete: String,
    pub default: String,
    #[serde(with = "crate::ui_art::rename_commands")]
    pub commands: [String; 3],
}

mod keyboard {
    use super::*;
    pub(crate) type Wire = [String; 8];
    pub fn serialize<S: serde::Serializer>(text: &str, serializer: S) -> Result<S::Ok, S::Error> {
        if !text.is_ascii() || text.len() != 104 {
            return Err(serde::ser::Error::custom(
                "name keyboard needs eight rows of thirteen ASCII cells",
            ));
        }
        (0..8)
            .map(|row| &text[row * 13..(row + 1) * 13])
            .collect::<Vec<_>>()
            .serialize(serializer)
    }
    pub fn deserialize<'de, D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> Result<String, D::Error> {
        let rows = Wire::deserialize(deserializer)?;
        if rows.iter().any(|row| !row.is_ascii() || row.len() != 13) {
            return Err(serde::de::Error::custom(
                "name keyboard row needs thirteen ASCII cells",
            ));
        }
        Ok(rows.concat())
    }
}

impl RenameData {
    pub fn validate(&self) -> Result<()> {
        ensure!(self.keyboard.len() == 13 * 8, "invalid name keyboard");
        ensure!(
            self.texts()
                .all(|s| !s.is_empty() && s.bytes().all(|b| (32..127).contains(&b))),
            "invalid name editor text"
        );
        ensure!(
            self.defaults.values().all(|n| n.len() <= 12),
            "invalid character name"
        );
        Ok(())
    }
    pub fn texts(&self) -> impl Iterator<Item = &str> {
        self.defaults
            .values()
            .chain(&self.commands)
            .chain([&self.keyboard, &self.heading, &self.delete, &self.default])
            .map(String::as_str)
    }
}
