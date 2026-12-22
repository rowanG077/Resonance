//! Instance-local script bindings; shared meshes and clips carry no behavior.
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct ModelBehaviorBinding {
    pub module: String,
    pub function: String,
}

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    symphonia_script::AssetSchema,
)]
pub struct Node {
    pub part: u16,
    pub bone: u16,
}

impl ModelBehaviorBinding {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.module.split("::").all(crate::script_identifier)
                && crate::script_identifier(&self.function),
            "invalid model behavior entry"
        );
        Ok(())
    }
}
