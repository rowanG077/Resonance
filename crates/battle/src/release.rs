//! Released volleys retain their origin; projectiles own their flight.
#[cfg(test)]
use crate::ResourceId;
use crate::{
    ActionId, ActorId, Battle, Cue, EffectAppearance, ProjectileDefinition, Sound, SpellSlot,
};
use anyhow::{Result, ensure};
#[cfg(test)]
use resonance_content::battle_scene::DistanceRecovery;
use std::sync::Arc;

#[derive(Debug, Clone)]
pub struct PreparedSpell {
    pub sounds: Vec<(u16, Sound)>,
    pub voices: Vec<(u16, Sound)>,
    pub summon: Option<Arc<crate::PreparedSummon>>,
    pub policy: SpellPolicy,
    pub cutin: Option<SpellCutin>,
    /// Projectile births, measured in scene ticks from release.
    pub projectiles: Vec<SpellProjectile>,
    pub effects: Vec<SpellEffect>,
    pub effect_paths: Vec<SpellEffectPath>,
    pub recovery: Vec<SpellRecovery>,
    /// Pay the caster's life once, just before the first recovery window opens.
    pub defeat_caster_at: Option<u16>,
    /// One-shot support spells can request a recipient's response at impact.
    pub aid_response: bool,
    pub origin: SpellOrigin,
    /// Opening scene transition holds gameplay while its framing and feedback advance.
    pub transition_ticks: u16,
    pub caster_protection: Option<resonance_content::battle_scene::CasterProtection>,
    pub reservation: Option<resonance_content::battle_scene::SpellReservation>,
    /// Starts when the stored scene initializes after its opening transition.
    pub stage_tint: Option<StageTint>,
    pub camera: Option<SpellCamera>,
    /// Retain the spell slot until this tick, including artwork after its last hit.
    pub duration: u16,
    /// Emitters and recovery rings scheduled for the same tick run in insertion order.
    pub startup: Vec<(u16, SpellStartup)>,
    pub sound: Option<Sound>,
    pub contact_sound: Option<(Sound, u8)>,
}

/// A contact's placement is relative to the retained scene origin and heading.
#[derive(Debug, Clone)]
pub struct SpellProjectile {
    pub at: u16,
    pub definition: Arc<ProjectileDefinition>,
    pub origin_offset: [f32; 3],
    pub launch: SpellLaunch,
}

impl SpellProjectile {
    pub fn new(at: u16, definition: Arc<ProjectileDefinition>) -> Self {
        Self {
            at,
            definition,
            origin_offset: [0.; 3],
            launch: SpellLaunch::Live,
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub enum SpellLaunch {
    #[default]
    Live,
    Captured(f32),
    /// Aim at the retained origin's XZ and this absolute height.
    AtHeight(f32),
    /// Sample the caster's root and body height independently for each shot.
    CasterAbove {
        center_height_scale: f32,
        height_offset: f32,
    },
    /// Retain the allocation visit's aim for initialization on the following visit.
    ForwardCone {
        minimum_dot: f32,
        vertical_limit: f32,
    },
}

#[derive(Debug, Clone, Default)]
pub enum SpellPolicy {
    #[default]
    Static,
    /// A scene starts a caster gesture on its independent release clock.
    CasterPose {
        at: u16,
        pose: Option<crate::AttackPose>,
        lift: Option<SpellLift>,
    },
    /// Carry a benefit upward from the caster, then down onto the moving recipient.
    TransferRecovery {
        appearance: EffectAppearance,
        apex: f32,
        speed: f32,
        benefit: SpellBenefit,
    },
    /// Move the retained anchor and its contacts toward the target during this interval.
    TrackGround { start: u16, end: u16, speed: f32 },
    /// Select once by roster order; later contacts keep that same recipient.
    CaptureRecipient { at: u16, radius: f32 },
}

/// Portrait timing is independent of targeting and movement.
#[derive(Debug, Clone)]
pub struct SpellCutin {
    pub at: u16,
    pub scene: crate::ArteScene,
    /// Enemy portraits are opt-in and may select a different scene image.
    pub enemy_image: Option<u8>,
    pub duration: u16,
    pub hold_ticks: u16,
    /// Replace a concealed technique caption on the spell's existing clock.
    pub reveal: Option<(u16, String, u16)>,
    /// Show the ordinary action name once at (tick, duration) instead of at opening.
    pub deferred_notice: Option<(u16, u16)>,
}

#[derive(Debug, Clone, Copy)]
pub struct SpellLift {
    pub height: f32,
    pub rise_until: u16,
    pub fall_at: u16,
}

fn cone_direction(
    origin: [f32; 3],
    target: [f32; 3],
    heading: f32,
    minimum_dot: f32,
    vertical_limit: f32,
) -> [f32; 3] {
    let (sin, cos) = heading.to_radians().sin_cos();
    let ahead = [sin, 0., cos];
    let delta = std::array::from_fn::<_, 3, _>(|axis| target[axis] - origin[axis]);
    let horizontal = delta[0].hypot(delta[2]);
    if horizontal < 0.5 {
        return ahead;
    }
    let x = delta[0] / horizontal;
    let z = delta[2] / horizontal;
    if sin * x + cos * z <= minimum_dot {
        return ahead;
    }
    [
        x,
        (delta[1] / horizontal.hypot(delta[1])).clamp(-vertical_limit, vertical_limit),
        z,
    ]
}

#[derive(Debug, Clone, Copy)]
pub struct SpellEffect {
    pub at: u16,
    pub appearance: EffectAppearance,
    pub placement: SpellEffectPlacement,
    /// Start the program now and initialize its particles on the next update.
    pub deferred: bool,
    /// Scene placement: None uses world heading zero; Some adds to the retained heading.
    pub captured_heading_offset: Option<f32>,
}

#[derive(Debug, Clone)]
pub struct SpellEffectPath {
    pub at: u16,
    pub appearance: EffectAppearance,
    pub positions: Arc<[[f32; 3]]>,
}

pub use resonance_content::battle_scene::PatternPlacement as SpellEffectPlacement;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StageTint {
    pub color: [u8; 3],
    pub duration: u16,
}

/// A scene's framing outlives its opening close-up and has its own camera clock.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpellCamera {
    pub bounds: resonance_content::battle_scene::CameraBounds,
    pub duration: u16,
}

#[derive(Debug, Clone, Copy)]
pub enum SpellStartup {
    Effect(EffectAppearance),
    /// Create particles after this update's particle visit.
    DeferredEffect(EffectAppearance),
    AllyRing {
        effects: [EffectAppearance; 4],
        first_heading: f32,
        heading_step: f32,
    },
}

use RecoveryBenefit as Benefit;
use SpellBenefit::Recovery;
pub use resonance_content::battle_scene::{
    RecoveryBenefit, RecoveryEffectPlacement, RecoveryTargets,
};

#[derive(Debug, Clone)]
pub struct SpellRecovery {
    pub at: u16,
    /// Number of consecutive updates during which recipients are reconsidered.
    pub duration: u16,
    pub benefits: Vec<SpellBenefit>,
    pub targets: RecoveryTargets,
    pub effect: Option<(EffectAppearance, crate::effect::EffectTint)>,
    pub effect_placement: RecoveryEffectPlacement,
    pub flash: Option<[u8; 3]>,
}

/// Most pulses play the authored operation directly. Inspection and enchantment
/// additionally bind information from the casting arte.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SpellBenefit {
    Recovery(RecoveryBenefit),
    Scan {
        location: bool,
    },
    Enchant {
        element: crate::Element,
        duration: resonance_content::battle_conditions::Duration,
    },
}

impl From<RecoveryBenefit> for SpellBenefit {
    fn from(value: RecoveryBenefit) -> Self {
        Self::Recovery(value)
    }
}

pub(crate) fn in_recovery_area(
    actor: &crate::Actor,
    origin: [f32; 3],
    radius: f32,
    inclusive: bool,
) -> bool {
    let distance = (actor.position[0] - origin[0]).hypot(actor.position[2] - origin[2]);
    if inclusive {
        distance <= radius
    } else {
        distance < radius
    }
}

impl SpellRecovery {
    pub(crate) fn allied(&self) -> bool {
        !matches!(
            self.targets,
            RecoveryTargets::OpponentTarget
                | RecoveryTargets::LivingOpponents
                | RecoveryTargets::OpponentArea { .. }
        )
    }

