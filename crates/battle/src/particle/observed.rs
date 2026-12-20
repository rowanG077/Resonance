//! Advance an independently observed first frame through ordinary particle motion.
use super::*;
use resonance_content::Required;

/// Test support for checking an observed trajectory without replaying its RNG stream.
/// The caller must validate the observed birth against its authored declaration.
/// Texture/color sampling is outside this motion-only observation.
pub struct FixtureParticle(Particle);

impl FixtureParticle {
    pub fn at_first_frame(
        source: &Arc<SourceBank>,
        member: u8,
        state: ParticleState,
        origin: [f32; 3],
    ) -> Result<Self> {
        let template = source.particle(member.into())?;
        (state.finite()
            && origin.iter().all(|value| value.is_finite())
            && template.lifetime.is_some()
            && !template.follow_origin
            && !template.follow_orientation
            && template.owner_bone.is_none()
            && template.follow_bone.is_none()
            && template.children().next().is_none())
        .require("observed particle requires independent finite motion")?;
        let definition = ParticleDefinition {
            member: 0,
            model: None,
            ..ParticleDefinition::bind(source, member)
        };
        let appearance = crate::EffectAppearance {
            resource: crate::ResourceId(0),
            member: 0,
        };
        let request = appearance.at(ActorId(0), ActorId(0), origin, 0.);
        let mut particle = Particle::new(ParticleId(0), definition, &request, state, None);
        particle.age = 1;
        Ok(Self(particle))
    }

    pub fn state(&self) -> &ParticleState {
        &self.0.frame.state
    }

    pub fn advance(&mut self) -> Result<()> {
        self.0
            .lifetime
            .is_some_and(|life| self.0.age < life)
            .require("observed particle outlived its declaration")?;
        self.0
            .step(None, None)?
            .is_none()
            .require("unexpected particle callback")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effect::tests::dimensions;

    #[test]
    fn observed_motion_preserves_bounce_scale_spin_and_lifetime() -> Result<()> {
        let mut source = crate::particle::model_follow_tests::declarations().clone();
        source.particle(0)?;
        let template = Arc::make_mut(&mut source).actors[0].template_mut()?;
        template.lifetime = Some(3);
        template.follow_origin = false;
        template.follow_orientation = false;
        template.ground_restitution = Some(0.65);
        template.state.offset = [1., 2., 3.];
        template.state.velocity = [2., -4., 0.];
        template.state.acceleration = [0., -1., 0.];
        template.state.angles = [10., 20., 30.];
        template.state.angular_velocity = [1., 2., 3.];
        template.state.geometry = ParticleGeometry::Size {
            value: [1.; 3],
            velocity: [-0.02; 3],
            acceleration: [0.; 3],
        };
        let state = template.state.clone();
        let mut observed = FixtureParticle::at_first_frame(&source, 0, state, [0.; 3])?;
        observed.advance()?;
        assert_eq!(observed.state().offset, [3., 0., 3.]);
        assert_eq!(observed.state().velocity, [2., 3.25, 0.]);
        assert_eq!(observed.state().angles, [11., 22., 33.]);
        assert_eq!(dimensions(observed.state()), [0.98; 3]);
        observed.advance()?;
        assert_eq!(observed.state().offset, [5., 3.25, 3.]);
        assert!(observed.advance().is_err());
        Ok(())
    }
}
