//! Bind the party action table to the encounter's model, sound, and effect banks.
use super::Technique;
use crate::battle::{
    authored::audio_or_movement, encounter::resources::Resources, model::ModelSource, normal,
};
use anyhow::{Context, Result, ensure};
use resonance_battle::{AttackEvent, AttackPose, Playback, PreparedAttack};
use resonance_content::{
    action::TechniqueTrack as Attack,
    battle_action::ActionPose,
    battle_martial::{PoseStart, PoseStep, TrackEvent, elapse_events, gameplay_tick},
    battle_normal::{Event, ProjectileRef},
    sound::Role,
};

type TimedEvent<H, E, S, V, P, F> = (u16, Event<H, E, S, V, P, F>);

pub(super) struct Continuation {
    attempt: u16,
    rates: Vec<(u16, f32)>,
    contacts: u16,
}

fn rate_change<H, E, S, V, P, F>((at, event): &TimedEvent<H, E, S, V, P, F>) -> Option<(u16, f32)> {
    match event {
        Event::AnimationRate(rate) => Some((*at, *rate)),
        _ => None,
    }
}

impl Continuation {
    pub(super) fn at_steal(attempt: u16, original: &Attack, resolved: &Attack) -> Result<Self> {
        // The attempt uses elapsed ticks, but clip completion needs the original
        // rate clock. Blend holds preserve the order of rate changes.
        let rates = original
            .events
            .iter()
            .filter_map(rate_change)
            .zip(resolved.events.iter().filter_map(rate_change))
            .take_while(|(_, (tick, _))| *tick <= attempt)
            .map(|(source, _)| source)
            .collect();
        let contacts = resolved
            .events
            .iter()
            .take_while(|(tick, _)| *tick <= attempt)
            .filter(|(_, event)| matches!(event, Event::Contact(_)))
            .count()
            .try_into()?;
        Ok(Self {
            attempt,
            rates,
            contacts,
        })
    }
}

/// Flatten completion-relative poses once the character's motion lengths are known.
pub(crate) fn append_poses<H, E, S, V, P, F>(
    sequence: &[PoseStep],
    events: &mut Vec<TimedEvent<H, E, S, V, P, F>>,
    motion_duration: impl Fn(u16) -> Option<f32>,
    blend_timing: bool,
    mut rate_controls: Vec<(u16, f32)>,
) -> Result<Vec<(u16, u8)>> {
    if sequence.is_empty() {
        return Ok(Vec::new());
    }
    rate_controls.extend(events.iter().filter_map(rate_change));
    // Source rate commands follow their sample. Elapsed commands already
    // name the update on which the model applies the new rate.
    if blend_timing {
        for (at, _) in &mut rate_controls {
            *at = at
                .checked_add(1)
                .context("martial animation rate exceeds timeline limit")?;
        }
    }
    let mut previous: Option<(u16, ActionPose)> = None;
    let mut holds = Vec::new();
    for step in sequence {
        let at = match step.start {
            PoseStart::At(at) => at,
            PoseStart::AfterPrevious => {
                let (start, pose) = previous.context("pose continuation has no preceding pose")?;
                let motion_end =
                    motion_duration(pose.clip).context("missing continued martial motion")?;
                // Source tracks apply blend holds later, to all event types.
                let blend = if blend_timing { 0 } else { pose.blend };
                Playback {
                    clip: pose.clip,
                    frame: pose.start,
                    rate: pose.rate,
                    repeat: pose.repeat,
                }
                .completion_tick(
                    start,
                    pose.end.unwrap_or(motion_end),
                    blend,
                    &rate_controls,
                )?
            }
        };
        ensure!(
            previous.is_none_or(|(start, _)| at >= start),
            "martial pose sequence moves backwards"
        );
        holds.push((at, step.pose.blend));
        events.push((at, Event::Pose(step.pose)));
        previous = Some((at, step.pose));
    }
    Ok(holds)
}

/// Remap only the copied track. The model's original slot remains available
/// to every other action, including its ordinary idle recovery.
fn bind_motions(attack: &mut Attack, motions: &std::collections::BTreeMap<u16, u16>) {
    if motions.is_empty() {
        return;
    }
    let bind = |pose: &mut ActionPose| {
        if let Some(&slot) = motions.get(&pose.clip) {
            pose.clip = slot;
        }
    };
    for (_, event) in &mut attack.events {
        if let Event::Pose(pose) = event {
            bind(pose);
        }
    }
    for step in &mut attack.pose_sequence {
        bind(&mut step.pose);
    }
    if let Some(pose) = &mut attack.finish_pose {
        bind(pose);
    }
}

