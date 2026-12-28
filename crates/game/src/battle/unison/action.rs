//! Resolve scene participant tracks through the ordinary attack owner.
use super::*;
use crate::battle::normal;
use resonance_content::{
    battle_action::{ActionPose, ContactAttachments},
    battle_normal::Event,
    battle_scene::UnisonTrack,
};

/// Only ordinary commands require the participant's rig and form substitutions.
pub(super) enum Command {
    Ordinary(Event),
    Prepared(AttackEvent),
}

impl FormTrack {
    pub(super) fn apply(&self, events: &mut Vec<(u16, Command)>, duration: u16) -> Result<()> {
        // A form with a target-relative crossing supplies its own takeoff,
        // flight and turn. The original dash must not resume after landing.
        let traverses = self
            .events
            .iter()
            .any(|(_, event)| matches!(event, Event::TraverseTarget { .. }));
        let performance = |event: &Event| {
            matches!(
                event,
                Event::Pose(_)
                    | Event::Voice(_)
                    | Event::WeightedVoice(_)
                    | Event::VoiceChoice { .. }
                    | Event::AnimationRate(_)
                    | Event::Trail { .. }
                    | Event::WeaponVisibility { .. }
                    | Event::ActionWeaponVisibility { .. }
            ) || traverses
                && matches!(
                    event,
                    Event::TraverseTarget { .. }
                        | Event::Forward(_)
                        | Event::Vertical(_)
                        | Event::Gravity(_)
                        | Event::PassThrough(_)
                        | Event::Turn(_)
                )
        };
        // Preserve scene timing. Bind the native contact windows
        // to the form's weapon or body, never to a bone on the original rig.
        events.retain_mut(|(_, command)| {
            let Command::Ordinary(event) = command else {
                return true;
            };
            if let Event::Contact(contact) = event {
                contact.attachments = match contact.attachments {
                    ContactAttachments::Groups(_) => ContactAttachments::Groups(vec![0]),
                    // An index on the native rig is meaningless on the form.
                    _ => ContactAttachments::BodyCenter {},
                };
            }
            !performance(event)
        });
        anyhow::ensure!(
            self.events
                .iter()
                .any(|(t, e)| *t == 0 && matches!(e, Event::Pose(_)))
                && self
                    .events
                    .iter()
                    .all(|(t, e)| *t <= duration && performance(e)),
            "invalid Unison performance track"
        );
        events.extend(
            self.events
                .iter()
                .cloned()
                .map(|(at, event)| (at, Command::Ordinary(event))),
        );
        Ok(())
    }
}

pub(super) fn prepare_opener(
    source: &battle_unison::Opener,
    actor: &HostMember<'_>,
    bank: &EffectResource,
    resources: &mut Resources<'_>,
) -> Result<resonance_battle::PreparedAttack> {
    let mut events = source.events.clone();
    remove_empty_opening_blend(&mut events, actor.null_motions)?;
    for (_, event) in &mut events {
        if let Event::Contact(contact) = event
            && let ContactAttachments::Groups(groups) = &mut contact.attachments
        {
            groups.retain(|group| !actor.model.contact_group_anchors(*group).is_empty());
            anyhow::ensure!(
                !groups.is_empty(),
                "Unison opener for {} has no contact anchors",
                actor.character
            );
        }
    }
    let mut attack = resonance_battle::PreparedAttack::new(source.duration);
    attack.recovery = source.recovery;
    let commands = events
        .into_iter()
        .map(|(at, event)| (at, Command::Ordinary(event)));
    prepare(
        &mut attack,
        commands,
        Some(&UnisonTrack::default()),
        actor,
        &[],
        Some(bank),
        resources,
    )?;
    attack.events.sort_by_key(|(at, _)| *at);
    Ok(attack)
}

