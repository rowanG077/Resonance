use super::*;
#[symphonia_script::asset(strict)]
pub struct Document {
    pub labels: Labels,
}
impl Document {
    pub fn prepare(&self, files: &crate::prepared::Files) -> Result<Data> {
        Ok(Data {
            labels: self.labels.clone(),
            recipes: files
                .catalogue::<Recipe>()?
                .iter()
                .map(|(key, recipe)| (key.clone(), recipe.clone()))
                .collect(),
            vendors: files
                .catalogue::<Vendor>()?
                .iter()
                .map(|(key, vendor)| (key.clone(), vendor.clone()))
                .collect(),
        })
    }
}
