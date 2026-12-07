//! Enemy preview animation bindings.
use crate::prelude::*;
use resonance_content::{
    TextureAnimation, TextureInterpolation, TextureStep, model_behavior::ModelBehaviorBinding,
    model_preview::PreviewPart,
};
use serde::Deserialize;
use symphonia_constants::MonsterId;

#[derive(Deserialize)]
struct PreviewSelector {
    #[serde(default)]
    monsters: Vec<MonsterId>,
}

#[derive(Deserialize)]
struct PreviewRule {
    select: PreviewSelector,
    module: String,
    function: String,
}

pub fn preview_behavior(id: MonsterId) -> Result<Option<ModelBehaviorBinding>> {
    let rules: Vec<PreviewRule> =
        serde_json::from_str(include_str!("../../../scripts/preview/bindings.json"))?;
    let mut selected = rules
        .into_iter()
        .filter(|rule| rule.select.monsters.contains(&id));
    let behavior = selected.next().map(|rule| ModelBehaviorBinding {
        module: rule.module,
        function: rule.function,
    });
    ensure!(
        selected.next().is_none(),
        "duplicate enemy preview behavior"
    );
    Ok(behavior)
}

pub(crate) fn member(package: &[u8], field: usize) -> Result<Option<&[u8]>> {
    crate::native_archive::battle_member(package, field, 0x18..0x1e8, "invalid enemy member")
}

pub fn animate_enemy_textures(parts: &mut [PreviewPart], settings: &[u8; 8]) -> Result<()> {
    let mut animations = Vec::new();
    for channel in 0..2 {
        let texture = usize::from(settings[2 + channel]);
        let amount = i32::from(settings[4 + channel] as i8);
        let rate = i32::from(settings[6 + channel] as i8);
        let (interpolation, delay_ticks, step) = match settings[channel] {
            0 => continue,
            1 => {
                ensure!(amount > 0 && rate >= 0, "invalid enemy texture atlas");
                (
                    TextureInterpolation::Step,
                    1,
                    TextureStep::Atlas {
                        grid: [1, amount as u32],
                        interval: rate as u32 + 1,
                        first: 0,
                        frames: None,
                    },
                )
            }
            2 => {
                // Both signed velocities are in thousandths per tick. The
                // shortest common cycle ends when both axes reach phase zero.
                let period = (1..=1000)
                    .find(|n| amount * n % 1000 == 0 && rate * n % 1000 == 0)
                    .unwrap();
                (
                    TextureInterpolation::Scroll,
                    0,
                    TextureStep::Cycle {
                        ticks: period as u32,
                        turns: [amount, rate].map(|v| v * period / 1000),
                    },
                )
            }
            mode => bail!("unsupported enemy texture animation mode {mode}"),
        };
        animations.push(TextureAnimation {
            texture,
            interpolation,
            delay_ticks,
            loop_start: 0,
            sequence: vec![step].try_into()?,
        });
    }
    for part in parts {
        part.scene.texture_animations = animations
            .iter()
            .filter(|animation| {
                part.scene
                    .materials
                    .iter()
                    .flat_map(resonance_content::SceneMaterial::stages)
                    .any(|(_, binding)| binding.texture == animation.texture)
            })
            .cloned()
            .collect();
    }
    Ok(())
}
