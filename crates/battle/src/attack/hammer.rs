//! Repeated hammers choose their contact variant independently at each release.
use crate::{ActionId, Battle, Element, HitElement, ProjectileDefinition, Random};
use anyhow::{Result, ensure};
use resonance_content::battle_martial::{ProjectileCondition, ProjectileVariant};
use std::sync::Arc;

#[derive(Debug, Clone)]
pub struct HammerProjectile {
    pub fallback: Arc<ProjectileDefinition>,
    pub variants: Vec<ProjectileVariant<Arc<ProjectileDefinition>>>,
    pub ring: Option<HammerRing>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(any(test, feature = "test-support"), derive(serde::Deserialize))]
#[cfg_attr(any(test, feature = "test-support"), serde(deny_unknown_fields))]
pub struct HammerRing {
    pub count: u8,
    pub angle_step: f32,
    pub speed: f32,
    pub speed_jitter: f32,
    pub lift: f32,
    pub lift_jitter: f32,
    pub jitter_range: u16,
}

impl HammerProjectile {
    pub(super) fn projectiles(&self) -> impl Iterator<Item = &Arc<ProjectileDefinition>> {
        std::iter::once(&self.fallback)
            .chain(self.variants.iter().map(|variant| &variant.projectile))
    }

    pub(super) fn validate(&self) -> Result<()> {
        for projectile in self.projectiles() {
            projectile.validate_independent_launch()?;
            if self.ring.is_some() {
                ensure!(
                    projectile.motion.speed.is_none()
                        && projectile.motion.velocity_jitter == [0.; 3],
                    "invalid hammer ring motion"
                );
            }
        }
        if let Some(ring) = self.ring {
            ensure!(
                ring.count > 0
                    && ring.jitter_range > 0
                    && [
                        ring.angle_step,
                        ring.speed,
                        ring.speed_jitter,
                        ring.lift,
                        ring.lift_jitter
                    ]
                    .iter()
                    .all(|value| value.is_finite()),
                "invalid hammer ring"
            );
        }
        Ok(())
    }

    fn choose(
        &self,
        uses: u16,
        luck: u16,
        element: Option<Element>,
        random: &mut Random,
    ) -> &Arc<ProjectileDefinition> {
        for variant in &self.variants {
            let selected = match variant.when {
                ProjectileCondition::Luck {
                    minimum_uses,
                    luck_divisor,
                } => super::roll_lucky_alternate(uses, minimum_uses, luck, luck_divisor, random),
                ProjectileCondition::Element {
                    minimum_uses,
                    element: required,
                    one_in,
                } => {
                    uses >= minimum_uses
                        && element == Some(required)
                        && random.next_u16().is_multiple_of(one_in.get())
                }
            };
            if selected {
                return &variant.projectile;
            }
        }
        &self.fallback
    }

    pub(super) fn emit(
        &self,
        battle: &mut Battle,
        action: ActionId,
        sequence: &crate::action::Sequence,
    ) -> Result<()> {
        let owner = sequence.actor;
        let target = sequence.target;
        let uses = battle.action_uses(sequence);
        let actor = battle.actor(owner)?;
        let position = actor.position;
        let heading = actor.heading;
        let luck = actor.equipment.luck;
        let element = crate::damage::resolve_element(HitElement::Inherited, actor);
        for index in 0..self.ring.map_or(1, |ring| ring.count) {
            let projectile = Arc::clone(self.choose(uses, luck, element, &mut battle.random));
            let mut launch = crate::projectile::Launch::from(heading);
            if let Some(ring) = self.ring {
                #[cfg(any(test, feature = "test-support"))]
                let observed = battle
                    .random_inputs
                    .as_mut()
                    .map(|inputs| {
                        inputs.hammer_ring(
                            crate::random_inputs::Key {
                                clock: battle.ledger.elapsed_ticks,
                                owner,
                                target,
                                action: action.0,
                                contact: crate::random_inputs::Contact::Projectile(
                                    battle.next_projectile,
                                ),
                            },
                            index,
                            ring,
                        )
                    })
                    .transpose()?;
                #[cfg(any(test, feature = "test-support"))]
                let values =
                    observed.unwrap_or_else(|| std::array::from_fn(|_| battle.random.next_u16()));
                #[cfg(not(any(test, feature = "test-support")))]
                let values = std::array::from_fn(|_| battle.random.next_u16());
                launch.velocity = Some(ring.velocity(index, values));
            }
            battle.emit_at(projectile, action, owner, target, position, launch)?;
        }
        Ok(())
    }
}