    /// Selection predicts the target and origin. Each pulse uses their resolved values.
    pub(crate) fn covers(
        &self,
        caster: ActorId,
        target: ActorId,
        origin: [f32; 3],
        id: ActorId,
        actor: &crate::Actor,
    ) -> bool {
        match self.targets {
            RecoveryTargets::Caster => id == caster,
            RecoveryTargets::Target
            | RecoveryTargets::SceneTarget
            | RecoveryTargets::OpponentTarget => id == target,
            RecoveryTargets::LivingAllies | RecoveryTargets::LivingOpponents => true,
            RecoveryTargets::OtherAllies => id != caster,
            RecoveryTargets::Area { radius, inclusive }
            | RecoveryTargets::OpponentArea { radius, inclusive } => {
                in_recovery_area(actor, origin, radius, inclusive)
            }
        }
    }

    fn resurrection(&self) -> Option<u8> {
        self.benefits.iter().find_map(|benefit| match benefit {
            Recovery(Benefit::Resurrect { percent }) => Some(*percent),
            _ => None,
        })
    }

    pub(crate) fn accepts(&self, actor: &crate::Actor) -> bool {
        // Adding a buff must not redirect a resurrection to a living ally.
        if let Some(percent) = self.resurrection() {
            return Recovery(Benefit::Resurrect { percent }).accepts(actor);
        }
        self.benefits.iter().any(|benefit| benefit.accepts(actor))
            && self.area_cure().is_none_or(|cure| {
                !actor.conditions.cure_targets(cure).is_empty()
                    || cure == crate::conditions::Cure::All && actor.haste.remaining() > 0
            })
    }

    fn area_cure(&self) -> Option<crate::conditions::Cure> {
        match (self.targets, self.benefits.as_slice()) {
            (RecoveryTargets::Area { .. }, [benefit]) => benefit.cure(),
            _ => None,
        }
    }

    fn accepts_scene_target(&self, actor: &crate::Actor) -> bool {
        // A cure seeks an afflicted ally. Healing areas remain centered
        // on the selected position even when that ally has fallen.
        let area = matches!(
            self.targets,
            RecoveryTargets::Area { .. } | RecoveryTargets::OpponentArea { .. }
        );
        (area && self.area_cure().is_none()) || self.accepts(actor)
    }
}

impl SpellBenefit {
    fn valid(self) -> bool {
        !matches!(self, Recovery(op) if op.invalid_reason().is_some())
    }

    pub(crate) fn cure(self) -> Option<crate::conditions::Cure> {
        use crate::conditions::Cure;
        Some(match self {
            Recovery(Benefit::Cleanse) => Cure::Ailments,
            Recovery(Benefit::CureAll) => Cure::All,
            Recovery(Benefit::Cure { magical: true }) => Cure::AntiMagic,
            Recovery(Benefit::Cure { magical: false }) => Cure::Physical,
            _ => return None,
        })
    }

    pub(crate) fn buff(self) -> Option<crate::conditions::Buff> {
        use crate::conditions::Buff;
        Some(match self {
            Self::Enchant { element, duration } => Buff::Enchant { element, duration },
            Recovery(Benefit::PhysicalBoost { percent, duration }) => {
                Buff::PhysicalBoost { percent, duration }
            }
            Recovery(Benefit::Invulnerable { duration }) => Buff::Invulnerable { duration },
            Recovery(Benefit::Barrier { magical, duration }) => {
                let duration = Some(duration);
                if magical {
                    Buff::MagicalBarrier { duration }
                } else {
                    Buff::PhysicalBarrier { duration }
                }
            }
            _ => return None,
        })
    }

    pub(crate) fn accepts(self, actor: &crate::Actor) -> bool {
        let fallen = actor.hp <= 0 && actor.availability == crate::ActorAvailability::Dead;
        if matches!(self, Recovery(Benefit::Resurrect { .. })) {
            return fallen;
        }
        if fallen
            && matches!(
                self,
                Recovery(
                    Benefit::Restore { .. } | Benefit::Revive { .. } | Benefit::ReviveByDistance(_)
                )
            )
        {
            return true;
        }
        actor.available()
            || (actor.hp > 0
                && actor.is_petrified()
                && self.cure().is_some_and(|cure| cure.thaws_petrify()))
    }

