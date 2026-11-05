//! Native Defense System controller values in the existing named definition.
use crate::{audio_effects, output, source::Source};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    battle_defense_system::{self as defense, Definition, FixedMember},
    battle_voice::Sound,
};
use std::path::Path;

pub(crate) fn cook(source: &Source, library: &Path) -> Result<()> {
    publish(source, library, library)
}

pub(crate) fn publish(source: &Source, library: &Path, output: &Path) -> Result<()> {
    let menu = source.menu()?;
    let image = menu.image;
    let sound = crate::battle_audio::sound_keys(library)?;
    let name = |id: u32| crate::monsters::enemy_key(id.try_into()?);
    ensure!(
        image.float(0x882ea4)? == 180.,
        "changed Defense System facing"
    );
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
        orbit: name(212)?,
        orbit_count: image.byte(0x401ee7)?,
        arm: name(image.word(0x401be4)?)?,
        arm_joints: ["PA00_Arm_R", "PA01_Arm_R", "PA02_Arm_L", "PA03_Arm_L"].map(str::to_owned),
        deployment: defense::Deployment {
            clip: u16::from(image.byte(0x401f58)?),
            ticks: image.word(0x401fdb)?.try_into()?,
            hp_percent: image.byte(0x401f34)?,
            rate: image.float(0x883e58)?,
            blend: image.byte(0x401f56)?,
        },
        repair_cycle: defense::RepairCycle {
            self_ticks: image.word(0x401d81)?.try_into()?,
            repeat_ticks: u16::from(image.byte(0x401dfd)?),
            orbit_ticks: image.word(0x401e4c)?.try_into()?,
            self_percent: image.byte(0x401dcd)?,
            orbit_percent: image.byte(0x401e9c)?,
            defense_divisor: 4,
            defense_multiplier: 3,
        },
        repair_sound: sound(Sound::Cue(audio_effects::id(
            image.word(0x401d90)?.try_into()?,
        )?))?,
        repair_sound_priority: image.byte(0x401d8e)?,
        messages: defense::Messages {
            automatic: menu.caption(messages, 0)?,
            orbit: menu.caption(messages, 1)?,
            deployment: menu.caption(messages, 2)?,
            duration: u16::from(image.byte(0x401dab)?),
        },
        camera_yaw_limits: [102., 256.],
    };
    definition
        .validate_rules()
        .context("Defense System definition")?;
    output::json(&output.join(defense::PATH), &definition)
}
