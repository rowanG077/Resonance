use super::*;
use serde_json::Value;
#[symphonia_script::asset(strict)]
pub struct Document {
    pub names: Value,
    pub field_locations: BTreeMap<crate::field::document::Key, crate::overworld::landmarks::Key>,
}
impl Document {
    pub fn prepare(&self, library: &Library) -> Result<WorldMapData> {
        Ok(WorldMapData {
            locations: library.catalogue::<Landmark>()?.clone(),
            field_locations: self.field_locations.clone(),
            shops: library.catalogue::<Shop>()?.clone(),
        })
    }
}
