//! Party benefits scheduled inside Colette's prayer and attack callbacks.
use super::{Definition, Result, pe};
use crate::battle_projectiles::call;
use anyhow::ensure;
use resonance_content::battle_scene::{
    RecipientEffect, Recovery, RecoveryBenefit, RecoveryEffectPlacement, RecoveryOrigin,
    RecoveryTargets, SacrificeAttack, SacrificeRecovery, SpellRecipe,
};

pub(super) fn bind(image: &pe::Image, init: u32, rules: &mut Definition) -> Result<()> {
    let word = |at| pe::word(image.slice(at, 4)?, 0);
    // A prayer gesture specifies the clip, blend, repeat flag and playback rate.
    let gesture = |clip, rate| -> Result<_> {
        Ok(resonance_content::battle_action::ActionPose {
            clip: image.byte(clip)?.into(),
            start: 0.,
            end: None,
            repeat: image.byte(clip - 10)? != 0,
            rate: image.float(word(rate)?)?,
            blend: image.byte(clip - 2)?,
        })
    };
    // Both prayers push the Holy Song status mask. A zero timer lets the
    // condition setter supply the duration before the duration extension.
    let song = |at| -> Result<_> {
        ensure!(
            call(image, at)? == 0x43d350 && image.byte(at - 5)? == 8,
            "unknown angel support status"
        );
        let duration = match image.byte(at - 9)? {
            0 => word(0x43dc54)?.try_into()?,
            ticks => u16::from(ticks),
        };
        Ok(RecoveryBenefit::HolySong { duration })
    };
    let mut origin = RecoveryOrigin::Center;
    let mut targets = RecoveryTargets::LivingAllies;
    let (age, benefit, member, flash) = match init {
        0x418000 => {
            rules.spell_recipe = Some(SpellRecipe::Prayer {
                tick: image.byte(0x41818d)?.into(),
                gesture: gesture(0x4181b1, 0x418196)?,
                startup_member: image.byte(0x41810a)?.into(),
                sacrifice: None,
            });
            origin = RecoveryOrigin::CasterRoot;
            (
                u32::from(image.byte(0x4181c0)?),
                song(0x41827e)?,
                0x418251,
                0x418287,
            )
        }
        0x41e9b0 => (word(0x41f0cb)?, song(0x41f198)?, 0x41f16b, 0x41f1aa),
        0x418700 => {
            rules.spell_recipe = Some(SpellRecipe::Prayer {
                tick: image.byte(0x418a57)?.into(),
                gesture: gesture(0x418a79, 0x418a60)?,
                startup_member: image.byte(0x418809)?.into(),
                sacrifice: Some(SacrificeAttack {
                    caster_member: image.byte(0x418856)?.into(),
                    burst_tick: word(0x418a9a)?.try_into()?,
                    burst_member: image.byte(0x418ae1)?.into(),
                    enemy_member: image.byte(0x418b88)?.into(),
                    fall_tick: word(0x418bcf)?.try_into()?,
                    contacts: [word(0x418936)?.try_into()?, word(0x4189bb)?.try_into()?],
                }),
            });
            // Sacrifice converts horizontal distance to an integer, divides
            // using a signed high multiply and shift, then cures before HP.
            let multiplier = u64::from(word(0x418dce)?);
            let shift = image.byte(0x418dd6)?;
            ensure!(
                multiplier > 0
                    && shift < 32
                    && image.byte(0x418e0b)? == 2
                    && call(image, 0x418e0e)? == 0x440110,
                "unknown Sacrifice recovery"
            );
            let step = ((1u64 << (32 + shift)) + multiplier / 2) / multiplier;
            let healing = SacrificeRecovery {
                percent: word(0x418ddf)?.try_into()?,
                distance_step: step.try_into()?,
                threshold: image.byte(0x418dff)?,
                far_percent: word(0x418e06)?.try_into()?,
            };
            targets = RecoveryTargets::OtherAllies;
            (
                word(0x418c0f)?,
                RecoveryBenefit::Sacrifice(healing),
                0x418d98,
                0x418e21,
            )
        }
        _ => return Ok(()),
    };
    rules.recovery = Some(Recovery {
        ticks: vec![(age + 1).try_into()?],
        duration: 1,
        origin,
        targets,
        benefit,
        recipient: Some(RecipientEffect::Scene {
            member: image.byte(member)?.into(),
        }),
        placement: RecoveryEffectPlacement::RecipientFacingCenterUnscaled,
        startup_member: None,
        ring: None,
        aid_response: false,
        flash: Some(image.slice(flash, 3)?.try_into()?),
    });
    Ok(())
}
