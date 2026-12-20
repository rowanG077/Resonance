use super::*;
use crate::Required;

#[symphonia_script::asset(checked, strict)]
pub struct RenameData {
    /// Native reset presets are independent of ordinary character names.
    pub defaults: BTreeMap<crate::characters::Key, String>,
    pub keyboard: String,
    pub heading: String,
    pub delete: String,
    pub default: String,
    pub commands: [String; 3],
}

impl RenameData {
    pub fn validate(&self) -> Result<()> {
        (self.keyboard.chars().count() == 13 * 8).require("invalid name keyboard")?;
        self.texts()
            .all(|s| !s.is_empty() && s.chars().all(|c| !c.is_control()))
            .require("invalid name editor text")?;
        self.defaults
            .values()
            .all(|n| n.chars().count() <= 12)
            .require("invalid character name")
    }
    pub fn texts(&self) -> impl Iterator<Item = &str> {
        self.defaults
            .values()
            .chain(&self.commands)
            .chain([&self.keyboard, &self.heading, &self.delete, &self.default])
            .map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn localized_name_editor_text_keeps_unicode_and_cell_limits() -> Result<()> {
        let owner = crate::characters::Key::new("characters/genis")?;
        let mut data = RenameData {
            defaults: BTreeMap::from([(owner.clone(), "é".repeat(12))]),
            keyboard: "éあcdefghijklm".repeat(8),
            heading: "Personnage".into(),
            delete: "Effacer".into(),
            default: "Défaut".into(),
            commands: ["Confirmer".into(), "Rétablir".into(), "Annuler".into()],
        };
        data.validate()?;
        let restored: RenameData = serde_json::from_slice(&serde_json::to_vec(&data)?)?;
        restored.validate()?;
        crate::observe!(restored.defaults => data.defaults, restored.keyboard => data.keyboard);
        data.defaults.get_mut(&owner).unwrap().push('é');
        assert!(data.validate().is_err());
        data.defaults.insert(owner, "Génis".into());
        data.heading.push('\n');
        assert!(data.validate().is_err());
        Ok(())
    }
}
