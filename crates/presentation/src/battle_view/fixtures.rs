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
    use resonance_battle::{
        AmbientEffect, EffectAppearance, EffectBank, EffectDefinition, Effects, ParticleDefinition,
    };
    use resonance_content::battle_effect::{EffectOperation, ScheduledEvent};
    let declaration = masked_particle();
    let particle = ParticleDefinition {
        member: 0,
        model: None,
        data: declaration.particle()?,
    };
    let birth = ScheduledEvent {
        at: 0,
        operation: EffectOperation::Spawn {
            particle: 0,
            blend: None,
            palette: None,
            birth: Box::default(),
        },
    };
    let definition = EffectDefinition {
        events: vec![birth; count].into(),
        particles: [(0, Arc::new(particle))].into(),
    };
    let diagnostics = Diagnostics::new(true);
    let bank = EffectBank::new(
        ResourceId(1),
        BTreeMap::new(),
        [(0, Arc::new(definition))].into(),
        &mut |_| Ok(None),
        &diagnostics,
    )?;
    let mut effects =
        Effects::new(vec![bank], None, 1, diagnostics)?.with_ambient(Some(AmbientEffect {
            appearance: EffectAppearance {
                resource: ResourceId(1),
                member: 0,
            },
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
