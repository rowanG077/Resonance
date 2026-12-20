//! Resolve scene participant tracks through the ordinary attack owner.
use super::*;
use crate::battle::normal;
use resonance_content::battle_action::Command as Op;
use resonance_content::{
    battle_action::{ActionPose, ContactAttachments},
    battle_normal::Event,
    battle_scene::UnisonTrack,
};

/// A rig replaces the original performance without disturbing the scene clock.
/// A target-relative crossing also supplies its own takeoff, flight and turn.
pub(super) fn performance(event: &Event, traverses: bool) -> bool {
    matches!(
        event,
        Event::Pose(_)
            | Event::Voice(_)
            | Event::WeightedVoice(_)
            | Event::VoiceChoice { .. }
            | Event::Command(
                Op::AnimationRate(_)
                    | Op::Trail { .. }
                    | Op::WeaponVisibility(_)
                    | Op::ActionWeaponVisibility(_)
            )
    ) || traverses
        && matches!(
            event,
            Event::Command(
                Op::TraverseTarget { .. }
                    | Op::Move { .. }
                    | Op::Gravity(_)
                    | Op::PassThrough { .. }
                    | Op::Turn(_)
            )
        )
}

pub(super) fn prepare_opener(
    source: &battle_unison::Opener,
    actor: &HostMember<'_>,
    bank: resonance_battle::ResourceId,
    resources: &mut Resources<'_>,
) -> Result<resonance_battle::PreparedAttack> {
    let mut events = source.events.clone();
    remove_empty_opening_blend(&mut events, actor.null_motions)?;
    for (_, event) in &mut events {
        if let Event::Contact(contact) = event
            && let ContactAttachments::Groups(groups) = &mut contact.attachments
        {
            groups.retain(|group| !actor.model.contact_group_anchors(*group).is_empty());
            (!groups.is_empty()).require_with(|| {
                format!(
                    "Unison opener for {} has no contact anchors",
                    actor.character
                )
            })?;
        }
    }
    let track = UnisonTrack {
        duration: source.duration,
        events,
        recovery: source.recovery,
        ..Default::default()
    };
    let mut attack = resonance_battle::PreparedAttack::new(track.duration);
    prepare(
        &mut attack,
        Some(&track),
        None,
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
    track: Option<&UnisonTrack>,
    role: Option<(&Role, &Scene, Option<&FormTrack>)>,
    actor: &HostMember<'_>,
    temporary_weapons: &[Arc<WeaponDefinition>],
    bank: Option<resonance_battle::ResourceId>,
    resources: &mut Resources<'_>,
) -> Result<()> {
    let mut model = std::borrow::Cow::Borrowed(actor.model);
    for weapon in temporary_weapons {
        let model = model.to_mut();
        model.weapons.retain(|old| old.slot != weapon.slot);
        model.weapons.push(Arc::clone(weapon));
    }
    let events = &mut attack.events;
    if let Some(track) = track {
        attack.recovery = track.recovery;
        events.push((0, AttackEvent::Command(Op::Braking(0.55))));
        if let Some(member) = track.effect {
            let bank = bank.context("Unison track effect requires a scene effects bank")?;
            events.push((0, resources.martial_effect(bank, member)?));
        }
    }
    let binding = normal::Track {
        model: Some(&model),
        empty: &|pose| empty_pose(pose, actor.null_motions),
        manual_trails: track.is_some_and(|track| track.manual_trails),
        voices: true,
    };
    authored::schedule(
        role.map(|r| r.0),
        track,
        role.and_then(|r| r.2),
        attack,
        resources,
        |resources, events, at, event| {
            (!matches!(event, Event::Throw { .. } | Event::Projectile { .. }))
                .require("unsupported combination participant emission")?;
            binding.model_event(
                resources,
                events,
                (at, event),
                bank,
                bank,
                |resources, line| match line {
                    normal::Audio::Effect(cue) => {
                        (resources.sound)(resonance_battle::Sound::Cue(*cue))
                    }
                    normal::Audio::Voice(line) => {
                        resources
                            .voices
                            .absolute(actor.source, Some(*line), &mut resources.sound)
                    }
                },
            )
        },
        |resources, callback| {
            let (_, scene, _) = role.context("missing Unison scene")?;
            authored::scene_events(callback, scene, bank, resources)
        },
    )?;
    let events = &mut attack.events;
    let Some(source) = track else { return Ok(()) };
    crate::battle::martial::authored::finish_track(
        events,
        attack.end_at,
        source.finish_pose,
        8,
        |p| binding.pose(p),
    )?;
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
                | Event::Command(Op::AnimationRate(_))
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
        assert!(empty_pose(pose, &nulls));
        assert!(!empty_pose(pose, &BTreeSet::new()));
        assert!(!empty_pose(ActionPose { clip: 100, ..pose }, &nulls));

        let mut track = UnisonTrack {
            duration: 169,
            recovery: 20,
            events: vec![
                (0, Event::Pose(ActionPose { clip: 0, ..pose })),
                (19, Event::Pose(ActionPose { clip: 61, ..pose })),
                (
                    19,
                    Event::Command(Op::PassThrough {
                        enabled: true,
                        duration: 0,
                    }),
                ),
                (26, Event::Command(Op::forward(5.))),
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
                (67, Event::Command(Op::Braking(0.5))),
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
        track.events = vec![(0, Event::Pose(pose)), (4, Event::Command(Op::forward(5.)))];
        remove_empty_blends(&mut track, &nulls)?;
        assert_eq!((track.duration, track.events[1].0), (59, 0));

        track.duration = 30;
        track.events = vec![
            (0, Event::Pose(pose)),
            (
                0,
                Event::Command(Op::trail(resonance_battle::WeaponSlot(0), 90)),
            ),
            (11, Event::Command(Op::forward(4.))),
        ];
        remove_empty_opening_blend(&mut track.events, &nulls)?;
        observe!("merged event timing";
            track.events.iter().map(|(at, _)| *at).collect::<Vec<_>>() => [0, 0, 8];
            track.duration => 30;
        );
        Ok(())
    }
}
