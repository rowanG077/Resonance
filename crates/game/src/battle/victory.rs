//! Prepare victory clips and result postures before battle activation.
use super::{lifecycle::victory_selection::ColetteState, model::MotionRole, party::Character};
use anyhow::{Context, Result, ensure};
use resonance_battle::{
    ActorAvailability, ActorId, Battle, Cue, ModelDefinition, MotionBinding, Pose as BattlePose,
    Sound,
};
use resonance_content::{
    MotionSource, MotionSources,
    animation::{Motion, MotionRef, Skeleton},
    battle_victory::{Event, Performances},
    characters::Key as CharacterKey,
    costumes::Key as CostumeKey,
    prepared::Files,
};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::Arc,
};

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
    character: &CharacterKey,
    costume: &CostumeKey,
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
    pub character: CharacterKey,
    pub selector: u8,
    pub motion: MotionBinding,
    pub timeline: Option<Vec<(u16, Event)>>,
}

/// A result performance has one update clock and a short, ordered list of changes.
#[derive(Clone)]
pub struct Playing {
    actor: ActorId,
    motion: MotionBinding,
    voice: Option<Sound>,
    elapsed: u16,
    events: VecDeque<(u16, Event)>,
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
        let motion = performance.motion;
        let mut events = match &performance.timeline {
            Some(events) => VecDeque::from(events.clone()),
            None => {
                battle.play_victory_pose(actor, motion)?;
                VecDeque::new()
            }
        };
        // A clip without a timed voice speaks after its other opening events.
        if voice.is_some() && !events.iter().any(|(_, e)| matches!(e, Event::Voice)) {
            let at = events.partition_point(|(tick, _)| *tick == 0);
            events.insert(at, (0, Event::Voice));
        }
        let mut playing = Self {
            actor,
            motion,
            voice,
            elapsed: 0,
            events,
        };
        playing.apply(battle)?;
        Ok(playing)
    }

    pub fn advance(&mut self, battle: &mut Battle) -> Result<()> {
        self.elapsed = self.elapsed.saturating_add(1);
        self.apply(battle)
    }

    fn apply(&mut self, battle: &mut Battle) -> Result<()> {
        let actor = self.actor;
        let motion = self.motion;
        while let Some(&(tick, event)) = self.events.front()
            && tick <= self.elapsed
        {
            match event {
                Event::Voice => {
                    if let Some(line) = self.voice {
                        battle.request_result_voice(actor, line)?
                    }
                }
                Event::Sound(id) => battle.request_result_sound(actor, id)?,
                Event::Expression(layers) => battle.set_result_posture(actor, None, layers)?,
                Event::VoiceExpression { voice, layers } => {
                    if self.voice == Some(voice) {
                        battle.set_result_posture(actor, None, layers)?;
                    }
                }
                Event::Idle { blend } => {
                    let idle = MotionBinding {
                        clip: MotionRole::Idle.id(),
                        ..motion
                    };
                    let pose = BattlePose {
                        blend,
                        repeat: true,
                        ..Default::default()
                    };
                    battle.play_result_pose(actor, idle, pose)?;
                }
                Event::Pose {
                    start,
                    end,
                    rate,
                    blend,
                    repeat,
                } => {
                    let pose = BattlePose {
                        frame: start,
                        end,
                        rate,
                        blend,
                        repeat,
                        loop_start: start,
                        restart: true,
                    };
                    battle.play_result_pose(actor, motion, pose)?;
                }
            }
            self.events.pop_front();
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct PostureBinding {
    character: CharacterKey,
    native_role: Option<Character>,
    healthy: Option<MotionBinding>,
    weak: Option<MotionBinding>,
}

pub fn prepare_posture(
    files: &Files,
    character: CharacterKey,
    model: Option<&ModelDefinition>,
) -> Result<PostureBinding> {
    let motion = |clip| {
        let Some(model) = model else { return Ok(None) };
        let binding = model
            .motions
            .get(&clip)
            .context("missing result posture")
            .map(|_| MotionBinding {
                model: model.resource,
                clip,
            });
        files.diagnostics().attempt("result posture", binding)
    };
    let healthy = motion(MotionRole::Idle.id())?;
    let weak = motion(MotionRole::WeakIdle.id())?.or(healthy);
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
    roster: &[(ActorId, CharacterKey)],
    postures: &[PostureBinding],
    colette_state: ColetteState,
) -> Result<Vec<Cue>> {
    let mut cues = Vec::new();
    let mut hide_weapons = false;
    for &(id, ref character) in roster {
        let mut bindings = postures.iter().filter(|row| &row.character == character);
        let binding = bindings.clone().next();
        let is_colette = |row: &PostureBinding| row.native_role == Some(Character::Colette);
        hide_weapons |= id == leader && bindings.any(is_colette);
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
        let sealed = binding.is_some_and(is_colette) && colette_state == ColetteState::Sealed;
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
    if hide_weapons
        && matches!(
            colette_state,
            ColetteState::Alternate | ColetteState::Silent
        )
    {
        battle.hide_result_weapons(leader)?;
    }
    Ok(cues)
}

pub fn prepare(
    files: &Files,
    source: &Performances,
    character: CharacterKey,
    costume: CostumeKey,
    model: &ModelDefinition,
) -> Result<(Arc<ModelDefinition>, Vec<Performance>)> {
    prepare_with_motions(files, source, character, costume, model, None)
}

pub(crate) fn prepare_with_motions(
    files: &Files,
    source: &Performances,
    character: CharacterKey,
    costume: CostumeKey,
    model: &ModelDefinition,
    retained: Option<&PreparedMotions>,
) -> Result<(Arc<ModelDefinition>, Vec<Performance>)> {
    let mut sources = MotionSources::new();
    let mut candidate = model.clone();
    let mut result = Vec::new();
    let rows = source
        .ordinary
        .iter()
        .filter(|row| row.character == character && row.costume.as_ref() == Some(&costume));
    let count = |selector| rows.clone().filter(|row| row.selector == selector).count();
    for row in rows.clone() {
        if let Some(reason) = &row.unsupported_reason {
            files.diagnostics().report(
                "native victory capability",
                anyhow::anyhow!("{} selector {}: {reason}", row.character, row.selector),
            )?;
            continue;
        }
        let prepared = (|| -> Result<(u16, Arc<Motion>)> {
            ensure!(row.selector < 5, "unknown victory selector");
            ensure!(count(row.selector) == 1, "duplicate victory selector");
            let (selected, bytes) = motion_input(files, &row.motion)?;
            let motion = match retained
                .and_then(|retained| retained.get(&selected, &bytes, &candidate.skeleton))
            {
                Some(motion) => motion,
                None => prepared_motion(&mut sources, &selected, &bytes, &candidate.skeleton)?,
            };
            if let Some(events) = &row.timeline {
                ensure!(
                    events.first().is_some_and(|e| e.0 == 0),
                    "victory timeline has no opening event"
                );
                ensure!(
                    events.is_sorted_by_key(|e| e.0),
                    "unordered victory timeline"
                );
                let voices = events.iter().filter(|(_, e)| matches!(e, Event::Voice));
                ensure!(
                    voices.count() <= 1,
                    "multiple voice requests in one victory timeline"
                );
                let duration = motion.duration_frames;
                for &(_, event) in events {
                    match event {
                        Event::Idle { .. } => {
                            candidate
                                .motions
                                .get(&MotionRole::Idle.id())
                                .context("victory completion idle is not prepared")?;
                        }
                        Event::Pose {
                            start, end, rate, ..
                        } => {
                            let ending =
                                |end: f32| end.is_finite() && end > start && end <= duration;
                            ensure!(
                                start.is_finite()
                                    && (0. ..duration).contains(&start)
                                    && end.is_none_or(ending)
                                    && (0.01..=4.).contains(&rate),
                                "victory pose exceeds its clip"
                            );
                        }
                        _ => {}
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
    use crate::battle::results::test_support::key;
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

    use crate::battle::results::test_support::{defeat, native_battle, native_fixture};
    use resonance_battle::{BattleInput, ModelRequest, Side, VoiceTiming};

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
                defeat(&mut actors, Side::Enemy);
                native_battle(actors)
            },
        )?;
        fixture.victory()?;
        let battle = &mut fixture.battle;
        let candidate = &mut fixture.candidate;
        candidate.select_victory(
            battle,
            crate::battle::lifecycle::victory_selection::Selection::Solo(0),
        )?;
        candidate.prepare_results(battle)?;
        battle.publish(Vec::new());
        candidate.start_victory_performance(battle)?;
        let opening = battle.publish(Vec::new());
        let cue_counts = |cues: &[Cue]| {
            let mut voice = 0;
            let mut effect = 0;
            for cue in cues {
                match cue {
                    Cue::Voice {
                        sound: Sound::Stream(30877),
                        timing: VoiceTiming::Victory,
                        ..
                    } => voice += 1,
                    Cue::Sound {
                        sound: Sound::Cue(60),
                        ..
                    } => effect += 1,
                    _ => {}
                }
            }
            (voice, effect)
        };
        assert_eq!(cue_counts(&opening.cues), (0, 0));
        assert!(opening.model_requests.iter().any(|request| matches!(
            request,
            ModelRequest::Expression {
                layers: [4, 0, 0, 0],
                ..
            }
        )));
        #[derive(Debug, PartialEq)]
        enum Pose {
            Held,
            Delayed,
            Expression,
            Idle,
        }
        use Pose::*;
        // Paused visits do not advance the authored timeline. Its second
        // live tick owns both audio cues and the delayed pose.
        fixture.check_steps(
            [
                (true, (Held, (0, 0))),
                (true, (Held, (0, 0))),
                (false, (Held, (0, 0))),
                (false, (Delayed, (1, 1))),
                (false, (Expression, (0, 0))),
                (false, (Idle, (0, 0))),
                (false, (Held, (0, 0))),
            ],
            |f, paused| {
                let frame = f.world(BattleInput {
                    paused,
                    ..Default::default()
                })?;
                let pose = match frame.model_requests.as_slice() {
                    [] => Held,
                    [ModelRequest::Play { pose, .. }]
                        if pose.frame == 3. && pose.rate == 1. && pose.repeat =>
                    {
                        Delayed
                    }
                    [
                        ModelRequest::Expression {
                            layers: [0, 1, 0, 0],
                            ..
                        },
                    ] => Expression,
                    [ModelRequest::Play { motion, pose, .. }]
                        if motion.clip == super::super::model::MotionRole::Idle.id()
                            && pose.frame == 0.
                            && pose.rate == 0.5
                            && pose.repeat
                            && pose.blend == 4 =>
                    {
                        Idle
                    }
                    requests => anyhow::bail!("unexpected pose {requests:?}"),
                };
                Ok((pose, cue_counts(&frame.cues)))
            },
        )?;
        Ok(())
    }
}
