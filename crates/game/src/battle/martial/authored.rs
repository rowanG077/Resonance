//! Bind the party action table to the encounter's model, sound, and effect banks.
use super::{Sound, Technique};
use crate::battle::encounter::resources::Resources;
use anyhow::{Context, Result, bail, ensure};
use resonance_battle::{AttackEvent, AttackPose, PreparedAttack};
use resonance_content::{
    battle_action::ActionPose,
    battle_martial::{Attack, PoseStart, PoseStep, animation_rate_tick, gameplay_tick, pose_tick},
    battle_normal::Event,
};

type TimedEvent<H, E, S, V, P, F> = (u16, Event<H, E, S, V, P, F>);

fn pose_completion(start: u16, pose: ActionPose, end: f32, controls: &[(u16, f32)]) -> Result<u16> {
    ensure!(
        !pose.repeat && pose.rate.is_finite() && pose.rate >= 0.,
        "pose continuation requires a finite forward motion"
    );
    ensure!(
        end.is_finite() && pose.start.is_finite() && end >= pose.start,
        "invalid continued martial motion length"
    );
    let (mut frame, mut rate) = (pose.start, pose.rate);
    let mut controls = controls
        .iter()
        .map(|&(at, rate)| (u32::from(at) + 1, rate))
        .filter(|&(at, _)| at > u32::from(start))
        .peekable();
    // A replacement retains its starting sample. On each later update, rate
    // events apply before the model advances; reaching the exact end still
    // displays that sample, and only crossing it completes the pose. Accumulate
    // frame-by-frame here as the model clock does, including f32 rounding.
    for at in u32::from(start) + 1..=u32::from(u16::MAX) {
        while controls.peek().is_some_and(|&(change, _)| change == at) {
            rate = controls.next().unwrap().1;
            ensure!(
                rate.is_finite() && rate >= 0.,
                "pose continuation requires finite forward rate controls"
            );
        }
        if rate == 0. && controls.peek().is_none() {
            bail!("continued martial pose remains held without a forward rate");
        }
        frame += rate;
        if frame > end {
            return Ok(at as u16);
        }
    }
    bail!("martial pose continuation exceeds timeline limit")
}

