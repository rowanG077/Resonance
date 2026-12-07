//! Explicit ribbon bindings and a shared, editable material palette.
use super::*;
use std::sync::Arc;

pub const MATERIALS: &str = "battle/trails.jsonc";

#[symphonia_script::asset(strict, PartialEq)]
pub struct TrailDefinition {
    /// Ordered points across the ribbon; repeated joints are permitted.
    pub joints: Vec<String>,
    pub material: TrailStyle,
}

#[symphonia_script::asset(PartialEq)]
#[serde(untagged)]
pub enum TrailStyle {
    Named(String),
    Inline(TrailMaterial),
}

impl TrailDefinition {
    pub fn prepare(
        self,
        skeleton: &Skeleton,
        mut read: impl FnMut(&str) -> Result<Arc<[u8]>>,
    ) -> Result<Trail> {
        ensure!(
            (2..=3).contains(&self.joints.len()),
            "trail requires two or three joints"
        );
        let bones = self
            .joints
            .iter()
            .map(|name| skeleton.unique_joint(name, "trail"))
            .collect::<Result<_>>()?;
        let material = match self.material {
            TrailStyle::Inline(material) => material,
            TrailStyle::Named(name) => {
                let bytes = read(MATERIALS)?;
                requirements!("trail materials exceed size limit" => bytes.len() <= JSON_LIMIT);
                let materials: BTreeMap<String, TrailMaterial> = serde_json::from_slice(&bytes)
                    .with_context(|| format!("decode {MATERIALS}"))?;
                *materials
                    .get(&name)
                    .with_context(|| format!("unknown trail material {name}"))?
            }
        };
        requirements!("invalid weapon trail color" =>
            material.color.iter().all(|v| v.is_finite() && *v >= 0.)
        );
        Ok(Trail { bones, material })
    }
}

pub(super) fn prepare_trails(
    definitions: BTreeMap<u8, TrailDefinition>,
    parts: &BTreeMap<u8, ModelPart>,
    diagnostics: &Diagnostics,
    mut read: impl FnMut(&str) -> Result<Arc<[u8]>>,
) -> Result<BTreeMap<u8, Trail>> {
    let mut trails = BTreeMap::new();
    for (slot, definition) in definitions {
        let result = (|| {
            let part = parts
                .get(&slot)
                .with_context(|| format!("trail refers to absent part {slot}"))?;
            definition.prepare(&part.rig.skeleton, &mut read)
        })();
        if let Some(trail) = diagnostics.attempt("battle weapon trail", result)? {
            trails.insert(slot, trail);
        }
    }
    Ok(trails)
}
