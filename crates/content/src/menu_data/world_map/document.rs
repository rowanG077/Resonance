use super::*;
use serde_json::Value;
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Document {
    pub names: Value,
    pub field_locations: BTreeMap<crate::field::document::Key, crate::overworld::landmarks::Key>,
}
impl Document {
    pub fn prepare(&self, files: &crate::prepared::Files) -> Result<WorldMapData> {
        Ok(WorldMapData {
            locations: files
                .catalogue::<Landmark>()?
                .iter()
                .map(|(key, landmark)| (key.clone(), landmark.clone()))
                .collect(),
            field_locations: self.field_locations.clone(),
            shops: files
                .catalogue::<Shop>()?
                .iter()
                .map(|(key, shop)| (key.clone(), shop.clone()))
                .collect(),
        })
    }
}
