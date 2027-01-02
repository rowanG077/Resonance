//! Summons retain their arrival point after the cinematic restores the fighters.
use crate::action::{due, finite, nonnegative, positive};
use crate::prelude::*;
use crate::release::Volley;
use crate::{EffectAppearance, EffectRequest, ProjectileDefinition};
use resonance_content::battle_scene::{SummonEmission, SummonSpell, SummonStrike};

pub use resonance_content::battle_scene::{SummonHeading, SummonOrigin, SummonPoint};
pub type SummonBlessing = resonance_content::battle_scene::SummonBlessing<EffectAppearance>;

pub type SummonEffect = SummonEmission<EffectAppearance>;
pub type SummonContact = SummonStrike<Arc<ProjectileDefinition>>;
type Timeline = SummonSpell<EffectAppearance, Arc<ProjectileDefinition>, Sound, Option<Sound>>;

#[derive(Debug, Clone)]
pub struct PreparedSummon {
    /// All schedule times include the initialization update at zero.
    pub timeline: Timeline,
    pub scale: f32,
}

impl PreparedSummon {
    pub(crate) fn validate(&self, duration: u16) -> Result<()> {
        let Self { timeline, scale } = self;
        (timeline.blessing_ticks[0] <= timeline.blessing_ticks[1]
            && timeline.blessing_ticks[1] < duration
            && !timeline.contacts.is_empty())
        .require("empty summon schedule")?;
        (positive(*scale)
            && positive(timeline.blessing_radius)
            && positive(timeline.focus_distance)
            && timeline.focus_ticks > 0
            && timeline.focus_ticks < duration)
            .require("invalid summon presentation")?;
        (match timeline.origin {
            SummonOrigin::World => true,
            SummonOrigin::TargetGround {
                height,
                nudge,
                direction_threshold,
            } => height.is_finite() && nonnegative(nudge) && positive(direction_threshold),
            SummonOrigin::TargetDirection { height, distance } => {
                height.is_finite() && distance.is_finite()
            }
        })
        .require("invalid summon arrival")?;
        for (at, point, heading) in timeline
            .effects
            .iter()
            .map(|e| (e.tick, e.point, e.heading))
            .chain(
                timeline
                    .contacts
                    .iter()
                    .map(|e| (e.tick, e.point, e.heading)),
            )
        {
            (at < duration
                && (match point {
                    SummonPoint::World => true,
                    SummonPoint::Arrival(offset) => finite(offset),
                })
                && (match heading {
                    SummonHeading::Caster => true,
                    SummonHeading::Captured(offset) => offset.is_finite(),
                }))
            .require("invalid summon emission")?;
        }
        timeline
            .voices
            .iter()
            .chain(&timeline.sounds)
            .all(|(at, _)| *at < duration)
            .require("invalid summon sound schedule")?;
        for contact in &timeline.contacts {
            contact.projectile.validate_independent_launch()?;
        }
        Ok(())
    }
}

#[derive(Clone)]
pub(crate) struct ActiveSummon {
    arrival: [f32; 3],
    heading: f32,
    blessed: crate::ActorSet,
}

impl ActiveSummon {
    fn begin(
        definition: &Timeline,
        battle: &mut Battle,
        owner: ActorId,
        target: &mut ActorId,
    ) -> Self {
        let recipient = &battle.actors[*target];
        if !recipient.available()
            && let Some(id) = battle.actor_ids().find(|&id| {
                let actor = &battle.actors[id];
                actor.side == recipient.side && actor.available()
            })
        {
            *target = id;
        }
        let actor = &battle.actors[owner];
        let recipient = &battle.actors[*target];
        let mut arrival = recipient.position;
        match definition.origin {
            SummonOrigin::World => arrival = [0.; 3],
            SummonOrigin::TargetGround {
                height,
                nudge,
                direction_threshold,
            } => {
                arrival[1] = height;
                let [dx, _, dz] = crate::distance::planar_delta(actor.position, arrival);
                let distance = dx.hypot(dz);
                if distance >= direction_threshold {
                    arrival[0] += dx / distance * nudge;
                    arrival[2] += dz / distance * nudge;
                }
            }
            SummonOrigin::TargetDirection { height, distance } => {
                arrival[1] = height;
                for (value, direction) in arrival.iter_mut().zip(actor.facing_direction) {
                    *value += direction * distance;
                }
            }
        }
        let heading = actor.heading;
        if let Some(camera) = &mut battle.camera {
            camera.request_summon_focus(
                if definition.focus_world {
                    [0.; 3]
                } else {
                    arrival
                },
                definition.focus_distance,
                definition.focus_ticks,
            );
        }
        Self {
            arrival,
            heading,
            blessed: Default::default(),
        }
    }

    fn point(&self, point: SummonPoint) -> [f32; 3] {
        match point {
            SummonPoint::World => [0.; 3],
            SummonPoint::Arrival([x, y, z]) => {
                let (sin, cos) = self.heading.to_radians().sin_cos();
                [
                    self.arrival[0] + cos * x + sin * z,
                    self.arrival[1] + y,
                    self.arrival[2] - sin * x + cos * z,
                ]
            }
        }
    }

    fn heading(&self, heading: SummonHeading, caster: f32) -> f32 {
        match heading {
            SummonHeading::Captured(offset) => self.heading + offset,
            SummonHeading::Caster => caster,
        }
    }
}

