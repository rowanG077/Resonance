//! Steam hit impulses and automatic guard preferences.
use crate::{
    pe::{self, Image},
    source::Source,
};
use anyhow::{Result, ensure};
use resonance_content::{
    battle_recoil::{self, GuardRecovery, Table},
    battle_rules::Recoil,
};
use std::path::Path;

pub(crate) fn cook(source: &Source, output: &Path) -> Result<()> {
    let image = source.executable.as_ref();
    let strategy = strategy_defaults(image)?;
    let guard_recovery = guard_recovery(image)?;
    let double = |address| -> Result<f32> {
        let value = f64::from_le_bytes(image.slice(address, 8)?.try_into()?) as f32;
        ensure!(value.is_finite(), "non-finite Steam recoil constant");
        Ok(value)
    };
    let table = Table {
        impulses: image
            .slice(0x918f98, 19 * 8)?
            .chunks_exact(8)
            .map(|row| {
                let value = [
                    f32::from_bits(pe::word(row, 0)?),
                    f32::from_bits(pe::word(row, 4)?),
                ];
                ensure!(
                    value.iter().all(|v| v.is_finite()),
                    "invalid Steam recoil impulse"
                );
                Ok(value)
            })
            .collect::<Result<_>>()?,
        suppression_distance: double(0x882e08)?,
        guard_speed: f32::from_bits(pe::word(image.slice(0x882bd0, 4)?, 0)?),
        light_vertical_scale: double(0x882e00)?,
        heavy_vertical_scale: double(0x882a80)?,
        guard_recovery,
        default_guard_recovery_bonuses: (1..=9)
            .map(|id| (id as u8, guard_recovery.bonus(strategy[19 + id])))
            .collect(),
    };
    crate::output::json(
        &output.join(battle_recoil::PATH),
        &Recoil::from_table(table, &mut |id| crate::characters::source_key(id.into()))?,
    )
}

pub(crate) fn guard_recovery(image: &Image) -> Result<GuardRecovery> {
    // At 0x44451C the controller subtracts one from the position, clamps
    // the index, then doubles it twice and adds the original index. A
    // separate comparison grants an extra bonus to the hold-position row.
    let limit = image.byte(0x444522)?;
    let special = image.byte(0x444534)?;
    let extra = image.byte(0x44453e)?;
    let divisor = u8::try_from(pe::word(image.slice(0x444504, 4)?, 0)?)?;
    ensure!(
        divisor > 0 && limit < 6,
        "invalid Steam guard recovery operands"
    );
    Ok(GuardRecovery {
        base_chance: image.byte(0x42fa52)?,
        variation: divisor - 1,
        position_bonuses: std::array::from_fn(|index| {
            let position = index as u8;
            position.wrapping_sub(1).min(limit) * 5 + if position == special { extra } else { 0 }
        }),
    })
}

pub(crate) fn strategy_defaults(image: &Image) -> Result<Vec<u8>> {
    let mut strategy = Vec::new();
    for index in 0..7u32 {
        let instruction = image.slice(0x44446c + index * 7, 7)?;
        ensure!(
            instruction[..3] == [0xc7, 0x45, 0xdc + index as u8 * 4],
            "Steam strategy initializer changed"
        );
        strategy.extend_from_slice(&instruction[3..]);
    }
    let tail = image.slice(0x44449d, 6)?;
    ensure!(
        tail[..4] == [0x66, 0xc7, 0x45, 0xf8],
        "Steam strategy initializer tail changed"
    );
    strategy.extend_from_slice(&tail[4..]);
    Ok(strategy)
}
