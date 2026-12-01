//! Pow, Ice and Toss Hammer each use their own motion and launch track.
use super::{PreparedAttack, Technique};
use crate::battle::encounter::resources::Resources;
use anyhow::{Context, Result};
use resonance_battle::{AttackEvent, HammerProjectile, HammerRing};
use resonance_content::battle_martial::{Attack, Hammer, HammerPattern, ProjectileFeedback};
use std::sync::Arc;

impl Technique {
    pub(super) fn prepare_hammer(
        self,
        resources: &mut Resources<'_>,
        model: Option<&resonance_battle::ModelDefinition>,
        tp_cost: u16,
        mut source: Attack,
        hammer: Hammer,
    ) -> Result<PreparedAttack> {
        let recoil = resources.recoil;
        let mut row = resources.projectiles.member(hammer.member)?.clone();
        let feedback = Some(ProjectileFeedback {
            effect: hammer.impact_effect,
            sound: hammer.impact_sound,
            on_guard: true,
        });
        let (odds, ring, opening) = match &hammer.pattern {
            HammerPattern::Volley {
                odds,
                offset,
                forward,
                jitter,
            } => {
                row.bindings.spawn_offset = *offset;
                row.velocity[2] = *forward;
                row.motion.velocity_jitter = [*jitter; 3];
                (*odds, None, None)
            }
            HammerPattern::Ring {
                odds,
                count,
                jitter_range,
                offset,
                step,
                radians,
                speed,
                speed_jitter,
                lift,
                lift_jitter,
                opening_member,
                opening_hit,
            } => {
                row.bindings.spawn_offset = *offset;
                let opening = resources.projectiles.member(*opening_member)?;
                let opening =
                    super::projectile::prepare(resources, opening, opening_hit, None, recoil)?;
                (
                    *odds,
                    Some(HammerRing {
                        count: *count,
                        angle_step: step * radians,
                        speed: *speed,
                        speed_jitter: *speed_jitter,
                        lift: *lift,
                        lift_jitter: *lift_jitter,
                        jitter_range: *jitter_range,
                    }),
                    Some(opening),
                )
            }
            HammerPattern::Single {
                ice,
                toss,
                toss_luck_divisor,
            } => {
                let alternate = resources
                    .voices
                    .party_table()
                    .martial_attacks
                    .variant(if self.elemental { *ice } else { *toss })?
                    .clone();
                let mut prepare = |timeline: Attack, index: usize| -> Result<PreparedAttack> {
                    let release = timeline
                        .launches
                        .first()
                        .context("missing Pow Hammer launch")?
                        .at;
                    let mut definition =
                        self.prepare_authored_attack(resources, model, timeline)?;
                    row.bindings.birth_effect.member = hammer.birth_effects[index];
                    let projectile = super::projectile::prepare(
                        resources,
                        &row,
                        &hammer.hits[index],
                        feedback,
                        recoil,
                    )?;
                    definition
                        .events
                        .push((release, AttackEvent::Projectile(projectile)));
                    definition.events.sort_by_key(|(at, _)| *at);
                    Ok(definition)
                };
                if self.elemental {
                    return prepare(alternate, 1);
                }
                let plain = prepare(source, 0)?;
                let mut toss = prepare(alternate, 2)?;
                toss.events
                    .retain(|(_, event)| !matches!(event, AttackEvent::Notice { .. }));
                let mut definition = plain.clone();
                definition.events = vec![(
                    0,
                    AttackEvent::ChooseHammer {
                        variants: [plain, toss]
                            .map(|attack| Arc::new(super::attack_definition(attack, tp_cost))),
                        toss_luck_divisor: *toss_luck_divisor,
                    },
                )];
                return Ok(definition);
            }
        };
        let mut choices = Vec::with_capacity(3);
        for (hit, birth) in hammer.hits.iter().zip(hammer.birth_effects) {
            row.bindings.birth_effect.member = birth;
            choices.push(super::projectile::prepare(
                resources, &row, hit, feedback, recoil,
            )?);
        }
        let shots = Arc::new(HammerProjectile {
            odds,
            choices: choices
                .try_into()
                .map_err(|_| anyhow::anyhow!("missing hammer variant"))?,
            ring,
        });
        let launches = std::mem::take(&mut source.launches);
        let mut definition = self.prepare_authored_attack(resources, model, source)?;
        if let Some(opening) = opening {
            let [start, rain] = launches.as_slice() else {
                anyhow::bail!("missing Hammer Rain launches");
            };
            definition.events.extend([
                (start.at, AttackEvent::Projectile(opening)),
                (rain.at, AttackEvent::HammerProjectile(shots)),
            ]);
        } else {
            definition.events.extend(
                launches
                    .into_iter()
                    .map(|launch| (launch.at, AttackEvent::HammerProjectile(Arc::clone(&shots)))),
            );
        }
        definition.events.sort_by_key(|(at, _)| *at);
        Ok(definition)
    }
}
