//! Native Defense System controller values in the existing named definition.
use crate::{audio_effects, prelude::*};
use resonance_content::battle_defense_system::{self as defense, Definition, FixedMember};

pub(crate) fn cook(job: Import<'_>, banks: &AudioBindings) -> Result<()> {
    let menu = job.source.menu()?;
    let image = menu.image;
    let name = |id: u32| crate::monsters::enemy_key(id.try_into()?);
    (image.float(0x882ea4)? == 180.).require("changed Defense System facing")?;
    let fixed = |id, address| -> Result<_> {
        Ok(FixedMember {
            enemy: name(id)?,
            position: [image.float(address)?, 0., 0.],
            heading: -90.,
        })
    };
    let messages = menu.directory(0x8ed0d0)?;
    let definition = Definition {
        core: fixed(image.word(0x401ca7)?, 0x8e5064)?,
        repair: fixed(image.word(0x401d1d)?, 0x8830a0)?,
        parts: defense::Components {
            orbit: name(212)?,
            orbit_count: image.byte(0x401ee7)?,
            arm: name(image.word(0x401be4)?)?,
            arm_joints: ["PA00_Arm_R", "PA01_Arm_R", "PA02_Arm_L", "PA03_Arm_L"].map(str::to_owned),
        },
        deployment: columns! { defense::Deployment from pe image {
            clip: small @ 0x401f58, ticks: narrow @ 0x401fdb, hp_percent: u8 @ 0x401f34,
            rate: f32 @ 0x883e58, blend: u8 @ 0x401f56,
        } },
        repair_cycle: columns! { defense::RepairCycle from pe image {
            self_ticks: narrow @ 0x401d81, repeat_ticks: small @ 0x401dfd,
            orbit_ticks: narrow @ 0x401e4c, self_percent: u8 @ 0x401dcd, orbit_percent: u8 @ 0x401e9c,
        } with { defense_divisor: 4, defense_multiplier: 3 } },
        repair_sound: banks
            .sounds
            .target(audio_effects::id(image.narrow(0x401d90)?)?.into())?
            .clone(),
        repair_sound_priority: image.byte(0x401d8e)?,
        messages: defense::Messages {
            automatic: menu.caption(messages, 0)?,
            orbit: menu.caption(messages, 1)?,
            deployment: menu.caption(messages, 2)?,
            duration: image.small(0x401dab)?,
        },
        camera_yaw_limits: [102., 256.],
    };
    definition
        .validate_rules()
        .context("Defense System definition")?;
    job.output.save(defense::PATH, &definition)
}