/// Imported recipes defer their native clock conversion until clip lengths are known.
fn resolve_timing(
    attack: &mut Attack,
    continuation: Option<Continuation>,
    motion_duration: impl Fn(u16) -> Option<f32>,
) -> Result<()> {
    let explicit = attack.events.len();
    let (attempt, rates, contacts) = continuation
        .map(|branch| (Some(branch.attempt), branch.rates, branch.contacts))
        .unwrap_or_default();
    let blend_timing = std::mem::take(&mut attack.blend_timing);
    let holds = append_poses(
        &attack.pose_sequence,
        &mut attack.events,
        motion_duration,
        blend_timing,
        rates,
    )?;
    if blend_timing {
        let elapsed = |at: u16| -> Result<u16> {
            if at == 0 {
                return Ok(0);
            }
            gameplay_tick(at, 0, &holds)
        };
        elapse_events(&mut attack.events, &holds, contacts)?;
        attack.duration = elapsed(attack.duration)?
            .checked_sub(1)
            .context("empty martial action")?;
        attack.chain_at = attack
            .chain_at
            .map(elapsed)
            .transpose()?
            .filter(|at| *at <= attack.duration);
        for (at, _) in attack.presentation.iter_mut().flatten() {
            *at = elapsed(*at)?;
        }
    }
    // Both steal paths share these releases. Check them against each resolved
    // clock, excluding generated pose continuations and contact lifetimes.
    let end = attack.duration;
    let check = |field: &str, index, at| {
        ensure!(
            at <= end,
            "{field}[{index}] starts at tick {at} after the final tick {end}"
        );
        Ok(())
    };
    for (index, (at, _)) in attack.events[..explicit].iter().enumerate() {
        check("events", index, *at)?;
    }
    for (index, step) in attack.pose_sequence.drain(..).enumerate() {
        if matches!(step.start, PoseStart::At(_)) {
            check("pose_sequence", index, attack.events[explicit + index].0)?;
        }
    }
    for (index, (at, _)) in attack.presentation.iter().flatten().enumerate() {
        check("presentation", index, *at)?;
    }
    for (index, launch) in attack.launches.iter().enumerate() {
        check("launches", index, launch.at)?;
    }
    for (index, wave) in attack.shockwaves.iter().enumerate() {
        check("shockwaves", index, wave.at)?;
    }
    if let Some(attempt) = attempt {
        // Explicit success events include the attempt tick. Sequence poses there
        // have already run on the original track, before the attempt.
        let poses = attack.events.split_off(explicit);
        for (index, (at, _)) in attack.events.iter().enumerate() {
            ensure!(
                *at >= attempt,
                "steal.success_events[{index}] at tick {at} precedes the attempt at tick {attempt}"
            );
        }
        attack
            .events
            .extend(poses.into_iter().filter(|(at, _)| *at > attempt));
    }
    // A stable sort keeps explicit commands before sequence poses on ties.
    attack.events.sort_by_key(|(at, _)| *at);
    Ok(())
}

impl Resources<'_> {
    pub(in crate::battle) fn martial_effect(
        &mut self,
        bank: &crate::battle::EffectResource,
        member: u16,
    ) -> Result<AttackEvent> {
        Ok(AttackEvent::ActionEffect {
            appearance: self.prepared.effect_member(bank, member)?,
            origin: resonance_battle::AttackOrigin::ActorRoot,
        })
    }
}

/// Techniques and Unison participants play the same model-slot commands.
/// Only their audio selectors and projectile banks differ.
pub(in crate::battle) struct ModelTrack<'a> {
    pub model: &'a resonance_battle::ModelDefinition,
    pub bank: Option<&'a crate::battle::EffectResource>,
    pub local: Option<&'a crate::battle::EffectResource>,
    pub manual_trails: bool,
}

