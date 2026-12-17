//! Enemy preview animation bindings.
use crate::dol;
use anyhow::{Result, ensure};
use resonance_content::{
    TextureAnimation, model_behavior::ModelBehaviorBinding, model_preview::PreviewPart,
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
    let start = dol::u32(package, field)? as usize;
    if start == 0 {
        return Ok(None);
    }
    ensure!(
        start >= 0x1e8 && start < package.len(),
        "invalid enemy member"
    );
    let mut end = package.len();
    for at in (0x18..0x1e8).step_by(4) {
        let other = dol::u32(package, at)? as usize;
        if other > start && other < end {
            end = other;
        }
    }
    Ok(Some(&package[start..end]))
}

pub fn animate_enemy_textures(parts: &mut [PreviewPart], settings: &[u8; 8]) -> Result<()> {
    let mut animations = Vec::new();
    for channel in 0..2 {
        let texture = usize::from(settings[2 + channel]);
        let amount = i32::from(settings[4 + channel] as i8);
        let rate = i32::from(settings[6 + channel] as i8);
        let (delay_ticks, offsets) = match settings[channel] {
            0 => continue,
            1 => {
                ensure!(amount > 0 && rate >= 0, "invalid enemy texture atlas");
                let interval = rate as usize + 1;
                let frames = amount as usize;
                (
                    1,
                    (0..frames * interval)
                        .map(|tick| [0., (tick / interval) as f32 / frames as f32])
                        .collect(),
                )
            }
            2 => {
                let mut phase = [0i32; 2];
                let mut offsets = Vec::new();
                loop {
                    offsets.push(phase.map(|value| value as f32 / 1000.));
                    phase[0] = (phase[0] + amount).rem_euclid(1000);
                    phase[1] = (phase[1] + rate).rem_euclid(1000);
                    if phase == [0; 2] {
                        break;
                    }
                }
                (0, offsets)
            }
            mode => anyhow::bail!("unsupported enemy texture animation mode {mode}"),
        };
        animations.push(TextureAnimation {
            texture,
            interpolation: if settings[channel] == 2 {
                resonance_content::TextureInterpolation::Scroll
            } else {
                resonance_content::TextureInterpolation::Step
            },
            delay_ticks,
            loop_start: 0,
            offsets,
        });
    }
    for part in parts {
        part.scene.texture_animations = animations
            .iter()
            .filter(|animation| {
                part.scene.materials.iter().any(|material| {
                    [&material.color, &material.multiply]
                        .into_iter()
                        .flatten()
                        .any(|binding| binding.texture == animation.texture)
                })
            })
            .cloned()
            .collect();
    }
    Ok(())
}