impl HammerRing {
    fn velocity(self, index: u8, values: [u16; 3]) -> [f32; 3] {
        let angle = self.angle_step * f32::from(index);
        let [x, z, lift] =
            values.map(|value| (i32::from(value as i16) % i32::from(self.jitter_range)) as f32);
        // Start on the actor's right; the shared projectile transform rotates
        // this local ring and its spawn offset together.
        let x = (self.speed + self.speed_jitter * x) * angle.cos();
        let z = (self.speed + self.speed_jitter * z) * angle.sin();
        let y = self.lift + self.lift_jitter * lift;
        [x, y, z]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ActionKey, ActorId, Side, action::Sequence, tests};

    fn projectile(lifetime: u32) -> Arc<ProjectileDefinition> {
        Arc::new(ProjectileDefinition {
            lifetime: Some(lifetime),
            ..Default::default()
        })
    }

    #[test]
    fn each_release_rolls_only_eligible_variants_until_the_first_success() -> Result<()> {
        let mut shots = HammerProjectile {
            fallback: projectile(10),
            variants: vec![
                ProjectileVariant {
                    when: ProjectileCondition::Luck {
                        minimum_uses: 200,
                        luck_divisor: 8u16.try_into()?,
                    },
                    projectile: projectile(20),
                },
                ProjectileVariant {
                    when: ProjectileCondition::Element {
                        minimum_uses: 150,
                        element: Element::Ice,
                        one_in: 4u16.try_into()?,
                    },
                    projectile: projectile(30),
                },
            ],
            ring: None,
        };
        let ice = Some(Element::Ice);
        // The second draw is divisible by four for seed 0, but not seed 1.
        for (seed, uses, luck, element, lifetime, draws) in [
            (0, 149, 800, ice, 10, 0),
            (0, 199, 800, ice, 30, 1),
            (0, 200, 800, ice, 20, 1),
            (0, 200, 0, None, 10, 1),
            (0, 200, 0, ice, 30, 2),
            (1, 200, 0, ice, 10, 2),
        ] {
            let mut random = Random::new(seed);
            let mut expected_random = random;
            for _ in 0..draws {
                expected_random.next_u16();
            }
            let selected = shots.choose(uses, luck, element, &mut random);
            assert_eq!(selected.lifetime, Some(lifetime));
            assert_eq!(random, expected_random);
        }
        shots.variants.reverse();
        let mut random = Random::new(0);
        assert_eq!(shots.choose(200, 800, ice, &mut random).lifetime, Some(30));
        shots.variants.clear();
        let before = random;
        assert_eq!(shots.choose(200, 800, ice, &mut random).lifetime, Some(10));
        assert_eq!(random, before);
        Ok(())
    }

    #[test]
    fn ring_rolls_each_variant_before_its_three_velocity_draws() -> Result<()> {
        let mut actor = tests::actor(Side::Party);
        actor.heading = 0.;
        actor.equipment.luck = 75;
        let mut battle = tests::prepared(vec![actor, tests::actor(Side::Enemy)], 1).finish()?;
        battle.random = Random::new(0);
        let sequence = Sequence::new(
            ActionKey(0),
            &Arc::new(tests::action(1)),
            ActorId(0),
            ActorId(1),
            0,
        );
        let shots = HammerProjectile {
            fallback: projectile(10),
            variants: vec![ProjectileVariant {
                when: ProjectileCondition::Luck {
                    minimum_uses: 0,
                    luck_divisor: std::num::NonZeroU16::MIN,
                },
                projectile: projectile(20),
            }],
            ring: Some(HammerRing {
                count: 2,
                angle_step: std::f32::consts::FRAC_PI_2,
                speed: 10.,
                speed_jitter: 1.,
                lift: 10.,
                lift_jitter: 1.,
                jitter_range: 10,
            }),
        };
        shots.emit(&mut battle, ActionId(1), &sequence)?;
        // Seed 0 rolls 88, then [0, 2, -9] jitter, then 69 and [1, 4, -2].
        let mut emitted = battle.projectiles.values();
        let first = emitted.next().unwrap();
        let second = emitted.next().unwrap();
        assert!(emitted.next().is_none());
        assert_eq!(first.definition.lifetime, Some(10));
        assert_eq!(second.definition.lifetime, Some(20));
        tests::assert_vector_close(first.velocity, [10., 1., 0.], 0.0001);
        tests::assert_vector_close(second.velocity, [0., 8., 14.], 0.0001);
        Ok(())
    }
}
