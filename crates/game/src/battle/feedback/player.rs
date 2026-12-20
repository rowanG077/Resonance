//! Turn semantic events into the ordered outputs of one battle visit.
//! This stream is also produced on speculative visits, without a HUD or mixer.
use super::{ActorFeedback, Feedback as Resources};
use VoicePriority::{Action, AfterSpeech, Announcement, Reaction};
use resonance_battle::{
    Actor, ActorId, BattleFrame, Control, Cue, EffectAppearance, EffectFollow, EffectRequest,
    GuardResult, Random, Side, VoiceActivity, VoicePriority, VoiceTiming,
};
use resonance_battle::{ActorFrame, ActorSet, CastPhase, ModelRequest, Pose, Sound};
use symphonia_constants::CommonEffect as Art;

#[derive(Default, Clone)]
pub struct Player {
    shake: Shake,
    motors: [u8; 4],
    appearance: super::super::appearance::Appearance,
    pub resources: std::sync::Arc<Resources>,
    pub entry_voice: Option<(ActorId, Sound)>,
    lost_target: LostTarget,
    pub(super) random: Random,
}

/// A missed target earns one title credit, then waits for a quiet voice channel.
#[derive(Default, Clone)]
struct LostTarget {
    observed: ActorSet,
    reported: ActorSet,
}

#[derive(Default, Clone)]
struct Shake {
    remaining: u32,
    strength: f32,
    offset: f32,
}

/// Speech is published at the requesting event. Artwork, sound effects and
/// other feedback follow the last gameplay cue. Both use the same actor snapshot.
struct Responses<'a> {
    resources: &'a Resources,
    frame: &'a BattleFrame,
    random: &'a mut Random,
    lost_target: &'a mut LostTarget,
    occupied: ActorSet,
    flashed: ActorSet,
    rescued: Vec<ActorId>,
    cues: Vec<Cue>,
    events: std::collections::VecDeque<Cue>,
    record: &'a mut dyn FnMut(ActorId),
    impacts: Vec<Cue>,
}

impl Player {
    pub fn new(mut resources: Resources, seed: u64) -> Self {
        Self {
            entry_voice: resources.entry_voice.take(),
            resources: resources.into(),
            random: Random::new(seed),
            ..Default::default()
        }
    }

    pub fn take_entry_voice(&mut self, frame: &BattleFrame) -> Option<Cue> {
        let (actor, sound) = self.entry_voice.take()?;
        Some(frame.actors[actor].voice(actor, sound, Reaction, None, true, VoiceTiming::default()))
    }

    /// Resolve semantic events before models, effects and audio consume the frame.
    pub fn resolve(
        &mut self,
        frame: &mut BattleFrame,
        voices: Option<VoiceActivity>,
        mut record_voice: impl FnMut(ActorId),
    ) {
        if retired(frame) {
            return;
        }
        let events = std::mem::take(&mut frame.cues);
        // An authored deferred flash must survive a generic healing flash.
        let mut flashed = ActorSet::default();
        let mut rescued = Vec::new();
        for cue in &events {
            match *cue {
                Cue::DeferredFlash { actor, .. } => {
                    flashed.insert(actor);
                }
                Cue::Rescued { actor, .. } => rescued.push(actor),
                _ => {}
            }
        }
        let entry = self.take_entry_voice(frame);
        let mut models = std::mem::take(&mut frame.model_requests);
        let mut responses = Responses {
            frame,
            random: &mut self.random,
            lost_target: &mut self.lost_target,
            occupied: voices.map_or_default(|v| v.occupied),
            flashed,
            rescued,
            resources: &self.resources,
            cues: Vec::new(),
            events: events.into(),
            record: &mut record_voice,
            impacts: Vec::new(),
        };
        let original = responses.events.len();
        if let Some(line) = entry {
            responses.speech(line);
        }
        // The published prefix becomes the output queue. Visit each input
        // once, keeping the issuing event ahead of its immediate speech.
        for _ in 0..original {
            let event = responses.events.pop_front().unwrap();
            let index = responses.events.len();
            responses.event(&event, &mut models);
            responses.events.insert(index, event);
        }
        // Impacts follow the other artwork, even when a hit also generated speech.
        responses.events.extend(responses.cues);
        responses.events.extend(responses.impacts);
        // Rescue recovery is the final appearance change of its lethal contact.
        if let Some(color) = self.resources.recovery_tint() {
            responses.events.extend(
                responses
                    .rescued
                    .into_iter()
                    .map(|actor| Cue::ActorFlash { actor, color }),
            );
        }
        frame.cues = responses.events.into();
        frame.model_requests = models;
    }
}

