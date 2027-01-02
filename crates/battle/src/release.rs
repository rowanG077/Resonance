//! Released volleys retain their origin; projectiles own their flight.
use crate::action::{at_tick, due, finite, nonnegative, positive, scheduled};
use crate::attack::PlayPose;
use crate::conditions::{AilmentRoll, Buff, Condition, ConditionLabel, Cure};
use crate::prelude::*;
use crate::{ActorAvailability, CastPhase, EffectFollow, EffectRequest};
use crate::{EffectAppearance, ProjectileDefinition, SpellSlot};
#[cfg(test)]
use resonance_content::battle_scene::DistanceRecovery;

state_record! {
    #[derive(Debug, Clone)]
    pub struct PreparedSpell {
        pub fn new(origin: SpellOrigin, duration: u16) -> Self {}

        /// Shared by ordinary casts and releases without a casting action.
        pub element: Option<crate::Element>,
        pub sounds: Vec<(u16, Sound)>,
        pub voices: Vec<(u16, Sound)>,
        pub summon: Option<Arc<crate::PreparedSummon>>,
        pub policy: SpellPolicy,
        /// Pattern rotation shared by all shots using the retained scene heading.
        pub heading_offset: f32,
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
        pub origin: SpellOrigin = origin,
        /// Opening scene transition holds gameplay while its framing and feedback advance.
        pub transition_ticks: u16,
        pub caster_protection: Option<resonance_content::battle_scene::CasterProtection>,
        pub reservation: Option<resonance_content::battle_scene::SpellReservation>,
        /// Starts when the stored scene initializes after its opening transition.
        pub stage_tint: Option<StageTint>,
        pub camera: Option<SpellCamera>,
        /// Retain the spell slot until this tick, including artwork after its last hit.
        pub duration: u16 = duration,
        /// Emitters and recovery rings scheduled for the same tick run in insertion order.
        pub startup: Vec<(u16, SpellStartup)>,
        pub sound: Option<Sound>,
        pub contact_sound: Option<(Sound, u8)>,
    }
}

state_record! {
    /// A contact's placement is relative to the retained scene origin and heading.
    #[derive(Debug, Clone)]
    pub struct SpellProjectile {
        pub fn new(at: u16, definition: Arc<ProjectileDefinition>) -> Self {}
        pub at: u16 = at,
        pub definition: Arc<ProjectileDefinition> = definition,
        pub origin_offset: [f32; 3],
        pub launch: SpellLaunch,
    }
}

pub use resonance_content::battle_scene::{CasterLift as SpellLift, PatternAim as SpellLaunch};
pub type SpellPolicy =
    resonance_content::battle_scene::PatternPolicy<Option<crate::AttackPose>, EffectAppearance>;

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

pub type SpellEffect = resonance_content::battle_scene::PatternEffect<EffectAppearance, u16>;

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
pub use resonance_content::battle_scene::{
    RecoveryBenefit, RecoveryEffectPlacement, RecoveryTargets,
};

#[derive(Debug, Clone)]
pub struct SpellRecovery {
    pub at: u16,
    /// Number of consecutive updates during which recipients are reconsidered.
    pub duration: u16,
    pub benefits: Vec<Benefit>,
    pub targets: RecoveryTargets,
    pub effect: Option<(EffectAppearance, crate::effect::EffectTint)>,
    pub effect_placement: RecoveryEffectPlacement,
    pub flash: Option<[u8; 3]>,
}

pub(crate) fn in_recovery_area(
    actor: &Actor,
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
        actor: &Actor,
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
            Benefit::Resurrect { percent } => Some(*percent),
            _ => None,
        })
    }

    pub(crate) fn accepts(&self, actor: &Actor) -> bool {
        // Adding a buff must not redirect a resurrection to a living ally.
        if let Some(percent) = self.resurrection() {
            return Benefit::Resurrect { percent }.accepts(actor);
        }
        self.benefits.iter().any(|benefit| benefit.accepts(actor))
            && self.area_cure().is_none_or(|cure| {
                !actor.conditions.cure_targets(cure).is_empty()
                    || cure == Cure::All && actor.haste.remaining() > 0
            })
    }

    fn area_cure(&self) -> Option<Cure> {
        match (self.targets, self.benefits.as_slice()) {
            (RecoveryTargets::Area { .. }, [Benefit::Cure { scope }]) => Some(*scope),
            _ => None,
        }
    }

    fn accepts_scene_target(&self, actor: &Actor) -> bool {
        // A cure seeks an afflicted ally. Healing areas remain centered
        // on the selected position even when that ally has fallen.
        let area = matches!(
            self.targets,
            RecoveryTargets::Area { .. } | RecoveryTargets::OpponentArea { .. }
        );
        (area && self.area_cure().is_none()) || self.accepts(actor)
    }
}

pub(crate) trait BenefitExt {
    fn accepts(self, actor: &Actor) -> bool;
}

