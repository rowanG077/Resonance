//! Prepare victory clips and result postures before battle activation.
use super::{lifecycle::victory_selection::ColetteState, party::Character};
use anyhow::{Context, Result, ensure};
use resonance_battle::{
    ActorAvailability, ActorId, Battle, Cue, ModelDefinition, MotionBinding, Sound,
};
use resonance_content::{
    MotionSource, MotionSources,
    animation::{Motion, MotionRef, Skeleton},
    battle_victory::{Event, Performances},
    prepared::Files,
};
use std::{collections::BTreeMap, sync::Arc};

const FIRST_VICTORY_CLIP: u16 = 0x100;
const WEAK_HP_PERCENT: u8 = 25;

fn motion_input(files: &Files, name: &str) -> Result<(MotionRef, Arc<[u8]>)> {
    let selected = files.resolve(name)?.motion()?;
    let bytes = files.read(name)?;
    Ok((selected, bytes))
}

fn prepared_motion(
    sources: &mut MotionSources,
    selected: &MotionRef,
    bytes: &Arc<[u8]>,
    skeleton: &Skeleton,
) -> Result<Arc<Motion>> {
    let motion = Arc::new(
        MotionSource::capture(sources, selected, bytes)?
            .bank
            .for_skeleton(selected.clip.as_deref(), skeleton)?,
    );
    motion.validate(skeleton)?;
    Ok(motion)
}

/// Body-owned victory curves survive eviction from the general animation cache.
/// The selected clip, exact source bytes and joint order must still match.
pub(crate) struct PreparedMotions {
    bones: Vec<String>,
    motions: BTreeMap<MotionRef, (Arc<[u8]>, Arc<Motion>)>,
}

impl PreparedMotions {
    fn get(
        &self,
        selected: &MotionRef,
        bytes: &Arc<[u8]>,
        skeleton: &Skeleton,
    ) -> Option<Arc<Motion>> {
        let (source, motion) = self.motions.get(selected)?;
        if !self
            .bones
            .iter()
            .map(String::as_str)
            .eq(skeleton.bones.iter().map(|bone| bone.name.as_str()))
        {
            return None;
        }
        resonance_content::same_bytes(source, bytes).then(|| motion.clone())
    }
}

/// Default costumes prepare at startup; an alternate prepares with its selected body.
pub(crate) fn prepare_motions(
    files: &Files,
    source: &Performances,
    character: &resonance_content::characters::Key,
    costume: &resonance_content::costumes::Key,
    skeleton: &Skeleton,
    cancelled: &impl Fn() -> bool,
) -> Result<PreparedMotions> {
    let mut sources = MotionSources::new();
    let mut prepared = PreparedMotions {
        bones: skeleton
            .bones
            .iter()
            .map(|bone| bone.name.clone())
            .collect(),
        motions: BTreeMap::new(),
    };
    for row in source
        .ordinary
        .iter()
        .filter(|row| &row.character == character && row.costume.as_ref() == Some(costume))
    {
        ensure!(!cancelled(), "victory warmup cancelled");
        if row.unsupported_reason.is_none() {
            let context = || format!("selected victory {}", row.motion);
            let (selected, bytes) = motion_input(files, &row.motion).with_context(context)?;
            let motion =
                prepared_motion(&mut sources, &selected, &bytes, skeleton).with_context(context)?;
            prepared.motions.insert(selected, (bytes, motion));
        }
    }
    ensure!(!cancelled(), "victory warmup cancelled");
    Ok(prepared)
}

#[derive(Debug, Clone)]
pub struct Performance {
    pub character: resonance_content::characters::Key,
    pub selector: u8,
    pub motion: MotionBinding,
    pub timeline: Option<Vec<(u16, Event)>>,
}

/// A result performance has one update clock and a short, ordered list of changes.
#[derive(Clone)]
pub struct Playing {
    actor: ActorId,
    performance: Performance,
    voice: Option<Sound>,
    elapsed: u16,
    next: usize,
}

impl Playing {
    pub fn start(battle: &mut Battle, actor: ActorId, performance: &Performance) -> Result<Self> {
        Self::start_with_voice(battle, actor, performance, None)
    }

