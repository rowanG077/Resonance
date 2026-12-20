//! Actor hit streams and per-target admission.
use crate::prelude::*;
use crate::{ActorSet, HitRule, HitShape};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct MeleeAnchor {
    /// A grouped swing omits this group while its matching weapon is in flight.
    pub group: Option<u8>,
    pub resource: crate::ResourceId,
    pub bone: u16,
}

#[derive(Debug, Clone, PartialEq)]
pub enum MeleeVolume {
    Fixed([f32; 3]),
    BodyCenter,
    Attached(Vec<MeleeAnchor>),
}

pub type MeleeDefinition = resonance_content::battle_action::MeleeContact<HitRule, MeleeVolume>;

pub(crate) fn validate(contact: &MeleeDefinition) -> Result<()> {
    contact.hit.recoil.validate()?;
    (!contact.hit.capture || matches!(&contact.attachments, MeleeVolume::Attached(_)))
        .require("capture requires a melee attachment")?;
    match &contact.attachments {
        MeleeVolume::Fixed(offset) => offset
            .iter()
            .all(|v| v.is_finite())
            .require("invalid melee offset")?,
        MeleeVolume::Attached(anchors) => (!anchors.is_empty()).require("empty melee anchors")?,
        MeleeVolume::BodyCenter => {}
    }
    if let HitShape::Ring { width } = contact.shape {
        width.is_finite().require("invalid melee ring")?;
    }
    (contact.radius.is_finite()
        && contact.radius >= 0.
        && contact.height.is_finite()
        && contact.height >= 0.)
        .require("invalid melee volume")
}

#[derive(Clone)]
pub(crate) struct Window {
    pub definition: Arc<MeleeDefinition>,
    /// First action age outside this contact window. A wait extends the deadline.
    pub end_at: u32,
    pub origins: Vec<crate::contact::Origin>,
    /// Each victim can be contacted once until the attack opens a new window.
    pub struck: ActorSet,
}
