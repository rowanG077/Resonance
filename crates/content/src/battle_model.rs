//! Source rigs shared by combat preparation and the existing model publications.
use crate::animation::Skeleton;
use crate::prelude::*;

pub mod document;

/// A single item lookup for the field, previews and combat. Some weapons
/// deliberately have no mesh and use the actor's contact joints instead.
pub struct Attachment {
    pub category: crate::items::Category,
    pub model: Option<Weapon>,
}

impl crate::library::Snapshot<'_> {
    pub fn equipment(&mut self, item: &crate::items::Key) -> anyhow::Result<Attachment> {
        let entry = self.resource(item)?;
        let category = entry.category;
        let model = entry
            .model
            .clone()
            .map(|key| document::capture_equipment(self, &key))
            .transpose()?;
        Ok(Attachment { category, model })
    }
}

impl Attachment {
    pub fn shield(&self) -> bool {
        self.category.equipment_kind() == Some(symphonia_constants::EquipmentClass::Arm)
    }
}

/// The same inventory of layers and trails is used after joint names are resolved.
pub type Weapon = document::WeaponDefinition<SharedPart, Trail>;

/// Keep a captured model immutable across startup, menu previews and encounters.
/// An edited rig or clip list gets a separate allocation.
pub type SharedPart = std::sync::Arc<ModelPart>;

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
    pub fn bind(skeleton: Skeleton, targets: &BTreeMap<u8, String>) -> anyhow::Result<Self> {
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
        use anyhow::Context;
        let mut matches = self
            .bones
            .iter()
            .enumerate()
            .filter(|(_, bone)| bone.name == name);
        let (index, _) = matches
            .next()
            .with_context(|| format!("{owner} refers to absent joint {name}"))?;
        matches
            .next()
            .is_none()
            .require_with(|| format!("{owner} refers to ambiguous joint {name}"))?;
        Ok(index.try_into()?)
    }
}