impl BenefitExt for Benefit {
    fn accepts(self, actor: &Actor) -> bool {
        let fallen = actor.hp <= 0 && actor.availability == ActorAvailability::Dead;
        if matches!(self, Benefit::Resurrect { .. }) {
            return fallen;
        }
        if fallen
            && matches!(
                self,
                Benefit::Restore { .. } | Benefit::Revive { .. } | Benefit::ReviveByDistance(_)
            )
        {
            return true;
        }
        actor.available()
            || (actor.hp > 0
                && actor.is_petrified()
                && matches!(self, Benefit::Cure { scope } if scope.thaws_petrify()))
    }
}

/// Choose the recipient once. A heal can precede a cure of Weak or Petrify.
fn apply_benefits(
    benefits: &[Benefit],
    battle: &mut Battle,
    caster: ActorId,
    target: ActorId,
) -> Result<()> {
    let mut group_label = false;
    let distance = |battle: &Battle| {
        let from = battle.actors[caster].position;
        let to = battle.actors[target].position;
        (to[0] - from[0]).hypot(to[2] - from[2])
    };
    // A captured recipient may stand up before the delayed HP pulse.
    let revive = |battle: &mut Battle, hp: Option<i16>| {
        if battle.actors[target].availability == ActorAvailability::Dead {
            battle.enter_revival(target);
        }
        hp.map_or(Ok(()), |percent| {
            battle.recover_vitals(target, percent, false, true)
        })
    };
    let prolong = battle.actors[caster].has_ex(Ex::Prolong);
    for &benefit in benefits {
        let actor = &mut battle.actors[target];
        match benefit {
            Benefit::Grant { buff } => battle.cues.extend(actor.buff_cue(target, buff, prolong)),
            Benefit::Cure { scope } => battle.apply_cure(target, scope),
            Benefit::Revive { .. } if actor.available() => {
                battle
                    .cues
                    .extend(actor.buff_cue(target, Buff::Revive, prolong));
            }
            Benefit::Stop { duration: ticks } => {
                actor.time_stop = actor.time_stop.max(ticks);
            }
            Benefit::Scan { location } => {
                if actor.side == Side::Enemy {
                    battle.reveal_enemy(target, location);
                }
            }
            Benefit::Hp { percent, lucky } => battle.recover(target, i16::from(percent), lucky)?,
            Benefit::Haste { percent, updates } => {
                battle.set_haste(target, crate::ActionRate::new(percent, updates))
            }
            Benefit::HpByDistance {
                percent,
                distance_step,
                penalty_per_step,
                maximum_penalty,
            } => {
                let distance = distance(battle);
                let steps = (distance / f32::from(distance_step)) as u32;
                let penalty = steps
                    .saturating_mul(u32::from(penalty_per_step))
                    .min(u32::from(maximum_penalty)) as u8;
                let hp = i16::from(percent.saturating_sub(penalty));
                battle.recover(target, hp, true)?;
            }
            Benefit::Tp { amount } => {
                battle.cues.push(actor.recover_flat(
                    target,
                    crate::RecoveryKind::Tp,
                    amount.into(),
                    true,
                ));
            }
            Benefit::ReviveByDistance(rule) => {
                let steps = distance(battle) as i32 / i32::from(rule.distance_step);
                let amount = i32::from(rule.percent) - steps;
                let hp = if amount < i32::from(rule.threshold) {
                    rule.far_percent.into()
                } else {
                    amount as i16
                };
                revive(battle, Some(hp))?;
            }
            Benefit::Resurrect { percent }
            | Benefit::Restore { percent }
            | Benefit::Revive { fallen_hp: percent } => {
                revive(battle, (percent != 0).then_some(i16::from(percent)))?;
            }
            Benefit::Stat {
                condition,
                percent,
                duration,
            } => {
                if benefits.len() == 1 && actor.conditions.rejects(condition, actor.equipment.ex) {
                    continue;
                }
                actor.conditions.apply_stat(
                    condition,
                    i16::from(percent),
                    duration.map(u32::from),
                    actor.has_ex(Ex::Boost),
                    actor.equipment.ex,
                );
                if benefits.len() > 1 {
                    group_label = true;
                } else {
                    let kind = match condition {
                        Condition::LongChant => ConditionLabel::StatusDown,
                        Condition::ShortChant => ConditionLabel::SpeedUp,
                        _ => ConditionLabel::StatUp(condition),
                    };
                    battle.cues.push(actor.condition_label(target, kind));
                }
            }
            Benefit::DefenseDown {
                amount,
                chance,
                duration,
                tint,
            } => {
                use Condition::{DefenseDown, DefenseUp};
                match battle.roll_direct_ailment(target, DefenseDown, chance) {
                    AilmentRoll::Apply => {}
                    AilmentRoll::Miss => continue,
                    AilmentRoll::Resisted(kind) => {
                        battle
                            .cues
                            .push(battle.actors[target].condition_label(target, kind));
                        continue;
                    }
                }
                let actor = &mut battle.actors[target];
                let conditions = &mut actor.conditions;
                let cancels_buff = !conditions.rejects(DefenseDown, actor.equipment.ex)
                    && conditions.effective().contains(DefenseUp);
                let amount = conditions.magnitude(DefenseDown).min(amount);
                let applied = conditions.apply_stat(
                    DefenseDown,
                    amount,
                    duration.map(u32::from),
                    false,
                    actor.equipment.ex,
                );
                if applied {
                    battle
                        .cues
                        .push(actor.condition_label(target, ConditionLabel::StatusDown));
                } else if cancels_buff {
                    battle
                        .cues
                        .push(actor.condition_label(target, ConditionLabel::StatusCancel));
                }
                battle.model_requests.push(crate::ModelRequest::Tint {
                    actor: target,
                    color: tint,
                });
            }
        }
    }
    if group_label {
        battle
            .cues
            .push(battle.actors[target].condition_label(target, ConditionLabel::Applied));
    }
    Ok(())
}