fn retired(frame: &BattleFrame) -> bool {
    frame
        .cues
        .iter()
        .any(|cue| matches!(cue, Cue::CombatRetired))
}

impl<'a> Responses<'a> {
    fn control(&self, actor: ActorId) -> &'a ActorFeedback {
        static SILENT: std::sync::LazyLock<ActorFeedback> =
            std::sync::LazyLock::new(ActorFeedback::default);
        self.resources.actors.get(actor.index()).unwrap_or(&SILENT)
    }

    fn sound(&mut self, actor: ActorId, sound: Option<Sound>, priority: u8) {
        if let Some(sound) = sound {
            self.cues.push(Cue::sound(
                actor,
                sound,
                self.frame.actors[actor].audio_position(),
                priority,
            ));
        }
    }
    fn speech(&mut self, line: Cue) {
        if let Cue::Voice { actor, .. } = line {
            (self.record)(actor);
        }
        self.events.push_back(line);
    }

    fn voice(&mut self, actor: ActorId, sound: Option<Sound>, priority: VoicePriority) {
        if let Some(sound) = sound {
            self.speech(self.frame.actors[actor].voice(
                actor,
                sound,
                priority,
                None,
                false,
                VoiceTiming::default(),
            ));
        }
    }
    fn aid(&mut self, actor: ActorId) {
        if self.frame.actors[actor].side == Side::Party {
            self.voice(actor, self.control(actor).aid_received, Reaction);
        }
    }
    fn flash(&mut self, actor: ActorId, color: Option<[u8; 3]>) {
        self.cues
            .extend(color.map(|color| Cue::ActorFlash { actor, color }));
    }

    /// Title credit follows the first request. A delayed fallback or a missed
    /// healing target can play again without earning a second credit.
    fn cast_speech(&mut self, actor: ActorId, phase: CastPhase) -> (bool, bool) {
        let lost = &mut self.lost_target;
        match phase {
            CastPhase::Started => {
                lost.observed.remove(actor);
                lost.reported.remove(actor);
                (false, false)
            }
            CastPhase::HealingTargetLost { chant_due } => {
                if lost.reported.contains(actor) {
                    return (false, false);
                }
                let first = lost.observed.insert(actor);
                let ready = !self.occupied.contains(actor);
                if ready {
                    lost.reported.insert(actor);
                }
                (first && !chant_due, ready && !chant_due)
            }
            CastPhase::FallbackIncantation { retry } => (!retry, true),
            _ => (true, true),
        }
    }

    fn event(&mut self, cue: &Cue, models: &mut Vec<ModelRequest>) {
        let r = self.resources;
        let roster = &self.frame.actors;
        match *cue {
            Cue::Casting {
                actor,
                action,
                phase,
                ..
            } => {
                let lost_voice = self.control(actor).healing_target_lost;
                if let Some(cues) = r
                    .cast(action)
                    .and_then(|cast| cast.resolve(self.frame, cue, lost_voice))
                {
                    self.cues
                        .extend([cues.effect, cues.sound, cues.notice].into_iter().flatten());
                    let (credit, play) = self.cast_speech(actor, phase);
                    if let Some(line) = cues.voice {
                        if credit {
                            (self.record)(actor);
                        }
                        if play {
                            self.events.push_back(line);
                        }
                    }
                }
            }
            Cue::EnemyDefeatedReaction { actor } => self.enemy_defeated(actor),
            Cue::Hit { .. } => self.hit(cue),
            Cue::Defeated { actor } => self.defeat_feedback(actor),
            Cue::HammerRevenge { projectile } => {
                if let Some(appearance) = r.hammer
                    && let Some(p) = self.frame.projectiles.iter().find(|p| p.id == projectile)
                {
                    self.cues.push(Cue::Effect(
                        appearance
                            .at(p.owner, p.target, p.position, p.heading)
                            .tracked(EffectFollow::Projectile(p.id), 1.),
                    ));
                }
            }
            Cue::Recovered {
                actor,
                nominal: 1..,
                ..
            }
            | Cue::SelfCured { actor }
                if !self.flashed.contains(actor) =>
            {
                self.flash(actor, r.recovery_tint())
            }
            Cue::Backstepped { actor } => self.sound(actor, self.control(actor).backstep, 0),
            Cue::Taunted { actor } => self.voice(actor, self.control(actor).taunt, Action),
            Cue::KnockdownImpact { actor } => self.sound(actor, self.control(actor).knockdown, 1),
            Cue::TechniqueQueued { actor } => {
                self.voice(actor, self.control(actor).technique_command, Announcement)
            }
            Cue::AidReceived { actor } => self.aid(actor),
            Cue::OverLimitEntered { actor, .. } => {
                self.sound(actor, r.acquisition_sound, 1);
                self.voice(actor, self.control(actor).overlimit_voice, Announcement);
            }
            Cue::TargetChanged { .. } | Cue::UnisonReady => {
                let sound = if matches!(cue, Cue::UnisonReady) {
                    r.acquisition_sound
                } else {
                    r.target_changed
                };
                self.cues
                    .extend(sound.map(|sound| Cue::GlobalSound { sound, priority: 1 }));
            }
            Cue::ResultAdvancement {
                ref actors,
                level_up,
            } => {
                if let Some(effect) = r.effect(Art::ResultAdvancement) {
                    self.cues.extend(actors.iter().map(|&actor| {
                        let owner = &roster[actor];
                        Cue::Effect(EffectRequest {
                            origin: std::array::from_fn(|axis| {
                                owner.position[axis] + owner.body.center_offset[axis] * 1.75
                            }),
                            scale: 0.8,
                            ..actor_effect(actor, owner, effect)
                        })
                    }));
                }
                let [left, right] = if level_up {
                    &r.captions.level_up
                } else {
                    &r.captions.new_ex_skill
                };
                for &actor in actors {
                    let mut position = roster[actor].condition_label_origin();
                    position[1] -= 8.;
                    self.cues.push(Cue::CustomLabel {
                        actor,
                        position,
                        left: left.clone(),
                        right: right.clone(),
                        duration: if level_up { 60 } else { 90 },
                    });
                }
                if let Some(&last) = actors.last() {
                    self.sound(last, r.result_advancement_sound, 1);
                }
            }
            Cue::TechniqueLinked { actor, action } => {
                if let Some(ring) = r.actions.get(&action).and_then(|a| a.ring) {
                    let owner = &roster[actor];
                    self.cues.push(Cue::DeferredEffect(EffectRequest {
                        origin: owner.effect_center,
                        ..ring.centered(actor, owner)
                    }));
                }
            }
            Cue::TechniqueAcquired { actor, spell, .. } => {
                let owner = &roster[actor];
                if let Some(art) = r.effect(Art::Acquisition) {
                    self.cues
                        .push(Cue::EffectDuringPause(actor_effect(actor, owner, art)));
                }
                let control = self.control(actor);
                if !owner.airborne()
                    && let Some(motion) = control.acquisition_motion
                {
                    models.push(ModelRequest::Play {
                        actor,
                        motion,
                        pose: Pose {
                            blend: 8,
                            ..Default::default()
                        },
                    });
                }
                let text = if spell {
                    &r.captions.acquired_spell
                } else {
                    &r.captions.acquired_skill
                };
                self.cues.push(Cue::EffectNotice {
                    actor,
                    text: text.clone(),
                    duration: 90,
                });
                self.sound(actor, r.acquisition_sound, 1);
                self.voice(actor, control.acquisition_voice, Announcement);
            }
            Cue::ItemReleased {
                user,
                target,
                effect,
                discovered,
            } => self.item_feedback(user, target, effect, discovered),
            Cue::Jumped { actor, position } | Cue::Landed { actor, position } => {
                if let Some(art) = r.effect(Art::TakeoffLanding) {
                    self.cues.push(Cue::Effect(EffectRequest {
                        origin: position,
                        ..actor_effect(actor, &roster[actor], art)
                    }));
                }
            }
            Cue::GuardReady { actor } | Cue::Countered { actor } | Cue::Charged { actor, .. } => {
                let owner = &roster[actor];
                let position = owner.condition_label_origin();
                let failed = matches!(
                    cue,
                    Cue::Charged {
                        level: resonance_battle::ChargeLevel::None,
                        ..
                    }
                );
                if failed {
                    let [left, right] = r.captions.ability_failed.clone();
                    self.cues.push(Cue::CustomLabel {
                        actor,
                        position,
                        left,
                        right,
                        duration: 45,
                    });
                } else {
                    self.cues.push(Cue::ExSkillLabel { actor, position });
                    let art = if matches!(cue, Cue::Countered { .. }) {
                        Art::Counter
                    } else {
                        Art::SkillReady
                    };
                    if let Some(art) = r.effect(art) {
                        self.cues.push(Cue::Effect(art.centered(actor, owner)));
                    }
                }
                if let Cue::Charged { .. } = cue {
                    let profile = self.control(actor);
                    self.voice(
                        actor,
                        if failed {
                            profile.charge_failed
                        } else {
                            profile.charge
                        },
                        Action,
                    );
                }
            }
            Cue::Paralyzed { actor } | Cue::Breakfall { actor } => {
                let jump = matches!(cue, Cue::Breakfall { .. });
                let color = if jump { [192; 3] } else { [192, 192, 160] };
                self.cues.push(Cue::ActorPulse {
                    actor,
                    color,
                    deferred: false,
                });
                if jump
                    && let Some(art) = &self.control(actor).breakfall
                    && let Some(effect) = r.effect(Art::Breakfall)
                {
                    self.cues
                        .push(Cue::Effect(effect.centered(actor, &roster[actor])));
                    self.sound(actor, art.sound, 0);
                    self.voice(actor, art.voice, Reaction);
                }
            }
            Cue::Rescued { actor, .. } => {
                if let Some(art) = r.effect(Art::LethalRescue) {
                    let effect = art.centered(actor, &roster[actor]);
                    self.cues.push(Cue::EffectDuringPause(effect));
                    self.sound(actor, r.acquisition_sound, 1);
                    let profile = self.control(actor);
                    if let Some(layers) = profile.rescue_expression {
                        models.push(ModelRequest::Expression { actor, layers });
                    }
                    if let Some(motion) = profile.rescue_motion {
                        models.push(ModelRequest::Play {
                            actor,
                            motion,
                            pose: Pose {
                                restart: false,
                                ..Default::default()
                            },
                        });
                    }
                }
            }
            _ => {}
        }
    }
    fn defeat_feedback(&mut self, actor: ActorId) {
        let target = &self.frame.actors[actor];
        let voice = self.control(actor);
        let sound = if target.side == Side::Party
            && let Some(other) = voice.alternate_defeat
            && self.random.next_u16() & 1 == 0
        {
            Some(other)
        } else {
            voice.defeat
        };
        if let Some(sound) = sound {
            let other_enemy = |other: &ActorFrame| other.side == Side::Enemy && other.available();
            let timing = if target.side == Side::Enemy {
                VoiceTiming::EnemyDefeat {
                    final_enemy: !self.frame.actors.iter().any(other_enemy),
                }
            } else {
                VoiceTiming::default()
            };
            self.speech(target.voice(actor, sound, Announcement, None, false, timing));
        }
        if let Some(effect) = self.resources.effect(Art::Defeat) {
            if target.side == Side::Enemy {
                // A confirmed defeat appears after the current particle visit.
                self.cues
                    .push(Cue::DeferredEffect(effect.centered(actor, target)));
                self.sound(actor, self.resources.defeat_sound, 1);
            } else {
                let variant = usize::from(self.random.next_u16() & 1);
                for &recipient in &self.control(actor).mourners {
                    if self.frame.actors[recipient].available() {
                        self.voice(
                            recipient,
                            self.control(recipient).ally_defeated[variant],
                            Announcement,
                        );
                    }
                }
            }
        }
    }

    fn item_feedback(
        &mut self,
        user: ActorId,
        target: ActorId,
        effect: resonance_battle::item::Effect,
        discovered: bool,
    ) {
        let Some(common) = self.resources.common else {
            return;
        };
        use resonance_battle::item::Effect;
        let owner = &self.frame.actors[user];
        if owner.side == Side::Party {
            let feedback = self.control(user);
            let mut sparkle = common.effect(Art::ItemUse.raw()).centered(user, owner);
            sparkle.origin = owner.local_point(std::array::from_fn(|axis| {
                owner.body.center_offset[axis] + feedback.item_use_offset[axis]
            }));
            sparkle.follow = None;
            self.cues.push(Cue::Effect(sparkle));
            self.sound(user, self.resources.item_sound, 1);
            let single = matches!(
                effect,
                Effect::Recover { party: false, .. }
                    | Effect::FullRecovery
                    | Effect::Revive
                    | Effect::Cure { .. }
            );
            // Profiles with no separate giving line retain ordinary item use.
            match feedback.item_for_ally {
                Some(giver) if single => {
                    let sound = if user == target {
                        feedback.item_use
                    } else {
                        Some(giver)
                    };
                    self.voice(user, sound, Reaction);
                }
                Some(_) if matches!(effect, Effect::Recover { party: true, .. }) => {}
                _ => self.voice(
                    user,
                    feedback
                        .item_discovery
                        .filter(|_| discovered)
                        .or(feedback.item_use),
                    Action,
                ),
            }
            if single && user != target {
                self.aid(target);
            }
        }
        if let Some(tints) = &self.resources.tints {
            let colors = &tints.actors;
            let color = match effect {
                Effect::Cure { .. } => Some(colors.recovery),
                Effect::Grant { .. } => Some(colors.buff),
                Effect::Scan => Some(colors.scan),
                _ => None,
            };
            self.flash(target, color.map(|[r, g, b, _]| [r, g, b]));
        }
        if matches!(effect, Effect::Revive) {
            let recipient = &self.frame.actors[target];
            let mut request = common
                .effect(Art::Revival.raw())
                .centered(target, recipient);
            self.cues.push(if owner.side == Side::Enemy {
                request.origin = recipient.position;
                request.follow = Some(EffectFollow::Actor(target));
                Cue::InitializedEffect(request)
            } else {
                Cue::Effect(request)
            });
        }
    }
}