impl ModelTrack<'_> {
    pub(in crate::battle) fn push<S, V>(
        &self,
        resources: &mut Resources<'_>,
        events: &mut Vec<(u16, AttackEvent)>,
        at: u16,
        command: &TrackEvent<S, V>,
        other: impl FnOnce(&mut Resources<'_>) -> Result<Option<AttackEvent>>,
    ) -> Result<()> {
        let hit = |resources: &mut Resources<'_>, source| {
            resources
                .prepared
                .native_hit(source, resources.recoil, resources.sound, self.bank)
        };
        let event = match command {
            Event::Pose(value) => AttackEvent::Pose(self.model.action_pose(*value)?),
            Event::Contact(contact) => {
                if let Some(trail) = normal::contact_trail(contact, self.manual_trails)? {
                    events.push((at, trail));
                }
                normal::contact_event(contact, Some(self.model), hit(resources, &contact.hit)?)?
            }
            Event::Throw {
                slot,
                flight,
                radius,
                hit: source,
            } => AttackEvent::Throw(std::sync::Arc::new(normal::flight(
                *slot,
                *flight,
                *radius,
                hit(resources, source)?,
            ))),
            Event::Projectile {
                member: ProjectileRef::Named(key),
                ..
            } => AttackEvent::projectile(resources.projectile(key, None, None)?),
            Event::Projectile {
                member: ProjectileRef::Resident(member),
                hit,
                feedback,
            } => {
                let row = resources.projectiles.member(u16::from(*member))?;
                let hit = hit.as_ref().context("missing martial projectile hit")?;
                AttackEvent::projectile(resources.martial_projectile(row, hit, *feedback, None)?)
            }
            Event::EmitProjectile {
                definition,
                hit,
                feedback,
            } => AttackEvent::projectile(
                resources.martial_projectile(definition, hit, *feedback, self.local)?,
            ),
            Event::Effect(member) => resources.martial_effect(
                self.bank
                    .context("action effect requires an effects bank")?,
                *member,
            )?,
            _ => {
                let Some(event) = other(resources)? else {
                    return Ok(());
                };
                event
            }
        };
        events.push((at, event));
        Ok(())
    }
}