pub use resonance_content::battle_scene::PatternOrigin as SpellOrigin;

impl PreparedSpell {
    pub(crate) fn begin_scene(&self, battle: &mut Battle) {
        if let Some(tint) = self.stage_tint {
            battle.cues.push(Cue::StageTint(tint));
        }
        if let (Some(request), Some(camera)) = (self.camera, &mut battle.camera) {
            camera.request_scene(request);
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
    pub(crate) fn recovery_center(&self, caster: &Actor, target: &Actor) -> [f32; 3] {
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
        actors: &'a [Actor],
        caster: ActorId,
        target: ActorId,
    ) -> impl Iterator<Item = &'a SpellRecovery> {
        let owner = &actors[caster];
        let recipient = &actors[target];
        let allied = owner.side == recipient.side;
        let center = self.recovery_center(owner, recipient);
        self.recovery.iter().filter(move |pulse| {
            pulse.allied() == allied && pulse.covers(caster, target, center, target, recipient)
        })
    }

    pub(crate) fn validate(&self) -> Result<()> {
        let end = self.duration;
        let transition = self.transition_ticks;
        let active = |at| at > transition && at < end;
        if let Some(reservation) = self.reservation {
            (transition > 0).require("spell reservation needs a stored scene")?;
            reservation.validate(end.saturating_sub(transition).saturating_sub(2))?;
        }
        let path_valid = |path: &SpellEffectPath| {
            active(path.at)
                && !path.positions.is_empty()
                && path.positions.len() <= usize::from(end - path.at)
                && path.positions.iter().copied().all(finite)
        };
        (u16::try_from(self.effect_paths.len()).is_ok()
            && self.effect_paths.iter().all(path_valid))
        .require("invalid spell effect path")?;
        self.policy
            .validate(self.origin, end, Some(transition))
            .context("invalid spell policy")?;
        if let Some(cutin) = &self.cutin {
            let form = matches!(cutin.scene, crate::ArteScene::Form { .. });
            let reveal = &cutin.reveal;
            (cutin.at < end
                && cutin.duration > 0
                && (form || active(cutin.at))
                && cutin.deferred_notice.is_none_or(|(tick, duration)| {
                    reveal.is_none() && active(tick) && duration > 0
                })
                && reveal.as_ref().is_none_or(|(tick, text, duration)| {
                    *duration > 0 && active(*tick) && !text.is_empty()
                }))
            .require("invalid spell portrait")?;
        }
        let ordinary = !self.projectiles.is_empty()
            || !self.effects.is_empty()
            || !self.effect_paths.is_empty()
            || !self.recovery.is_empty()
            || !self.startup.is_empty();
        if let Some(summon) = &self.summon {
            (!ordinary && transition == 0).require("summon duplicates ordinary spell release")?;
            summon.validate(end)?;
        }
        let first = self.origin.first_tick(transition);
        let stored = (transition > 0 || self.summon.is_some()) && transition < end;
        let valid_pulse = |pulse: &SpellRecovery| {
            let area = match pulse.targets {
                RecoveryTargets::Area { radius, .. }
                | RecoveryTargets::OpponentArea { radius, .. } => positive(radius),
                _ => true,
            };
            area && pulse.duration > 0
                && pulse
                    .at
                    .checked_add(pulse.duration - 1)
                    .is_some_and(|at| at <= end)
                && !pulse.benefits.is_empty()
                && pulse
                    .benefits
                    .iter()
                    .all(|benefit| benefit.invalid_reason().is_none())
        };
        let has_content = ordinary
            || !self.sounds.is_empty()
            || self.summon.is_some()
            || matches!(self.policy, SpellPolicy::TransferRecovery { .. });
        (has_content
            && transition <= end
            && scheduled(&self.projectiles, |shot| shot.at, first, end)
            && scheduled(&self.effects, |effect| effect.tick, first, end)
            && scheduled(&self.recovery, |pulse| pulse.at, first, end)
            && scheduled(&self.sounds, |(at, _)| *at, 0, end)
            && self
                .startup
                .iter()
                .all(|(at, _)| u32::from(*at) >= first && *at <= end)
            && self
                .defeat_caster_at
                .is_none_or(|at| self.recovery.iter().any(|pulse| pulse.at == at))
            && self.recovery.iter().all(valid_pulse)
            && self.voices.windows(2).all(|pair| pair[0].0 < pair[1].0)
            && self.voices.iter().all(|(at, _)| active(*at))
            && self
                .stage_tint
                .is_none_or(|tint| tint.duration > 0 && stored))
        .require("empty or invalid spell schedule")?;
        if let Some(camera) = self.camera {
            camera.bounds.validate()?;
            (camera.duration > 0 && stored).require("invalid stored scene camera duration")?;
        }
        for (_, startup) in &self.startup {
            if let SpellStartup::AllyRing {
                first_heading,
                heading_step,
                ..
            } = startup
            {
                finite([*first_heading, *heading_step]).require("invalid spell ring heading")?;
            }
        }
        use SpellOrigin::*;
        let valid = match self.origin {
            GroundAtRelease { toward_caster } | SceneGround { toward_caster } => {
                nonnegative(toward_caster)
            }
            SceneTarget { minimum_height } => minimum_height.is_finite(),
            SceneCasterAhead { distance, height }
            | SceneCasterRing {
                distance,
                minimum_height: height,
            }
            | SceneTargetPlane {
                height,
                toward_caster: distance,
                ..
            } => nonnegative(distance) && height.is_finite(),
            FixedAtRelease { position } | SceneFixed { position } => finite(position),
            _ => true,
        };
        valid.require("invalid spell origin")?;
        for shot in &self.projectiles {
            use SpellLaunch::*;
            let valid = match shot.launch {
                Live => true,
                Captured => self.heading_offset.is_finite(),
                AtHeight(offset) => offset.is_finite(),
                CasterAbove {
                    center_height_scale,
                    height_offset,
                } => finite([center_height_scale, height_offset]),
                ForwardCone {
                    minimum_dot,
                    vertical_limit,
                } => (0. ..1.).contains(&minimum_dot) && (0. ..1.).contains(&vertical_limit),
            };
            (finite(shot.origin_offset) && valid).require("invalid spell projectile placement")?;
            shot.definition.validate_independent_launch()?;
        }
        let valid_placement = |effect: &SpellEffect| {
            !matches!(effect.placement, SpellEffectPlacement::Scene(offset) if !finite(offset))
                && effect.heading_offset.is_none_or(f32::is_finite)
        };
        self.effects
            .iter()
            .all(valid_placement)
            .require("invalid spell effect placement")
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

state_record! {
    /// A released spell owns its targeting and clock independently of the caster.
    #[derive(Clone)]
    pub(crate) struct Volley {
        pub(crate) fn new(
            battle: &Battle,
            definition: Arc<PreparedSpell>,
            actor: ActorId,
            target: ActorId,
            slot: SpellSlot,
        ) -> Self {
            let allied = battle.actors[target].side == battle.actors[actor].side;
            let recovery_target = if allied {
                target
            } else {
                battle.runtime[actor].support_target
            };
        }

        /// Resolve the caster's fallback once, before the spell becomes independent.
        pub element: Option<crate::Element> = battle.actors[actor].spell_element(definition.element),
        pub definition: Arc<PreparedSpell> = definition,
        pub actor: ActorId = actor,
        pub target: ActorId = target,
        /// Ally selected at dispatch, retained independently of the spell's primary aim.
        pub(crate) recovery_target: ActorId = recovery_target,
        /// Positive resurrection pulses can keep healing the fallen scene target after revival.
        scene_target_was_fallen: bool,
        /// Aim captured during the caster's visit, before later actors move.
        pub projectile_target: [f32; 3] = battle.runtime[target].geometry.center,
        pub slot: SpellSlot = slot,
        pub age: u32,
        pub origin: Option<[f32; 3]>,
        pub effect_origin: Option<[f32; 3]>,
        pub effect_positions: Vec<(u16, [f32; 3])>,
        pub heading: f32,
        pub summon: Option<crate::summon::ActiveSummon>,
        pub recipient: Option<ActorId>,
        /// Only the parent may animate a gesture. Its immutable track is the
        /// source of the pose even when the volley outlives that parent.
        pub cast_pose: Option<(ActionId, crate::ActionKey)>,
        /// Stored scenes can still name their action after the parent finishes.
        pub scene_action: Option<SceneAction>,
        pub transfer_phase: TransferPhase,
    }
}

fn resolve_recipient(
    battle: &Battle,
    selected: ActorId,
    side: Side,
    accepts: impl Fn(&Actor) -> bool,
) -> ActorId {
    let eligible = |actor: &Actor| actor.side == side && accepts(actor);
    if eligible(&battle.actors[selected]) {
        return selected;
    }
    battle
        .actor_ids()
        .filter(|&id| eligible(&battle.actors[id]))
        .min_by_key(|&id| match side {
            Side::Party => battle.actors[id].control_slot.index(),
            Side::Enemy => id.index(),
        })
        .unwrap_or(selected)
}

impl Volley {
    /// Capturing an opponent redirects the attack without displacing a scene's chosen ally.
    pub(crate) fn aim(&self) -> ActorId {
        self.recipient.unwrap_or(self.target)
    }

    fn emit_sounds(&self, origin: [f32; 3], cues: &mut Vec<Cue>) {
        for &(_, sound) in at_tick(&self.definition.sounds, self.age, |row| row.0) {
            cues.push(Cue::sound(self.actor, sound, origin, 2));
        }
    }

    fn parent_pose(&self, battle: &Battle) -> Option<crate::CastReleasePose> {
        use crate::action::Execution::*;
        let (parent, key) = self.cast_pose?;
        let sequence = battle.runtime[self.actor].sequence(parent)?;
        if sequence.action != key
            || !battle.actors[self.actor].available()
            || matches!(sequence.execution, Complete | LeavingArena)
        {
            return None;
        }
        // Embedded martial releases keep their attack motion. Only a
        // casting parent can author a gesture on the transition clock.
        Some(match &sequence.definition {
            crate::ActionDefinition::Casting(cast) => cast.release_pose,
            _ => crate::CastReleasePose::Ordinary,
        })
    }

    pub(crate) fn advancing_cast_pose(&self, battle: &Battle) -> Option<ActorId> {
        (self.age > 0 && self.parent_pose(battle).is_some()).then_some(self.actor)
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

    pub(crate) fn step(&mut self, battle: &mut Battle, id: ActionId) -> Result<bool> {
        // The release owns this clock, but only the original cast owns its pose.
        // Age zero precedes consumption of the opening's model request.
        if self.age > 0 && self.cast_pose.is_some() {
            let owner = self.actor;
            let pose = self.parent_pose(battle).filter(|pose| {
                let models = &battle.models;
                if models.is_empty() {
                    return true;
                }
                let Some(model) = models.definition(owner) else {
                    return false;
                };
                pose.scene_pose(self.age - 1).is_none_or(|(_, motion, _)| {
                    model.resource == motion.model
                        && models
                            .main_motion_observation(owner)
                            .is_some_and(|current| current.clip == motion.clip)
                })
            });
            if let Some(pose) = pose {
                pose.play_scene(battle, owner, self.age);
            }
            if pose.is_none() || self.age > u32::from(self.definition.transition_ticks) {
                self.cast_pose = None;
            }
        }
        // A form portrait can precede the active phase or accompany a summon.
        let party = battle.actors[self.actor].side == Side::Party;
        let show_cutin = |cutin: &&SpellCutin| party || cutin.enemy_image.is_some();
        if let Some(cutin) = self.definition.cutin.as_ref().filter(show_cutin)
            && self.age == u32::from(cutin.at)
        {
            battle.cutin(
                id,
                cutin.scene,
                cutin.enemy_image.unwrap_or_default(),
                cutin.duration,
                cutin.hold_ticks,
            );
        }
        let complete = self.age >= u32::from(self.definition.duration);
        if self.definition.summon.is_some() {
            self.step_summon(battle, id, complete)?;
        } else {
            if self.age == u32::from(self.definition.transition_ticks) + 1
                && let Some(scene) = &self.scene_action
                && scene.emit_release
            {
                battle
                    .cues
                    .push(CastPhase::Released.cue(self.actor, scene.key, Some(id)));
            }
            let placement = self.definition.origin;
            if self.age < placement.first_tick(self.definition.transition_ticks) {
                self.emit_sounds(
                    match placement {
                        SpellOrigin::SceneFixed { position } => position,
                        _ => self.projectile_target,
                    },
                    &mut battle.cues,
                );
                self.age += 1;
                return Ok(false);
            }
            let following = placement == SpellOrigin::FollowingTarget;
            let origin = self.resolve_origin(battle, following);
            for &(_, sound) in at_tick(&self.definition.voices, self.age, |row| row.0) {
                battle.play_voice(
                    self.actor,
                    sound,
                    crate::VoicePriority::Action,
                    Some(id),
                    None,
                );
            }
            if let Some(cutin) = self.definition.cutin.as_ref().filter(show_cutin) {
                if let Some((tick, text, duration)) = &cutin.reveal
                    && self.age == u32::from(*tick)
                {
                    battle
                        .cues
                        .push(Cue::effect_notice(self.actor, text, *duration));
                }
                if let Some((tick, duration)) = cutin.deferred_notice
                    && self.age == u32::from(tick)
                    && let Some(scene) = &self.scene_action
                {
                    battle.cues.push(Cue::Notice {
                        actor: self.actor,
                        action: scene.key,
                        duration,
                    });
                }
            }
            let origin = self.advance_scene(battle, id, origin)?;
            let missed_capture = matches!(
                self.definition.policy,
                SpellPolicy::CaptureRecipient { at, .. }
                    if self.age >= u32::from(at) && self.recipient.is_none()
            );
            self.emit_scene(battle, id, origin, following, !missed_capture)?;
            self.apply_recovery(battle, origin, !missed_capture)?;
            // Turning projectiles finish contacts before their independent scene retires them.
            battle.discard_projectiles(|shot| {
                shot.action == id && shot.definition.motion.turn.is_some() && shot.retiring
            });
        }
        if !complete {
            self.age += 1;
        }
        Ok(complete)
    }

    fn resolve_origin(&mut self, battle: &Battle, following: bool) -> [f32; 3] {
        if let Some(origin) = self.origin {
            return if following {
                battle.actors[self.aim()].effect_origin()
            } else {
                origin
            };
        }
        let target = &battle.actors[self.target];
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
            self.projectile_target = battle.runtime[fallback].geometry.center;
        }

        let actor = &battle.actors[self.actor];
        let target = &battle.actors[self.target];
        self.heading = actor.heading;
        let ahead = |distance: f32, height| {
            let [x, _, z] = actor.effect_origin();
            let (sin, cos) = actor.heading.to_radians().sin_cos();
            [x + sin * distance, height, z + cos * distance]
        };
        match self.definition.origin {
            SpellOrigin::Caster | SpellOrigin::SceneCasterCenter => actor.effect_origin(),
            SpellOrigin::CasterRoot | SpellOrigin::SceneCasterRoot => actor.position,
            SpellOrigin::GroundAtRelease { toward_caster }
            | SpellOrigin::SceneGround { toward_caster } => {
                let mut point = target.audio_position();
                let direction = crate::distance::planar_delta(actor.position, point);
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
            SpellOrigin::SceneCasterAhead { distance, height } => ahead(distance, height),
            SpellOrigin::SceneCasterRing {
                distance,
                minimum_height,
            } => ahead(distance, actor.effect_origin()[1].max(minimum_height)),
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
            SpellOrigin::TargetGround => target.audio_position(),
        }
    }

    fn advance_scene(
        &mut self,
        battle: &mut Battle,
        id: ActionId,
        mut origin: [f32; 3],
    ) -> Result<[f32; 3]> {
        // Visual emitters visit the captured anchor before scene movement.
        self.effect_origin = Some(origin);
        match self.definition.policy {
            SpellPolicy::CasterPose {
                tick: at,
                gesture: pose,
                lift,
            } => {
                if self.age == u32::from(at)
                    && let Some(pose) = pose
                {
                    pose.play(battle, self.actor);
                }
                if let Some(lift) = lift {
                    let rise_ticks = lift.rise_until - at;
                    let landing = lift.landing(at);
                    if (u32::from(at)..=landing).contains(&self.age) {
                        let movement = &mut battle.actors[self.actor].movement;
                        let speed = lift.lift_height(at) / f32::from(rise_ticks);
                        movement.gravity = if self.age == landing && !movement.flying {
                            crate::movement::GRAVITY
                        } else {
                            0.
                        };
                        movement.vertical = if self.age < u32::from(lift.rise_until) {
                            speed
                        } else if self.age >= u32::from(lift.fall_tick) && self.age < landing {
                            -speed
                        } else {
                            0.
                        };
                        if self.age < landing {
                            // The next actor visit precedes the scene's next update.
                            battle
                                .models
                                .preserve_pose_through(self.actor, battle.update + 2);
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
                let target = &battle.actors[self.target];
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
                let heading = battle.actors[self.actor].heading;
                let request = appearance.at(self.actor, self.target, origin, heading);
                battle
                    .cues
                    .push(Cue::DeferredEffect(request.with_element(self.element)));
                if arrived && benefit.accepts(target) {
                    self.transfer_phase = TransferPhase::Complete;
                    apply_benefits(&[benefit], battle, self.actor, self.target)?;
                }
            }
            SpellPolicy::TrackGround { start, end, speed }
                if (u32::from(start)..u32::from(end)).contains(&self.age) =>
            {
                let target = battle.actors[self.target].position;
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
                let side = battle.actors[self.actor].side;
                self.recipient = battle.actor_ids().find(|&id| {
                    let actor = &battle.actors[id];
                    actor.side != side && in_recovery_area(actor, origin, radius, false)
                });
                if let Some(target) = self.recipient
                    && self.target != target
                {
                    self.projectile_target = battle.runtime[target].geometry.center;
                }
            }
            _ => {}
        }
        self.origin = Some(origin);
        Ok(origin)
    }

    /// One release tick owns all births. Paths and startup artwork always run,
    /// even when the capture missed and there is no contact recipient.
    fn emit_scene(
        &mut self,
        battle: &mut Battle,
        id: ActionId,
        origin: [f32; 3],
        following: bool,
        has_recipient: bool,
    ) -> Result<()> {
        let aim = self.aim();
        let owner = self.actor;
        if self.age == u32::from(self.definition.transition_ticks) + 1 {
            if let Some(protection) = self.definition.caster_protection {
                use resonance_content::battle_scene::CasterProtection;
                let current = &mut battle.actors[owner].reaction.protection;
                match protection {
                    CasterProtection::Armor(ticks) => current.armor(ticks.into()),
                    CasterProtection::Transition(ticks) => current.protect_transition(ticks.into()),
                }
            }
            if let Some(reservation) = self.definition.reservation {
                battle.enter_scene(owner, reservation.party_protection);
            }
            self.definition.begin_scene(battle);
        }
        let caster = &battle.actors[owner];
        let follow = if matches!(self.definition.policy, SpellPolicy::TrackGround { .. }) {
            Some(EffectFollow::Spell(id))
        } else {
            following.then_some(EffectFollow::Center(aim))
        };
        for &startup in due(&self.definition.startup, self.age) {
            match startup {
                SpellStartup::Effect(effect) | SpellStartup::DeferredEffect(effect) => {
                    let mut request = effect.at(owner, aim, origin, caster.heading);
                    request.element = self.element;
                    request.follow = follow;
                    if self.definition.transition_ticks == 0 {
                        request.scale = caster.effect_scale;
                    }
                    battle
                        .cues
                        .push(request.cue(matches!(startup, SpellStartup::DeferredEffect(_))));
                }
                SpellStartup::AllyRing {
                    effects,
                    first_heading,
                    heading_step,
                } => {
                    let count = battle
                        .actors
                        .iter()
                        .filter(|other| {
                            other.side == caster.side
                                && other.availability != ActorAvailability::Absent
                        })
                        .count();
                    // Enemy groups can outnumber the ring models. The recovery
                    // pulse selects its own recipients independently of the art.
                    for (slot, appearance) in effects.into_iter().take(count).enumerate() {
                        let heading = caster.heading + first_heading + slot as f32 * heading_step;
                        let mut request = appearance.at(owner, aim, [0.; 3], heading);
                        request.element = self.element;
                        request.follow = follow;
                        battle.cues.push(Cue::DeferredEffect(request));
                    }
                }
            }
        }
        self.emit_sounds(origin, &mut battle.cues);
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
                let follow = EffectFollow::SpellPath {
                    action: id,
                    path: index as u16,
                };
                let request = path.appearance.at(owner, aim, position, self.heading);
                battle.cues.push(Cue::DeferredEffect(
                    request.tracked(follow, 1.).with_element(self.element),
                ));
            }
        }
        if !has_recipient {
            return Ok(());
        }
        let recipient = &battle.actors[aim];
        let captured = matches!(self.definition.policy, SpellPolicy::CaptureRecipient { .. });
        for effect in at_tick(&self.definition.effects, self.age, |event| event.tick) {
            use SpellEffectPlacement::*;
            let appearance = effect.member;
            let emit =
                |request: EffectRequest| request.with_element(self.element).cue(effect.deferred);
            let center = |target: ActorId| EffectRequest {
                owner,
                scale: 1.,
                ..appearance.centered(target, &battle.actors[target])
            };
            let request = match effect.placement {
                Scene(offset) => {
                    let heading = if captured {
                        recipient.heading
                    } else {
                        effect
                            .heading_offset
                            .map_or(0., |offset| self.heading + offset)
                    };
                    appearance.at(owner, aim, self.placed(origin, offset), heading)
                }
                CasterRoot => EffectRequest {
                    origin: caster.position,
                    follow: None,
                    ..appearance.centered(owner, caster)
                },
                RecipientCenter => EffectRequest {
                    owner,
                    follow: None,
                    ..appearance.centered(aim, recipient)
                },
                CasterGround => {
                    appearance.at(owner, owner, caster.audio_position(), caster.heading)
                }
                CasterCenter => center(owner),
                TargetCenter => center(aim),
                EnemyCenters => {
                    for (id, actor) in battle.actor_ids().zip(&battle.actors) {
                        if actor.side != caster.side && actor.available() {
                            battle.cues.push(emit(center(id)));
                        }
                    }
                    continue;
                }
            };
            battle.cues.push(emit(request));
        }
        // A scene can play a caster cue when it creates a contact, one tick
        // before that projectile receives its first update.
        let launches = |age| at_tick(&self.definition.projectiles, age, |shot| shot.at);
        if let Some((sound, priority)) = self.definition.contact_sound {
            for _ in launches(self.age + 1) {
                battle
                    .cues
                    .push(Cue::sound(owner, sound, caster.position, priority));
            }
        }
        for projectile in launches(self.age) {
            let actor = &battle.actors[owner];
            let mut launch = crate::projectile::Launch::from(actor.heading);
            let mut target = self.projectile_target;
            let mut position = self.placed(origin, projectile.origin_offset);
            match projectile.launch {
                SpellLaunch::Live => {}
                SpellLaunch::Captured => {
                    launch.heading = self.heading + self.definition.heading_offset
                }
                SpellLaunch::AtHeight(height) => target = [origin[0], height, origin[2]],
                SpellLaunch::CasterAbove {
                    center_height_scale,
                    height_offset,
                } => {
                    let mut anchor = actor.position;
                    anchor[1] += actor.body.center_offset[1] * center_height_scale + height_offset;
                    position = self.placed(anchor, projectile.origin_offset);
                }
                SpellLaunch::ForwardCone {
                    minimum_dot,
                    vertical_limit,
                } => {
                    launch.world_direction = Some(cone_direction(
                        position,
                        target,
                        launch.heading,
                        minimum_dot,
                        vertical_limit,
                    ));
                }
            }
            launch.aim = Some(target);
            launch.element = self.element;
            battle.emit_at(
                projectile.definition.clone(),
                id,
                owner,
                aim,
                position,
                launch,
            )?;
            if let Some(sound) = self.definition.sound {
                battle.cues.push(Cue::sound(owner, sound, origin, 2));
            }
        }
        Ok(())
    }

    fn apply_recovery(
        &mut self,
        battle: &mut Battle,
        origin: [f32; 3],
        has_recipient: bool,
    ) -> Result<()> {
        let aim = self.aim();
        let actor = &mut battle.actors[self.actor];
        if self.definition.defeat_caster_at.map(u32::from) == Some(self.age)
            && (actor.available() || actor.is_petrified())
        {
            let amount = actor.hp;
            actor.hp = 0;
            battle.cues.push(Cue::IncidentalDamage {
                actor: self.actor,
                amount,
            });
            battle.enter_death(self.actor);
        }
        self.scene_target_was_fallen |=
            battle.actors[self.target].availability == ActorAvailability::Dead;
        for recovery in self.definition.recovery.iter().filter(|pulse| {
            (u32::from(pulse.at)..u32::from(pulse.at) + u32::from(pulse.duration))
                .contains(&self.age)
        }) {
            let side = battle.actors[self.actor].side;
            let resurrection = recovery.resurrection();
            let cure = matches!(recovery.benefits.first(), Some(Benefit::Cure { .. }));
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
            // Every pulse snapshots eligibility before any recipient mutates the party.
            let targets = battle.actor_set(|id, actor| {
                // A scene can restore more HP after its chosen ally stands up.
                let revived = recovery.targets == RecoveryTargets::SceneTarget
                    && self.scene_target_was_fallen
                    && resurrection.is_some_and(|percent| percent > 0)
                    && actor.available();
                (actor.side == side) == recovery.allied()
                    && recovery.covers(self.actor, recipient, origin, id, actor)
                    && (revived || recovery.accepts(actor))
            });
            for target in battle.actor_ids().filter(|&id| targets.contains(id)) {
                let flash = recovery
                    .flash
                    .filter(|_| match recovery.benefits.as_slice() {
                        [Benefit::Stat { condition, .. }] => !battle.actors[target]
                            .conditions
                            .rejects(*condition, battle.actors[target].equipment.ex),
                        _ => true,
                    });
                let already_alive = resurrection.is_some() && battle.actors[target].available();
                apply_benefits(&recovery.benefits, battle, self.actor, target)?;
                // Recover and Dispel also request a response on self. Direct
                // healing and party-wide heals skip the caster.
                if self.definition.aid_response
                    && side == Side::Party
                    && (target != self.actor || cure)
                {
                    battle.cues.push(Cue::AidReceived { actor: target });
                }
                if let Some(color) = flash {
                    battle.cues.push(Cue::DeferredFlash {
                        actor: target,
                        color,
                        fade_first: false,
                    });
                }
                let Some((appearance, tint)) = recovery.effect.filter(|_| !already_alive) else {
                    continue;
                };
                let actor = &battle.actors[target];
                use RecoveryEffectPlacement::*;
                let mut request = EffectRequest {
                    owner: self.actor,
                    element: self.element,
                    scale: 1.,
                    tint,
                    ..appearance.centered(target, actor)
                };
                match recovery.effect_placement {
                    RecipientCenter => {
                        request.owner = target;
                        request.scale = actor.effect_scale;
                        if recovery.targets != RecoveryTargets::LivingAllies {
                            request.heading = 0.;
                        }
                    }
                    RecipientRoot => {
                        request.owner = target;
                        request.origin = actor.position;
                        request.follow = Some(EffectFollow::Actor(target));
                    }
                    CasterFacingCenter => {
                        request.heading = battle.actors[self.actor].heading;
                    }
                    RecipientFacingCenter => request.scale = actor.effect_scale,
                    RecipientFacingCenterUnscaled => {}
                }
                battle.cues.push(if resurrection.is_some() {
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

impl Battle {
    /// Resident volleys do not allocate the side's shared stored-scene slot.
    /// A released scene retains that slot until its independent volley retires.
    pub(crate) fn spell_scene_active(&self, side: Side) -> bool {
        self.summon_entry.active()
            || self.volleys.values().any(|volley| {
                self.actors[volley.actor].side == side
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
        self.cues.push(Cue::Released {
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
