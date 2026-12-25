//! Innocent Edge's two native participant callbacks, without a family controller.
use super::{double, effect, execution, projectile, role, scalar, voice};
use crate::pe;
use anyhow::Result;
use resonance_content::battle_unison::{Execution, Origin};

pub(super) fn read(image: &pe::Image) -> Result<Execution> {
    let distance = scalar(image, 0x8830a0)?;
    let minimum_height = double(image, 0x882d68)?;
    let mut roles = [
        role(&[("presea", 0)], 0., distance),
        role(&[("lloyd", 1)], double(image, 0x884078)?, distance),
    ];
    roles[0].events.extend([
        (0, voice(image, 0x4202b9)?),
        (
            0,
            effect(1, Origin::TargetAimHeight { minimum_height }, false),
        ),
    ]);
    roles[1]
        .events
        .push((30, projectile(1, 0, Origin::TargetAim)));
    Ok(execution(roles, Vec::new(), [16, 4, 4], (25, 130, 12)))
}
