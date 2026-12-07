//! Contact artwork/audio, camera impacts and controller pulses owned by the scene.
use VoicePriority::{Action, AfterSpeech, Announcement, Reaction};
use resonance_battle::{
    Actor, ActorId, BattleFrame, Control, Cue, EffectAppearance, EffectFollow, EffectRequest,
    GuardResult, Random, Side, VoicePriority, VoiceTiming,
};
use resonance_battle::{ActorFrame, ActorSet, CastPhase, ModelRequest, Pose, Sound};
#[cfg(test)]
use resonance_battle::{ContactSource, ResourceId};
use resonance_game::battle::feedback::{ActorFeedback, Feedback as Resources};
use symphonia_constants::CommonEffect as Art;

#[derive(Default, Clone)]
pub(super) struct Feedback {
    shake: Shake,
    motors: [u8; 4],
    appearance: super::appearance::Appearance,
    pub(super) resources: std::sync::Arc<Resources>,
    pub(super) entry_voice: Option<(ActorId, Sound)>,
    pub(super) occupied_voices: ActorSet,
    lost_target: LostTarget,
    random: Random,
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
    occupied: &'a ActorSet,
    flashed: ActorSet,
    rescued: Vec<ActorId>,
    cues: Vec<Cue>,
    events: Vec<Cue>,
    record: &'a mut dyn FnMut(ActorId),
    impacts: Vec<Cue>,
}

impl Feedback {
    pub fn new(mut resources: Resources, seed: u64) -> Self {
        Self {
            entry_voice: resources.entry_voice.take(),
            resources: resources.into(),
            random: Random::new(seed),
            ..Default::default()
        }
    }

    pub(super) fn take_entry_voice(&mut self, frame: &BattleFrame) -> Option<Cue> {
        let (actor, sound) = self.entry_voice.take()?;
        Some(frame.actors[actor].voice(actor, sound, Reaction, None, true, VoiceTiming::default()))
    }