/// Flatten completion-relative poses once the character's motion lengths are known.
pub(crate) fn append_poses<H, E, S, V, P, F>(
    sequence: Vec<PoseStep>,
    events: &mut Vec<TimedEvent<H, E, S, V, P, F>>,
    motion_duration: impl Fn(u16) -> Option<f32>,
) -> Result<Vec<(u16, u8)>> {
    let mut rate_controls: Vec<_> = events
        .iter()
        .filter_map(|(at, event)| match event {
            Event::AnimationRate(rate) => Some((*at, *rate)),
            _ => None,
        })
        .collect();
    rate_controls.sort_by_key(|(at, _)| *at);
    let mut previous: Option<(u16, ActionPose)> = None;
    let mut holds = Vec::new();
    for step in sequence {
        let at = match step.start {
            PoseStart::At(at) => at,
            PoseStart::AfterPrevious => {
                let (start, pose) = previous.context("pose continuation has no preceding pose")?;
                let motion_end =
                    motion_duration(pose.clip).context("missing continued martial motion")?;
                // The previous clip's final sample is displayed before its successor.
                pose_completion(start, pose, pose.end.unwrap_or(motion_end), &rate_controls)?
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

/// Imported recipes defer their native clock conversion until clip lengths are known.
fn resolve_native(attack: &mut Attack, motion_duration: impl Fn(u16) -> Option<f32>) -> Result<()> {
    let Some(sequence) = attack.pose_sequence.take() else {
        return Ok(());
    };
    let holds = append_poses(sequence, &mut attack.events, motion_duration)?;
    let elapsed = |at: u16| -> Result<u16> {
        if at == 0 {
            return Ok(0);
        }
        gameplay_tick(at, 0, &holds)
    };
    let mut preceding_contacts = 0;
    for (at, event) in &mut attack.events {
        *at = if matches!(
            event,
            Event::Contact(_) | Event::Projectile { .. } | Event::EmitProjectile { .. }
        ) {
            let elapsed = gameplay_tick(*at, preceding_contacts, &holds)?;
            if matches!(event, Event::Contact(_)) {
                preceding_contacts = preceding_contacts
                    .checked_add(1)
                    .context("too many martial contact rows")?;
            }
            elapsed
        } else if *at == 0
            && matches!(
                event,
                Event::Forward(_) | Event::Vertical(_) | Event::Gravity(_)
            )
        {
            holds.first().map_or(0, |(_, blend)| u16::from(*blend))
        } else if matches!(event, Event::Pose(_)) {
            pose_tick(*at, &holds)?
        } else if matches!(event, Event::AnimationRate(_)) {
            animation_rate_tick(*at, &holds)?
        } else {
            elapsed(*at)?
        };
    }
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

    /// Ordinary martial and Unison participant tracks share the same sound and effect opcodes.
    pub(in crate::battle) fn martial_event(
        &mut self,
        event: &Event,
        bank: Option<&crate::battle::EffectResource>,
        voice_owner: impl FnOnce(&Self) -> Result<crate::battle::model::ModelSource>,
    ) -> Result<Option<AttackEvent>> {
        Ok(Some(match event {
            Event::Sound { cue, priority } => AttackEvent::Sound {
                sound: (self.sound)(Sound::Cue(*cue))?,
                priority: *priority,
            },
            Event::Voice(voice) => {
                let Some(sound) =
                    self.voices
                        .absolute(voice_owner(self)?, *voice, &mut self.sound)?
                else {
                    return Ok(None);
                };
                AttackEvent::Voice {
                    sound,
                    priority: resonance_battle::VoicePriority::Action,
                }
            }
            Event::WeightedVoice(choice) => AttackEvent::WeightedVoice {
                choice: self
                    .voices
                    .choice(voice_owner(self)?, *choice, &mut self.sound)?,
                priority: resonance_battle::VoicePriority::Action,
            },
            Event::Effect(member) => self.martial_effect(
                bank.context("action effect requires an effects bank")?,
                *member,
            )?,
            other => crate::battle::normal::movement_event(other)?,
        }))
    }
}

impl Technique<'_> {
    pub(super) fn prepare_authored_attack(
        self,
        resources: &mut Resources<'_>,
        model: Option<&resonance_battle::ModelDefinition>,
        mut attack: Attack,
    ) -> Result<PreparedAttack> {
        let model = model.context("missing martial action model")?;
        resolve_native(&mut attack, |clip| {
            model
                .motions
                .get(&clip)
                .map(|motion| motion.duration_frames)
        })?;
        let local = resources
            .arte_scenes
            .get(&self.catalogue)
            .map(|scene| scene.bank.clone());
        let effect_bank = if attack.skill_effects {
            local
                .as_ref()
                .context("martial action has no stored skill artwork")?
                .clone()
        } else {
            resources.techniques.clone()
        };
        let recoil = resources.recoil;
        let pose = |source: ActionPose| -> Result<AttackPose> {
            crate::battle::model::action_pose(Some(model), source)
                .context("missing martial action pose")
        };
        // Grounded arte movement loses this speed each gameplay tick.
        const GROUND_BRAKING: f32 = 0.55;
        let mut events = vec![(0, AttackEvent::Braking(GROUND_BRAKING))];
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
        for (at, event) in &attack.events {
            let event = match event {
                Event::Pose(source) => {
                    if !model.motions.contains_key(&source.clip)
                        && resources
                            .party_null_motions
                            .get(resources.party_owner()?)
                            .is_some_and(|slots| slots.contains(&source.clip))
                    {
                        // An authored empty slot keeps the current pose.
                        continue;
                    }
                    AttackEvent::Pose(pose(*source)?)
                }
                Event::Contact(contact) => {
                    let hit = resources.native_hit(&contact.hit, |resources, member| {
                        resources.prepared.effect_member(&effect_bank, member)
                    })?;
                    // Explicit timelines supply their own weapon ribbon commands.
                    if !attack.manual_trails
                        && let Some(trail) = crate::battle::normal::contact_trail(contact)?
                    {
                        events.push((*at, trail));
                    }
                    let volume = crate::battle::hit::volume(contact, |attachments| {
                        model.contact_anchors(attachments)
                    })?;
                    crate::battle::hit::contact(contact.duration, volume, hit)
                }
                Event::Projectile {
                    member,
                    hit,
                    feedback,
                } => {
                    let row = resources.projectiles.member(u16::from(*member))?.clone();
                    let hit = hit.as_ref().context("missing martial projectile hit")?;
                    AttackEvent::Projectile(super::projectile::prepare(
                        resources, &row, hit, *feedback, recoil,
                    )?)
                }
                Event::EmitProjectile {
                    definition,
                    hit,
                    feedback,
                } => {
                    let projectile = super::projectile::projectile_with_local(
                        resources,
                        definition,
                        hit,
                        *feedback,
                        recoil,
                        local.as_ref(),
                    )?;
                    if definition.motion.origin == resonance_battle::ProjectileOrigin::ContactFloor
                    {
                        AttackEvent::ContactBurst {
                            definition: projectile,
                            appearance: None,
                        }
                    } else {
                        AttackEvent::Projectile(projectile)
                    }
                }
                Event::Throw { .. } => {
                    bail!("unsupported martial action event")
                }
                other => {
                    let Some(event) =
                        resources.martial_event(other, Some(&effect_bank), Resources::source)?
                    else {
                        continue;
                    };
                    event
                }
            };
            events.push((*at, event));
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
                    clip: 0,
                    start: 0.,
                    end: None,
                    rate: 0.5,
                    blend: attack
                        .recovery
                        .try_into()
                        .context("martial recovery exceeds limit")?,
                    repeat: true,
                })?),
            ));
        }
        if let Some(member) = attack.effect.filter(|_| attack.skill_effects) {
            events.push((
                0,
                AttackEvent::InitializedActionEffect {
                    appearance: resources.prepared.effect_member(&effect_bank, member)?,
                    origin: resonance_battle::AttackOrigin::ActorRoot,
                },
            ));
        }
        if let Some(shots) = attack.shots {
            resources.shot_events(&attack, shots, &mut events)?;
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
            resources.seal_events(
                &attack.launches,
                &attack.callback_hits,
                seal,
                |at| at,
                &mut events,
            )?;
        }
        for (at, event) in attack.presentation.into_iter().flatten() {
            ensure!(
                at <= attack.duration,
                "authored presentation exceeds action duration"
            );
            events.push((
                at,
                resources.skill_presentation(self.catalogue, Some(model), event)?,
            ));
        }
        resources.shockwaves(&attack.shockwaves, &mut events)?;
        super::default_notice(&mut events);
        events.sort_by_key(|(at, _)| *at);
        Ok(PreparedAttack {
            contact_recovery: None,
            opening: None,
            events,
            chain_at: attack.chain_at,
            chain_retry_at: None,
            combo_input_until: None,
            recovery_pose: None,
            end_at: attack.duration,
            recovery: attack.recovery,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn continuation_keeps_intervening_held_and_restored_source_rates() -> Result<()> {
        let pose = ActionPose {
            clip: 69,
            start: 0.,
            end: None,
            blend: 0,
            rate: 0.75,
            repeat: false,
        };
        assert_eq!(pose_completion(90, pose, 20., &[])?, 117);
        assert_eq!(
            pose_completion(90, pose, 20., &[(92, 0.05), (165, 0.4)])?,
            203
        );
        // Later controls belong to the next pose and must not lengthen this one.
        assert_eq!(pose_completion(90, pose, 20., &[(150, 0.01)])?, 117);
        assert_eq!(
            pose_completion(90, pose, 20., &[(92, 0.), (165, 0.4)])?,
            212
        );
        assert!(pose_completion(90, pose, 20., &[(92, 0.)]).is_err());
        assert!(pose_completion(90, pose, 20., &[(92, -1.)]).is_err());
        Ok(())
    }

    #[test]
    fn continuation_applies_rate_changes_before_their_model_sample() -> Result<()> {
        let pose = ActionPose {
            clip: 0,
            start: 0.,
            end: Some(1.),
            blend: 0,
            rate: 0.5,
            repeat: false,
        };
        // The real Model clock counterpart is covered in battle/model/tests.rs.
        // Start sample 0; tick 1 -> .5; tick 2 applies the hold before advancing.
        assert!(pose_completion(0, pose, 1., &[(1, 0.)]).is_err());
        assert_eq!(pose_completion(0, pose, 1., &[(1, 0.), (4, 0.5)])?, 6);
        // Holding at the would-be completion update retains the final sample.
        assert!(pose_completion(0, pose, 1., &[(2, 0.)]).is_err());
        assert_eq!(pose_completion(0, pose, 1., &[])?, 3);
        Ok(())
    }

    #[test]
    fn consecutive_kicks_follow_clip_completion_and_blends() -> Result<()> {
        let pose = |clip, blend, start, end, rate| ActionPose {
            clip,
            start,
            end,
            blend,
            rate,
            repeat: false,
        };
        let mut attack: Attack = Attack {
            duration: 75,
            chain_at: Some(65),
            recovery: 10,
            effect: None,
            skill_effects: false,
            presentation: None,
            events: vec![(0, Event::Gravity(0.1)), (46, Event::Forward(7.))],
            pose_sequence: Some(vec![
                PoseStep {
                    start: PoseStart::At(0),
                    pose: pose(34, 4, 0., None, 0.5),
                },
                PoseStep {
                    start: PoseStart::AfterPrevious,
                    pose: pose(35, 0, 0., Some(10.), 0.5),
                },
                PoseStep {
                    start: PoseStart::AfterPrevious,
                    pose: pose(44, 4, 10., None, 0.45),
                },
            ]),
            finish_pose: None,
            hammer: None,
            steal: None,
            shockwaves: Vec::new(),
            contact_burst: None,
            shots: None,
            chain_delay: None,
            manual_trails: false,
            landing: None,
            seal: None,
            launches: Vec::new(),
            callback_hits: Default::default(),
        };
        resolve_native(&mut attack, |clip| match clip {
            34 => Some(12.),
            35 => Some(22.),
            _ => None,
        })?;
        assert_eq!(
            attack
                .events
                .iter()
                .filter_map(|(at, event)| { matches!(event, Event::Pose(_)).then_some(*at) })
                .collect::<Vec<_>>(),
            [0, 29, 50]
        );
        assert_eq!(attack.duration, 81);
        assert!(
            attack
                .events
                .iter()
                .any(|(at, event)| *at == 50 && matches!(event, Event::Forward(7.)))
        );
        assert!(
            attack
                .events
                .iter()
                .any(|(at, event)| *at == 4
                    && matches!(event, Event::Gravity(value) if *value == 0.1))
        );
        assert!(attack.pose_sequence.is_none());
        // Re-preparation must not count the same blend holds twice.
        resolve_native(&mut attack, |_| None)?;
        assert_eq!(attack.duration, 81);
        Ok(())
    }
}
