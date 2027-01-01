use super::*;
#[symphonia_script::asset(strict)]
pub struct Document {
    pub labels: Labels,
}
impl Document {
    pub fn prepare(&self, library: &Library) -> Result<Data> {
        Ok(Data {
            labels: self.labels.clone(),
            recipes: library.catalogue::<Recipe>()?.clone(),
            vendors: library.catalogue::<Vendor>()?.clone(),
        })
    }
}
