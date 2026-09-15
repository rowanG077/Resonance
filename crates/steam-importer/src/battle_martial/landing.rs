//! Martial callbacks select a landing pose and rewind the action clock for recovery.
use crate::pe::{Image, word};
use anyhow::Result;
use resonance_content::{
    battle_action::ActionPose,
    battle_martial::{Binding, Landing, LandingKind},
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
        Some(RisingFalcon) if variant == 0 => {
            // 0x407c13 selects the elemental pair, then adds one when airborne.
            let track = |variant| Binding { member, variant };
            (
                0x407d10,
                LandingKind::Dive {
                    sound: BattleCue::RisingFalconLanding.raw(),
                    airborne: track(1),
                    elemental: [track(2), track(3)],
                },
            )
        }
        Some(EagleDive | EagleRage | EagleFall) => {
            // Only the member compared at 0x40c0ed emits the ring. The LEA
            // operand is a byte displacement into the resident projectile table.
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
    // All four call sites push blend and clip before calling 0x440770.
    // The following SUB sets the remaining action time. Count the interior
    // blend updates between entering the pose and resuming its action clock.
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
