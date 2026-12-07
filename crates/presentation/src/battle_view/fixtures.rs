//! One simulator-backed source of particle IDs, poses and atlas data for rendering tests.
use super::*;
use resonance_battle::{EffectModelFrame, ParticleFrame, ResourceId};
use resonance_content::{
    animation::pose::Palette,
    battle_effect::{declaration::Declaration, visual::ParticleVisual},
};

pub(crate) fn bones<const N: usize>(transforms: [Mat4; N]) -> Arc<Palette> {
    Arc::new(Palette::independent(
        transforms.map(|m| m.to_cols_array_2d()).into(),
    ))
}

pub(crate) fn particle_model(resource: u32, bone: Vec3) -> EffectModelFrame {
    EffectModelFrame {
        resource: ResourceId(resource),
        clip: None,
        frame: 0.,
        attachment: None,
        world: Mat4::IDENTITY.to_cols_array_2d(),
        bones: bones([Mat4::from_translation(bone)]),
    }
}

pub(super) fn masked_particle() -> Declaration {
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/masked-particle.json")).unwrap();
    serde_json::from_value(fixture["declaration"].clone()).unwrap()
}

pub(super) fn visual(declaration: &mut Declaration) -> &mut ParticleVisual {
    let Declaration::Particle { visual, .. } = declaration else {
        panic!("sprite fixture");
    };
    visual
}

pub(crate) fn particles(count: usize) -> Result<Vec<ParticleFrame>> {
    use resonance_battle::{AmbientEffect, EffectLibrary, Effects};
    use resonance_content::battle_effect::{EffectOperation, ScheduledEvent, SourceBank};
    let birth = ScheduledEvent {
        at: 0,
        operation: EffectOperation::Spawn {
            particle: 0,
            blend: None,
            palette: None,
            birth: Box::default(),
        },
    };
    let source = Arc::new(SourceBank {
        programs: vec![vec![birth; count]],
        actors: vec![masked_particle()],
        ..default()
    });
    let diagnostics = Diagnostics::new(true);
    let bank = EffectLibrary::default().prepare(
        &source,
        ResourceId(1),
        &[0],
        default(),
        &mut |_| Ok(None),
        &diagnostics,
    )?;
    let mut effects =
        Effects::new(vec![bank], None, 1, diagnostics)?.with_ambient(Some(AmbientEffect {
            appearance: ResourceId(1).effect(0),
            interval: u16::MAX,
            translation: [0.; 3],
            yaw_degrees: 0.,
        }))?;
    let frame = BattleFrame::default();
    effects.advance(&frame, false)?;
    effects.advance(&frame, false)?;
    let particles = effects.frames();
    ensure!(particles.len() == count, "expected every fixture particle");
    Ok(particles)
}