    pub(super) fn start_with_voice(
        battle: &mut Battle,
        actor: ActorId,
        performance: &Performance,
        voice: Option<Sound>,
    ) -> Result<Self> {
        let mut playing = Self {
            actor,
            performance: performance.clone(),
            voice,
            elapsed: 0,
            next: 0,
        };
        if performance.timeline.is_some() {
            playing.apply(battle)?;
        } else {
            battle.play_victory_pose(actor, performance.motion)?;
        }
        if !performance
            .timeline
            .iter()
            .flatten()
            .any(|(_, event)| matches!(event, Event::Voice))
        {
            playing.speak(battle)?;
        }
        Ok(playing)
    }

    fn speak(&self, battle: &mut Battle) -> Result<()> {
        if let Some(line) = self.voice {
            battle.request_result_voice(self.actor, line)?;
        }
        Ok(())
    }

    pub fn advance(&mut self, battle: &mut Battle) -> Result<()> {
        self.elapsed = self.elapsed.saturating_add(1);
        self.apply(battle)
    }

    fn apply(&mut self, battle: &mut Battle) -> Result<()> {
        let Some(events) = &self.performance.timeline else {
            return Ok(());
        };
        while let Some(&(at, event)) = events.get(self.next) {
            if at > self.elapsed {
                break;
            }
            match event {
                Event::Voice => self.speak(battle)?,
                Event::Sound(id) => battle.request_result_sound(self.actor, id)?,
                Event::Expression(expression) => {
                    battle.set_result_posture(self.actor, None, expression)?;
                }
                Event::VoiceExpression { voice, layers } => {
                    if self.voice == Some(voice) {
                        battle.set_result_posture(self.actor, None, layers)?;
                    }
                }
                Event::Idle { blend } => {
                    battle.play_result_pose(
                        self.actor,
                        MotionBinding {
                            model: self.performance.motion.model,
                            clip: super::model::MotionRole::Idle.id(),
                        },
                        resonance_battle::Pose {
                            blend,
                            repeat: true,
                            ..Default::default()
                        },
                    )?;
                }
                Event::Pose {
                    start,
                    end,
                    rate,
                    blend,
                    repeat,
                } => {
                    battle.play_result_pose(
                        self.actor,
                        self.performance.motion,
                        resonance_battle::Pose {
                            frame: start,
                            end,
                            rate,
                            blend,
                            repeat,
                            loop_start: start,
                            restart: true,
                        },
                    )?;
                }
            }
            self.next += 1;
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct PostureBinding {
    character: resonance_content::characters::Key,
    native_role: Option<Character>,
    healthy: Option<MotionBinding>,
    weak: Option<MotionBinding>,
}

pub fn prepare_posture(
    files: &Files,
    character: resonance_content::characters::Key,
    model: Option<&ModelDefinition>,
) -> Result<PostureBinding> {
    let motion = |clip| {
        let Some(model) = model else {
            return Ok(None);
        };
        files.diagnostics().attempt(
            "result posture",
            (|| {
                model.motions.get(&clip).context("missing result posture")?;
                Ok(MotionBinding {
                    model: model.resource,
                    clip,
                })
            })(),
        )
    };
    let healthy = motion(super::model::MotionRole::Idle.id())?;
    let weak = motion(super::model::MotionRole::WeakIdle.id())?.or(healthy);
    Ok(PostureBinding {
        native_role: files
            .catalogue::<resonance_content::characters::Entry>()?
            .get(&character)?
            .native_role,
        character,
        healthy,
        weak,
    })
}

/// Choose result poses before replacing combat availability and controllers.
pub fn construct_result_actors(
    battle: &mut Battle,
    leader: ActorId,
    roster: &[(ActorId, resonance_content::characters::Key)],
    postures: &[PostureBinding],
    colette_state: ColetteState,
) -> Result<Vec<Cue>> {
    let mut cues = Vec::new();
    for (id, character) in roster {
        let binding = postures.iter().find(|row| &row.character == character);
        let id = *id;
        let actor = battle
            .actors()
            .get(id.index())
            .context("missing result actor")?;
        if actor.availability == ActorAvailability::Absent {
            continue;
        }
        let petrified = actor.availability == ActorAvailability::Petrified;
        let weak = !petrified
            && (!actor.available()
                || (id != leader && actor.hp_percent() <= i16::from(WEAK_HP_PERCENT)));
        let sealed = binding.is_some_and(|b| b.native_role == Some(Character::Colette))
            && colette_state == ColetteState::Sealed;
        cues.extend(battle.reset_result_actor(id)?);
        if !petrified && !weak {
            battle.end_overlimit(id)?;
        }
        if !petrified || sealed {
            let motion = binding
                .filter(|_| !petrified)
                .and_then(|binding| if weak { binding.weak } else { binding.healthy });
            let expression = if sealed {
                [15, 0, 0, 0]
            } else if weak {
                [10, 5, 0, 0]
            } else {
                [0; 4]
            };
            battle.set_result_posture(id, motion, expression)?;
        }
    }
    // Hide weapons only for a selected Colette in her alternate state.
    if matches!(
        colette_state,
        ColetteState::Alternate | ColetteState::Silent
    ) && roster.iter().any(|(id, character)| {
        *id == leader
            && postures.iter().any(|row| {
                &row.character == character && row.native_role == Some(Character::Colette)
            })
    }) {
        battle.hide_result_weapons(leader)?;
    }
    Ok(cues)
}

pub fn prepare(
    files: &Files,
    source: &Performances,
    character: resonance_content::characters::Key,
    costume: resonance_content::costumes::Key,
    model: &ModelDefinition,
) -> Result<(Arc<ModelDefinition>, Vec<Performance>)> {
    prepare_with_motions(files, source, character, costume, model, None)
}

pub(crate) fn prepare_with_motions(
    files: &Files,
    source: &Performances,
    character: resonance_content::characters::Key,
    costume: resonance_content::costumes::Key,
    model: &ModelDefinition,
    retained: Option<&PreparedMotions>,
) -> Result<(Arc<ModelDefinition>, Vec<Performance>)> {
    let mut sources = MotionSources::new();
    let mut candidate = model.clone();
    let mut result = Vec::new();
    let matches = |row: &&resonance_content::battle_victory::Ordinary| {
        row.character == character && row.costume.as_ref() == Some(&costume)
    };
    for row in source.ordinary.iter().filter(matches) {
        if let Some(reason) = &row.unsupported_reason {
            files.diagnostics().report(
                "native victory capability",
                anyhow::anyhow!("{} selector {}: {reason}", row.character, row.selector),
            )?;
            continue;
        }
        let prepared = (|| -> Result<(u16, Arc<Motion>)> {
            ensure!(row.selector < 5, "unknown victory selector");
            ensure!(
                source
                    .ordinary
                    .iter()
                    .filter(matches)
                    .filter(|other| other.selector == row.selector)
                    .count()
                    == 1,
                "duplicate victory selector"
            );
            let (selected, bytes) = motion_input(files, &row.motion)?;
            let motion = match retained
                .and_then(|retained| retained.get(&selected, &bytes, &candidate.skeleton))
            {
                Some(motion) => motion,
                None => prepared_motion(&mut sources, &selected, &bytes, &candidate.skeleton)?,
            };
            if let Some(events) = &row.timeline {
                ensure!(
                    !events.is_empty() && events[0].0 == 0,
                    "victory timeline has no opening event"
                );
                ensure!(
                    events.windows(2).all(|pair| pair[0].0 <= pair[1].0),
                    "unordered victory timeline"
                );
                ensure!(
                    events
                        .iter()
                        .filter(|(_, event)| matches!(event, Event::Voice))
                        .count()
                        <= 1,
                    "multiple voice requests in one victory timeline"
                );
                for &(_, event) in events {
                    if matches!(event, Event::Idle { .. }) {
                        candidate
                            .motions
                            .get(&super::model::MotionRole::Idle.id())
                            .context("victory completion idle is not prepared")?;
                    }
                    if let Event::Pose {
                        start, end, rate, ..
                    } = event
                    {
                        ensure!(
                            start.is_finite()
                                && (0. ..motion.duration_frames).contains(&start)
                                && end.is_none_or(|end| end.is_finite()
                                    && end > start
                                    && end <= motion.duration_frames)
                                && rate.is_finite()
                                && (0.01..=4.).contains(&rate),
                            "victory pose exceeds its clip"
                        );
                    }
                }
            }
            let clip = FIRST_VICTORY_CLIP + u16::from(row.selector);
            ensure!(
                !candidate.motions.contains_key(&clip),
                "victory clip conflicts with actor bank"
            );
            Ok((clip, motion))
        })();
        let (clip, motion) = prepared.with_context(|| {
            format!(
                "selected victory {} selector {}",
                row.character, row.selector
            )
        })?;
        candidate.motions.insert(clip, motion);
        result.push(Performance {
            character: character.clone(),
            selector: row.selector,
            motion: MotionBinding {
                model: model.resource,
                clip,
            },
            timeline: row.timeline.clone(),
        });
    }
    Ok((Arc::new(candidate), result))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::battle::rewards::tests::key;
    use resonance_content::animation::{Channel, Interpolation, NodeTrack, Track, Transform};

    #[test]
    fn cached_victory_curves_preserve_joint_binding_and_fresh_bytes() -> Result<()> {
        let mut source = Skeleton::single("root");
        for name in ["hand-b", "hand-a"] {
            let mut bone = source.bones[0].clone();
            bone.name = name.into();
            bone.parent = Some(0);
            source.bones.push(bone);
        }
        let mut target = source.clone();
        target.bones.swap(1, 2);
        let motion = |distance| Motion {
            duration_frames: 12.,
            tracks: vec![Track {
                bone: 1,
                nodes: vec![
                    NodeTrack {
                        visibility: None,
                        translation: Some(Channel {
                            interpolation: Interpolation::Linear,
                            times: vec![0., 12.],
                            values: vec![[0.; 3], [distance, 0., 0.]],
                        }),
                        ..NodeTrack::new(Transform::default())
                    }
                    .into(),
                ],
            }],
        };
        for skin in [false, true] {
            let encoded = |distance| {
                if skin {
                    motion(distance).encode(&source)
                } else {
                    motion(distance).encode_nodes(&source)
                }
            };
            let bytes = encoded(9.)?;
            let mut files = Files::default();
            files.insert("victory.glb".into(), bytes.clone().into());
            let (selected, captured) = motion_input(&files, "victory.glb")?;
            let cached = prepared_motion(&mut MotionSources::new(), &selected, &captured, &target)?;
            let again = prepared_motion(&mut MotionSources::new(), &selected, &captured, &target)?;
            assert_eq!(*cached, *again);
            let performances = Performances {
                ordinary: vec![resonance_content::battle_victory::Ordinary {
                    character: key(1),
                    costume: Some(key(0)),
                    selector: 0,
                    motion: "victory.glb".into(),
                    timeline: None,
                    unsupported_reason: None,
                }],
                groups: vec![],
            };
            let resident =
                prepare_motions(&files, &performances, &key(1), &key(0), &target, &|| false)?;
            let cached = resident.get(&selected, &captured, &target).unwrap();
            assert!(Arc::ptr_eq(
                &cached,
                &resident.get(&selected, &captured, &target).unwrap()
            ));
            assert!(
                resident.get(&selected, &captured, &source).is_none(),
                "a different joint order must rebind the motion"
            );
            let other = MotionRef {
                clip: Some("Other".into()),
                ..selected.clone()
            };
            assert!(
                resident.get(&other, &captured, &target).is_none(),
                "changing only the clip selector must miss the resident binding"
            );
            files.insert("victory.glb".into(), bytes.clone().into());
            let captured = files.read("victory.glb")?;
            assert!(
                Arc::ptr_eq(
                    &cached,
                    &resident.get(&selected, &captured, &target).unwrap()
                ),
                "equal bytes from a fresh capture may reuse the resident binding"
            );
            let direct = Motion::decode_for_skeleton(&bytes, &target)?;
            assert_eq!(cached.duration_frames, direct.duration_frames);
            for frame in [0., 6., 12.] {
                assert_eq!(
                    target.sample(&cached, frame)?.global,
                    target.sample(&direct, frame)?.global
                );
            }
            files.insert("victory.glb".into(), encoded(18.)?.into());
            let captured = files.read("victory.glb")?;
            assert!(
                resident.get(&selected, &captured, &target).is_none(),
                "edited content must miss the resident binding"
            );
            let changed =
                prepared_motion(&mut MotionSources::new(), &selected, &captured, &target)?;
            assert!(!Arc::ptr_eq(&cached, &changed));
            assert_ne!(
                target.sample(&cached, 12.)?.global,
                target.sample(&changed, 12.)?.global
            );
        }
        Ok(())
    }

    use crate::battle::results::item_tests::native_fixture;
    use resonance_battle::{ActorAvailability, BattleInput, ModelRequest, PreparedBattle, Side};

    #[test]
    fn result_timeline_holds_when_paused_and_emits_delayed_pose_once() -> Result<()> {
        let mut fixture = native_fixture(
            &[1],
            |_, _, _| Ok(()),
            |mut actors, setup| {
                setup.style.celebrate = true;
                setup
                    .victory_voices
                    .insert(key(1), vec![[Some(Sound::Stream(30877)); 2]]);
                setup.performances.push(Performance {
                    character: key(1),
                    selector: 0,
                    motion: MotionBinding {
                        model: resonance_battle::ResourceId(1),
                        clip: FIRST_VICTORY_CLIP,
                    },
                    timeline: Some(vec![
                        (0, Event::Expression([4, 0, 0, 0])),
                        (2, Event::Voice),
                        (2, Event::Sound(Sound::Cue(60))),
                        (
                            2,
                            Event::Pose {
                                start: 3.,
                                end: None,
                                rate: 1.,
                                blend: 0,
                                repeat: true,
                            },
                        ),
                        (
                            3,
                            Event::VoiceExpression {
                                voice: Sound::Stream(30878),
                                layers: [0, 2, 0, 0],
                            },
                        ),
                        (
                            3,
                            Event::VoiceExpression {
                                voice: Sound::Stream(30877),
                                layers: [0, 1, 0, 0],
                            },
                        ),
                        (4, Event::Idle { blend: 4 }),
                    ]),
                });
                for actor in &mut actors {
                    if actor.side == Side::Enemy {
                        actor.hp = 0;
                        actor.availability = ActorAvailability::Dead;
                    }
                }
                PreparedBattle::new(
                    actors
                        .into_iter()
                        .map(|actor| (actor, Default::default()))
                        .collect(),
                    Default::default(),
                    1,
                )?
                .finish()
            },
        )?;
        let battle = &mut fixture.battle;
        let candidate = &mut fixture.candidate;
        battle.recognize_result();
        battle.retire_combat()?;
        candidate.select_victory(
            battle,
            crate::battle::lifecycle::victory_selection::Selection::Solo(0),
        )?;
        candidate.prepare_results(battle)?;
        battle.publish(Vec::new());
        candidate.start_victory_performance(battle)?;
        let opening = battle.publish(Vec::new());
        let voices = |cues: &[Cue]| {
            cues.iter()
                .filter(|cue| {
                    matches!(
                        cue,
                        Cue::Voice {
                            sound: Sound::Stream(30877),
                            timing: resonance_battle::VoiceTiming::Victory,
                            ..
                        }
                    )
                })
                .count()
        };
        let effects = |cues: &[Cue]| {
            cues.iter()
                .filter(|cue| {
                    matches!(
                        cue,
                        Cue::Sound {
                            sound: Sound::Cue(60),
                            ..
                        }
                    )
                })
                .count()
        };
        assert_eq!(voices(&opening.cues), 0);
        assert_eq!(effects(&opening.cues), 0);
        assert!(opening.model_requests.iter().any(|request| matches!(
            request,
            ModelRequest::Expression {
                layers: [4, 0, 0, 0],
                ..
            }
        )));
        for paused in [true, true, false] {
            let cues = candidate.world_update(
                battle,
                BattleInput {
                    paused,
                    ..Default::default()
                },
            )?;
            let frame = battle.publish(cues);
            assert!(frame.model_requests.is_empty());
            assert_eq!(voices(&frame.cues), 0);
            assert_eq!(effects(&frame.cues), 0);
        }
        let cues = candidate.world_update(battle, BattleInput::default())?;
        let second = battle.publish(cues);
        assert_eq!(voices(&second.cues), 1);
        assert_eq!(effects(&second.cues), 1);
        assert!(matches!(second.model_requests.as_slice(),
            [ModelRequest::Play { pose, .. }] if pose.frame == 3. && pose.rate == 1. && pose.repeat
        ));
        let cues = candidate.world_update(battle, BattleInput::default())?;
        let third = battle.publish(cues);
        assert_eq!(voices(&third.cues), 0);
        assert_eq!(effects(&third.cues), 0);
        assert!(matches!(
            third.model_requests.as_slice(),
            [ModelRequest::Expression {
                layers: [0, 1, 0, 0],
                ..
            }]
        ));
        let cues = candidate.world_update(battle, BattleInput::default())?;
        assert!(matches!(battle.publish(cues).model_requests.as_slice(),
            [ModelRequest::Play { motion, pose, .. }]
                if motion.clip == super::super::model::MotionRole::Idle.id()
                    && pose.frame == 0. && pose.rate == 0.5 && pose.repeat && pose.blend == 4
        ));
        let cues = candidate.world_update(battle, BattleInput::default())?;
        assert!(battle.publish(cues).model_requests.is_empty());
        Ok(())
    }
}