    /// Choose the recipient once. A heal can precede a cure of Weak or Petrify.
    fn apply_all(
        benefits: &[Self],
        battle: &mut Battle,
        caster: ActorId,
        target: ActorId,
        cues: &mut Vec<Cue>,
    ) -> Result<()> {
        let mut group_label = false;
        for &benefit in benefits {
            match benefit {
                Recovery(Benefit::Stop { duration: ticks }) => {
                    let actor = &mut battle.actors[target.index()];
                    actor.time_stop = actor.time_stop.max(ticks);
                }
                Self::Scan { location } => {
                    if battle.actors[target.index()].side == crate::Side::Enemy {
                        battle.reveal_enemy(target, cues);
                        if location {
                            battle.ledger.discovered_locations.insert(target);
                        }
                    }
                }
                Recovery(Benefit::Hp { percent, lucky }) => {
                    battle.recover(target, i16::from(percent), lucky, cues)?
                }
                Recovery(Benefit::Haste { percent, updates }) => {
                    battle.set_haste(target, crate::ActionRate::new(percent, updates))
                }
                Recovery(Benefit::HpByDistance {
                    percent,
                    distance_step,
                    penalty_per_step,
                    maximum_penalty,
                }) => {
                    let origin = battle.actors[caster.index()].position;
                    let point = battle.actors[target.index()].position;
                    let distance = (point[0] - origin[0]).hypot(point[2] - origin[2]);
                    let steps = (distance / f32::from(distance_step)) as u32;
                    let penalty = steps
                        .saturating_mul(u32::from(penalty_per_step))
                        .min(u32::from(maximum_penalty)) as u8;
                    battle.recover(
                        target,
                        i16::from(percent.saturating_sub(penalty)),
                        true,
                        cues,
                    )?;
                }
                Recovery(Benefit::Tp { amount }) => {
                    let actor = &mut battle.actors[target.index()];
                    let previous = actor.tp;
                    actor.recover_flat_tp(i32::from(amount));
                    cues.push(Cue::Recovered {
                        floating: true,
                        actor: target,
                        kind: crate::RecoveryKind::Tp,
                        nominal: i32::from(amount),
                        applied: i32::from(actor.tp) - i32::from(previous),
                    });
                }

                Recovery(Benefit::Revive { .. }) if battle.actors[target.index()].available() => {
                    apply_buff(
                        battle,
                        caster,
                        target,
                        crate::conditions::Buff::Revive,
                        cues,
                    );
                }
                Recovery(
                    Benefit::Resurrect { percent }
                    | Benefit::Restore { percent }
                    | Benefit::Revive { fallen_hp: percent },
                ) => {
                    // A captured recipient can stand up before the delayed HP pulse.
                    if battle.actors[target.index()].availability == crate::ActorAvailability::Dead
                    {
                        battle.enter_revival(target, cues);
                    }
                    if percent != 0 {
                        battle.recover_vitals(target, i16::from(percent), false, true, cues)?;
                    }
                }
                Recovery(Benefit::ReviveByDistance(rule)) => {
                    let origin = battle.actors[caster.index()].position;
                    let point = battle.actors[target.index()].position;
                    let distance = (point[0] - origin[0]).hypot(point[2] - origin[2]);
                    let steps = distance as i32 / i32::from(rule.distance_step);
                    let mut percent = i32::from(rule.percent) - steps;
                    if percent < i32::from(rule.threshold) {
                        percent = i32::from(rule.far_percent);
                    }
                    if battle.actors[target.index()].availability == crate::ActorAvailability::Dead
                    {
                        battle.enter_revival(target, cues);
                    }
                    battle.recover_vitals(target, percent as i16, false, true, cues)?;
                }
                Recovery(Benefit::Stat {
                    condition,
                    percent,
                    duration,
                }) => {
                    let actor = &mut battle.actors[target.index()];
                    if benefits.len() == 1 && actor.conditions.rejects(condition) {
                        continue;
                    }
                    actor.conditions.apply_stat(
                        condition,
                        i16::from(percent),
                        duration.map(u32::from),
                        actor.equipment.recovery.boost,
                    );
                    if benefits.len() > 1 {
                        group_label = true;
                    } else {
                        cues.push(Cue::ConditionLabel {
                            actor: target,
                            kind: match condition {
                                crate::conditions::Condition::LongChant => {
                                    crate::conditions::ConditionLabel::StatusDown
                                }
                                crate::conditions::Condition::ShortChant => {
                                    crate::conditions::ConditionLabel::SpeedUp
                                }
                                _ => crate::conditions::ConditionLabel::StatUp(condition),
                            },
                            position: actor.condition_label_origin(),
                        });
                    }
                }
                Recovery(Benefit::DefenseDown {
                    amount,
                    chance,
                    duration,
                    tint,
                }) => {
                    use crate::conditions::{AilmentRoll, Condition, ConditionLabel};
                    match battle.roll_direct_ailment(target, Condition::DefenseDown, chance) {
                        AilmentRoll::Apply => {}
                        AilmentRoll::Miss => continue,
                        AilmentRoll::Resisted(kind) => {
                            cues.push(Cue::ConditionLabel {
                                actor: target,
                                kind,
                                position: battle.actors[target.index()].condition_label_origin(),
                            });
                            continue;
                        }
                    }
                    let actor = &mut battle.actors[target.index()];
                    let cancels_buff = !actor.conditions.rejects(Condition::DefenseDown)
                        && actor.conditions.effective().contains(Condition::DefenseUp);
                    let amount = actor
                        .conditions
                        .magnitude(Condition::DefenseDown)
                        .min(amount);
                    let applied = actor.conditions.apply_stat(
                        Condition::DefenseDown,
                        amount,
                        duration.map(u32::from),
                        false,
                    );
                    if applied || cancels_buff {
                        cues.push(Cue::ConditionLabel {
                            actor: target,
                            position: actor.condition_label_origin(),
                            kind: if applied {
                                ConditionLabel::StatusDown
                            } else {
                                ConditionLabel::StatusCancel
                            },
                        });
                    }
                    battle.model_requests.push(crate::ModelRequest::Tint {
                        actor: target,
                        color: tint,
                    });
                }
                _ => {
                    if let Some(cure) = benefit.cure() {
                        battle.apply_cure(target, cure, cues);
                    } else if let Some(buff) = benefit.buff() {
                        apply_buff(battle, caster, target, buff, cues);
                    } else {
                        anyhow::bail!("unsupported spell benefit {benefit:?}");
                    }
                }
            }
        }
        if group_label {
            cues.push(Cue::ConditionLabel {
                actor: target,
                kind: crate::conditions::ConditionLabel::Applied,
                position: battle.actors[target.index()].condition_label_origin(),
            });
        }
        Ok(())
    }
}

fn apply_buff(
    battle: &mut Battle,
    caster: ActorId,
    target: ActorId,
    buff: crate::conditions::Buff,
    cues: &mut Vec<Cue>,
) {
    let prolong = battle.actors[caster.index()].equipment.contact.prolong;
    let actor = &mut battle.actors[target.index()];
    let position = actor.condition_label_origin();
    if let Some(kind) = actor.conditions.prepare_buff(buff, prolong).commit(actor) {
        cues.push(Cue::ConditionLabel {
            actor: target,
            kind,
            position,
        });
    }
}

pub use resonance_content::battle_scene::PatternOrigin as SpellOrigin;

impl PreparedSpell {
    pub fn new(origin: SpellOrigin, duration: u16) -> Self {
        Self {
            sounds: vec![],
            voices: vec![],
            summon: None,
            policy: SpellPolicy::Static,
            cutin: None,
            projectiles: vec![],
            effects: vec![],
            effect_paths: vec![],
            recovery: vec![],
            defeat_caster_at: None,
            aid_response: false,
            origin,
            transition_ticks: 0,
            caster_protection: None,
            reservation: None,
            stage_tint: None,
            camera: None,
            duration,
            startup: vec![],
            sound: None,
            contact_sound: None,
        }
    }

    pub(crate) fn provides_support(&self) -> bool {
        self.recovery.iter().any(SpellRecovery::allied)
            || matches!(self.policy, SpellPolicy::TransferRecovery { .. })
    }

    pub(crate) fn caster_area(&self, targeting_self: bool) -> bool {
        let centered = match self.origin {
            SpellOrigin::SceneFixed { .. } | SpellOrigin::FixedAtRelease { .. } => false,
            SpellOrigin::SceneCasterRoot | SpellOrigin::CasterRoot => true,
            _ => targeting_self,
        };
        centered
            && self
                .recovery
                .iter()
                .any(|pulse| matches!(pulse.targets, RecoveryTargets::Area { .. }))
    }

    // Predict coverage using current positions. Each pulse rechecks at impact.
    pub(crate) fn recovery_center(&self, caster: &crate::Actor, target: &crate::Actor) -> [f32; 3] {
        match self.origin {
            SpellOrigin::SceneFixed { position } | SpellOrigin::FixedAtRelease { position } => {
                position
            }
            SpellOrigin::SceneCasterRoot | SpellOrigin::CasterRoot => caster.position,
            _ => target.position,
        }
    }