pub(super) fn prepare(
    attack: &mut resonance_battle::PreparedAttack,
    commands: impl IntoIterator<Item = (u16, Command)>,
    track: Option<&UnisonTrack>,
    actor: &HostMember<'_>,
    temporary_weapons: &[Arc<WeaponDefinition>],
    bank: Option<&EffectResource>,
    resources: &mut Resources<'_>,
) -> Result<()> {
    let mut model = std::borrow::Cow::Borrowed(actor.model);
    for weapon in temporary_weapons {
        let model = model.to_mut();
        model.weapons.retain(|old| old.slot != weapon.slot);
        model.weapons.push(Arc::clone(weapon));
    }
    let pose = |source: ActionPose| {
        prepare_pose(
            source,
            crate::battle::model::motion(Some(&model), source.clip),
            actor.null_motions,
        )
    };
    let events = &mut attack.events;
    if track.is_some() {
        events.push((0, AttackEvent::Braking(0.55)));
    }
    if let Some(member) = track.and_then(|source| source.effect) {
        let bank = bank.context("Unison track effect requires a scene effects bank")?;
        events.push((0, resources.martial_effect(bank, member)?));
    }
    for (at, command) in commands {
        let event = match command {
            Command::Ordinary(event) => event,
            Command::Prepared(event) => {
                events.push((at, event));
                continue;
            }
        };
        let event = match &event {
            Event::Pose(value) => {
                let Some(pose) = pose(*value)? else { continue };
                AttackEvent::Pose(pose)
            }
            Event::Contact(contact) => {
                if let Some(trail) =
                    normal::contact_trail(contact, track.is_some_and(|track| track.manual_trails))?
                {
                    events.push((at, trail));
                }
                let hit = resources.native_hit(&contact.hit, |resources, member| {
                    let bank = bank.context("Unison hit effect requires a scene effects bank")?;
                    resources.prepared.effect_member(bank, member)
                })?;
                normal::contact_event(contact, Some(&model), hit)?
            }
            Event::Throw { .. } | Event::Projectile { .. } => {
                anyhow::bail!("unsupported combination participant emission")
            }
            other => {
                let Some(event) = resources.martial_event(other, bank, bank, |_| {
                    Ok(crate::battle::model::ModelSource::Party(
                        actor.character.clone(),
                    ))
                })?
                else {
                    continue;
                };
                event
            }
        };
        events.push((at, event));
    }
    let Some(source) = track else { return Ok(()) };
    if let Some(finish_pose) = source.finish_pose {
        events.push((
            attack.end_at,
            AttackEvent::Land {
                pose: pose(finish_pose)?,
                effect: None,
                settle: None,
                recovery_pose: None,
            },
        ));
    } else if let Some(pose) = pose(ActionPose {
        clip: 0,
        start: 0.,
        end: None,
        rate: 0.5,
        blend: 8,
        repeat: true,
    })? {
        events.push((attack.end_at, AttackEvent::Pose(pose)));
    }
    resources.shockwaves(&source.shockwaves, events)
}

/// Remove only waits for motions explicitly absent from this participant's bank.
pub(super) fn remove_empty_blends(
    source: &mut UnisonTrack,
    null_motions: &BTreeSet<u16>,
) -> Result<()> {
    let mut pose_holds = Vec::new();
    let mut command_holds = Vec::new();
    let mut command_overlap = 0u16;
    for &(at, ref event) in &source.events {
        let Event::Pose(pose) = event else { continue };
        // Later blend admissions already advance the command clock by one.
        let command_blend = if at == 0 {
            pose.blend
        } else {
            pose.blend.saturating_sub(1)
        };
        if empty_pose(*pose, null_motions) {
            pose_holds.push((at, pose.blend));
            command_holds.push((
                at.checked_sub(command_overlap)
                    .context("invalid combination pose age")?,
                command_blend,
            ));
        }
        command_overlap = command_overlap
            .checked_add(u16::from(pose.blend - command_blend))
            .context("combination interval overflow")?;
    }
    if pose_holds.is_empty() {
        return Ok(());
    }
    for (at, event) in &mut source.events {
        let holds = if matches!(
            event,
            Event::Pose(_)
                | Event::AnimationRate(_)
                | Event::Contact(_)
                | Event::Projectile { .. }
                | Event::EmitProjectile { .. }
        ) {
            &pose_holds
        } else {
            &command_holds
        };
        *at = remove_holds(*at, holds)?;
        if let Event::Pose(pose) = event
            && empty_pose(*pose, null_motions)
        {
            pose.blend = 0;
        }
    }
    // The terminal update is inclusive; its authored deadline was one tick later.
    let deadline = source
        .duration
        .checked_add(1)
        .context("combination deadline overflow")?;
    source.duration = remove_holds(deadline, &command_holds)?
        .checked_sub(1)
        .context("empty combination duration")?;
    for pulse in &mut source.shockwaves {
        pulse.at = remove_holds(pulse.at, &pose_holds)?;
    }
    source.events.sort_by_key(|(at, _)| *at);
    Ok(())
}

fn remove_holds(at: u16, holds: &[(u16, u8)]) -> Result<u16> {
    holds
        .iter()
        .filter(|(start, _)| at > *start)
        .try_fold(at, |remaining, (_, blend)| {
            remaining
                .checked_sub(u16::from(*blend))
                .context("invalid combination event age")
        })
}

fn remove_empty_opening_blend(
    events: &mut [(u16, Event)],
    null_motions: &BTreeSet<u16>,
) -> Result<()> {
    let hold = events
        .iter()
        .find_map(|(at, event)| match event {
            Event::Pose(pose) if *at == 0 && empty_pose(*pose, null_motions) => {
                Some(u16::from(pose.blend.saturating_sub(1)))
            }
            _ => None,
        })
        .unwrap_or(0);
    for (at, _) in events {
        if *at != 0 {
            *at = at.checked_sub(hold).context("invalid Unison opening age")?;
        }
    }
    // The opening owner has a fixed deadline, independent of the pose blend.
    Ok(())
}