impl Player {
    /// Sample activation attachments only after the current actor pose has been published.
    pub fn resolve_model_effects(&self, frame: &mut BattleFrame) -> anyhow::Result<()> {
        use anyhow::Context as ContextExt;
        use resonance_content::animation::transform_point;
        if retired(frame) {
            return Ok(());
        }
        let Some(appearance) = self.resources.effect(Art::OverLimit) else {
            return Ok(());
        };
        let mut effects = Vec::new();
        for cue in &frame.cues {
            let Cue::OverLimitEntered { actor, .. } = *cue else {
                continue;
            };
            let Some(effect) = self
                .resources
                .actors
                .get(actor.index())
                .and_then(|feedback| feedback.overlimit.as_ref())
            else {
                continue;
            };
            let model = frame
                .models
                .iter()
                .find(|model| model.actor == actor)
                .context("Over Limit actor has no prepared model pose")?;
            let bone = model
                .bones
                .get(usize::from(effect.bone))
                .context("Over Limit attachment bone is unavailable")?;
            effects.push(Cue::EffectDuringPause(EffectRequest {
                origin: transform_point(model.world, transform_point(*bone, [0.; 3])),
                scale: effect.scale,
                ..actor_effect(actor, &frame.actors[actor], appearance)
            }));
        }
        frame.cues.extend(effects);
        Ok(())
    }
}