    pub(crate) fn targeted_recovery<'a>(
        &'a self,
        actors: &'a [crate::Actor],
        caster: ActorId,
        target: ActorId,
    ) -> impl Iterator<Item = &'a SpellRecovery> {
        let owner = &actors[caster.index()];
        let recipient = &actors[target.index()];
        let allied = owner.side == recipient.side;
        let center = self.recovery_center(owner, recipient);
        self.recovery.iter().filter(move |pulse| {
            pulse.allied() == allied && pulse.covers(caster, target, center, target, recipient)
        })
    }

    pub(crate) fn validate(&self) -> Result<()> {
        if let Some(reservation) = self.reservation {
            ensure!(
                self.transition_ticks > 0,
                "spell reservation needs a stored scene"
            );
            reservation.validate(
                self.duration
                    .saturating_sub(self.transition_ticks)
                    .saturating_sub(2),
            )?;
        }
        ensure!(
            self.effect_paths.len() <= usize::from(u16::MAX)
                && self
                    .effect_paths
                    .iter()
                    .all(|path| path.at > self.transition_ticks
                        && !path.positions.is_empty()
                        && usize::from(path.at) + path.positions.len() - 1
                            < usize::from(self.duration)
                        && path
                            .positions
                            .iter()
                            .flatten()
                            .all(|value| value.is_finite())),
            "invalid spell effect path"
        );
        ensure!(
            match self.policy {
                SpellPolicy::Static => true,
                SpellPolicy::CasterPose { at, lift, .. } =>
                    at > self.transition_ticks
                        && at < self.duration
                        && lift.is_none_or(|lift| lift.height.is_finite()
                            && lift.height > 0.
                            && lift.rise_until > at
                            && lift.fall_at >= lift.rise_until
                            && u32::from(lift.fall_at) + u32::from(lift.rise_until - at)
                                < u32::from(self.duration)),
                SpellPolicy::TransferRecovery {
                    apex,
                    speed,
                    benefit,
                    ..
                } =>
                    apex.is_finite()
                        && speed.is_finite()
                        && speed > 0.
                        && benefit.valid()
                        && self.origin == SpellOrigin::Caster
                        && self.transition_ticks == 0,
                SpellPolicy::TrackGround { start, end, speed } =>
                    start > self.transition_ticks
                        && start < end
                        && end <= self.duration
                        && speed.is_finite()
                        && speed > 0.,
                SpellPolicy::CaptureRecipient { at, radius } =>
                    at > self.transition_ticks
                        && at < self.duration
                        && radius.is_finite()
                        && radius > 0.,
            },
            "invalid spell policy"
        );
        if let Some(SpellCutin {
            scene,
            at,
            duration,
            ref reveal,
            deferred_notice,
            ..
        }) = self.cutin
        {
            ensure!(
                at < self.duration
                    && duration > 0
                    && (matches!(scene, crate::ArteScene::Form { .. })
                        || at > self.transition_ticks)
                    && deferred_notice.is_none_or(|(tick, duration)| {
                        reveal.is_none()
                            && tick > self.transition_ticks
                            && tick < self.duration
                            && duration > 0
                    })
                    && reveal.as_ref().is_none_or(|(tick, text, duration)| {
                        *duration > 0
                            && *tick > self.transition_ticks
                            && *tick < self.duration
                            && !text.is_empty()
                    }),
                "invalid spell portrait"
            );
        }
        if let Some(summon) = &self.summon {
            ensure!(
                self.projectiles.is_empty()
                    && self.effects.is_empty()
                    && self.effect_paths.is_empty()
                    && self.recovery.is_empty()
                    && self.transition_ticks == 0
                    && self.startup.is_empty(),
                "summon duplicates ordinary spell release"
            );
            summon.validate(self.duration)?;
        }
        let in_schedule = |at: u16| {
            at <= self.duration
                && (!self.origin.waits_for_target() || at > 0)
                && (!self.origin.waits_for_scene() || at > self.transition_ticks)
        };
        let stored = (self.transition_ticks > 0 || self.summon.is_some())
            && self.transition_ticks < self.duration;
        ensure!(
            (!self.projectiles.is_empty()
                || !self.recovery.is_empty()
                || !self.effects.is_empty()
                || !self.effect_paths.is_empty()
                || !self.sounds.is_empty()
                || !self.startup.is_empty()
                || self.summon.is_some()
                || matches!(self.policy, SpellPolicy::TransferRecovery { .. }))
                && self.projectiles.is_sorted_by_key(|shot| shot.at)
                && self.effects.is_sorted_by_key(|effect| effect.at)
                && self.recovery.is_sorted_by_key(|pulse| pulse.at)
                && self.projectiles.iter().all(|shot| in_schedule(shot.at))
                && self.effects.iter().all(|effect| in_schedule(effect.at))
                && self.startup.iter().all(|(at, _)| in_schedule(*at))
                && self
                    .defeat_caster_at
                    .is_none_or(|at| { self.recovery.iter().any(|pulse| pulse.at == at) })
                && self.recovery.iter().all(|recovery| {
                    in_schedule(recovery.at)
                        && recovery.duration > 0
                        && u32::from(recovery.at) + u32::from(recovery.duration) - 1
                            <= u32::from(self.duration)
                        && !recovery.benefits.is_empty()
                        && recovery.benefits.iter().all(|benefit| benefit.valid())
                        && match recovery.targets {
                            RecoveryTargets::Area { radius, .. }
                            | RecoveryTargets::OpponentArea { radius, .. } => {
                                radius.is_finite() && radius > 0.
                            }
                            _ => true,
                        }
                })
                && self.sounds.is_sorted_by_key(|&(at, _)| at)
                && self.sounds.iter().all(|(at, _)| *at <= self.duration)
                && self.voices.windows(2).all(|pair| pair[0].0 < pair[1].0)
                && self
                    .voices
                    .iter()
                    .all(|(at, _)| *at > self.transition_ticks && *at < self.duration)
                && self.transition_ticks <= self.duration
                && self
                    .stage_tint
                    .is_none_or(|tint| tint.duration > 0 && stored),
            "empty or invalid spell schedule"
        );
        if let Some(camera) = self.camera {
            camera.bounds.validate()?;
            ensure!(
                camera.duration > 0 && stored,
                "invalid stored scene camera duration"
            );
        }
        for (_, startup) in &self.startup {
            if let SpellStartup::AllyRing {
                first_heading,
                heading_step,
                ..
            } = startup
            {
                ensure!(
                    first_heading.is_finite() && heading_step.is_finite(),
                    "invalid spell ring heading"
                );
            }
        }
        ensure!(
            match self.origin {
                SpellOrigin::GroundAtRelease { toward_caster }
                | SpellOrigin::SceneGround { toward_caster } =>
                    toward_caster.is_finite() && toward_caster >= 0.,
                SpellOrigin::SceneTarget { minimum_height } => minimum_height.is_finite(),
                SpellOrigin::SceneCasterAhead { distance, height } =>
                    distance.is_finite() && distance >= 0. && height.is_finite(),
                SpellOrigin::SceneCasterRing {
                    distance,
                    minimum_height,
                } => distance.is_finite() && distance >= 0. && minimum_height.is_finite(),
                SpellOrigin::FixedAtRelease { position } | SpellOrigin::SceneFixed { position } => {
                    position.iter().all(|v| v.is_finite())
                }
                SpellOrigin::SceneTargetPlane {
                    height,
                    toward_caster,
                    ..
                } => height.is_finite() && toward_caster.is_finite() && toward_caster >= 0.,
                _ => true,
            },
            "invalid spell origin"
        );
        for projectile in &self.projectiles {
            ensure!(
                projectile
                    .origin_offset
                    .iter()
                    .all(|value| value.is_finite())
                    && match projectile.launch {
                        SpellLaunch::Live => true,
                        SpellLaunch::Captured(offset) | SpellLaunch::AtHeight(offset) =>
                            offset.is_finite(),
                        SpellLaunch::CasterAbove {
                            center_height_scale,
                            height_offset,
                        } => center_height_scale.is_finite() && height_offset.is_finite(),
                        SpellLaunch::ForwardCone {
                            minimum_dot,
                            vertical_limit,
                        } =>
                            (0. ..1.).contains(&minimum_dot) && (0. ..1.).contains(&vertical_limit),
                    },
                "invalid spell projectile placement"
            );
            projectile.definition.validate_independent_launch()?;
        }
        ensure!(
            self.effects.iter().all(|effect| {
                let placement_valid = match effect.placement {
                    SpellEffectPlacement::Scene(offset) => {
                        offset.iter().all(|value| value.is_finite())
                    }
                    _ => true,
                };
                placement_valid && effect.captured_heading_offset.is_none_or(f32::is_finite)
            }),
            "invalid spell effect placement"
        );
        Ok(())
    }
}

#[derive(Clone)]
pub(crate) struct CastPoseTransition {
    pub parent: ActionId,
    pub action: crate::ActionKey,
    pub opening: Option<crate::MotionBinding>,
    pub release: Option<crate::AttackPose>,
    pub release_loop_start: f32,
    pub at: u16,
}

impl CastPoseTransition {
    fn owns(&self, battle: &Battle, actor: ActorId) -> bool {
        battle.actors[actor.index()].available()
            && battle.sequence(&self.parent).is_some_and(|sequence| {
                sequence.actor == actor
                    && sequence.action == self.action
                    && matches!(
                        &sequence.execution,
                        crate::action::Execution::Attack(_)
                            | crate::action::Execution::Casting(_)
                            | crate::action::Execution::Recovering { .. }
                    )
            })
    }
}

#[derive(Default, Clone)]
pub(crate) enum TransferPhase {
    #[default]
    Rising,
    Falling,
    Complete,
}

#[derive(Clone)]
pub(crate) struct SceneAction {
    pub key: crate::ActionKey,
    /// A parent with its own scene pose already handles release feedback.
    pub emit_release: bool,
}

/// A released spell owns its targeting and clock independently of the caster.
#[derive(Clone)]
pub(crate) struct Volley {
    pub definition: Arc<PreparedSpell>,
    pub actor: ActorId,
    pub target: ActorId,
    /// Ally selected at dispatch, retained independently of the spell's primary aim.
    pub(crate) recovery_target: ActorId,
    /// Positive resurrection pulses can keep healing the fallen scene target after revival.
    scene_target_was_fallen: bool,
    /// Aim captured during the caster's visit, before later actors move.
    pub projectile_target: [f32; 3],
    pub slot: SpellSlot,
    pub age: u32,
    pub origin: Option<[f32; 3]>,
    pub effect_origin: Option<[f32; 3]>,
    pub effect_positions: Vec<(u16, [f32; 3])>,
    pub heading: f32,
    pub emitted: usize,
    pub summon: Option<crate::summon::ActiveSummon>,
    pub recipient: Option<ActorId>,
    pub cast_pose: Option<CastPoseTransition>,
    /// Stored scenes can still name their action after the parent finishes.
    pub scene_action: Option<SceneAction>,
    pub transfer_phase: TransferPhase,
}

