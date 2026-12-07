//! Source rigs shared by combat preparation and the existing model publications.
use crate::animation::Skeleton;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub mod document;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Attachment {
    Weapon(Weapon),
    Shield(Weapon),
    Nonvisual,
}

/// The same inventory of layers and trails is used after joint names are resolved.
pub type Weapon = document::WeaponDefinition<ModelPart, Trail>;

mod controls;
pub use controls::*;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelPart {
    pub rig: Rig,
    /// Independent visual skeletons keyed by scene resource. Other layers share the contact rig.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub layer_skeletons: BTreeMap<u16, Skeleton>,
    pub layers: Vec<crate::model_preview::PreviewPart>,
}

/// A costume keeps its own motion bank and victory selection through preparation.
pub type Party = document::PartyDefinition<Rig, crate::ScenePart>;

#[symphonia_script::asset]
pub struct AttachedModel {
    pub model_slot: u8,
    pub motion_slot: Option<u8>,
    pub placement: AttachmentPlacement,
    pub visible: bool,
    pub additive: bool,
    pub inherit_tint: bool,
    pub wing_layers: bool,
    pub transform: crate::animation::Transform,
}

#[symphonia_script::asset(snake_case, Copy, PartialEq, Eq)]
pub enum AttachmentPlacement {
    Bone(u8),
    Independent,
}

pub type SecondaryBody = document::enemy::Secondary<ModelPart>;
pub type WeaponVariant = document::enemy::Variant<ModelPart, Trail>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Rig {
    pub skeleton: Skeleton,
    /// KK slots point into this body's skeleton.
    pub attachments: BTreeMap<u8, u16>,
}

impl Rig {
    /// Resolve editable attachment targets against the current model nodes.
    pub fn from_glb(bytes: &[u8], targets: &BTreeMap<u8, String>) -> anyhow::Result<Self> {
        let skeleton = Skeleton::from_glb(bytes)?;
        let attachments = targets
            .iter()
            .map(|(&slot, name)| {
                let joint = skeleton.unique_joint(name, format_args!("attachment {slot}"))?;
                Ok((slot, joint))
            })
            .collect::<anyhow::Result<_>>()?;
        Ok(Self {
            skeleton,
            attachments,
        })
    }

    /// Publication keeps only gameplay slots and their readable joint targets.
    pub fn attachment_names(&self) -> anyhow::Result<BTreeMap<u8, String>> {
        use anyhow::Context;
        self.attachments
            .iter()
            .map(|(&slot, &bone)| {
                Ok((
                    slot,
                    self.skeleton
                        .bones
                        .get(usize::from(bone))
                        .context("attachment bone is absent")?
                        .name
                        .clone(),
                ))
            })
            .collect()
    }
}

impl Skeleton {
    /// Editable references require one exact match. Duplicate exported labels
    /// elsewhere in the rig are harmless until a binding names them.
    fn unique_joint(&self, name: &str, owner: impl std::fmt::Display) -> anyhow::Result<u16> {
        use anyhow::{Context, ensure};
        let mut matches = self
            .bones
            .iter()
            .enumerate()
            .filter(|(_, bone)| bone.name == name);
        let (index, _) = matches
            .next()
            .with_context(|| format!("{owner} refers to absent joint {name}"))?;
        ensure!(
            matches.next().is_none(),
            "{owner} refers to ambiguous joint {name}"
        );
        Ok(index.try_into()?)
    }
}