    /// Title credit follows the first request. A delayed fallback or a missed
    /// healing target can play again without earning a second credit.
    fn cast_speech(
        lost: &mut LostTarget,
        occupied: &ActorSet,
        actor: ActorId,
        phase: CastPhase,
    ) -> (bool, bool) {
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
                let ready = !occupied.contains(actor);
                if ready {
                    lost.reported.insert(actor);
                }
                (first && !chant_due, ready && !chant_due)
            }
            CastPhase::FallbackIncantation { retry } => (!retry, true),
            _ => (true, true),
        }
    }

    /// Resolve semantic events before models, effects and audio consume the frame.
    pub fn resolve(&mut self, frame: &mut BattleFrame, mut record_voice: impl FnMut(ActorId)) {
        if retired(frame) {
            return;
        }
        let original = std::mem::take(&mut frame.cues);
        // An authored deferred flash must survive a generic healing flash.
        let mut flashed = ActorSet::default();
        let mut rescued = Vec::new();
        for cue in &original {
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
            occupied: &self.occupied_voices,
            flashed,
            rescued,
            resources: &self.resources,
            cues: Vec::new(),
            events: Vec::with_capacity(original.len()),
            record: &mut record_voice,
            impacts: Vec::new(),
        };
        if let Some(line) = entry {
            responses.speech(line);
        }
        for event in original {
            // Reserve the event's position. Only its immediate speech may be
            // appended here, before the next request can interrupt that actor.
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
        frame.cues = responses.events;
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
        self.events.push(line);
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
                    let (credit, play) =
                        Feedback::cast_speech(self.lost_target, self.occupied, actor, phase);
                    if let Some(line) = cues.voice {
                        if credit {
                            (self.record)(actor);
                        }
                        if play {
                            self.events.push(line);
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

impl Feedback {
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
impl Feedback {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::battle::fixtures::{actor_id, emitted, roster};
    use anyhow::Result;
    use bevy::math::{Mat4, Vec3};
    use resonance_battle::{
        ActorAvailability::Dead,
        Element::Fire,
        RecoveryKind::{Hp, Tp},
    };
    use resonance_content::observe;

    use resonance_battle::{
        ActionKey, Activity, BattleResult, CameraDefinition, DefenderVoice, EffectAppearance,
        EffectFollow,
        Sound::{Cue as Sfx, Named, Stream},
        VoiceTiming,
    };
    use resonance_game::battle::feedback::{
        ActionFeedback, BreakfallFeedback, CastingFeedback, OverLimitFeedback,
    };

    impl Feedback {
        fn common() -> Self {
            let mut feedback = Self::new(Resources::default(), 1);
            feedback.assets().common = Some(ResourceId(1));
            feedback
        }
        fn set_cast(&mut self, cast: CastingFeedback) {
            self.assets().actions.insert(
                SPELL,
                ActionFeedback {
                    cast: Some(Box::new(cast)),
                    ..ActionFeedback::new(resonance_battle::TechniqueId(75))
                },
            );
        }
        fn events(&mut self, frame: &mut BattleFrame, cues: impl IntoIterator<Item = Cue>) {
            frame.cues.clear();
            frame.cues.extend(cues);
            self.resolve(frame, |_| {});
        }
        fn assets(&mut self) -> &mut Resources {
            std::sync::Arc::make_mut(&mut self.resources)
        }
    }

    fn tints() -> resonance_content::battle_effect::Tints {
        let mut tints = resonance_content::battle_effect::Tints {
            contact_effects: [7; 10],
            contact_colors: [[64, 96, 128, 255]; 10],
            ..Default::default()
        };
        tints.actors.scan = [20, 40, 60, 255];
        tints.actors.recovery = [40, 112, 40, 255];
        tints
    }

    fn effect(member: u16) -> EffectAppearance {
        ResourceId(1).effect(member)
    }

    const SPELL: ActionKey = ActionKey(0);
    fn cast(actor: ActorId, phase: CastPhase) -> Cue {
        Cue::Casting {
            source: None,
            actor,
            action: SPELL,
            phase,
        }
    }

    fn spell(
        [chant_effect, charged_effect, stored_effect, release_effect]: [u16; 4],
    ) -> CastingFeedback {
        CastingFeedback {
            deferred_notice: false,
            chant_voice: None,
            self_chant_voice: None,
            fallback_voice: None,
            release_voice: None,
            start_sound: None,
            release_sound: None,
            chant_effect: effect(chant_effect),
            charged_effect: effect(charged_effect),
            stored_effect: effect(stored_effect),
            release_effect: effect(release_effect),
            opening_effect: None,
            tint: Default::default(),
        }
    }

    #[test]
    fn resolved_battle_voices_reach_the_title_counter_without_audio_playback() -> Result<()> {
        let mut battle = roster([Side::Party, Side::Enemy])?;
        let actor = battle.actor_ids().next().unwrap();
        let mut feedback = Feedback::new(Resources::default(), 1);
        feedback.assets().actors.push(ActorFeedback {
            taunt: Some(Stream(1)),
            technique_command: Some(Stream(2)),
            overlimit_voice: Some(Stream(3)),
            healing_target_lost: Some(Stream(7)),
            ..Default::default()
        });
        feedback.set_cast(CastingFeedback {
            chant_voice: Some(Stream(4)),
            fallback_voice: Some(Stream(6)),
            release_voice: Some(Stream(5)),
            ..spell([1; 4])
        });
        let casting = |phase| cast(actor, phase);
        for cast in 0..10 {
            let mut cues = vec![
                Cue::Taunted { actor },
                Cue::TechniqueQueued { actor },
                Cue::OverLimitEntered {
                    actor,
                    position: [0.; 3],
                },
            ];
            let full_chant = cast < 5;
            if full_chant {
                cues.push(casting(CastPhase::Incantation));
            }
            cues.push(casting(CastPhase::FallbackIncantation {
                retry: full_chant,
            }));
            cues.push(casting(CastPhase::Released));
            let mut frame = battle.publish(cues);
            frame.actors[actor].activity = Activity::Casting { held: false };
            feedback.resolve(&mut frame, |actor| battle.record_voice(actor));
            observe!(format_args!("chant {cast}");
                emitted!(frame, Cue::Voice { sound: Stream(6), timing: VoiceTiming::IfIdle, .. });
            );
        }
        assert_eq!(battle.ledger().achievements[0].voices, 50);
        assert_eq!(battle.ledger().achievements[1].voices, 0);
        for (idle_at, chant_at, requests) in [
            (0, None, 1),
            (1, None, 1),
            (1, Some(1), 2),
            (3, None, 1),    // Occupied for the entire cast.
            (0, Some(0), 1), // A simultaneous chant consumes the idle opportunity.
            (1, Some(0), 1), // While busy the response can still retry later.
        ] {
            let before = battle.ledger().achievements[0].voices;
            let mut frame = battle.publish(vec![casting(CastPhase::Started)]);
            frame.actors[actor].activity = Activity::Casting { held: false };
            feedback.resolve(&mut frame, |_| {});
            feedback.occupied_voices.insert(actor);
            for tick in 0..3 {
                if tick == idle_at {
                    feedback.occupied_voices.remove(actor);
                }
                let due = chant_at == Some(tick);
                frame.cues = vec![casting(CastPhase::HealingTargetLost { chant_due: due })];
                if due {
                    frame.cues.push(casting(CastPhase::Incantation));
                }
                feedback.resolve(&mut frame, |actor| battle.record_voice(actor));
                let expected = if due {
                    Some((Stream(4), VoiceTiming::default()))
                } else if tick == idle_at {
                    Some((Stream(7), VoiceTiming::IfIdle))
                } else {
                    None
                };
                assert_eq!(actor_lines(&frame, actor), expected.as_slice());
            }
            assert_eq!(battle.ledger().achievements[0].voices, before + requests);
        }
        Ok(())
    }

    #[test]
    fn result_advancement_uses_one_fanfare_for_all_awarded_members() -> Result<()> {
        let battle = roster([Side::Party, Side::Party, Side::Enemy])?;
        let effect = effect(20);
        let sound = Sfx(symphonia_constants::BattleCue::ResultAdvancement.raw());
        let mut feedback = Feedback::common();
        feedback.assets().result_advancement_sound = Some(sound);
        let mut frame = battle.snapshot();
        let event = Cue::ResultAdvancement {
            level_up: true,
            actors: vec![actor_id(0), actor_id(1)],
        };
        feedback.events(&mut frame, [event]);
        assert_eq!(
            emitted!(frame,Cue::Effect(r) if r.appearance==effect => ()).count(),
            2
        );
        let sounds = emitted!(frame, Cue::Sound { actor, sound, priority, .. } => (*actor, *sound, *priority));
        assert_eq!(sounds.collect::<Vec<_>>(), [(actor_id(1), sound, 1)]);
        Ok(())
    }

    #[test]
    fn confirmed_enemy_defeat_defers_its_attached_burst_to_contact_phase() -> Result<()> {
        let battle = roster([Side::Party, Side::Enemy])?;
        let actor = actor_id(1);
        let appearance = effect(14);
        let mut frame = battle.snapshot();
        let actors = frame.actors.clone();
        Feedback::common().events(&mut frame, [Cue::Defeated { actor }]);
        let effects = emitted!(frame, cue @ (Cue::Effect(_) | Cue::DeferredEffect(_)) => cue)
            .collect::<Vec<_>>();
        assert!(matches!(effects.as_slice(), [Cue::DeferredEffect(request)]
            if request.owner == actor && request.appearance == appearance
            && request.follow == Some(EffectFollow::Center(actor))));
        assert_eq!(frame.actors, actors);
        Ok(())
    }

    #[test]
    fn item_feedback_selects_the_user_and_eligible_recipients() -> Result<()> {
        use resonance_battle::item::Effect;
        let battle = roster([Side::Party, Side::Enemy, Side::Party])?;
        let ids: Vec<_> = battle.actor_ids().collect();
        let event = Cue::ItemReleased {
            user: ids[0],
            target: ids[1],
            effect: Effect::Scan,
            discovered: true,
        };
        let mut feedback = Feedback::common();
        let assets = feedback.assets();
        assets.actors = vec![
            ActorFeedback {
                aid_received: Some(Stream(4)),
                ..Default::default()
            };
            ids.len()
        ];
        assets.tints = Some(tints().into());
        let mut frame = battle.snapshot();
        let user = &mut feedback.assets().actors[0];
        user.item_use = Some(Stream(1));
        user.item_for_ally = Some(Stream(3));
        user.item_discovery = Some(Stream(2));
        feedback.events(&mut frame, [event.clone()]);
        let voices = |frame: &BattleFrame| {
            emitted!(frame, Cue::Voice { actor, sound, .. } => (*actor, *sound)).collect::<Vec<_>>()
        };
        observe!(
            voices(&frame) => [(ids[0], Stream(2))],
            frame.cues.contains(&Cue::ActorFlash { actor: ids[1], color: [20, 40, 60] }),
            frame.actors[1].hp => 100,
        );
        Feedback::default().events(&mut frame, [event.clone()]);
        assert_eq!(frame.cues, [event]);

        let recovery = |party| Effect::Recover {
            hp: 30,
            tp: 0,
            party,
        };
        for (effect, target, expected) in [
            (recovery(false), ids[0], vec![(ids[0], Stream(1))]),
            (
                recovery(false),
                ids[2],
                vec![(ids[0], Stream(3)), (ids[2], Stream(4))],
            ),
            (recovery(true), ids[0], vec![]),
        ] {
            frame.cues = vec![Cue::ItemReleased {
                user: ids[0],
                target,
                effect,
                discovered: false,
            }];
            feedback.resolve(&mut frame, |_| {});
            assert_eq!(voices(&frame), expected);
        }
        Ok(())
    }

    fn contact_battle() -> Result<(resonance_battle::Battle, BattleFrame)> {
        use resonance_battle::{ActionRequest, BattleInput, PreparedAttack};

        let mut attack = PreparedAttack::new(10);
        attack.events.push((
            0,
            resonance_battle::AttackEvent::Projectile(std::sync::Arc::new(
                resonance_battle::ProjectileDefinition {
                    lifetime: Some(30),
                    ..Default::default()
                },
            )),
        ));
        let mut battle = crate::test_support::prepare_attack(
            crate::test_support::actor(Side::Party, 100, 20),
            attack,
        )?
        .finish()?;
        let ids: Vec<_> = battle.actor_ids().collect();
        let admitted = battle.step(BattleInput::from(ActionRequest {
            actor: ids[0],
            target: ids[1],
            action: SPELL,
        }))?;
        Ok((battle, admitted))
    }

    #[test]
    fn only_linked_advanced_and_arcane_artes_request_a_deferred_ring() -> Result<()> {
        let (_, mut frame) = contact_battle()?;
        let (action, actor, _) = frame.actions[0];
        let basic = ActionKey(0);
        let advanced = ActionKey(1);
        let arcane = ActionKey(2);

        let mut feedback = Feedback::new(Resources::default(), 1);
        for (key, id) in [(advanced, 21), (arcane, 22)] {
            let mut action = ActionFeedback::new(resonance_battle::TechniqueId(id));
            action.ring = Some(effect(id));
            feedback.assets().actions.insert(key, action);
        }
        let owner = &mut frame.actors[actor];
        let center = owner.effect_center;
        // The link samples the center before the outgoing attack takes its last step.
        owner.position[0] += 1.5;
        for (technique, linked, member) in [
            (advanced, false, None),
            (basic, true, None),
            (advanced, true, Some(21)),
            (arcane, true, Some(22)),
        ] {
            frame.cues = vec![Cue::Started {
                definition: Some(technique),
                action,
                actor,
            }];
            if linked {
                frame.cues.push(Cue::TechniqueLinked {
                    actor,
                    action: technique,
                });
            }
            let gameplay_cues = frame.cues.len();
            feedback.resolve(&mut frame, |_| {});
            let expected = member.map(|member| {
                Cue::DeferredEffect(EffectRequest {
                    owner: actor,
                    target: actor,
                    appearance: effect(member),
                    origin: center,
                    heading: frame.actors[actor].heading,
                    follow: Some(EffectFollow::Center(actor)),
                    scale: frame.actors[actor].effect_scale,
                    tint: Default::default(),
                })
            });
            assert_eq!(&frame.cues[gameplay_cues..], expected.as_slice());
        }
        Ok(())
    }

    fn contacts() -> Resources {
        Resources {
            actors: vec![
                ActorFeedback {
                    hurt: [Some(Stream(1)), Some(Stream(2))],
                    guard: Some(Stream(3)),
                    interrupted_cast: Some(Stream(4)),
                    defeat: Some(Named(5)),
                    alternate_defeat: Some(Stream(7)),
                    enemy_defeated: Some(Stream(8)),
                    critical: Some(Stream(6)),
                    ..Default::default()
                };
                2
            ],
            contact_audio: Some(resonance_game::battle::contact_audio::ContactAudio {
                neutral: vec![Some(Sfx(10)); 2],
                elements: [Some(Sfx(11)); 8],
                weapons: Default::default(),
                guard: Some(Sfx(12)),
                guard_break: Some(Sfx(13)),
                overlimit: Some(Sfx(14)),
            }),
            ..Default::default()
        }
    }

    const FIRST_BLOCK: GuardResult = GuardResult::Blocked {
        first: true,
        special: false,
    };

    #[derive(Clone, Copy, Default)]
    struct Reaction {
        guard: GuardResult,
        voice: Option<DefenderVoice>,
        critical: bool,
        defeated: bool,
        stunned: bool,
        sound: Option<Sound>,
        suppress: bool,
    }

    impl Reaction {
        fn melee(self, action: resonance_battle::ActionId, owner: ActorId, actor: ActorId) -> Cue {
            self.hit(
                ContactSource::Melee {
                    actor: owner,
                    action,
                },
                owner,
                actor,
                Some(Fire),
            )
        }
        fn hit(
            self,
            source: ContactSource,
            owner: ActorId,
            actor: ActorId,
            element: Option<resonance_battle::Element>,
        ) -> Cue {
            Cue::Hit {
                source,
                owner,
                actor,
                position: [1., 2., 3.],
                element,
                contact_sound: self.sound,
                suppress_guard_sound: self.suppress,
                defender_voice: self.voice,
                attacker_voice: None,
                overlimit: false,
                stunned: self.stunned,
                defeated: self.defeated,
                repeated: false,
                result: resonance_battle::HitResult {
                    amount: 10,
                    hp_change: -10,
                    critical: self.critical,
                    guard: self.guard,
                    ..Default::default()
                },
            }
        }
    }

    fn actor_lines(frame: &BattleFrame, speaker: ActorId) -> Vec<(Sound, VoiceTiming)> {
        emitted!(frame, Cue::Voice { actor, sound, timing, .. } if *actor == speaker => (*sound, *timing)).collect()
    }

    #[test]
    fn neutral_weapon_sound_follows_live_equipment_and_skips_projectiles() -> Result<()> {
        let (_, mut frame) = contact_battle()?;
        let (action, owner, _) = frame.actions[0];
        let target = actor_id(1);
        let melee = ContactSource::Melee {
            actor: owner,
            action,
        };
        let projectile = ContactSource::Projectile(frame.projectiles[0].id);
        let fan = resonance_content::items::Key::new("items/paper-fan")?;
        let mut assets = contacts();
        assets
            .contact_audio
            .as_mut()
            .unwrap()
            .weapons
            .insert(fan.clone(), Sfx(15));
        let mut feedback = Feedback::new(assets, 1);
        for (equipped, source, element, explicit, expected) in [
            (true, melee, None, None, 15),
            (true, projectile, None, None, 10),
            (true, melee, Some(Fire), None, 11),
            (true, melee, None, Some(Sfx(16)), 16),
            (false, melee, None, None, 10),
        ] {
            frame.actors[owner].state.equipment.weapon = equipped.then(|| fan.clone());
            let hit = Reaction {
                sound: explicit,
                ..Default::default()
            }
            .hit(source, owner, target, element);
            feedback.events(&mut frame, [hit]);
            assert!(
                matches!(&frame.cues[..], [Cue::Hit { .. }, Cue::Sound { sound, .. }] if *sound == Sfx(expected))
            );
        }
        Ok(())
    }

    #[test]
    fn defeat_voices_preserve_same_update_speech_order() -> Result<()> {
        let (mut battle, admitted) = contact_battle()?;
        let action = admitted.actions[0].0;
        let [speaker, enemy] = [0, 1].map(actor_id);
        let mut feedback = Feedback::new(contacts(), 1);
        let hit = |guard, voice, stunned| {
            Reaction {
                guard,
                voice: Some(voice),
                stunned,
                ..Default::default()
            }
            .melee(action, enemy, speaker)
        };
        let block = hit(FIRST_BLOCK, DefenderVoice::Guard, false);
        let kill = Cue::EnemyDefeatedReaction { actor: speaker };
        let stop = Cue::StopVoice {
            actor: speaker,
            max_priority: VoicePriority::Announcement,
        };
        let summon = admitted.actors[speaker].voice(
            speaker,
            Stream(9),
            Announcement,
            None,
            true,
            VoiceTiming::default(),
        );
        // Contact reactions and the summon's explicit stop and announcement share one channel.
        for (events, expected, resolved) in [
            (vec![block.clone(), kill.clone()], vec![Some(3), Some(8)], 2),
            (vec![kill.clone(), block], vec![Some(8), Some(3)], 2),
            (
                vec![kill.clone(), stop.clone(), summon.clone()],
                vec![Some(8), None, Some(9)],
                1,
            ),
            (vec![stop, summon, kill], vec![None, Some(9), Some(8)], 1),
        ] {
            let mut ordered = battle.publish(events);
            let before = battle.ledger().achievements[speaker.index()].voices;
            feedback.resolve(&mut ordered, |actor| battle.record_voice(actor));
            let speech = ordered.cues.iter().filter_map(|cue| match *cue {
                Cue::Voice {
                    actor,
                    sound: Stream(line),
                    ..
                } if actor == speaker => Some(Some(line)),
                Cue::StopVoice { actor, .. } if actor == speaker => Some(None),
                _ => None,
            });
            observe!(format_args!("speech {expected:?}");
                speech.collect::<Vec<_>>() => expected;
                battle.ledger().achievements[speaker.index()].voices => before + resolved;
            );
        }

        // Sacrifice can defeat the caster after an unrelated hit on the same update.
        let caster = speaker;
        for (seed, defeat) in [(0, Stream(7)), (1, Named(5))] {
            feedback.random = Random::new(seed);
            let mut frame = battle.publish(vec![
                hit(GuardResult::None, DefenderVoice::Hurt, false),
                Cue::IncidentalDamage {
                    actor: caster,
                    amount: 90,
                },
                Cue::Defeated { actor: caster },
            ]);
            frame.actors[caster].hp = 0;
            frame.actors[caster].availability = Dead;
            let before = battle.ledger().achievements[caster.index()].voices;
            feedback.resolve(&mut frame, |actor| battle.record_voice(actor));
            let immediate = |line| (line, VoiceTiming::Immediate);
            observe!(format_args!("sacrifice seed {seed}");
                actor_lines(&frame, caster) => [immediate(Stream(1)), immediate(defeat)];
                battle.ledger().achievements[caster.index()].voices => before + 2;
            );
        }

        let profile = &mut feedback.assets().actors[0];
        profile.alternate_enemy_defeated = Some([Stream(10), Stream(11)]);
        profile.alternate_interrupted_cast = Some(Stream(12));
        profile.stunned = Some(Stream(13));
        // Cover all pairs of consecutive coin flips. Only the alternate KO needs both.
        for (seed, ko, interruption) in [(0, 8, 4), (1, 8, 4), (3, 11, 12), (5, 10, 12)] {
            let interruption_hit = hit(GuardResult::None, DefenderVoice::InterruptedCast, true);
            for (event, expected) in [
                (Cue::EnemyDefeatedReaction { actor: speaker }, ko),
                (interruption_hit, interruption),
            ] {
                feedback.random = Random::new(seed);
                let mut frame = battle.publish(vec![event]);
                feedback.resolve(&mut frame, |_| {});
                assert_eq!(
                    actor_lines(&frame, speaker),
                    [(Stream(expected), VoiceTiming::Immediate)]
                );
            }
        }
        Ok(())
    }

    #[test]
    fn contact_feedback_uses_resolved_hits_and_keeps_gameplay_unchanged() -> Result<()> {
        let (battle, admitted) = contact_battle()?;
        let action = admitted.actions[0].0;
        let [hero, enemy] = [0, 1].map(actor_id);
        let hit = |reaction: Reaction| reaction.melee(action, hero, enemy);
        let base = battle.snapshot();
        let gameplay_random = battle.random_state();

        let mut feedback = Feedback::new(
            Resources {
                common: Some(ResourceId(1)),
                tints: Some(std::sync::Arc::new(tints())),
                ..contacts()
            },
            99,
        );
        feedback.entry_voice = Some((hero, Stream(90)));
        feedback.assets().target_changed = Some(Sfx(108));
        let mut entry = base.clone();
        feedback.resolve(&mut entry, |_| {});
        assert!(
            emitted!(entry, Cue::Voice { actor, sound: Stream(90), centered: true, .. }
            if *actor == hero)
        );
        feedback.events(
            &mut entry,
            [Cue::TargetChanged {
                actor: hero,
                target: enemy,
            }],
        );
        observe!("target switch after entry";
            !emitted!(entry,Cue::Voice {..});
            emitted!(entry,Cue::GlobalSound {sound:Sfx(108), priority:1});
        );
        use DefenderVoice::*;
        use GuardResult::{Broken, None as Open};
        for (guard, role, hp, critical, impacts, sound, voice) in [
            (Open, InterruptedCast, 100, false, &[7, 12][..], 11, Some(4)),
            (FIRST_BLOCK, Guard, 100, false, &[1][..], 12, Some(3)),
            (Broken, Critical, 100, false, &[1, 0][..], 13, Some(6)),
            (Open, Hurt, 0, false, &[7, 12][..], 11, None),
            (Open, Hurt, 100, false, &[7, 12][..], 11, None),
            (Open, Critical, 100, true, &[7, 12, 16][..], 11, Some(6)),
        ] {
            let mut frame = base.clone();
            frame.actors[1].state.hp = hp;
            let reaction = Reaction {
                guard,
                critical,
                voice: Some(role),
                ..Default::default()
            };
            frame.cues = vec![hit(reaction)];
            let actors = frame.actors.clone();
            feedback.resolve(&mut frame, |_| {});
            let effects: Vec<_> =
                emitted!(frame, Cue::DeferredEffect(request) => request).collect();
            let appearances: Vec<_> = effects.iter().map(|r| r.appearance).collect();
            let expected = impacts.iter().copied().map(effect).collect::<Vec<_>>();
            assert_eq!(appearances, expected, "{role:?}");
            for request in effects {
                if request.appearance == effect(0) {
                    observe!("guard break";
                        request.origin => frame.actors[1].effect_origin();
                        request.follow => Some(EffectFollow::Center(enemy));
                        request.scale => frame.actors[1].effect_scale;
                    );
                } else {
                    assert_eq!(request.origin, [1., 2., 3.]);
                }
                let owner = if request.appearance == effect(16) {
                    hero
                } else {
                    enemy
                };
                observe!(format_args!("{role:?}"); request.target => enemy; request.owner => owner;);
            }
            let voices: Vec<_> = emitted!(frame, Cue::Voice { sound, .. } => *sound).collect();
            observe!(format_args!("{role:?}");
                emitted!(frame, Cue::Sound { sound: emitted, .. } if *emitted == Sfx(sound));
                voices.len() => 1;
                !emitted!(frame, Cue::Voice { action: Some(_), .. });
            );
            if let Some(voice) = voice {
                assert_eq!(voices[0], Stream(voice));
            } else {
                assert!([Stream(1), Stream(2)].contains(&voices[0]));
            }
            assert_eq!(frame.actors, actors);
            if hp == 0 {
                frame.actors[1].availability = Dead;
                frame.cues = vec![
                    hit(Reaction {
                        voice: None,
                        defeated: true,
                        ..reaction
                    }),
                    Cue::Defeated { actor: enemy },
                ];
                feedback.resolve(&mut frame, |_| {});
                assert_eq!(
                    actor_lines(&frame, enemy),
                    [(Named(5), VoiceTiming::EnemyDefeat { final_enemy: true })]
                );
            }
            if matches!(guard, GuardResult::Blocked { .. }) {
                for (authored, suppressed, expected) in [
                    (None, false, vec![Sfx(12)]),
                    (None, true, vec![]),
                    (Some(Sfx(107)), false, vec![Sfx(107), Sfx(12)]),
                    (Some(Sfx(107)), true, vec![Sfx(107)]),
                ] {
                    let mut guarded = frame.clone();
                    feedback.events(
                        &mut guarded,
                        [hit(Reaction {
                            sound: authored,
                            suppress: suppressed,
                            ..reaction
                        })],
                    );
                    let sounds: Vec<_> =
                        emitted!(guarded, Cue::Sound { sound, .. } => *sound).collect();
                    observe!(sounds => expected, guarded.actors => actors);
                }
            }
        }

        let recovery = |kind, nominal, applied| Cue::Recovered {
            floating: true,
            actor: hero,
            kind,
            nominal,
            applied,
        };
        let flash = Cue::ActorFlash {
            actor: hero,
            color: [40, 112, 40],
        };
        for kind in [Hp, Tp] {
            for nominal in [0, 10] {
                let mut capped = base.clone();
                feedback.events(&mut capped, [recovery(kind, nominal, 0)]);
                assert_eq!(
                    capped.cues.contains(&flash),
                    nominal > 0,
                    "{kind:?}, amount={nominal}"
                );
            }
        }
        feedback.assets().self_cure_notice = Some("Self Cure".into());
        feedback.assets().rescue_names[0] = "Angel's Tear".into();
        feedback.assets().actors[0].rescue_motion = Some(resonance_battle::MotionBinding {
            model: ResourceId(1),
            clip: 3,
        });
        feedback.assets().actors[0].breakfall = Some(BreakfallFeedback {
            voice: Some(Stream(19)),
            sound: Some(Sfx(15)),
        });
        let mut frame = admitted;
        frame.cues.extend([
            recovery(Hp, 10, 10),
            Cue::SelfCured { actor: hero },
            Cue::Breakfall { actor: hero },
            Cue::Rescued {
                actor: hero,
                kind: resonance_battle::RescueKind::AngelTear,
            },
            Cue::Landed {
                actor: hero,
                position: [5., 0., 0.],
            },
        ]);
        let notices: Vec<_> = frame
            .cues
            .iter()
            .filter_map(|cue| feedback.resources.notice(cue))
            .collect();
        assert_eq!(
            notices,
            [(hero, "Self Cure".into()), (hero, "Angel's Tear".into())]
        );
        feedback.resolve(&mut frame, |_| {});
        observe!("rescued actor";
            frame.cues.contains(&flash);
            emitted!(frame,Cue::EffectDuringPause(request) if request.appearance==effect(19));
            emitted!(frame,Cue::Effect(r) if r.appearance==effect(17) && r.origin==[5.,0.,0.]);
            emitted!(frame,Cue::Effect(r) if r.appearance==effect(15));
            emitted!(frame,Cue::Voice{actor,sound:Stream(19),..} if *actor==hero);
            frame.model_requests.iter().any(|request|matches!(request,
                ModelRequest::Play{actor,motion,..} if *actor==hero&&motion.clip==3));
        );
        let actor = &mut feedback.assets().actors[0];
        actor.overlimit = Some(OverLimitFeedback {
            bone: 1,
            scale: 1.25,
        });
        actor.overlimit_voice = Some(Stream(25));
        actor.technique_command = Some(Stream(24));
        actor.taunt = Some(Stream(21));
        actor.backstep = Some(Sfx(22));
        actor.charge_failed = Some(Stream(23));
        feedback.assets().acquisition_sound = Some(Sfx(77));
        feedback.assets().hammer = Some(effect(14));
        feedback.set_cast(CastingFeedback {
            chant_voice: Some(Stream(26)),
            self_chant_voice: Some(Stream(28)),
            release_voice: Some(Stream(27)),
            start_sound: Some(Sfx(109)),
            release_sound: Some(Sfx(123)),
            ..spell([3, 6, 50, 7])
        });
        let casting = Activity::Casting { held: false };
        use Activity::Recovering;
        use CastPhase::*;
        // phase, activity, first voice, start chime, first effect
        for (phase, activity, voice, chime, art) in [
            (Started, casting, None, true, None),
            (Started, Recovering, None, false, None),
            (Chanting, casting, None, false, Some(3)),
            (Chanting, Recovering, None, false, Some(3)),
            (Chanting, Activity::Hurt, None, false, None),
            (Charged, casting, None, false, Some(6)),
            (Stored, Recovering, None, false, Some(50)),
            (Incantation, casting, Some(26), false, None),
            (Incantation, Recovering, None, false, None),
            (SelfIncantation, casting, Some(28), false, None),
            (SelfIncantation, Recovering, None, false, None),
        ] {
            let mut frame = base.clone();
            frame.actors[hero].activity = activity;
            feedback.events(&mut frame, [cast(hero, phase)]);
            observe!(format_args!("{phase:?}, {activity:?}");
                emitted!(frame, Cue::Voice { sound, .. } => *sound).next() => voice.map(Stream);
                emitted!(frame, Cue::Sound { sound: Sfx(109), .. }) => chime;
                emitted!(frame, Cue::Effect(r) => r.appearance).next() => art.map(effect);
            );
        }
        let mut frame = base.clone();
        let hammer = frame.projectiles[0].id;
        frame.projectiles[0].position = [5., 80., 0.];
        frame.cues.extend([
            Cue::Taunted { actor: hero },
            Cue::Backstepped { actor: hero },
            Cue::OverLimitEntered {
                actor: hero,
                position: [0.; 3],
            },
            Cue::HammerRevenge { projectile: hammer },
            Cue::Casting {
                source: Some(base.actions[0].0),
                actor: hero,
                action: SPELL,
                phase: CastPhase::Released,
            },
            Cue::TechniqueQueued { actor: hero },
            Cue::Jumped {
                actor: hero,
                position: [2., 0., 3.],
            },
            Cue::Charged {
                actor: hero,
                level: resonance_battle::ChargeLevel::None,
            },
            Cue::GuardReady { actor: hero },
            Cue::UnisonReady,
        ]);
        feedback.resolve(&mut frame, |_| {});
        assert!(frame.models.is_empty());
        assert!(
            !emitted!(frame, Cue::EffectDuringPause(request) if request.appearance == effect(45))
        );
        let world = Mat4::from_translation(Vec3::new(10., 20., 30.)).to_cols_array_2d();
        frame.models.push(resonance_battle::ModelFrame {
            tint: [128; 4],
            blend_weight: 0.,
            world,
            particle_world: world,
            bones: crate::battle_view::fixtures::bones([
                Mat4::IDENTITY,
                Mat4::from_translation(Vec3::new(3., 4., 5.)),
            ]),
            ..crate::battle::fixtures::model(hero)
        });
        feedback.resolve_model_effects(&mut frame)?;
        assert!(emitted!(frame, Cue::EffectDuringPause(request)
                if request.appearance == effect(45)
                    && request.origin == [13., 24., 35.]
                    && request.scale == 1.25
                    && request.follow.is_none()));
        assert!(emitted!(frame, Cue::Effect(request)
                if request.origin == [2., 0., 3.]
                    && request.follow.is_none()));
        assert!(emitted!(frame, Cue::CustomLabel { right, .. } if right == "FAILED"));
        assert!(emitted!(frame, Cue::ExSkillLabel { .. }));
        assert!(emitted!(frame, Cue::GlobalSound { sound: Sfx(77), .. }));
        assert!(emitted!(frame, Cue::Sound { sound: Sfx(22), .. }));
        assert!(emitted!(frame, Cue::Effect(request)
                if request.appearance == effect(14)
                    && request.origin == [5., 80., 0.]
                    && request.follow == Some(EffectFollow::Projectile(hammer))));
        assert!(emitted!(frame, Cue::Sound { sound: Sfx(77), .. }));
        for expected in [Stream(21), Stream(23), Stream(24), Stream(25), Stream(27)] {
            assert!(emitted!(frame, Cue::Voice { sound, .. } if *sound == expected));
        }
        assert!(
            emitted!(frame, Cue::Voice { sound: Stream(27), action: Some(action), .. }
                if *action == base.actions[0].0)
        );
        assert!(emitted!(frame, Cue::Effect(request) if request.appearance == effect(7)));
        assert!(emitted!(frame, Cue::Notice { actor, action: SPELL, .. } if *actor == hero));
        for (phase, deferred) in [
            (CastPhase::SceneOpening, false),
            (CastPhase::Released, false),
            (CastPhase::SceneOpening, true),
        ] {
            let config = feedback
                .assets()
                .actions
                .get_mut(&SPELL)
                .unwrap()
                .cast
                .as_mut()
                .unwrap();
            config.opening_effect = Some(effect(37));
            config.deferred_notice = deferred;
            let mut frame = base.clone();
            feedback.events(&mut frame, [cast(hero, phase)]);
            let opening = phase == CastPhase::SceneOpening;
            let n = usize::from(opening);
            observe!(format_args!("{phase:?} deferred={deferred}");
                emitted!(frame, Cue::InitializedEffect(r) if r.appearance == effect(37)) => opening;
                emitted!(frame, Cue::Effect(r) if r.appearance == effect(7)) => !opening;
                emitted!(frame, Cue::Voice { .. } => ()).count() => n;
                emitted!(frame, Cue::Sound { .. } => ()).count() => n;
                emitted!(frame, Cue::Notice { .. } => ()).count() => usize::from(opening && !deferred);
            );
        }
        observe!(battle.snapshot() => base, battle.random_state() => gameplay_random);
        Ok(())
    }

    #[test]
    fn impacts_route_hold_expire_and_end_without_changing_gameplay() {
        let actors: Vec<_> = [
            (Side::Party, Control::Manual, 3),
            (Side::Party, Control::SemiAuto, 1),
            (Side::Party, Control::Auto, 2),
            (Side::Enemy, Control::Enemy, 0),
        ]
        .into_iter()
        .enumerate()
        .map(|(index, (side, control, slot))| {
            let mut actor = crate::test_support::actor(side, 100, 20);
            actor.control = control;
            actor.control_slot = resonance_battle::ControllerPort::from_index(slot).unwrap();
            actor.position[0] = index as f32 * 100.;
            actor
        })
        .collect();
        let prepared = crate::test_support::prepare_battle(actors).unwrap();
        let leader = prepared.actor_ids().next().unwrap();
        let battle = prepared
            .with_camera(CameraDefinition {
                leader,
                stage_pitch: 0.,
                auto_zoom: false,
                yaw_limits: None,
            })
            .unwrap()
            .finish()
            .unwrap();
        let base = battle.snapshot();
        let mut feedback = Feedback::default();
        let shake = |duration, amplitude| Cue::Shake {
            duration,
            amplitude,
        };
        let damage = |actor| Cue::IncidentalDamage { actor, amount: 2 };
        let sample = |feedback: &mut Feedback, paused, cues: Vec<_>| {
            let mut frame = base.clone();
            frame.cues = cues;
            feedback.advance(&mut frame, paused, &[]);
            frame
        };
        let offset =
            |frame: &BattleFrame| frame.camera.unwrap().eye[1] - base.camera.unwrap().eye[1];
        let routed = [false, true, false, true];
        let initial = sample(&mut feedback, false, vec![shake(12, 8)]);
        assert_eq!(initial.camera, base.camera);
        let mut frame = initial;
        for expected in [0., 4.] {
            frame = sample(&mut feedback, false, vec![]);
            assert_eq!(offset(&frame), expected);
        }
        observe!("party impact";
            feedback.motors(false) => routed;
            frame.actors => base.actors;
            battle.snapshot() => base;
            sample(&mut feedback,true,vec![]).camera => frame.camera;
            feedback.motors(true) => [false; 4];
            feedback.motors(false) => routed;
        );
        frame = sample(&mut feedback, false, vec![shake(0, 0)]);
        observe!(offset(&frame) => 4., sample(&mut feedback, true, vec![]).camera => frame.camera);
        for _ in 0..40 {
            frame = sample(&mut feedback, false, vec![]);
        }
        observe!("impact expired"; frame => base; feedback.motors(false) => [false; 4];);

        let automatic = battle.actor_ids().nth(2).unwrap();
        frame = sample(
            &mut feedback,
            false,
            vec![damage(leader), damage(automatic)],
        );
        observe!("only the player gets rumble";
            feedback.motors(false) => [false, false, false, true];
            frame.camera => base.camera;
        );
        frame = sample(&mut feedback, false, vec![shake(120, 100)]);
        assert_eq!(frame.camera, base.camera);
        for expected in [0., 50., 50., 0.].into_iter().cycle().take(120) {
            frame = sample(&mut feedback, false, vec![]);
            assert_eq!(offset(&frame), expected);
        }
        observe!("long shake expired"; frame => base; feedback.motors(false) => [false; 4];);

        sample(&mut feedback, false, vec![shake(12, 8)]);
        frame = base.clone();
        frame.recognized_result = Some(BattleResult::Victory);
        feedback.advance(&mut frame, true, &[]);
        observe!("victory"; frame.camera => base.camera; feedback.motors(false) => [false; 4];);
    }
}
