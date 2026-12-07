//! Actor hit streams and per-target admission.
use crate::{ActorSet, HitRule, HitShape};
use anyhow::{Result, ensure};
use resonance_content::requirements;
use std::sync::Arc;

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
    requirements!("capture requires a melee attachment" =>
        !contact.hit.capture || matches!(&contact.attachments, MeleeVolume::Attached(_))
    );
    match &contact.attachments {
        MeleeVolume::Fixed(offset) => {
            ensure!(offset.iter().all(|v| v.is_finite()), "invalid melee offset")
        }
        MeleeVolume::Attached(anchors) => ensure!(!anchors.is_empty(), "empty melee anchors"),
        MeleeVolume::BodyCenter => {}
    }
    if let HitShape::Ring { width } = contact.shape {
        ensure!(width.is_finite(), "invalid melee ring");
    }
    requirements!("invalid melee volume" =>
        contact.radius.is_finite(), contact.radius >= 0., contact.height.is_finite(), contact.height >= 0.
    );
    Ok(())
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