fn resolve_recipient(
    battle: &Battle,
    selected: ActorId,
    side: crate::Side,
    accepts: impl Fn(&crate::Actor) -> bool,
) -> ActorId {
    let eligible = |actor: &crate::Actor| actor.side == side && accepts(actor);
    if eligible(&battle.actors[selected.index()]) {
        return selected;
    }
    battle
        .actors
        .iter()
        .enumerate()
        .filter(|(_, actor)| eligible(actor))
        .min_by_key(|(index, actor)| match side {
            crate::Side::Party => actor.control_slot.index(),
            crate::Side::Enemy => *index,
        })
        .map_or(selected, |(index, _)| ActorId(index as u8))
}

impl Volley {
    pub(crate) fn new(
        battle: &Battle,
        definition: Arc<PreparedSpell>,
        actor: ActorId,
        target: ActorId,
        slot: SpellSlot,
    ) -> Self {
        Self {
            definition,
            actor,
            target,
            scene_target_was_fallen: false,
            recovery_target: if battle.actors[target.index()].side
                == battle.actors[actor.index()].side
            {
                target
            } else {
                battle.runtime[actor.index()].support_target
            },
            projectile_target: battle.actor_start_centers[target.index()],
            slot,
            age: 0,
            origin: None,
            effect_origin: None,
            effect_positions: Vec::new(),
            heading: 0.,
            emitted: 0,
            summon: None,
            recipient: None,
            cast_pose: None,
            scene_action: None,
            transfer_phase: TransferPhase::default(),
        }
    }

    /// Capturing an opponent redirects the attack without displacing a scene's chosen ally.
    pub(crate) fn aim(&self) -> ActorId {
        self.recipient.unwrap_or(self.target)
    }

    fn emit_sounds(&self, origin: [f32; 3], cues: &mut Vec<Cue>) {
        for &(at, sound) in &self.definition.sounds {
            if self.age == u32::from(at) {
                cues.push(Cue::Sound {
                    actor: self.actor,
                    sound,
                    position: origin,
                    priority: 2,
                });
            }
        }
    }
    pub(crate) fn advancing_cast_pose(&self, battle: &Battle) -> Option<ActorId> {
        let pose = self.cast_pose.as_ref()?;
        (self.age > 0 && pose.owns(battle, self.actor)).then_some(self.actor)
    }

    pub(crate) fn transitioning(&self) -> bool {
        self.definition.transition_ticks != 0
            && self.age <= u32::from(self.definition.transition_ticks)
    }

    /// The volley owns the reservation even if the caster changes actions.
    /// Age is the next visit. Initialization precedes active tick zero.
    pub(crate) fn scene_owner(&self) -> Option<ActorId> {
        let reservation = self.definition.reservation?;
        let start = u32::from(self.definition.transition_ticks) + 2;
        (start..=start + u32::from(reservation.release_at))
            .contains(&self.age)
            .then_some(self.actor)
    }

    pub(crate) fn step(
        &mut self,
        battle: &mut Battle,
        id: ActionId,
        cues: &mut Vec<Cue>,
    ) -> Result<bool> {
        // The release owns this clock, but only the original cast owns its pose.
        // Age zero precedes consumption of the opening's model request.
        if self.age > 0
            && let Some(pose) = &self.cast_pose
        {
            let owned = pose.owns(battle, self.actor)
                && battle.models.as_ref().is_none_or(|models| {
                    models.definition(self.actor).is_some_and(|model| {
                        let expected = if self.age > u32::from(pose.at) || pose.at == 0 {
                            pose.release.map(|release| release.motion)
                        } else {
                            pose.opening
                        };
                        expected.is_none_or(|expected| {
                            model.resource == expected.model
                                && models
                                    .main_motion_observation(self.actor)
                                    .is_some_and(|motion| motion.clip == expected.clip)
                        })
                    })
                });
            if owned
                && self.age == u32::from(pose.at)
                && let Some(release) = pose.release
            {
                battle.request_pose(
                    self.actor,
                    Some(release.motion),
                    crate::Pose {
                        loop_start: pose.release_loop_start,
                        ..release.playback()
                    },
                );
            }
            if !owned || self.age > u32::from(self.definition.transition_ticks) {
                self.cast_pose = None;
            }
        }
        // A form portrait can precede the active phase or accompany a summon.
        let show_cutin = self.definition.cutin.as_ref().is_some_and(|cutin| {
            cutin.enemy_image.is_some()
                || battle.actors[self.actor.index()].side == crate::Side::Party
        });
        if show_cutin
            && let Some(cutin) = &self.definition.cutin
            && self.age == u32::from(cutin.at)
        {
            battle.request_timed_hold(cutin.hold_ticks, None);
            cues.push(Cue::Cutin {
                action: id,
                scene: cutin.scene,
                image: cutin.enemy_image.unwrap_or_default(),
                duration: cutin.duration,
            });
        }
        if let Some(definition) = &self.definition.summon {
            if self.summon.is_none() {
                self.summon = Some(crate::summon::ActiveSummon::begin(
                    definition,
                    battle,
                    self.actor,
                    &mut self.target,
                ));
                cues.push(Cue::EffectNotice {
                    actor: self.actor,
                    text: definition.title.clone(),
                    duration: self.definition.duration,
                });
                if let Some(tint) = self.definition.stage_tint {
                    cues.push(Cue::StageTint(tint));
                }
                if let (Some(request), Some(camera)) = (self.definition.camera, &mut battle.camera)
                {
                    camera.request_scene(request);
                }
            }
            self.summon.as_mut().unwrap().step(
                definition,
                battle,
                id,
                self.actor,
                self.target,
                self.age,
                cues,
            )?;
            if self.age >= u32::from(self.definition.duration) {
                let resources: std::collections::BTreeSet<_> = definition
                    .effects
                    .iter()
                    .map(|effect| effect.appearance.resource)
                    .collect();
                for resource in resources {
                    cues.push(Cue::ClearEffectBank {
                        actor: self.actor,
                        resource,
                    });
                }
                battle.discard_projectiles(id, cues);
                return Ok(true);
            }
            self.age += 1;
            return Ok(false);
        }
        if self.age == u32::from(self.definition.transition_ticks) + 1
            && let Some(scene) = &self.scene_action
            && scene.emit_release
        {
            cues.push(Cue::Casting {
                source: Some(id),
                actor: self.actor,
                action: scene.key,
                phase: crate::CastPhase::Released,
            });
        }
        if self.definition.origin.waits_for_scene()
            && self.age <= u32::from(self.definition.transition_ticks)
        {
            self.emit_sounds(
                match self.definition.origin {
                    SpellOrigin::SceneFixed { position } => position,
                    _ => self.projectile_target,
                },
                cues,
            );
            self.age += 1;
            return Ok(false);
        }
        if self.age == 0 && self.definition.origin.waits_for_target() {
            self.emit_sounds(self.projectile_target, cues);
            self.age = 1;
            return Ok(false);
        }
        let following = self.definition.origin == SpellOrigin::FollowingTarget;
        let origin = self.resolve_origin(battle, following);
        for &(at, sound) in &self.definition.voices {
            if self.age == u32::from(at) {
                cues.push(battle.voice_cue(
                    self.actor,
                    sound,
                    crate::VoicePriority::Action,
                    Some(id),
                ));
            }
        }
        if show_cutin && let Some(cutin) = &self.definition.cutin {
            if let Some((tick, text, duration)) = &cutin.reveal
                && self.age == u32::from(*tick)
            {
                cues.push(Cue::EffectNotice {
                    actor: self.actor,
                    text: text.clone(),
                    duration: *duration,
                });
            }
            if let Some((tick, duration)) = cutin.deferred_notice
                && self.age == u32::from(tick)
                && let Some(scene) = &self.scene_action
            {
                cues.push(Cue::Notice {
                    actor: self.actor,
                    action: scene.key,
                    duration,
                });
            }
        }
        let origin = self.advance_scene(battle, id, cues, origin)?;
        let frame = SpellFrame {
            origin,
            aim: self.aim(),
            has_recipient: !matches!(self.definition.policy,
                SpellPolicy::CaptureRecipient { at, .. } if self.age >= u32::from(at) && self.recipient.is_none()),
        };
        self.start_scene(battle, id, cues, frame, following);
        self.emit_effects(battle, id, cues, frame)?;
        self.launch_projectiles(battle, id, cues, frame)?;
        self.apply_recovery(battle, cues, frame)?;
        // Turning projectiles finish contacts before their independent scene retires them.
        let retired: Vec<_> = battle
            .projectiles
            .iter()
            .filter_map(|(&flight, projectile)| {
                (projectile.action == id
                    && projectile.definition.motion.turn.is_some()
                    && projectile.retiring)
                    .then_some(flight)
            })
            .collect();
        for flight in retired {
            battle.expire_projectile(flight, cues);
        }
        if self.age >= u32::from(self.definition.duration) {
            return Ok(true);
        }
        self.age += 1;
        Ok(false)
    }