fn empty_pose(pose: ActionPose, null_motions: &BTreeSet<u16>) -> bool {
    pose.clip < 100 && null_motions.contains(&pose.clip)
}

fn prepare_pose(
    source: ActionPose,
    motion: Option<resonance_battle::MotionBinding>,
    null_motions: &BTreeSet<u16>,
) -> Result<Option<resonance_battle::AttackPose>> {
    let null = empty_pose(source, null_motions);
    anyhow::ensure!(
        !null || motion.is_none(),
        "combination motion {} is both present and authored empty",
        source.clip
    );
    if null {
        return Ok(None);
    }
    Ok(Some(resonance_battle::AttackPose {
        motion: motion.with_context(|| format!("missing combination motion {}", source.clip))?,
        start: source.start,
        end: source.end,
        rate: source.rate,
        blend: source.blend,
        repeat: source.repeat,
    }))
}

/// Callback clocks pause for each admitted pose blend, like the action tracks.
pub(super) fn elapsed(source: &UnisonTrack, tick: u16) -> Result<u16> {
    let mut holds = 0u16;
    for (at, event) in &source.events {
        if let Event::Pose(pose) = event {
            let authored = at
                .checked_sub(holds)
                .context("invalid combination pose age")?;
            if authored >= tick {
                break;
            }
            holds = holds
                .checked_add(u16::from(pose.blend))
                .context("combination blend interval overflow")?;
        }
    }
    tick.checked_add(holds)
        .context("combination callback age overflow")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_authored_empty_body_poses_leave_the_current_animation_running() -> Result<()> {
        let pose = ActionPose {
            clip: 46,
            start: 0.,
            end: None,
            rate: 0.5,
            blend: 4,
            repeat: false,
        };
        let nulls = BTreeSet::from([46, 100]);
        assert!(prepare_pose(pose, None, &nulls)?.is_none());
        assert!(prepare_pose(pose, None, &BTreeSet::new()).is_err());
        let motion = resonance_battle::MotionBinding {
            model: resonance_battle::ResourceId(1),
            clip: 46,
        };
        assert!(prepare_pose(pose, Some(motion), &nulls).is_err());
        assert_eq!(
            prepare_pose(pose, Some(motion), &BTreeSet::new())?
                .unwrap()
                .motion,
            motion
        );
        assert!(prepare_pose(ActionPose { clip: 100, ..pose }, None, &nulls).is_err());

        let mut track = UnisonTrack {
            duration: 169,
            recovery: 20,
            events: vec![
                (0, Event::Pose(ActionPose { clip: 0, ..pose })),
                (19, Event::Pose(ActionPose { clip: 61, ..pose })),
                (19, Event::PassThrough(true)),
                (26, Event::Forward(5.)),
                (
                    31,
                    Event::Pose(ActionPose {
                        clip: 61,
                        blend: 0,
                        ..pose
                    }),
                ),
                (32, Event::sound(60)),
                (63, Event::Pose(ActionPose { clip: 60, ..pose })),
                (67, Event::Braking(0.5)),
                (
                    95,
                    Event::Pose(ActionPose {
                        clip: 60,
                        blend: 0,
                        ..pose
                    }),
                ),
            ],
            shockwaves: vec![serde_json::from_value(serde_json::json!({
                "at":32,"offset":[0,20,40],"lifetime":2,"size":90,
                "hit":{"kind":"slash","power":"normal"}
            }))?],
            ..Default::default()
        };
        assert_eq!(elapsed(&track, 70)?, 82);
        remove_empty_blends(&mut track, &BTreeSet::from([61]))?;
        assert_eq!(
            track.events.iter().map(|(at, _)| *at).collect::<Vec<_>>(),
            [0, 19, 19, 23, 27, 29, 59, 64, 91]
        );
        assert_eq!((track.duration, elapsed(&track, 70)?), (166, 78));
        assert_eq!(track.shockwaves[0].at, 28);
        assert!(matches!(&track.events[1].1, Event::Pose(pose) if pose.blend == 0));

        track.duration = 63;
        track.shockwaves.clear();
        track.events = vec![(0, Event::Pose(pose)), (4, Event::Forward(5.))];
        remove_empty_blends(&mut track, &nulls)?;
        assert_eq!((track.duration, track.events[1].0), (59, 0));

        track.duration = 30;
        track.events = vec![
            (0, Event::Pose(pose)),
            (
                0,
                Event::Trail {
                    slot: resonance_battle::WeaponSlot(0),
                    duration: 90,
                },
            ),
            (11, Event::Forward(4.)),
        ];
        remove_empty_opening_blend(&mut track.events, &nulls)?;
        assert_eq!(
            track.events.iter().map(|(at, _)| *at).collect::<Vec<_>>(),
            [0, 0, 8]
        );
        assert_eq!(track.duration, 30);
        Ok(())
    }
}
