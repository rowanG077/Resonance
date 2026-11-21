//! Steam hit impulses and automatic guard preferences.
use crate::prelude::*;
use resonance_content::{
    battle_recoil::{self, GuardRecovery, Table},
    battle_rules::Recoil,
};

pub(crate) fn cook(source: &Source, output: &Path) -> Result<()> {
    let image = source.executable.as_ref();
    let strategy = strategy_defaults(image)?;
    let guard_recovery = guard_recovery(image)?;
    let double = |address| -> Result<f32> {
        let value = image.double_as_float(address)?;
        ensure!(value.is_finite(), "non-finite Steam recoil constant");
        Ok(value)
    };
    let table = Table {
        impulses: image
            .rows::<8>(0x918f98, 19)?
            .iter()
            .map(|row| {
                let value = [f32::from_bits(word(row, 0)?), f32::from_bits(word(row, 4)?)];
                ensure!(
                    value.iter().all(|v| v.is_finite()),
                    "invalid Steam recoil impulse"
                );
                Ok(value)
            })
            .collect::<Result<_>>()?,
        suppression_distance: double(0x882e08)?,
        guard_speed: image.float(0x882bd0)?,
        light_vertical_scale: double(0x882e00)?,
        heavy_vertical_scale: double(0x882a80)?,
        guard_recovery,
        default_guard_recovery_bonuses: (1..=9)
            .map(|id| (id as u8, guard_recovery.bonus(strategy[19 + id])))
            .collect(),
    };
    output.save(
        battle_recoil::PATH,
        &Recoil::from_table(table, &mut |id| crate::characters::source_key(id.into()))?,
    )
}

pub(crate) fn guard_recovery(image: &PeImage) -> Result<GuardRecovery> {
    // Subtract one from the position, clamp the index and multiply
    // by five. Position zero wraps to the maximum index, and the
    // hold-position row gets an additional bonus.
    let limit = image.byte(0x444522)?;
    let special = image.byte(0x444534)?;
    let extra = image.byte(0x44453e)?;
    let divisor = u8::try_from(image.word(0x444504)?)?;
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

pub(crate) fn strategy_defaults(image: &PeImage) -> Result<Vec<u8>> {
    let mut strategy = Vec::new();
    for index in 0..7u32 {
        instruction!(image, 0x44446c + index * 7, "Steam strategy initializer changed";
            [0xc7, 0x45, 0xdc + index as u8 * 4] => values: u32);
        strategy.extend(values.to_le_bytes());
    }
    instruction!(image, 0x44449d, "Steam strategy initializer tail changed";
        [0x66, 0xc7, 0x45, 0xf8] => tail: u16);
    strategy.extend(tail.to_le_bytes());
    Ok(strategy)
}