impl Volley {
    /// Summons replace the ordinary projectile and recovery tracks but still
    /// share the independent release clock, portrait and final visit.
    pub(super) fn step_summon(
        &mut self,
        battle: &mut Battle,
        id: ActionId,
        complete: bool,
    ) -> Result<()> {
        let summon = self.definition.summon.as_ref().unwrap();
        let definition = &summon.timeline;
        let owner = self.actor;
        let age = self.age;
        let active = self.summon.get_or_insert_with(|| {
            let summon = ActiveSummon::begin(definition, battle, owner, &mut self.target);
            battle.cues.push(Cue::effect_notice(
                owner,
                &definition.title,
                self.definition.duration,
            ));
            self.definition.begin_scene(battle);
            summon
        });
        let target = self.target;
        let caster_heading = battle.actors[owner].heading;
        for effect in definition
            .effects
            .iter()
            .filter(|e| u32::from(e.tick) == age)
        {
            let position = active.point(effect.point);
            let heading = active.heading(effect.heading, caster_heading);
            battle.cues.push(Cue::DeferredEffect(EffectRequest {
                scale: summon.scale,
                element: self.element,
                ..effect.member.at(owner, target, position, heading)
            }));
        }
        for contact in definition
            .contacts
            .iter()
            .filter(|e| u32::from(e.tick) == age)
        {
            battle.emit_at(
                Arc::clone(&contact.projectile),
                id,
                owner,
                target,
                active.point(contact.point),
                crate::projectile::Launch {
                    heading: active.heading(contact.heading, caster_heading),
                    element: self.element,
                    ..Default::default()
                },
            )?;
        }
        let priority = crate::VoicePriority::Announcement;
        for &sound in due(&definition.voices, age) {
            battle.stop_voice(owner, priority);
            battle.cues.push(battle.actors[owner].voice(
                owner,
                sound,
                priority,
                None,
                true,
                Default::default(),
            ));
        }
        for &sound in due(&definition.sounds, age) {
            battle
                .cues
                .push(Cue::sound(owner, sound, battle.actors[owner].position, 2));
        }
        let [first, last] = definition.blessing_ticks.map(u32::from);
        if (first..=last).contains(&age) {
            active.bless(definition, battle, owner, self.element)?;
        }
        if complete {
            let resources: std::collections::BTreeSet<_> = definition
                .effects
                .iter()
                .map(|effect| effect.member.resource)
                .collect();
            battle
                .cues
                .extend(resources.into_iter().map(|resource| Cue::ClearEffectBank {
                    actor: owner,
                    resource,
                }));
            battle.discard_projectiles(|shot| shot.action == id);
        }
        Ok(())
    }
}

impl ActiveSummon {
    fn bless(
        &mut self,
        definition: &Timeline,
        battle: &mut Battle,
        owner: ActorId,
        element: Option<crate::Element>,
    ) -> Result<()> {
        use crate::conditions::{
            Buff,
            Condition::{AccuracyUp, AttackUp, DefenseUp, MagicAttackUp},
            ConditionLabel, Cure,
        };
        use resonance_content::battle_scene::SummonBlessing::*;
        let side = battle.actors[owner].side;
        for target in battle.actor_ids() {
            let actor = &battle.actors[target];
            if actor.side != side
                || !actor.available()
                || actor.hp <= 0
                || self.blessed.contains(target)
                || actor.position[0].hypot(actor.position[2]) > definition.blessing_radius
            {
                continue;
            }
            self.blessed.insert(target);
            let ex = actor.equipment.ex;
            let mut stat = |kind, amount, label| {
                battle.actors[target]
                    .conditions
                    .bless_stat(kind, amount, ex);
                label
            };
            let label = match definition.blessing {
                Attack(amount) => stat(AttackUp, amount, ConditionLabel::StatUp(AttackUp)),
                Defense(amount) => stat(DefenseUp, amount, ConditionLabel::StatUp(DefenseUp)),
                Accuracy(amount) => stat(AccuracyUp, amount, ConditionLabel::SummonAccuracyUp),
                Magic(amount) => stat(MagicAttackUp, amount, ConditionLabel::SummonMagicUp),
                AttackDefense { attack, defense } => {
                    let conditions = &mut battle.actors[target].conditions;
                    conditions.bless_stat(AttackUp, attack, ex);
                    conditions.bless_stat(DefenseUp, defense, ex);
                    ConditionLabel::StatusUp
                }
                Speed => {
                    battle.actors[target].conditions.bless_speed();
                    ConditionLabel::SpeedUp
                }
                PhysicalProtection | MagicalProtection => {
                    let (cure, buff) = if matches!(definition.blessing, PhysicalProtection) {
                        (Cure::Physical, Buff::PhysicalBarrier { duration: None })
                    } else {
                        (Cure::AntiMagic, Buff::MagicalBarrier { duration: None })
                    };
                    battle.apply_cure(target, cure);
                    let actor = &mut battle.actors[target];
                    actor.apply_buff(buff, false);
                    ConditionLabel::StatusSet
                }
                Heal { percent, effect } => {
                    battle.cues.push(Cue::DeferredEffect(
                        effect
                            .centered(target, &battle.actors[target])
                            .with_element(element),
                    ));
                    battle.recover(target, i16::from(percent), true)?;
                    battle.cues.push(Cue::DeferredFlash {
                        actor: target,
                        color: definition.blessing_flash,
                        fade_first: false,
                    });
                    continue;
                }
            };
            battle.cues.push(Cue::ActorFlash {
                actor: target,
                color: definition.blessing_flash,
            });
            battle
                .cues
                .push(battle.actors[target].condition_label(target, label));
        }
        Ok(())
    }
}
