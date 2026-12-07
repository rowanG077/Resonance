//! Martial callbacks select a landing pose and rewind the action clock for recovery.
use crate::{pe::Image, prelude::*};
use resonance_content::battle_martial::{CallbackProjectile, Landing, LandingKind};
use symphonia_constants::{BattleCue, TechniqueId};

pub(super) fn read(
    image: &Image,
    id: TechniqueId,
    member: u16,
    variant: usize,
    read_projectile: impl FnOnce(u8, u32) -> Result<u16>,
) -> Result<Option<Landing>> {
    use TechniqueId::*;
    let (clip_operand, kind) = match id {
        Tempest => (0x40798a, LandingKind::AfterStrikes),
        OmegaTempest | PsiTempest => (0x407a2a, LandingKind::AfterStrikes),
        RisingFalcon if variant == 0 || variant == usize::from(super::RISING_PHOENIX_TRACK) => {
            // Each ground track is followed by its own aerial version.
            (
                0x407d10,
                LandingKind::Dive {
                    sound: BattleCue::RisingFalconLanding.raw(),
                    airborne: (variant + 1).try_into()?,
                },
            )
        }
        EagleDive | EagleRage | EagleFall => {
            // Only Eagle Fall emits the ring, using the second hit rule.
            let projectile = if member == image.small(0x40c0f4)? {
                let hit = 1;
                Some(CallbackProjectile {
                    member: read_projectile(hit, 0x40c142)?,
                    hit,
                })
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
        pose: crate::battle_party_native::whole_clip(
            image.byte(clip_operand)?,
            image.float(0x72f3b8)?,
            blend,
            false,
        ),
        settle: u16::from(tail) + u16::from(blend.saturating_sub(2)),
        kind,
    }))
}