impl Responses<'_> {
    fn hit(&mut self, cue: &Cue) {
        let frame = self.frame;
        use resonance_battle::{DefenderVoice::*, ElementalVoice};
        let cues = &mut self.impacts;
        let Cue::Hit {
            owner,
            actor,
            position,
            element,
            contact_sound,
            suppress_guard_sound,
            overlimit,
            repeated,
            result,
            attacker_voice,
            defender_voice,
            stunned,
            ..
        } = *cue
        else {
            return;
        };
        let target = &frame.actors[actor];
        if let (Some(tints), Some(bank)) = (&self.resources.tints, self.resources.common) {
            let index = element.map_or(0, |element| element as usize + 1);
            let mut emit = |effect_owner, member| {
                cues.push(Cue::DeferredEffect(bank.effect(member).at(
                    effect_owner,
                    actor,
                    position,
                    0.,
                )));
            };
            match result.guard {
                _ if overlimit => emit(actor, Art::OverLimitContact.raw()),
                GuardResult::Broken | GuardResult::Blocked { .. } => {
                    let guard = if repeated {
                        Art::RepeatedGuard
                    } else {
                        Art::Guard
                    };
                    emit(actor, guard.raw());
                    if matches!(result.guard, GuardResult::Broken) {
                        let mut effect = bank.effect(Art::GuardBreak.raw()).centered(actor, target);
                        effect.heading = 0.;
                        cues.push(Cue::DeferredEffect(effect));
                    }
                }
                GuardResult::None => {
                    let elemental = tints.contact_effects[index];
                    if element.is_some() && elemental != 0 {
                        emit(actor, u16::from(elemental));
                    }
                    let impact = if element.is_some() || repeated {
                        Art::CompactImpact
                    } else {
                        Art::Impact
                    };
                    emit(actor, impact.raw());
                    if result.critical {
                        emit(owner, Art::Critical.raw());
                    }
                }
            }
            if result.is_unblocked_damage() && !overlimit && !self.rescued.contains(&actor) {
                let [r, g, b, _] = tints.contact_colors[index];
                cues.push(Cue::ActorPulse {
                    actor,
                    color: [r, g, b],
                    deferred: true,
                });
            }
        }
        let Some(audio) = &self.resources.contact_audio else {
            return;
        };
        let at_contact = |sound| Cue::sound(actor, sound, position, 1);
        match result.guard {
            _ if overlimit => cues.extend(audio.overlimit.map(at_contact)),
            GuardResult::Broken => cues.extend(audio.guard_break.map(at_contact)),
            GuardResult::Blocked { .. } => {
                cues.extend(contact_sound.map(at_contact));
                if !suppress_guard_sound {
                    cues.extend(audio.guard.map(at_contact));
                }
            }
            GuardResult::None => cues.extend(audio.impact_sound(frame, cue)),
        }

        if let Some(role) = attacker_voice {
            let profile = self.control(owner);
            let line = match role {
                ElementalVoice::AttackNullified => profile.attack_nullified,
                ElementalVoice::WeaknessExploited => profile.weakness_exploited,
            };
            self.voice(owner, line, AfterSpeech);
        }
        let Some(role) = defender_voice else {
            return;
        };
        let profile = self.control(actor);
        let line = match role {
            Guard => return self.voice(actor, profile.guard, Reaction),
            RepeatGuard => {
                if profile.guard.is_some() {
                    self.speech(Cue::StopVoice {
                        actor,
                        max_priority: Action,
                    });
                }
                return;
            }
            ArteGuardBreak => profile.arte_guard_break,
            Critical => profile.critical,
            FifthHit => profile.fifth_hit,
            HalfHp => return self.voice(actor, profile.half_hp, Announcement),
            InterruptedCast => {
                if let Some(alternate) = profile.alternate_interrupted_cast
                    && self.random.next_u16() & 1 != 0
                {
                    Some(alternate)
                } else {
                    profile.interrupted_cast
                }
            }
            Hurt if stunned && profile.stunned.is_some() => profile.stunned,
            Hurt => profile.hurt[usize::from(self.random.next_u16() & 1)]
                .or(profile.hurt[0])
                .or(profile.hurt[1]),
        };
        self.voice(actor, line, Action);
    }

    fn enemy_defeated(&mut self, actor: ActorId) {
        let profile = self.control(actor);
        let line = if let Some([first, second]) = profile.alternate_enemy_defeated
            && self.random.next_u16() & 1 != 0
        {
            Some(if self.random.next_u16() & 1 != 0 {
                first
            } else {
                second
            })
        } else {
            profile.enemy_defeated
        };
        self.voice(actor, line, AfterSpeech);
    }
}
impl Player {
    /// Called once with the completed simulation snapshot, never while drawing.
    pub fn advance(&mut self, frame: &mut BattleFrame, paused: bool, actor_ticks: &[u16]) {
        self.appearance
            .advance(frame, paused, actor_ticks, &self.resources.actions);
        if frame.recognized_result.is_some() || frame.outcome.is_some() {
            self.shake = Shake::default();
            self.motors.fill(0);
            return;
        }
        if !paused {
            for motor in &mut self.motors {
                *motor = motor.saturating_sub(1);
            }
            let shake = &mut self.shake;
            shake.offset = if (shake.remaining / 2).is_multiple_of(2) {
                0.
            } else {
                0.5 * shake.strength
            };
            shake.remaining = shake.remaining.saturating_sub(1);
        }
        for cue in &frame.cues {
            match *cue {
                Cue::Shake {
                    duration,
                    amplitude,
                } => {
                    // Requests replace the timer after this visit's displacement is published.
                    self.shake.remaining = duration;
                    self.shake.strength = amplitude as f32;
                    if duration > 0 && amplitude > 0 {
                        let motor_duration = duration.min(30) as u8;
                        for actor in &frame.actors {
                            self.pulse(actor, (motor_duration / 2).max(1));
                        }
                    }
                }
                Cue::IncidentalDamage { actor, amount } if amount > 0 => {
                    if let Some(actor) = frame.actors.get(actor.index()) {
                        self.pulse(actor, 6);
                    }
                }
                _ => {}
            }
        }
        if let Some(camera) = &mut frame.camera
            && self.shake.offset != 0.
        {
            camera.eye[1] += self.shake.offset;
            camera.focus[1] += self.shake.offset;
        }
    }

    fn pulse(&mut self, actor: &Actor, duration: u8) {
        if actor.side == Side::Party && matches!(actor.control, Control::Manual | Control::SemiAuto)
        {
            let motor = &mut self.motors[actor.control_slot.index()];
            *motor = (*motor).max(duration);
        }
    }

    pub fn motors(&self, paused: bool) -> [bool; 4] {
        self.motors.map(|remaining| !paused && remaining > 0)
    }
}

fn actor_effect(actor: ActorId, target: &Actor, appearance: EffectAppearance) -> EffectRequest {
    EffectRequest {
        follow: None,
        ..appearance.centered(actor, target)
    }
}
