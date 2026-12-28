//! Martial callbacks select a landing pose and rewind the action clock for recovery.
use crate::pe::{Image, word};
use anyhow::Result;
use resonance_content::{
    battle_action::ActionPose,
    battle_martial::{Landing, LandingKind},
};
use symphonia_constants::{BattleCue, TechniqueId};

pub(super) fn read(
    image: &Image,
    id: Option<TechniqueId>,
    member: u16,
    variant: usize,
) -> Result<Option<Landing>> {
    use TechniqueId::*;
    let (clip_operand, kind) = match id {
        Some(Tempest) => (0x40798a, LandingKind::AfterStrikes),
        Some(OmegaTempest | PsiTempest) => (0x407a2a, LandingKind::AfterStrikes),
        Some(RisingFalcon)
            if variant == 0 || variant == usize::from(super::RISING_PHOENIX_TRACK) =>
        {
            // Each ground track is followed by its own aerial version.
            (
                0x407d10,
                LandingKind::Dive {
                    sound: BattleCue::RisingFalconLanding.raw(),
                    airborne: (variant + 1).try_into()?,
                },
            )
        }
        Some(EagleDive | EagleRage | EagleFall) => {
            // Only the matching action member emits the ring. Its projectile
            // selector is a byte offset into the resident projectile table.
            let projectile = if member == u16::from(image.byte(0x40c0f4)?) {
                Some((word(image.slice(0x40c142, 4)?, 0)? / 400).try_into()?)
            } else {
                None
            };
            (
                0x40c186,
                LandingKind::Chain {
                    effect: image.byte(0x40c0cd)?.into(),
                    projectile,
                },
            )
        }
        _ => return Ok(None),
    };
    // All four landing poses specify the blend before the clip.
    // Add the interior blend updates to the remaining action time,
    // excluding the ticks that enter the pose and resume the action clock.
    let blend = image.byte(clip_operand - 2)?;
    let tail = image.byte(clip_operand + 21)?;
    Ok(Some(Landing {
        pose: ActionPose {
            clip: image.byte(clip_operand)?.into(),
            start: 0.,
            end: None,
            rate: image.float(0x72f3b8)?,
            blend,
            repeat: false,
        },
        settle: u16::from(tail) + u16::from(blend.saturating_sub(2)),
        kind,
    }))
}