    fn resolve_origin(&mut self, battle: &Battle, following: bool) -> [f32; 3] {
        if let Some(origin) = self.origin {
            return if following {
                battle.actors[self.aim().index()].effect_origin()
            } else {
                origin
            };
        }
        let target = &battle.actors[self.target.index()];
        let mut recovery =
            self.definition
                .targeted_recovery(&battle.actors, self.actor, self.target);
        let first = recovery.next();
        // Charge checks on arrival. Keep the chosen actor if any pulse accepts
        // them. Otherwise the first pulse chooses a fallback.
        let fallback = if matches!(self.definition.policy, SpellPolicy::TransferRecovery { .. })
            || recovery.any(|pulse| pulse.accepts_scene_target(target))
        {
            self.target
        } else {
            resolve_recipient(battle, self.target, target.side, |actor| {
                first.map_or_else(
                    || actor.available(),
                    |pulse| pulse.accepts_scene_target(actor),
                )
            })
        };
        if self.target != fallback {
            self.target = fallback;
            self.projectile_target = battle.actor_start_centers[fallback.index()];
        }

        self.heading = battle.actors[self.actor.index()].heading;
        let actor = &battle.actors[self.actor.index()];
        let target = &battle.actors[self.target.index()];
        match self.definition.origin {
            SpellOrigin::Caster | SpellOrigin::SceneCasterCenter => actor.effect_origin(),
            SpellOrigin::CasterRoot | SpellOrigin::SceneCasterRoot => actor.position,
            SpellOrigin::GroundAtRelease { toward_caster }
            | SpellOrigin::SceneGround { toward_caster } => {
                let mut point = [target.position[0], 0., target.position[2]];
                let direction = [
                    actor.position[0] - point[0],
                    0.,
                    actor.position[2] - point[2],
                ];
                let distance = crate::distance::length(direction);
                if distance >= 0.5 {
                    for axis in [0, 2] {
                        point[axis] += direction[axis] / distance * toward_caster;
                    }
                }
                point
            }
            SpellOrigin::SceneTarget { minimum_height } => {
                let mut point = target.effect_origin();
                point[1] = point[1].max(minimum_height);
                point
            }
            SpellOrigin::SceneTargetRoot => target.position,
            SpellOrigin::SceneAboveTarget => {
                let mut point = target.position;
                point[1] += 2. * target.effect_origin()[1];
                point
            }
            SpellOrigin::SceneCasterAhead { distance, height } => {
                let point = actor.effect_origin();
                let (sin, cos) = actor.heading.to_radians().sin_cos();
                [point[0] + sin * distance, height, point[2] + cos * distance]
            }
            SpellOrigin::SceneCasterRing {
                distance,
                minimum_height,
            } => {
                let point = actor.effect_origin();
                let (sin, cos) = actor.heading.to_radians().sin_cos();
                [
                    point[0] + sin * distance,
                    point[1].max(minimum_height),
                    point[2] + cos * distance,
                ]
            }
            SpellOrigin::FixedAtRelease { position } | SpellOrigin::SceneFixed { position } => {
                position
            }
            SpellOrigin::SceneTargetPlane {
                height,
                toward_caster,
                body_center,
            } => {
                let point = if body_center {
                    target.effect_origin()
                } else {
                    target.position
                };
                let delta = [actor.position[0] - point[0], actor.position[2] - point[2]];
                let distance = delta[0].hypot(delta[1]);
                let nudge = if distance >= 0.5 {
                    toward_caster / distance
                } else {
                    0.
                };
                [
                    point[0] + delta[0] * nudge,
                    height,
                    point[2] + delta[1] * nudge,
                ]
            }
            SpellOrigin::Target | SpellOrigin::FollowingTarget => target.effect_origin(),
            SpellOrigin::TargetGround => [target.position[0], 0., target.position[2]],
        }
    }

    fn advance_scene(
        &mut self,
        battle: &mut Battle,
        id: ActionId,
        cues: &mut Vec<Cue>,
        mut origin: [f32; 3],
    ) -> Result<[f32; 3]> {
        // Visual emitters visit the captured anchor before scene movement.
        self.effect_origin = Some(origin);
        match self.definition.policy {
            SpellPolicy::CasterPose { at, pose, lift } => {
                if self.age == u32::from(at)
                    && let Some(pose) = pose
                {
                    battle.request_pose(self.actor, Some(pose.motion), pose.playback());
                }
                if let Some(lift) = lift {
                    let rise_ticks = lift.rise_until - at;
                    let landing = u32::from(lift.fall_at) + u32::from(rise_ticks);
                    if (u32::from(at)..=landing).contains(&self.age) {
                        let movement = &mut battle.actors[self.actor.index()].movement;
                        let speed = lift.height / f32::from(rise_ticks);
                        movement.gravity = if self.age == landing && !movement.flying {
                            crate::movement::GRAVITY
                        } else {
                            0.
                        };
                        movement.vertical = if self.age < u32::from(lift.rise_until) {
                            speed
                        } else if self.age >= u32::from(lift.fall_at) && self.age < landing {
                            -speed
                        } else {
                            0.
                        };
                        if self.age < landing
                            && let Some(models) = &mut battle.models
                        {
                            // The next actor visit precedes the scene's next update.
                            models.preserve_pose_through(self.actor, battle.update + 2);
                        }
                    }
                }
            }
            SpellPolicy::TransferRecovery {
                appearance,
                apex,
                speed,
                benefit,
            } if self.age > 0 && !matches!(self.transfer_phase, TransferPhase::Complete) => {
                let target = &battle.actors[self.target.index()];
                let arrived = match self.transfer_phase {
                    TransferPhase::Rising => {
                        origin[1] += speed;
                        if origin[1] >= apex {
                            self.transfer_phase = TransferPhase::Falling;
                        }
                        false
                    }
                    TransferPhase::Falling => {
                        origin = [target.position[0], origin[1] - speed, target.position[2]];
                        (origin[1] - target.position[1]).abs() <= speed
                    }
                    TransferPhase::Complete => unreachable!(),
                };
                cues.push(Cue::DeferredEffect(crate::EffectRequest {
                    owner: self.actor,
                    target: self.target,
                    appearance,
                    origin,
                    heading: battle.actors[self.actor.index()].heading,
                    follow: None,
                    scale: 1.,
                    tint: Default::default(),
                }));
                if arrived && benefit.accepts(target) {
                    self.transfer_phase = TransferPhase::Complete;
                    SpellBenefit::apply_all(&[benefit], battle, self.actor, self.target, cues)?;
                }
            }
            SpellPolicy::TrackGround { start, end, speed }
                if (u32::from(start)..u32::from(end)).contains(&self.age) =>
            {
                let target = battle.actors[self.target.index()].position;
                let delta = [target[0] - origin[0], target[2] - origin[2]];
                let distance = delta[0].hypot(delta[1]);
                if distance >= 0.5 {
                    let delta = [delta[0] / distance * speed, 0., delta[1] / distance * speed];
                    for (coordinate, delta) in origin.iter_mut().zip(delta) {
                        *coordinate += delta;
                    }
                    for projectile in battle.projectiles.values_mut().filter(|p| p.action == id) {
                        for (coordinate, delta) in projectile.frame.position.iter_mut().zip(delta) {
                            *coordinate += delta;
                        }
                    }
                }
            }
            SpellPolicy::CaptureRecipient { at, radius } if self.age == u32::from(at) => {
                let side = battle.actors[self.actor.index()].side;
                self.recipient = battle
                    .actors
                    .iter()
                    .position(|actor| {
                        actor.side != side && in_recovery_area(actor, origin, radius, false)
                    })
                    .map(|index| ActorId(index as u8));
                if let Some(target) = self.recipient
                    && self.target != target
                {
                    self.projectile_target = battle.actor_start_centers[target.index()];
                }
            }
            _ => {}
        }
        self.origin = Some(origin);
        Ok(origin)
    }

