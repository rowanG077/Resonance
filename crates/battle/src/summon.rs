//! Summons retain their arrival point after the cinematic restores the fighters.
use crate::action::{due, finite, nonnegative, positive};
use crate::release::Volley;
use crate::{
    ActionId, ActorId, Battle, Cue, EffectAppearance, EffectRequest, ProjectileDefinition, Sound,
    SummonEntryDefinition,
};
use anyhow::{Result, ensure};
use std::sync::Arc;

pub use resonance_content::battle_scene::{SummonHeading, SummonOrigin, SummonPoint};
pub type SummonBlessing = resonance_content::battle_scene::SummonBlessing<EffectAppearance>;

#[derive(Debug, Clone)]
pub struct SummonEffect {
    pub at: u16,
    pub appearance: EffectAppearance,
    pub point: SummonPoint,
    pub heading: SummonHeading,
}

#[derive(Debug, Clone)]
pub struct SummonContact {
    pub at: u16,
    pub projectile: Arc<ProjectileDefinition>,
    pub point: SummonPoint,
    pub heading: SummonHeading,
}

#[derive(Debug, Clone)]
pub struct PreparedSummon {
    pub entry: SummonEntryDefinition,
    pub origin: SummonOrigin,
    /// All schedule times include the initialization update at zero.
    pub effects: Vec<SummonEffect>,
    pub contacts: Vec<SummonContact>,
    pub voices: Vec<(u16, Sound)>,
    pub sounds: Vec<(u16, Sound)>,
    pub scale: f32,
    pub title: String,
    pub focus_distance: f32,
    pub focus_ticks: u16,
    pub focus_world: bool,
    pub blessing: SummonBlessing,
    pub blessing_ticks: [u16; 2],
    pub blessing_radius: f32,
    pub blessing_flash: [u8; 3],
}