impl Technique<'_> {
    pub(super) fn prepare_authored_attack(
        self,
        resources: &mut Resources<'_>,
        model: Option<&resonance_battle::ModelDefinition>,
        attack: &mut Attack,
    ) -> Result<PreparedAttack> {
        let mut definition = self.prepare_track(resources, model, attack, None)?;
        self.append_callbacks(resources, model, attack, &mut definition.events)?;
        super::default_notice(&mut definition.events);
        definition.events.sort_by_key(|(at, _)| *at);
        Ok(definition)
    }

    pub(super) fn prepare_track(
        self,
        resources: &mut Resources<'_>,
        model: Option<&resonance_battle::ModelDefinition>,
        attack: &mut Attack,
        continuation: Option<Continuation>,
    ) -> Result<PreparedAttack> {
        let model = model.context("missing martial action model")?;
        let opening = continuation.is_none();
        bind_motions(attack, self.motions);
        resolve_timing(attack, continuation, |clip| {
            model
                .motions
                .get(&clip)
                .map(|motion| motion.duration_frames)
        })?;
        let local = resources
            .arte_scenes
            .get(&resonance_battle::ArteScene::Skill(self.catalogue))
            .and_then(|scene| scene.bank.clone());
        let effect_bank = if attack.skill_effects {
            local
                .as_ref()
                .context("martial action has no stored skill artwork")?
                .clone()
        } else {
            resources.techniques.clone()
        };
        let pose = |source: ActionPose| -> Result<AttackPose> {
            crate::battle::model::action_pose(Some(model), source)
                .context("missing martial action pose")
        };
        // Grounded arte movement loses this speed each gameplay tick.
        const GROUND_BRAKING: f32 = 0.55;
        let mut events = Vec::new();
        if opening {
            events.push((0, AttackEvent::Braking(GROUND_BRAKING)));
            if let Some(delay) = &attack.chain_delay {
                events.push((
                    0,
                    AttackEvent::DelayChainBelowProficiency {
                        minimum: delay.minimum_proficiency,
                        ticks: delay.ticks,
                    },
                ));
            }
            if let Some(member) = attack.effect.filter(|_| !attack.skill_effects) {
                events.push((0, resources.martial_effect(&effect_bank, member)?));
            }
        }
        let track = ModelTrack {
            model,
            bank: Some(&effect_bank),
            local: local.as_ref(),
            manual_trails: attack.manual_trails,
        };
        let empty = resources.party_null_motions.get(self.owner).copied();
        for (at, event) in &attack.events {
            if let Event::Pose(value) = event
                && !model.motions.contains_key(&value.clip)
                && empty.is_some_and(|slots| slots.contains(&value.clip))
            {
                continue;
            }
            track.push(resources, &mut events, *at, event, |resources| {
                // A muted technique still schedules the weighted voice draw.
                audio_or_movement(event, true, |key, role| {
                    if role == Role::ActionVoice {
                        resources.voices.absolute_keyed(
                            ModelSource::Party(self.owner.clone()),
                            Some(key),
                            &mut resources.sound,
                        )
                    } else {
                        (resources.sound)(resources.voices.sound(key, role)?)
                    }
                })
            })?;
        }
        let already_idle = attack
            .events
            .iter()
            .rev()
            .find(|(at, event)| {
                *at <= attack.duration && matches!(event, Event::Pose(_) | Event::AnimationRate(_))
            })
            .is_some_and(|(_, event)| {
                matches!(event, Event::Pose(pose)
                    if pose.clip == 0 && pose.start == 0. && pose.end.is_none()
                        && pose.rate == 0.5)
            });
        if let Some(finish_pose) = attack.finish_pose {
            // The strike and launch keep their own times. Only the final
            // pose waits for the floor, with its own blend and motion.
            events.push((
                attack.duration,
                AttackEvent::Land {
                    pose: Some(pose(finish_pose)?),
                    effect: None,
                    settle: None,
                    recovery_pose: None,
                },
            ));
        } else if !already_idle {
            events.push((
                attack.duration,
                AttackEvent::Pose(pose(ActionPose {
                    clip: crate::battle::model::MotionRole::Idle.id(),
                    start: 0.,
                    end: None,
                    rate: 0.5,
                    blend: u8::try_from(attack.recovery).unwrap_or(u8::MAX),
                    repeat: true,
                })?),
            ));
        }
        if let Some(member) = attack.effect.filter(|_| attack.skill_effects && opening) {
            events.push((
                0,
                AttackEvent::InitializedActionEffect {
                    appearance: resources.prepared.effect_member(&effect_bank, member)?,
                    origin: resonance_battle::AttackOrigin::ActorRoot,
                },
            ));
        }
        Ok(PreparedAttack {
            events,
            rearm_on_blend: attack.rearm_on_blend,
            chain_at: attack.chain_at,
            recovery: attack.recovery,
            ..PreparedAttack::new(attack.duration)
        })
    }

    pub(super) fn append_callbacks(
        self,
        resources: &mut Resources<'_>,
        model: Option<&resonance_battle::ModelDefinition>,
        attack: &mut Attack,
        events: &mut Vec<(u16, AttackEvent)>,
    ) -> Result<()> {
        if let Some(shots) = attack.shots {
            resources.shot_events(attack, shots, events)?;
        }
        if let Some(burst) = &attack.contact_burst {
            let at = attack
                .launches
                .first()
                .context("missing contact burst release")?
                .at;
            events.push((at, resources.contact_burst(burst)?));
        }
        if let Some(seal) = attack.seal {
            resources.seal_events(&attack.launches, &attack.callback_hits, seal, events)?;
        }
        for (at, event) in attack.presentation.take().into_iter().flatten() {
            events.push((
                at,
                resources.skill_presentation(
                    Some(self.owner),
                    Some(self.catalogue),
                    model,
                    event,
                )?,
            ));
        }
        resources.shockwaves(&attack.shockwaves, events)?;
        // Imported throws follow presentation and shockwaves on the same tick.
        if let Some(hammer) = attack.hammer.take() {
            resources.hammer_events(&attack.launches, hammer, events)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{from_value, json};

    fn after(attempt: u16) -> Option<Continuation> {
        Some(Continuation {
            attempt,
            rates: Vec::new(),
            contacts: 0,
        })
    }

    #[test]
    fn camera_shot_deadline_uses_elapsed_ticks_across_blends() -> Result<()> {
        use resonance_battle::{
            ActionDefinition, Actor, Control, EquipmentAttributes, PreparedBattle, Side,
        };
        use resonance_content::{
            action::{Definition, Execution},
            resources::Resource,
        };

        let prepare = |length| -> Result<()> {
            let key = |tick| json!({"tick":tick,"focus_offset":[0,85,0],"distance":950,"yaw":20,"pitch":5});
            let action: Definition = from_value(json!({"execution":{"kind":"technique","track":{
                "duration":10,"recovery":2,"blend_timing":true,
                "pose_sequence":[
                    {"start":{"at":0},"pose":{"clip":"slot-34","blend":3}},
                    {"start":{"at":2},"pose":{"clip":"slot-35","blend":4}}
                ],
                "events":[[1,{"camera_shot":{"vertical_fov_degrees":40,"keys":[key(0),key(length)]}}]]
            }}}))?;
            action.validate()?;
            let Execution::Technique { mut track, .. } = action.execution else {
                unreachable!()
            };
            resolve_timing(&mut track, None, |_| None)?;
            // The first blend moves the shot to tick 4. Both blends delay recovery to tick 15.
            let (at, shot) = &track.events[1];
            assert_eq!((*at, track.duration), (4, 15));
            let mut attack = PreparedAttack::new(track.duration);
            attack.events.push((*at, normal::movement_event(shot)?));
            let actor = Actor::new(
                Side::Party,
                Control::Manual,
                EquipmentAttributes::new(100, 30, Default::default()),
            );
            let actions = vec![ActionDefinition::attack(attack, 0)];
            PreparedBattle::new(vec![(actor, Default::default())], actions.into(), 1)?.finish()?;
            Ok(())
        };
        prepare(11)?;
        let error = prepare(12).unwrap_err();
        assert!(
            format!("{error:#}")
                .contains("camera_shot starting at tick 4 exceeds the final tick 15"),
            "{error:#}"
        );
        Ok(())
    }

    #[test]
    fn resolved_deadline_bounds_starts_but_not_contact_lifetimes() -> Result<()> {
        let mut track: Attack = from_value(json!({
            "duration":10, "recovery":2, "blend_timing":true,
            "events":[[10, {"reaction_armor":0}]],
            "launches":[{"at":9}],
            "shockwaves":[{"at":9,"hit":{"kind":"slash","power":"normal"},
                "offset":[0,20,40],"lifetime":20,"size":90.0}]
        }))?;
        let resolve = |mut track: Attack| resolve_timing(&mut track, after(4), |_| None);
        let rejects = |track: &Attack, field: &str| {
            let error = resolve(track.clone()).unwrap_err();
            assert!(error.to_string().contains(field), "{error}");
        };
        rejects(&track, "events[0]");
        track.events[0].0 = 9;
        resolve(track.clone())?;
        track.launches[0].at = 10;
        rejects(&track, "launches[0]");
        track.launches[0].at = 9;
        track.shockwaves[0].at = 10;
        rejects(&track, "shockwaves[0]");
        Ok(())
    }

    #[test]
    fn steal_keeps_prior_rate_changes_on_the_pose_clock_only() -> Result<()> {
        for blend_timing in [false, true] {
            let mut primary: Attack = from_value(json!({
                "duration":60, "recovery":3, "blend_timing":blend_timing,
                "events":[[1, {"animation_rate":1.0}], [18, {"animation_rate":0.25}]],
                "pose_sequence":[
                    {"start":{"at":0}, "pose":{"clip":"slot-34","rate":0.5,"blend":3}},
                    {"start":"after_previous", "pose":{"clip":"slot-35","rate":0.5}},
                    {"start":"after_previous", "pose":{"clip":"idle"}}
                ]
            }))?;
            let mut success = primary.clone();
            resolve_timing(&mut primary, None, |_| Some(10.))?;
            let branch = Continuation::at_steal(16, &success, &primary)?;
            success.events = vec![(17, Event::AnimationRate(1.0))];
            resolve_timing(&mut success, Some(branch), |_| Some(10.))?;
            assert!(
                matches!(
                    success.events.as_slice(),
                    [
                        (_, Event::AnimationRate(1.0)),
                        (_, Event::Pose(ActionPose { clip: 0, .. }))
                    ]
                ),
                "{:?}",
                success.events
            );
            assert!(success.events[1].0 < primary.events.last().unwrap().0);
        }
        Ok(())
    }

    #[test]
    fn steal_continues_the_contact_clock_through_the_attempt() -> Result<()> {
        let mut main: Attack = from_value(json!({
            "duration":20,"recovery":3,"blend_timing":true,
            "events":[[2,{"contact":{"duration":1,"groups":[0],"shape":{"kind":"box"},
                "radius":10.0,"height":10.0,"hit":{"kind":"slash","power":"normal"}}}],
                [6,{"projectile":{"member":1,"hit":{"kind":"slash","power":"normal"}}}]]
        }))?;
        let mut success = main.clone();
        resolve_timing(&mut main, None, |_| None)?;
        let branch = Continuation::at_steal(5, &success, &main)?;
        let shot = success.events.pop().unwrap().1;
        success.events = vec![(4, shot.clone()), (6, shot)];
        resolve_timing(&mut success, Some(branch), |_| None)?;
        assert_eq!(success.events[0].0, 5);
        assert_eq!(success.events[1].0, main.events[1].0);
        Ok(())
    }

    #[test]
    fn steal_presentation_uses_the_blends_reached_on_each_path() -> Result<()> {
        let mut main: Attack = from_value(json!({
            "duration":40, "recovery":3, "blend_timing":true, "events":[],
            "presentation":[[12,{"notice":{"text":"Follow-up","duration":8}}]],
            "pose_sequence":[
                {"start":{"at":0}, "pose":{"clip":"slot-34","rate":1.0,"blend":0}},
                {"start":"after_previous", "pose":{"clip":"slot-35","blend":10}}
            ]
        }))?;
        let mut success = main.clone();
        resolve_timing(&mut main, None, |_| Some(8.))?;
        success.duration = 15;
        success.events = vec![(3, Event::AnimationRate(0.25))];
        resolve_timing(&mut success, after(3), |_| Some(8.))?;
        assert_eq!(main.presentation.unwrap()[0].0, 21);
        assert_eq!(success.presentation.unwrap()[0].0, 12);
        assert_eq!(success.duration, 14);
        Ok(())
    }

    #[test]
    fn success_events_replace_same_tick_sequence_poses() -> Result<()> {
        let mut track: Attack = from_value(json!({
            "duration":136, "recovery":8,
            "events":[[64, {"reaction_armor":60}], [64, {"pose":{"clip":"slot-55"}}]],
            "pose_sequence":[
                {"start":{"at":64}, "pose":{"clip":"slot-53"}},
                {"start":{"at":74}, "pose":{"clip":"slot-54"}}
            ]
        }))?;
        resolve_timing(&mut track, after(64), |_| None)?;
        assert!(matches!(
            track.events.as_slice(),
            [
                (64, Event::ReactionArmor(60)),
                (64, Event::Pose(ActionPose { clip: 55, .. })),
                (74, Event::Pose(ActionPose { clip: 54, .. })),
            ]
        ));
        Ok(())
    }

    #[test]
    fn success_events_must_reach_the_attempt_after_blend_holds() -> Result<()> {
        let mut track: Attack = from_value(json!({
            "duration":136, "recovery":8, "blend_timing":true,
            "events":[[60, {"reaction_armor":60}]],
            "pose_sequence":[{"start":{"at":0}, "pose":{"clip":"slot-53", "blend":4}}]
        }))?;
        let error = resolve_timing(&mut track.clone(), after(65), |_| None).unwrap_err();
        assert_eq!(
            error.to_string(),
            "steal.success_events[0] at tick 64 precedes the attempt at tick 65"
        );
        resolve_timing(&mut track, after(64), |_| None)?;
        assert!(matches!(
            track.events.as_slice(),
            [(64, Event::ReactionArmor(60))]
        ));
        Ok(())
    }

    #[test]
    fn elapsed_rate_controls_apply_on_the_authored_update() -> Result<()> {
        for (blend, expected) in [(0, 3), (1, 3), (3, 6)] {
            let pose = ActionPose {
                clip: 1,
                start: 0.,
                end: None,
                blend,
                rate: 0.5,
                repeat: false,
            };
            let mut events: Vec<(u16, Event)> = vec![(1, Event::AnimationRate(1.))];
            let poses =
                [PoseStart::At(0), PoseStart::AfterPrevious].map(|start| PoseStep { start, pose });
            append_poses(&poses, &mut events, |_| Some(2.), false, Vec::new())?;
            assert_eq!(events.last().unwrap().0, expected);
        }
        Ok(())
    }

    #[test]
    fn only_clip_relative_poses_can_start_after_the_resolved_end() -> Result<()> {
        let mut track: Attack = from_value(json!({
            "duration":10,"recovery":2,"blend_timing":true,"events":[],
            "pose_sequence":[
                {"start":{"at":0}, "pose":{"clip":"slot-34","blend":4}},
                {"start":{"at":10}, "pose":{"clip":"idle"}}
            ]
        }))?;
        let error = resolve_timing(&mut track.clone(), None, |_| None).unwrap_err();
        assert_eq!(
            error.to_string(),
            "pose_sequence[1] starts at tick 14 after the final tick 13"
        );
        track.pose_sequence[1].start = PoseStart::AfterPrevious;
        resolve_timing(&mut track, None, |_| Some(24.))?;
        assert!(track.events[1].0 > track.duration);
        Ok(())
    }

    #[test]
    fn local_technique_clip_controls_pose_completion_only() -> Result<()> {
        use resonance_content::{action, resources::Resource};
        let action: action::Definition = from_value(json!({
            "motions": {"slot-34": {"file":"battle/artes/kick/kick.glb"}},
            "execution": {"kind":"technique", "track": {
                "duration":28, "chain_at":22, "recovery":3,
                "events":[[0, {"gravity":0.1}], [6, {"forward":4.0}]],
                "pose_sequence":[
                    {"start":{"at":0}, "pose":{"clip":"slot-34", "blend":3, "rate":1.0}},
                    {"start":"after_previous", "pose":{"clip":"idle"}}
                ],
                "steal":{"attempt_at":8,"luck_divisor":10,"success_duration":20,
                    "success_events":[[8,{"pose":{"clip":"slot-34"}}]]}
            }}
        }))?;
        action.validate()?;
        let action::Execution::Technique { mut track, .. } = action.execution else {
            unreachable!()
        };
        let motions = [(34, 400)].into();
        bind_motions(&mut track, &motions);
        resolve_timing(&mut track, None, |slot| (slot == 400).then_some(2.))?;
        assert_eq!((track.duration, track.chain_at), (28, Some(22)));
        assert!(matches!(
            track.events.as_slice(),
            [
                (0, Event::Gravity(_)),
                (0, Event::Pose(ActionPose { clip: 400, .. })),
                (6, Event::Forward(_)),
                (6, Event::Pose(ActionPose { clip: 0, .. }))
            ]
        ));
        track.events = track.steal.take().unwrap().success_events;
        bind_motions(&mut track, &motions);
        assert!(matches!(
            track.events[0],
            (8, Event::Pose(ActionPose { clip: 400, .. }))
        ));
        Ok(())
    }

    #[test]
    fn consecutive_kicks_follow_clip_completion_and_blends() -> Result<()> {
        let mut attack: Attack = from_value(json!({
            "duration":75, "chain_at":65, "recovery":10, "blend_timing":true, "rearm_on_blend":true,
            "events":[[0, {"gravity":0.1}], [46, {"forward":7.0}]],
            "pose_sequence":[
                {"start":{"at":0}, "pose":{"clip":"slot-34", "blend":4, "rate":0.5}},
                {"start":"after_previous", "pose":{"clip":"slot-35", "blend":0, "end":10.0, "rate":0.5}},
                {"start":"after_previous", "pose":{"clip":"slot-44", "blend":4, "start":10.0, "rate":0.45}}
            ]
        }))?;
        resolve_timing(&mut attack, None, |clip| match clip {
            34 => Some(12.),
            35 => Some(22.),
            _ => None,
        })?;
        assert!(matches!(
            attack.events.as_slice(),
            [
                (0, Event::Pose(_)),
                (4, Event::Gravity(0.1)),
                (29, Event::Pose(_)),
                (50, Event::Forward(7.)),
                (50, Event::Pose(_)),
            ]
        ));
        assert_eq!(attack.duration, 81);
        assert!(attack.pose_sequence.is_empty());
        // Re-preparation must not count the same blend holds twice.
        resolve_timing(&mut attack, None, |_| None)?;
        assert_eq!(attack.duration, 81);
        Ok(())
    }
}