    fn start_scene(
        &self,
        battle: &mut Battle,
        id: ActionId,
        cues: &mut Vec<Cue>,
        frame: SpellFrame,
        following: bool,
    ) {
        let SpellFrame { origin, aim, .. } = frame;
        if self.age == u32::from(self.definition.transition_ticks) + 1 {
            if let Some(protection) = self.definition.caster_protection {
                use resonance_content::battle_scene::CasterProtection;
                let current = &mut battle.actors[self.actor.index()].reaction.protection;
                match protection {
                    CasterProtection::Armor(ticks) => current.armor(ticks.into()),
                    CasterProtection::Transition(ticks) => current.protect_transition(ticks.into()),
                }
            }
            if let Some(reservation) = self.definition.reservation {
                battle.enter_scene(self.actor, reservation.party_protection);
            }
            if let Some(tint) = self.definition.stage_tint {
                cues.push(Cue::StageTint(tint));
            }
            if let (Some(request), Some(camera)) = (self.definition.camera, &mut battle.camera) {
                camera.request_scene(request);
            }
        }
        for &(at, startup) in &self.definition.startup {
            if self.age != u32::from(at) {
                continue;
            }
            let actor = &battle.actors[self.actor.index()];
            let request = crate::EffectRequest {
                owner: self.actor,
                target: aim,
                appearance: match startup {
                    SpellStartup::Effect(effect) | SpellStartup::DeferredEffect(effect) => effect,
                    SpellStartup::AllyRing { effects, .. } => effects[0],
                },
                origin,
                heading: actor.heading,
                follow: if matches!(self.definition.policy, SpellPolicy::TrackGround { .. }) {
                    Some(crate::EffectFollow::Spell(id))
                } else {
                    following.then_some(crate::EffectFollow::Center(aim))
                },
                scale: if self.definition.transition_ticks > 0 {
                    1.
                } else {
                    actor.effect_scale
                },
                tint: Default::default(),
            };
            match startup {
                SpellStartup::Effect(_) => cues.push(Cue::Effect(request)),
                SpellStartup::DeferredEffect(_) => cues.push(Cue::DeferredEffect(request)),
                SpellStartup::AllyRing {
                    effects,
                    first_heading,
                    heading_step,
                } => {
                    let count = battle
                        .actors
                        .iter()
                        .filter(|other| {
                            other.side == actor.side
                                && other.availability != crate::ActorAvailability::Absent
                        })
                        .count();
                    // Enemy groups can outnumber the ring models. The recovery
                    // pulse selects its own recipients independently of the art.
                    for (slot, appearance) in effects.into_iter().take(count).enumerate() {
                        cues.push(Cue::DeferredEffect(crate::EffectRequest {
                            appearance,
                            origin: [0.; 3],
                            heading: actor.heading + first_heading + slot as f32 * heading_step,
                            scale: 1.,
                            ..request.clone()
                        }));
                    }
                }
            }
        }
    }
    fn emit_effects(
        &mut self,
        battle: &mut Battle,
        id: ActionId,
        cues: &mut Vec<Cue>,
        frame: SpellFrame,
    ) -> Result<()> {
        let SpellFrame {
            origin,
            aim,
            has_recipient,
        } = frame;
        self.emit_sounds(origin, cues);
        self.effect_positions.clear();
        for (index, path) in self.definition.effect_paths.iter().enumerate() {
            let Some(age) = self.age.checked_sub(u32::from(path.at)) else {
                continue;
            };
            let Some(&offset) = path.positions.get(age as usize) else {
                continue;
            };
            let position = self.placed(origin, offset);
            self.effect_positions.push((index as u16, position));
            if age == 0 {
                cues.push(Cue::DeferredEffect(crate::EffectRequest {
                    owner: self.actor,
                    target: aim,
                    appearance: path.appearance,
                    origin: position,
                    heading: self.heading,
                    follow: Some(crate::EffectFollow::SpellPath {
                        action: id,
                        path: index as u16,
                    }),
                    scale: 1.,
                    tint: Default::default(),
                }));
            }
        }
        for effect in &self.definition.effects {
            if self.age == u32::from(effect.at) && has_recipient {
                let mut emit = |target, position, heading, follow| {
                    let request = crate::EffectRequest {
                        owner: self.actor,
                        target,
                        appearance: effect.appearance,
                        origin: position,
                        heading,
                        follow,
                        scale: match effect.placement {
                            SpellEffectPlacement::CasterRoot
                            | SpellEffectPlacement::RecipientCenter => {
                                battle.actors[target.index()].effect_scale
                            }
                            _ => 1.,
                        },
                        tint: Default::default(),
                    };
                    cues.push(if effect.deferred {
                        Cue::DeferredEffect(request)
                    } else {
                        Cue::Effect(request)
                    })
                };
                let mut emit_center = |target: ActorId| {
                    let actor = &battle.actors[target.index()];
                    emit(
                        target,
                        actor.effect_origin(),
                        actor.heading,
                        Some(crate::EffectFollow::Center(target)),
                    );
                };
                match effect.placement {
                    SpellEffectPlacement::Scene(offset) => {
                        let heading = if matches!(
                            self.definition.policy,
                            SpellPolicy::CaptureRecipient { .. }
                        ) {
                            battle.actors[aim.index()].heading
                        } else {
                            effect
                                .captured_heading_offset
                                .map_or(0., |offset| self.heading + offset)
                        };
                        emit(aim, self.placed(origin, offset), heading, None);
                    }
                    SpellEffectPlacement::CasterRoot => {
                        let actor = &battle.actors[self.actor.index()];
                        emit(self.actor, actor.position, actor.heading, None);
                    }
                    SpellEffectPlacement::RecipientCenter => {
                        let actor = &battle.actors[aim.index()];
                        emit(aim, actor.effect_origin(), actor.heading, None);
                    }
                    SpellEffectPlacement::CasterGround => {
                        let actor = &battle.actors[self.actor.index()];
                        emit(
                            self.actor,
                            [actor.position[0], 0., actor.position[2]],
                            actor.heading,
                            None,
                        );
                    }
                    SpellEffectPlacement::CasterCenter => emit_center(self.actor),
                    SpellEffectPlacement::TargetCenter => emit_center(aim),
                    SpellEffectPlacement::EnemyCenters => {
                        let side = battle.actors[self.actor.index()].side;
                        for (index, actor) in battle.actors.iter().enumerate() {
                            if actor.side != side && actor.available() {
                                emit_center(ActorId::from_index(index)?);
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn launch_projectiles(
        &mut self,
        battle: &mut Battle,
        id: ActionId,
        cues: &mut Vec<Cue>,
        frame: SpellFrame,
    ) -> Result<()> {
        let SpellFrame {
            origin,
            aim,
            has_recipient,
        } = frame;
        // A scene can play a caster cue when it creates a contact, one tick
        // before that projectile receives its first update.
        if has_recipient && let Some((sound, priority)) = self.definition.contact_sound {
            for _ in self.definition.projectiles[self.emitted..]
                .iter()
                .skip_while(|shot| u32::from(shot.at) <= self.age)
                .take_while(|shot| u32::from(shot.at) == self.age + 1)
            {
                cues.push(Cue::Sound {
                    actor: self.actor,
                    sound,
                    priority,
                    position: battle.actors[self.actor.index()].position,
                });
            }
        }
        while let Some(projectile) = self.definition.projectiles.get(self.emitted)
            && self.age >= u32::from(projectile.at)
        {
            self.emitted += 1;
            if !has_recipient {
                continue;
            }
            let anchor = match projectile.launch {
                SpellLaunch::CasterAbove {
                    center_height_scale,
                    height_offset,
                } => {
                    let actor = &battle.actors[self.actor.index()];
                    let mut point = actor.position;
                    point[1] += actor.body.center_offset[1] * center_height_scale + height_offset;
                    point
                }
                _ => origin,
            };
            let position = self.placed(anchor, projectile.origin_offset);
            let live_heading = battle.actors[self.actor.index()].heading;
            let heading = match projectile.launch {
                SpellLaunch::Captured(offset) => self.heading + offset,
                _ => live_heading,
            };
            let direction = match projectile.launch {
                SpellLaunch::ForwardCone {
                    minimum_dot,
                    vertical_limit,
                } => Some(cone_direction(
                    position,
                    self.projectile_target,
                    live_heading,
                    minimum_dot,
                    vertical_limit,
                )),
                _ => None,
            };
            battle.emit_aimed(
                Arc::clone(&projectile.definition),
                id,
                self.actor,
                aim,
                position,
                heading,
                match projectile.launch {
                    SpellLaunch::AtHeight(height) => Some([origin[0], height, origin[2]]),
                    _ => Some(self.projectile_target),
                },
                direction,
            )?;
            if let Some(sound) = self.definition.sound {
                cues.push(Cue::Sound {
                    actor: self.actor,
                    sound,
                    position: origin,
                    priority: 2,
                });
            }
        }
        Ok(())
    }

    fn apply_recovery(
        &mut self,
        battle: &mut Battle,
        cues: &mut Vec<Cue>,
        frame: SpellFrame,
    ) -> Result<()> {
        let SpellFrame {
            origin,
            aim,
            has_recipient,
        } = frame;
        let actor = &mut battle.actors[self.actor.index()];
        if self.definition.defeat_caster_at.map(u32::from) == Some(self.age)
            && (actor.available() || actor.is_petrified())
        {
            let amount = actor.hp;
            actor.hp = 0;
            cues.push(Cue::IncidentalDamage {
                actor: self.actor,
                amount,
            });
            battle.enter_death(self.actor, cues);
        }
        self.scene_target_was_fallen |=
            battle.actors[self.target.index()].availability == crate::ActorAvailability::Dead;
        for recovery in self.definition.recovery.iter().filter(|pulse| {
            (u32::from(pulse.at)..u32::from(pulse.at) + u32::from(pulse.duration))
                .contains(&self.age)
        }) {
            let side = battle.actors[self.actor.index()].side;
            let resurrection = recovery.resurrection();
            let recipient = match recovery.targets {
                RecoveryTargets::Target => {
                    resolve_recipient(battle, self.recovery_target, side, |actor| {
                        recovery.accepts(actor)
                    })
                }
                RecoveryTargets::OpponentTarget if !has_recipient => continue,
                RecoveryTargets::OpponentTarget => aim,
                _ => self.target,
            };
            let targets: Vec<_> = battle
                .actors
                .iter()
                .enumerate()
                .filter_map(|(index, actor)| {
                    if (actor.side == side) != recovery.allied() {
                        return None;
                    }
                    let id = ActorId(index as u8);
                    let selected = recovery.covers(self.actor, recipient, origin, id, actor);
                    // A scene can restore more HP after its chosen ally stands up.
                    let revived = recovery.targets == RecoveryTargets::SceneTarget
                        && self.scene_target_was_fallen
                        && resurrection.is_some_and(|percent| percent > 0)
                        && actor.available();
                    (selected && (revived || recovery.accepts(actor))).then_some(id)
                })
                .collect();
            for target in targets {
                let flash = recovery
                    .flash
                    .filter(|_| match recovery.benefits.as_slice() {
                        [Recovery(Benefit::Stat { condition, .. })] => {
                            !battle.actors[target.index()].conditions.rejects(*condition)
                        }
                        _ => true,
                    });
                let already_alive =
                    resurrection.is_some() && battle.actors[target.index()].available();
                SpellBenefit::apply_all(&recovery.benefits, battle, self.actor, target, cues)?;
                // Recover and Dispel also request a response on self. Direct
                // healing and party-wide heals skip the caster.
                if self.definition.aid_response
                    && side == crate::Side::Party
                    && (target != self.actor
                        || recovery
                            .benefits
                            .first()
                            .is_some_and(|benefit| benefit.cure().is_some()))
                {
                    cues.push(Cue::AidReceived { actor: target });
                }
                if let Some(color) = flash {
                    cues.push(Cue::DeferredFlash {
                        actor: target,
                        color,
                        fade_first: false,
                    });
                }
                let Some((appearance, tint)) = recovery.effect.filter(|_| !already_alive) else {
                    continue;
                };
                let actor = &battle.actors[target.index()];
                let mut request = crate::EffectRequest {
                    owner: self.actor,
                    target,
                    appearance,
                    origin: actor.effect_origin(),
                    heading: actor.heading,
                    follow: Some(crate::EffectFollow::Center(target)),
                    scale: 1.,
                    tint,
                };
                match recovery.effect_placement {
                    RecoveryEffectPlacement::RecipientCenter => {
                        request.owner = target;
                        request.scale = actor.effect_scale;
                        if recovery.targets != RecoveryTargets::LivingAllies {
                            request.heading = 0.;
                        }
                    }
                    RecoveryEffectPlacement::RecipientRoot => {
                        request.owner = target;
                        request.origin = actor.position;
                        request.follow = Some(crate::EffectFollow::Actor(target));
                    }
                    RecoveryEffectPlacement::CasterFacingCenter => {
                        request.heading = battle.actors[self.actor.index()].heading;
                    }
                    RecoveryEffectPlacement::RecipientFacingCenter => {
                        request.scale = actor.effect_scale
                    }
                    RecoveryEffectPlacement::RecipientFacingCenterUnscaled => {}
                }
                cues.push(if resurrection.is_some() {
                    Cue::AfterParticlesEffect(request)
                } else {
                    Cue::DeferredEffect(request)
                });
            }
        }
        Ok(())
    }

    fn placed(&self, anchor: [f32; 3], offset: [f32; 3]) -> [f32; 3] {
        let offset = crate::geometry::rotate(offset, self.heading);
        std::array::from_fn(|axis| anchor[axis] + offset[axis])
    }
}

#[derive(Clone, Copy)]
struct SpellFrame {
    origin: [f32; 3],
    aim: ActorId,
    has_recipient: bool,
}

impl Battle {
    /// Resident volleys do not allocate the side's shared stored-scene slot.
    /// A released scene retains that slot until its independent volley retires.
    pub(crate) fn spell_scene_active(&self, side: crate::Side) -> bool {
        self.summon_entry.active()
            || self.volleys.values().any(|volley| {
                self.actors[volley.actor.index()].side == side
                    && (volley.definition.transition_ticks != 0
                        || volley.definition.summon.is_some())
            })
    }

    pub(crate) fn spell_active(&self, actor: ActorId, slot: SpellSlot) -> bool {
        self.volleys
            .values()
            .any(|volley| volley.actor == actor && volley.slot == slot)
    }

    /// Release work is independent of the caster's current actor action.
    pub(crate) fn release_volley(
        &mut self,
        definition: Arc<PreparedSpell>,
        actor: ActorId,
        target: ActorId,
        slot: SpellSlot,
        parent: Option<ActionId>,
        cues: &mut Vec<Cue>,
    ) -> Result<Option<ActionId>> {
        if self.spell_active(actor, slot) {
            return Ok(None);
        }
        if definition.transition_ticks != 0 {
            self.finisher_ready_at = self.update + 2;
        }
        let volley = Volley::new(self, definition, actor, target, slot);
        let id = self.allocate_action_id()?;
        #[cfg(any(test, feature = "test-support"))]
        if let Some(inputs) = &mut self.random_inputs {
            inputs.released(actor, parent, id);
        }
        self.volleys.insert(id, volley);
        cues.push(Cue::Released {
            action: id,
            parent,
            actor,
            slot,
        });
        Ok(Some(id))
    }
}

#[cfg(test)]
mod advanced_tests;