impl PreparedSummon {
    pub(crate) fn validate(&self, duration: u16) -> Result<()> {
        ensure!(
            self.blessing_ticks[0] <= self.blessing_ticks[1]
                && self.blessing_ticks[1] < duration
                && !self.contacts.is_empty(),
            "empty summon schedule"
        );
        ensure!(
            positive(self.scale)
                && positive(self.blessing_radius)
                && positive(self.focus_distance)
                && self.focus_ticks > 0
                && self.focus_ticks < duration,
            "invalid summon presentation"
        );
        ensure!(
            match self.origin {
                SummonOrigin::World => true,
                SummonOrigin::TargetGround {
                    height,
                    nudge,
                    direction_threshold,
                } => height.is_finite() && nonnegative(nudge) && positive(direction_threshold),
                SummonOrigin::TargetDirection { height, distance } =>
                    height.is_finite() && distance.is_finite(),
            },
            "invalid summon arrival"
        );
        for (at, point, heading) in self
            .effects
            .iter()
            .map(|e| (e.at, e.point, e.heading))
            .chain(self.contacts.iter().map(|e| (e.at, e.point, e.heading)))
        {
            ensure!(
                at < duration
                    && match point {
                        SummonPoint::World => true,
                        SummonPoint::Arrival(offset) => finite(offset),
                    }
                    && match heading {
                        SummonHeading::Caster => true,
                        SummonHeading::Captured(offset) => offset.is_finite(),
                    },
                "invalid summon emission"
            );
        }
        ensure!(
            self.voices
                .iter()
                .chain(&self.sounds)
                .all(|(at, _)| *at < duration),
            "invalid summon sound schedule"
        );
        for contact in &self.contacts {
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
        definition: &PreparedSummon,
        battle: &mut Battle,
        owner: ActorId,
        target: &mut ActorId,
    ) -> Self {
        let recipient = &battle.actors[target.index()];
        if !recipient.available()
            && let Some(index) = battle
                .actors
                .iter()
                .position(|a| a.side == recipient.side && a.available())
        {
            *target = ActorId(index as u8);
        }
        let actor = &battle.actors[owner.index()];
        let recipient = &battle.actors[target.index()];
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
        cues: &mut Vec<Cue>,
        complete: bool,
    ) -> Result<()> {
        let definition = self.definition.summon.as_ref().unwrap();
        let owner = self.actor;
        let age = self.age;
        let active = self.summon.get_or_insert_with(|| {
            let summon = ActiveSummon::begin(definition, battle, owner, &mut self.target);
            cues.push(Cue::effect_notice(
                owner,
                &definition.title,
                self.definition.duration,
            ));
            self.definition.begin_scene(battle, cues);
            summon
        });
        let target = self.target;
        let caster_heading = battle.actors[owner.index()].heading;
        for effect in definition.effects.iter().filter(|e| u32::from(e.at) == age) {
            let position = active.point(effect.point);
            let heading = active.heading(effect.heading, caster_heading);
            cues.push(Cue::DeferredEffect(EffectRequest {
                scale: definition.scale,
                ..effect.appearance.at(owner, target, position, heading)
            }));
        }
        for contact in definition
            .contacts
            .iter()
            .filter(|e| u32::from(e.at) == age)
        {
            battle.emit_at(
                Arc::clone(&contact.projectile),
                id,
                owner,
                target,
                active.point(contact.point),
                active.heading(contact.heading, caster_heading),
            )?;
        }
        let priority = crate::VoicePriority::Announcement;
        for &sound in due(&definition.voices, age) {
            battle.stop_voice(owner, priority, cues);
            cues.push(battle.voice_request(owner, sound, priority, None, true, Default::default()));
        }
        for &sound in due(&definition.sounds, age) {
            cues.push(Cue::sound(
                owner,
                sound,
                battle.actors[owner.index()].position,
                2,
            ));
        }
        let [first, last] = definition.blessing_ticks.map(u32::from);
        if (first..=last).contains(&age) {
            active.bless(definition, battle, owner, cues)?;
        }
        if complete {
            let resources: std::collections::BTreeSet<_> = definition
                .effects
                .iter()
                .map(|effect| effect.appearance.resource)
                .collect();
            cues.extend(resources.into_iter().map(|resource| Cue::ClearEffectBank {
                actor: owner,
                resource,
            }));
            battle.discard_projectiles(id, cues);
        }
        Ok(())
    }
}

impl ActiveSummon {
    fn bless(
        &mut self,
        definition: &PreparedSummon,
        battle: &mut Battle,
        owner: ActorId,
        cues: &mut Vec<Cue>,
    ) -> Result<()> {
        use crate::conditions::{
            Buff,
            Condition::{AccuracyUp, AttackUp, DefenseUp, MagicAttackUp},
            ConditionLabel, Cure,
        };
        use resonance_content::battle_scene::SummonBlessing::*;
        let side = battle.actors[owner.index()].side;
        for index in 0..battle.actors.len() {
            let actor = &battle.actors[index];
            let target = ActorId(index as u8);
            if actor.side != side
                || !actor.available()
                || actor.hp <= 0
                || self.blessed.contains(target)
                || actor.position[0].hypot(actor.position[2]) > definition.blessing_radius
            {
                continue;
            }
            self.blessed.insert(target);
            let mut stat = |kind, amount, label| {
                battle.actors[index].conditions.bless_stat(kind, amount);
                label
            };
            let label = match definition.blessing {
                Attack(amount) => stat(AttackUp, amount, ConditionLabel::StatUp(AttackUp)),
                Defense(amount) => stat(DefenseUp, amount, ConditionLabel::StatUp(DefenseUp)),
                Accuracy(amount) => stat(AccuracyUp, amount, ConditionLabel::SummonAccuracyUp),
                Magic(amount) => stat(MagicAttackUp, amount, ConditionLabel::SummonMagicUp),
                AttackDefense { attack, defense } => {
                    let conditions = &mut battle.actors[index].conditions;
                    conditions.bless_stat(AttackUp, attack);
                    conditions.bless_stat(DefenseUp, defense);
                    ConditionLabel::StatusUp
                }
                Speed => {
                    battle.actors[index].conditions.bless_speed();
                    ConditionLabel::SpeedUp
                }
                PhysicalProtection | MagicalProtection => {
                    let (cure, buff) = if matches!(definition.blessing, PhysicalProtection) {
                        (Cure::Physical, Buff::PhysicalBarrier { duration: None })
                    } else {
                        (Cure::AntiMagic, Buff::MagicalBarrier { duration: None })
                    };
                    battle.apply_cure(target, cure, cues);
                    let actor = &mut battle.actors[index];
                    actor.conditions.prepare_buff(buff, false).commit(actor);
                    ConditionLabel::StatusSet
                }
                Heal { percent, effect } => {
                    cues.push(Cue::DeferredEffect(
                        effect.centered(target, &battle.actors[index]),
                    ));
                    battle.recover(target, i16::from(percent), true, cues)?;
                    cues.push(Cue::DeferredFlash {
                        actor: target,
                        color: definition.blessing_flash,
                        fade_first: false,
                    });
                    continue;
                }
            };
            cues.push(Cue::ActorFlash {
                actor: target,
                color: definition.blessing_flash,
            });
            cues.push(battle.actors[index].condition_label(target, label));
        }
        Ok(())
    }
}
