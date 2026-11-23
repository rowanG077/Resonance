//! Optional enemy opening shots and final-enemy voice holds share the battle clock.
use crate::{
    Actor, ActorId, Battle, BattleClock, CameraPose, Cue, ResourceId, Side, UnisonFeedback,
};
use crate::{
    CommonPose::Idle, EffectAppearance, ModelRequest as Model, MotionBinding, Sound,
    TransitionFrame, VoicePriority,
};
use anyhow::{Result, ensure};
use resonance_content::{
    battle_enemy::{self as enemy, EntranceCue},
    characters::Key,
};

type Presentation = enemy::Presentation<Key, Sound, EffectAppearance>;
type OpeningDefinition = enemy::Opening<Key, Sound, EffectAppearance>;
type Entrance = enemy::Entrance<Key, Sound, EffectAppearance>;

// Scene time is measured in fixed battle updates, independently of audio playback.
const OPENING_TAIL: u16 = 30;
const DEFEAT_DELAY: u8 = 10;
const DEFEAT_FEEDBACK_TAIL: u16 = 60;
const DISSOLVE_STEP: u8 = 8;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EnemyPresentationFrame {
    pub hide_combat_indicators: bool,
    pub hide_party: bool,
    pub hidden_enemy: Option<ActorId>,
    pub hide_hud: bool,
    pub dissolve: u8,
    pub flash: Option<crate::TransitionFrame>,
    pub feedback: Option<UnisonFeedback>,
    pub letterbox: u16,
}

/// Prepared resources for an enemy's optional entrance and defeat presentation.
#[derive(Debug, Clone)]
pub struct EnemyPresentation {
    pub actor: ActorId,
    pub definition: Presentation,
    pub model: ResourceId,
    pub speaker: Option<ActorId>,
    pub speaker_model: Option<ResourceId>,
}

#[derive(Clone)]
struct Opening {
    actor: ActorId,
    definition: OpeningDefinition,
    model: ResourceId,
    anchor: [f32; 3],
    speaker: Option<ActorId>,
    speaker_model: Option<ResourceId>,
    party_anchor: [f32; 3],
    age: u16,
}

impl Opening {
    fn entrance(&self) -> Option<&Entrance> {
        match &self.definition {
            OpeningDefinition::Entrance(e) => Some(e),
            _ => None,
        }
    }

    fn duration(&self) -> u16 {
        match &self.definition {
            OpeningDefinition::Voice(voice) => voice.ticks + OPENING_TAIL,
            OpeningDefinition::Entrance(e) => e.ticks,
        }
    }

    fn flash(&self) -> Option<TransitionFrame> {
        let flash = self.entrance()?.flash?;
        let age = self.age.checked_sub(flash.tick)?;
        let step = u16::from(flash.step);
        let rise = 255_u16.div_ceil(step);
        // Completing the rise takes one update before the authored hold begins.
        let fall = age.saturating_sub(rise + 1 + u16::from(flash.hold));
        if fall > rise {
            return None;
        }
        let alpha = if age <= rise {
            (age * step).min(255)
        } else {
            255_u16.saturating_sub(fall * step)
        };
        Some(TransitionFrame {
            color: flash.color,
            alpha: alpha as u8,
            wipe: None,
        })
    }
}
fn announcement(actor: ActorId, sound: Sound, position: [f32; 3]) -> Cue {
    Cue::Voice {
        actor,
        sound,
        priority: VoicePriority::Announcement,
        action: None,
        position,
        centered: true,
        timing: Default::default(),
    }
}

fn enemy_alive(actors: &[Actor]) -> bool {
    actors
        .iter()
        .any(|a| a.side == Side::Enemy && a.available())
}

#[derive(Clone)]
struct Enemy {
    actor: ActorId,
    voice_ticks: u16,
    disabled_ticks: u8,
    finished: bool,
}

#[derive(Default, Clone)]
pub(crate) struct State {
    enemies: Vec<Enemy>,
    opening: Option<Opening>,
    hold: Option<u16>,
    pub(crate) defeat_started: bool,
    dissolve: u8,
    feedback: Option<UnisonFeedback>,
    generation: u64,
}

impl State {
    pub(crate) fn new(
        actors: &mut [Actor],
        definitions: &[EnemyPresentation],
        entry: bool,
    ) -> Self {
        let first = actors.iter().position(|a| a.side == Side::Enemy);
        let opening = definitions.iter().find_map(|p| {
            let i = p.actor.index();
            if !entry || Some(i) != first {
                return None;
            }
            let definition = p.definition.opening.as_ref()?;
            let mut anchor = actors[i].effect_origin();
            if let OpeningDefinition::Entrance(e) = definition
                && let Some(stage) = &e.staging
            {
                // The speaker takes slot zero. Everyone else keeps formation order.
                let speaker = p.speaker.expect("prepared entrance speaker").index();
                let mut positions = stage.party_positions.iter().copied();
                actors[speaker].position = positions.next().expect("prepared entrance positions");
                for (index, actor) in actors.iter_mut().enumerate() {
                    if index != speaker && actor.side == Side::Party {
                        actor.position = positions.next().expect("prepared entrance positions");
                    }
                }
                anchor = stage.enemy_position;
                actors[i].position = anchor;
                if let Some(heading) = stage.enemy_heading {
                    actors[i].heading = heading;
                }
            }
            let party_anchor = p.speaker.map_or([0.; 3], |id| actors[id.index()].position);
            Some(Opening {
                actor: p.actor,
                model: p.model,
                definition: definition.clone(),
                speaker: p.speaker,
                speaker_model: p.speaker_model,
                age: 0,
                anchor,
                party_anchor,
            })
        });
        Self {
            opening,
            enemies: definitions
                .iter()
                .map(|prepared| Enemy {
                    actor: prepared.actor,
                    voice_ticks: prepared.definition.defeat.ticks,
                    disabled_ticks: 0,
                    finished: false,
                })
                .collect(),
            ..Default::default()
        }
    }

    pub(crate) fn opening(&self) -> bool {
        self.opening.is_some()
    }

    pub(crate) fn holding(&self) -> bool {
        self.opening() || self.hold.is_some()
    }

    /// A surviving enemy keeps combat running while the defeated enemy's voice plays.
    pub(crate) fn continue_combat(&mut self, actors: &[Actor]) {
        self.hold = None;
        self.defeat_started = false;
        for enemy in &mut self.enemies {
            if !actors[enemy.actor.index()].available() {
                enemy.finished = true;
            }
        }
    }

    pub(crate) fn delays_departure(&self, actors: &[Actor]) -> bool {
        self.holding() || self.enemies.iter().any(|e| !e.finished) && !enemy_alive(actors)
    }

    pub(crate) fn camera(&self) -> Option<CameraPose> {
        let opening = self.opening.as_ref()?;
        let age = opening.age;
        let mut focus = opening.anchor;
        let (eye, yaw, horizontal) = if let Some(entrance) = opening.entrance() {
            let shots = entrance
                .staging
                .as_ref()
                .map(|stage| stage.shots.as_slice())
                .unwrap_or_default();
            let mut vertical = 0.;
            let (c, t) = if let Some(&(at, shot)) = shots.iter().rev().find(|(at, _)| *at <= age) {
                if shot.party {
                    focus = opening.party_anchor;
                }
                let t = f32::from(age - at);
                focus[2] += shot.lateral + shot.lateral_step * t;
                vertical = shot.vertical + shot.vertical_step * t;
                (shot.camera, t)
            } else {
                (entrance.camera, f32::from(age.saturating_sub(1)))
            };

            let yaw = (c.yaw + c.yaw_step * t).min(c.maximum_yaw.unwrap_or(f32::INFINITY));
            let elevation = (c.elevation + c.elevation_step * t).max(c.minimum_elevation);
            focus[1] = c.focus_height + c.focus_height_step * t + vertical;
            let eye = [
                focus[0] + c.radius * yaw.to_radians().cos(),
                c.height_radius * elevation.to_radians().sin() + vertical,
                focus[2] + c.radius * yaw.to_radians().sin(),
            ];
            (eye, yaw, c.radius)
        } else {
            focus[1] += -20. + 0.1 * f32::from(age);
            let eye = [focus[0] - 1050., 1500. * 5_f32.to_radians().sin(), focus[2]];
            (eye, 180., 1050.)
        };
        let vertical = eye[1] - focus[1];
        Some(CameraPose {
            eye,
            focus,
            pitch: vertical.atan2(horizontal).to_degrees(),
            yaw,
            radius: horizontal.hypot(vertical),
        })
    }

    pub(crate) fn frame(&self) -> Option<EnemyPresentationFrame> {
        if self.enemies.is_empty() && self.feedback.is_none() {
            return None;
        }
        let mut frame = EnemyPresentationFrame {
            dissolve: self.dissolve,
            feedback: self.feedback,
            ..Default::default()
        };
        if let Some(opening) = &self.opening {
            if let Some(e) = opening.entrance() {
                let age = opening.age;
                frame.hide_party = e.staging.as_ref().map_or(!e.show_party, |stage| {
                    stage.hide_party_at.is_some_and(|at| age >= at)
                });
                frame.hidden_enemy = e
                    .reveal_at
                    .is_some_and(|at| age < at)
                    .then_some(opening.actor);
                frame.hide_hud = !e.show_hud;
                frame.hide_combat_indicators = e.hide_combat_indicators;
                frame.letterbox = e.letterbox.min(age);
                frame.flash = opening.flash();
            } else {
                frame.hide_party = true;
                frame.hide_hud = true;
            }
        }
        Some(frame)
    }

    fn feedback(&mut self, remaining: u16, limit: u8, alpha: u8) {
        self.generation += 1;
        self.feedback = Some(UnisonFeedback {
            generation: self.generation,
            expansion: self.feedback.map_or(0, |feedback| feedback.expansion),
            alpha,
            limit,
            remaining,
        });
    }

    pub(crate) fn victory(&mut self) -> u64 {
        self.feedback(45, 8, 128);
        self.generation
    }

    pub(crate) fn cancel_feedback(&mut self, generation: u64) {
        if self.generation == generation {
            self.feedback = None;
        }
    }

    fn tick_feedback(&mut self) {
        self.dissolve = self.dissolve.saturating_sub(DISSOLVE_STEP);
        if let Some(feedback) = &mut self.feedback {
            if feedback.remaining != 0 {
                feedback.remaining -= 1;
                if feedback.expansion < feedback.limit {
                    feedback.expansion += 1;
                }
            } else {
                feedback.expansion = feedback.expansion.saturating_sub(1);
                if feedback.expansion == 0 {
                    self.feedback = None;
                }
            }
        }
    }
}

impl crate::PreparedBattle {
    pub fn with_enemy_presentations(mut self, definitions: Vec<EnemyPresentation>) -> Result<Self> {
        let mut seen = std::collections::BTreeSet::new();
        let on_side =
            |id: ActorId, side| self.actors.get(id.index()).is_some_and(|a| a.side == side);
        let party = self.actors.iter().filter(|a| a.side == Side::Party).count();
        for p in &definitions {
            let d = &p.definition;
            ensure!(
                on_side(p.actor, Side::Enemy) && seen.insert(p.actor),
                "enemy presentation requires distinct enemy actors"
            );
            let valid = match &d.opening {
                None => true,
                Some(OpeningDefinition::Voice(voice)) => voice.ticks < u16::MAX - OPENING_TAIL,
                Some(OpeningDefinition::Entrance(e)) => {
                    (1..u16::MAX).contains(&e.ticks)
                        && e.reveal_at.is_none_or(|at| at <= e.ticks)
                        && e.gravity.is_finite()
                        && e.flash.is_none_or(|f| f.step != 0)
                }
            };
            ensure!(
                d.defeat.ticks <= u16::MAX - DEFEAT_FEEDBACK_TAIL && valid,
                "invalid enemy presentation timing or motion"
            );
            let Some(OpeningDefinition::Entrance(e)) = &d.opening else {
                continue;
            };
            for &(tick, cue) in &e.cues {
                if let EntranceCue::AnimationRate(rate) = cue {
                    ensure!(
                        resonance_content::battle_action::valid_animation_rate(rate),
                        "invalid entrance animation rate {rate} at update {tick}"
                    );
                }
            }
            if let Some(stage) = &e.staging {
                ensure!(
                    p.speaker.is_some_and(|id| on_side(id, Side::Party)),
                    "entrance conversation requires its party speaker"
                );
                let positions = &stage.party_positions;
                let shots = &stage.shots;
                let mut coords = positions.iter().flatten().chain(&stage.enemy_position);
                ensure!(
                    positions.len() >= party
                        && coords.all(|x| x.is_finite())
                        && stage.enemy_heading.is_none_or(f32::is_finite)
                        && shots.first().is_some_and(|(at, _)| *at == 0)
                        && shots.windows(2).all(|pair| pair[0].0 < pair[1].0)
                        && shots.iter().all(|(at, _)| *at < e.ticks),
                    "invalid entrance conversation staging"
                );
            }
        }
        self.resources.enemy_presentations = definitions;
        Ok(self)
    }
}

impl Battle {
    /// A longer dub can extend an authored defeat hold, but never create one.
    pub fn extend_enemy_defeat_holds(&mut self, duration: impl Fn(ActorId) -> Option<u32>) {
        for enemy in &mut self.enemy_presentation.enemies {
            if enemy.voice_ticks != 0
                && let Some(ticks) = duration(enemy.actor)
            {
                let ticks = ticks.min(u32::from(u16::MAX - DEFEAT_FEEDBACK_TAIL));
                enemy.voice_ticks = enemy.voice_ticks.max(ticks as u16);
            }
        }
    }

    fn restore_combat_camera(&mut self) -> Result<()> {
        if let Some(camera) = &mut self.camera {
            *camera = crate::camera::Camera::new(
                camera.definition.clone(),
                &self.actors,
                self.runtime[camera.definition.leader.index()].target,
            )?;
        }
        Ok(())
    }

    fn advance_entrance(&mut self, opening: &Opening, e: &Entrance, cues: &mut Vec<Cue>) {
        use EntranceCue::*;
        let id = opening.actor;
        let age = opening.age;
        let speaker = || opening.speaker.expect("prepared entrance speaker");
        if age == 0 {
            if e.staging.is_some() {
                self.request_common(speaker(), Idle);
            }
            self.actors[id.index()].movement.gravity = e.gravity;
            // Entrance cues and motion completion select the pose throughout the shot.
            if let Some(models) = &mut self.models {
                models.preserve_pose_through(id, self.update + u64::from(e.ticks));
            }
        }
        // Movement owns the pose until replaced. Otherwise grounded enemies
        // blend back to idle after the entrance pose finishes.
        if e.launches.is_empty()
            && !self.actors[id.index()].airborne()
            && let Some(motion) = self.models.as_ref().and_then(|m| m.entrance_idle(id))
        {
            self.request_pose(
                id,
                Some(motion),
                crate::Pose {
                    repeat: true,
                    blend: 15,
                    ..Default::default()
                },
            );
        }
        let actor = &mut self.actors[id.index()];
        for &(at, vertical) in &e.launches {
            if at == age {
                actor.movement.vertical = vertical;
            }
        }
        actor.movement.integrate(&mut actor.position);
        crate::movement::floor(actor);

        // Launches use actor age, presentation cues use the displayed update.
        let models = &mut self.model_requests;
        for &(_, event) in e.cues.iter().filter(|(tick, _)| *tick == age + 1) {
            match event {
                Height(y) => actor.position[1] = y,
                Vertical(y) => actor.movement.vertical = y,
                AnimationRate(rate) => models.push(Model::AnimationRate { actor: id, rate }),
                Pose {
                    clip,
                    rate,
                    repeat,
                    blend,
                }
                | PartyPose {
                    clip,
                    rate,
                    repeat,
                    blend,
                } => {
                    let (actor, model) = if matches!(event, PartyPose { .. }) {
                        (
                            speaker(),
                            opening
                                .speaker_model
                                .expect("prepared entrance speaker model"),
                        )
                    } else {
                        (id, opening.model)
                    };
                    let motion = MotionBinding { model, clip };
                    let pose = crate::Pose {
                        rate,
                        repeat,
                        blend,
                        ..Default::default()
                    };
                    models.push(Model::Play {
                        actor,
                        motion,
                        pose,
                    });
                }
                Expression(expression) => models.push(Model::Expression {
                    actor: id,
                    layers: [expression, 0, 0, 0],
                }),
                ActiveExpression | PartyActiveExpression => {
                    let actor = if matches!(event, ActiveExpression) {
                        id
                    } else {
                        speaker()
                    };
                    models.push(Model::ActiveExpression { actor });
                }
                Voice(sound) => cues.push(announcement(id, sound, actor.audio_position())),
                PartyVoice(sound) => {
                    cues.push(announcement(speaker(), sound, opening.party_anchor))
                }
                StageTint {
                    color,
                    duration,
                    step,
                } => {
                    let tint = crate::StageTint { color, duration };
                    cues.push(Cue::InitializedStageTint { tint, step });
                }
                Feedback {
                    duration,
                    limit,
                    alpha,
                } => {
                    let scene = &mut self.enemy_presentation;
                    scene.feedback(duration.saturating_sub(1), limit, alpha);
                    if let Some(f) = &mut scene.feedback {
                        f.expansion = 1.min(limit);
                    }
                }
                Effect(appearance) => cues.push(actor.effect_at_root(id, appearance)),
                Dissolve => self.enemy_presentation.dissolve = u8::MAX,
                Sound(sound) => cues.push(Cue::Sound {
                    actor: id,
                    sound,
                    position: actor.position,
                    priority: 2,
                }),
                Shake {
                    duration,
                    amplitude,
                } => cues.push(Cue::Shake {
                    duration,
                    amplitude,
                }),
            }
        }
        self.publish_landing(id.index(), cues);
    }

    /// Returns true only when this update belongs to the opening or defeat hold.
    pub(crate) fn advance_enemy_presentation(&mut self, cues: &mut Vec<Cue>) -> Result<bool> {
        let scene = &mut self.enemy_presentation;
        scene.tick_feedback();
        if let Some(opening) = &scene.opening {
            let end = opening.duration();
            let entrance = opening.entrance().is_some();
            if entrance && opening.age < end {
                // Common updates must still see the opening active.
                for i in 0..self.actors.len() {
                    self.advance_actor_common(i, cues)?;
                }
            }
            let mut opening = self.enemy_presentation.opening.take().unwrap();
            self.clock = BattleClock::Running;
            if opening.age == end {
                if entrance && let Some(speaker) = opening.speaker {
                    self.request_common(speaker, Idle);
                }
                self.restore_combat_camera()?;
                return Ok(false);
            }
            match &opening.definition {
                OpeningDefinition::Entrance(e) => self.advance_entrance(&opening, e, cues),
                OpeningDefinition::Voice(voice) => {
                    if opening.age == 0
                        && let Some(sound) = voice.sound
                    {
                        let id = opening.actor;
                        cues.push(announcement(
                            id,
                            sound,
                            self.actors[id.index()].audio_position(),
                        ));
                    }
                    if opening.age + 1 == end {
                        self.enemy_presentation.dissolve = u8::MAX;
                    }
                }
            }
            opening.age += 1;
            self.enemy_presentation.opening = Some(opening);
            return Ok(true);
        }
        if let Some(ticks) = scene.hold {
            self.clock = BattleClock::DefeatHold;
            scene.hold = ticks.checked_sub(1);
            return Ok(true);
        }
        if enemy_alive(&self.actors) {
            scene.continue_combat(&self.actors);
            return Ok(false);
        }
        let unison = self.unison.active();
        let mut ticks = 0;
        for enemy in scene.enemies.iter_mut().filter(|e| !e.finished) {
            scene.defeat_started = !unison;
            if enemy.disabled_ticks == DEFEAT_DELAY {
                enemy.finished = true;
                ticks = ticks.max(enemy.voice_ticks);
            } else {
                enemy.disabled_ticks += 1;
            }
        }
        if ticks > 0 {
            scene.feedback(ticks + DEFEAT_FEEDBACK_TAIL - 1, 2, 176);
            // Actors finish this update, but the fade sees the hold immediately.
            // A performance starting during Unison leaves its clock in charge.
            if !unison {
                scene.hold = Some(ticks);
            }
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ActorAvailability, ActorSetup, BattleInput, BattlePhase, BattleResult, PreparedBattle,
        Sound,
    };
    use resonance_content::battle_voice::TimedVoice;

    #[test]
    fn staged_opening_plays_both_speakers_before_starting_combat() -> Result<()> {
        use resonance_content::battle_enemy::{EntranceCamera, EntranceShot, EntranceStaging};

        let camera = EntranceCamera {
            radius: 1150.,
            height_radius: 1500.,
            focus_height: 75.,
            focus_height_step: 0.,
            yaw: -100.,
            yaw_step: 0.,
            maximum_yaw: None,
            elevation: 5.,
            elevation_step: 0.,
            minimum_elevation: 5.,
        };
        let entrance = Entrance {
            ticks: 715,
            gravity: 0.,
            letterbox: 0,
            show_party: false,
            show_hud: false,
            hide_combat_indicators: false,
            flash: None,
            reveal_at: None,
            launches: vec![],
            cues: vec![
                (25, EntranceCue::Voice(Sound::Stream(2047))),
                (
                    40,
                    EntranceCue::Pose {
                        clip: 27,
                        rate: 0.2,
                        repeat: false,
                        blend: 10,
                    },
                ),
                (300, EntranceCue::Dissolve),
                (320, EntranceCue::PartyVoice(Sound::Stream(2048))),
                (320, EntranceCue::PartyActiveExpression),
                (530, EntranceCue::Voice(Sound::Stream(2049))),
                (530, EntranceCue::ActiveExpression),
                (550, EntranceCue::Dissolve),
            ],
            camera,
            staging: Some(EntranceStaging {
                character: resonance_content::characters::Key::new("characters/speaker")?,
                party_positions: vec![[-300., 0., 0.], [-450., 0., 200.]],
                enemy_position: [300., 0., 0.],
                enemy_heading: None,
                hide_party_at: Some(550),
                fallback: None,
                shots: vec![
                    (
                        0,
                        EntranceShot {
                            party: true,
                            camera,
                            lateral: 20.,
                            lateral_step: -0.25,
                            vertical: 0.,
                            vertical_step: 0.,
                        },
                    ),
                    (
                        301,
                        EntranceShot {
                            party: false,
                            camera,
                            lateral: 20.,
                            lateral_step: -0.25,
                            vertical: 0.,
                            vertical_step: 0.,
                        },
                    ),
                    (
                        551,
                        EntranceShot {
                            party: false,
                            camera,
                            lateral: 0.,
                            lateral_step: 0.,
                            vertical: 0.,
                            vertical_step: 0.,
                        },
                    ),
                ],
            }),
        };
        // The speaker is not necessarily the controlled or first party member.
        let prepare = |entrance| {
            PreparedBattle::new(
                vec![
                    (crate::tests::actor(Side::Party), ActorSetup::default()),
                    (crate::tests::actor(Side::Party), ActorSetup::default()),
                    (crate::tests::actor(Side::Enemy), ActorSetup::default()),
                ],
                Default::default(),
                1,
            )?
            .with_enemy_presentations(vec![EnemyPresentation {
                actor: ActorId(2),
                definition: Presentation {
                    conversation: None,
                    opening: Some(OpeningDefinition::Entrance(entrance)),
                    defeat: TimedVoice {
                        sound: None,
                        ticks: 0,
                    },
                },
                model: ResourceId(0),
                speaker: Some(ActorId(1)),
                speaker_model: None,
            }])
        };
        let mut invalid = entrance.clone();
        invalid.cues.push((600, EntranceCue::AnimationRate(5.)));
        assert!(prepare(invalid).is_err());
        let mut battle = prepare(entrance)?.with_entry().finish()?;
        let definitions = [
            ([7, 9, 0, 0], None),
            ([4, 6, 0, 0], None),
            ([8, 5, 0, 0], Some(0)),
        ]
        .map(|(expression, idle)| {
            let mut model = crate::tests::model_definition(0, [(0, 60.), (27, 60.)]);
            model.idle_motions[0] = idle;
            model.active_expression = expression;
            Some(std::sync::Arc::new(model))
        })
        .into();
        battle.set_models(crate::Models::new(
            battle.actors(),
            definitions,
            Default::default(),
            Default::default(),
        )?);
        let initial = battle.snapshot();
        assert_eq!(initial.actors[0].position, [-450., 0., 200.]);
        assert_eq!(initial.actors[1].position, [-300., 0., 0.]);
        assert_eq!(initial.actors[2].position, [300., 0., 0.]);
        assert_eq!(initial.camera.unwrap().focus, [-300., 75., 20.]);
        let mut voices = Vec::new();
        for update in 1..=716 {
            let mut frame = battle.step(BattleInput::default())?;
            battle.advance_models(&mut frame, crate::BattleClock::Running, true)?;
            match update {
                349 => assert_eq!(frame.models[2].clip, 27),
                350..=365 => assert_eq!((frame.models[2].clip, frame.models[2].frame), (0, 0.)),
                366 => assert_eq!((frame.models[2].clip, frame.models[2].frame), (0, 0.5)),
                _ => {}
            }
            if update == 320 || update == 530 {
                assert_eq!(frame.models[0].texture_layers, [0; 4]);
                assert_eq!(frame.models[1].texture_layers, [4, 6, 0, 0]);
                assert_eq!(
                    frame.models[2].texture_layers,
                    if update == 530 { [8, 5, 0, 0] } else { [0; 4] }
                );
            }
            for cue in &frame.cues {
                if let Cue::Voice {
                    actor,
                    sound,
                    centered: true,
                    ..
                } = cue
                {
                    voices.push((update, *actor, *sound));
                }
            }
            let presentation = frame.enemy_presentation.unwrap();
            assert_eq!(frame.combat_active, update == 716);
            assert_eq!(battle.command_admission_allowed(), update == 716);
            assert_eq!(presentation.hide_hud, update <= 715);
            assert_eq!(presentation.hide_party, (550..=715).contains(&update));
            if update == 300 || update == 550 {
                assert_eq!(presentation.dissolve, 255);
            }
            if update == 301 {
                assert_eq!(frame.camera.unwrap().focus, [300., 75., 20.]);
            }
            if update == 551 {
                assert_eq!(frame.camera.unwrap().focus, [300., 75., 0.]);
            }
            if update == 320 {
                let paused = battle.step(BattleInput {
                    paused: true,
                    ..Default::default()
                })?;
                assert_eq!(paused.update, frame.update);
                assert!(paused.cues.is_empty());
            }
        }
        assert_eq!(
            voices,
            vec![
                (25, ActorId(2), Sound::Stream(2047)),
                (320, ActorId(1), Sound::Stream(2048)),
                (530, ActorId(2), Sound::Stream(2049)),
            ]
        );
        Ok(())
    }

    const DEFEAT_VOICE_TICKS: u16 = 3;

    fn prepared_enemy(
        opening: Option<OpeningDefinition>,
        companion: bool,
    ) -> Result<PreparedBattle> {
        let mut actors = vec![
            (crate::tests::actor(Side::Party), ActorSetup::default()),
            (crate::tests::actor(Side::Enemy), ActorSetup::default()),
        ];
        if companion {
            actors.push((crate::tests::actor(Side::Enemy), ActorSetup::default()));
        }
        PreparedBattle::new(actors, Default::default(), 1)?.with_enemy_presentations(vec![
            EnemyPresentation {
                actor: ActorId(1),
                definition: Presentation {
                    conversation: None,
                    opening,
                    defeat: TimedVoice {
                        sound: Some(Sound::Stream(8)),
                        ticks: DEFEAT_VOICE_TICKS,
                    },
                },
                model: ResourceId(0),
                speaker: None,
                speaker_model: None,
            },
        ])
    }

    #[test]
    fn enemy_opening_and_final_voice_hold_pause_and_finish_once() -> Result<()> {
        let opening = OpeningDefinition::Voice(TimedVoice {
            sound: Some(Sound::Stream(7)),
            ticks: 2,
        });
        let mut battle = prepared_enemy(Some(opening), false)?
            .with_entry()
            .finish()?;
        assert_eq!(battle.phase(), BattlePhase::Entry);
        assert!(battle.snapshot().enemy_presentation.unwrap().hide_party);
        let paused = battle.step(BattleInput {
            paused: true,
            ..Default::default()
        })?;
        assert_eq!(paused.update, 0);
        assert!(paused.cues.is_empty());
        let first = battle.step(BattleInput::default())?;
        assert_eq!(
            first
                .cues
                .iter()
                .filter(|cue| matches!(cue, Cue::Voice { centered: true, .. }))
                .count(),
            1
        );
        for update in 2..=2 + OPENING_TAIL + 1 {
            let frame = battle.step(BattleInput::default())?;
            assert_eq!(frame.combat_active, update == 2 + OPENING_TAIL + 1);
            assert!(
                !frame
                    .cues
                    .iter()
                    .any(|cue| matches!(cue, Cue::Voice { .. }))
            );
        }
        assert_eq!(battle.phase(), BattlePhase::Combat);
        assert!(!battle.snapshot().enemy_presentation.unwrap().hide_party);
        battle.actors[1].availability = ActorAvailability::Dead;
        battle.actors[1].hp = 0;
        assert!(!battle.snapshot().enemy_defeat_started);
        assert_eq!(battle.recognize_result(), None);
        assert!(battle.victory_pending());
        battle.begin_transition(crate::TransitionKind::FadeOut, [255; 3], 6)?;
        for visit in 1..=DEFEAT_DELAY {
            let frame = battle.step(BattleInput::default())?;
            assert_eq!(frame.clock, BattleClock::Running);
            if visit > 1 {
                assert!(!battle.advance_victory_fade()?);
            }
        }
        let start = battle.step(BattleInput::default())?;
        assert_eq!(start.clock, BattleClock::Running);
        assert!(battle.is_paused());
        assert!(!battle.advance_victory_fade()?);
        assert_eq!(battle.transition().unwrap().alpha, 54);
        let before = battle.snapshot().enemy_presentation;
        let menu = battle.step(BattleInput {
            paused: true,
            ..Default::default()
        })?;
        assert_eq!(menu.clock, BattleClock::Held);
        assert_eq!(menu.enemy_presentation, before);
        for _ in 0..DEFEAT_VOICE_TICKS {
            let frame = battle.step(BattleInput::default())?;
            assert_eq!(frame.clock, BattleClock::DefeatHold);
            assert!(!battle.advance_victory_fade()?);
            assert_eq!(battle.transition().unwrap().alpha, 54);
            assert!(
                !frame
                    .cues
                    .iter()
                    .any(|cue| matches!(cue, Cue::Voice { .. }))
            );
        }
        // On release the fade resumes before the actors' next running update.
        let release = battle.step(BattleInput::default())?;
        assert_eq!(release.clock, BattleClock::DefeatHold);
        assert!(!battle.is_paused());
        assert!(!battle.advance_victory_fade()?);
        assert_eq!(battle.transition().unwrap().alpha, 60);
        assert_eq!(
            battle.step(BattleInput::default())?.clock,
            BattleClock::Running
        );

        Ok(())
    }

    #[test]
    fn double_knockouts_resolve_as_defeat_after_the_boss_performance() -> Result<()> {
        for (enemy_hit_delay, voice_ticks) in [
            (0, DEFEAT_VOICE_TICKS),
            (1, DEFEAT_VOICE_TICKS),
            (5, DEFEAT_VOICE_TICKS),
            (DEFEAT_DELAY + 1, DEFEAT_VOICE_TICKS),
            (DEFEAT_DELAY + 1, 0),
        ] {
            let mut battle = prepared_enemy(None, false)?.finish()?;
            battle.enemy_presentation.enemies[0].voice_ticks = voice_ticks;
            for owner in [0, 1] {
                let mut projectile = crate::tests::contact_projectile(false, false);
                projectile.contact.as_mut().unwrap().hit.power = crate::Power::Fixed(100);
                if owner == 1 {
                    let age = 1 + u32::from(enemy_hit_delay);
                    projectile.active = Some([age, age]);
                }
                battle.actors[owner].body.collider = Some(crate::Collider::sphere(1.));
                battle.emit(
                    std::sync::Arc::new(projectile),
                    crate::ActionId(owner as u64 + 1),
                    ActorId(owner as u8),
                    ActorId(1 - owner as u8),
                    [0.; 3],
                )?;
            }
            battle.step(BattleInput::default())?;
            let boss_ko = battle.step(BattleInput::default())?;
            assert!(!boss_ko.actors[1].available());
            assert_eq!(boss_ko.actors[0].available(), enemy_hit_delay != 0);

            for tick in 1..=DEFEAT_DELAY + 1 {
                assert_eq!(battle.recognize_result(), None);
                if tick == 1 && enemy_hit_delay != 0 {
                    assert!(battle.victory_pending());
                    battle.begin_transition(crate::TransitionKind::FadeOut, [255; 3], 6)?;
                }
                let frame = battle.step(BattleInput::default())?;
                assert_eq!(frame.clock, BattleClock::Running);
                assert_eq!(frame.actors[0].available(), tick < enemy_hit_delay);
                assert_eq!(battle.transition().is_some(), tick < enemy_hit_delay);
                if tick < enemy_hit_delay {
                    assert!(!battle.advance_victory_fade()?);
                } else {
                    assert_eq!(frame.recognized_result, None);
                    let feedback = frame.enemy_presentation.unwrap().feedback;
                    // The boss still gets its own defeat effect on the hold's first update.
                    assert_eq!(
                        feedback.map(|trail| trail.alpha),
                        (tick > DEFEAT_DELAY && voice_ticks != 0).then_some(176)
                    );
                }
            }
            if voice_ticks != 0 {
                for _ in 0..=voice_ticks {
                    assert_eq!(battle.recognize_result(), None);
                    assert_eq!(
                        battle.step(BattleInput::default())?.clock,
                        BattleClock::DefeatHold
                    );
                }
            }
            assert_eq!(battle.recognize_result(), Some(BattleResult::Defeat));
        }
        Ok(())
    }

    #[test]
    fn released_resurrection_returns_a_pending_victory_to_combat() -> Result<()> {
        let caster = ActorId(1);
        let ally = ActorId(2);
        for delay in [2, DEFEAT_DELAY + 1] {
            let mut battle = prepared_enemy(None, true)?.finish()?;
            battle.actors[ally.index()].hp = 0;
            battle.enter_death(ally, &mut Vec::new());
            let target = battle
                .decision_target_pool(caster, crate::TargetPolicy::NearestIncapacitated, true)?
                .expect("Resurrection needs a fallen ally");
            assert_eq!(target, ally);
            let at = 2 + u16::from(delay);
            let mut spell = crate::PreparedSpell::new(
                crate::SpellOrigin::SceneGround { toward_caster: 0. },
                at,
            );
            spell.transition_ticks = 1;
            spell.recovery.push(crate::tests::recovery(
                at,
                crate::RecoveryTargets::SceneTarget,
                crate::RecoveryBenefit::Resurrect { percent: 30 },
            ));
            battle.release_volley(
                spell.into(),
                caster,
                target,
                crate::SpellSlot::Primary,
                None,
                &mut Vec::new(),
            )?;
            // Let the spell place its scene, then defeat its caster before the revival pulse.
            for _ in 0..3 {
                battle.step(Default::default())?;
            }
            battle.actors[caster.index()].hp = 0;
            battle.enter_death(caster, &mut Vec::new());
            assert_eq!(battle.recognize_result(), None);
            assert!(battle.victory_pending());
            battle.begin_transition(crate::TransitionKind::FadeOut, [255; 3], 6)?;
            for _ in 1..delay {
                battle.step(Default::default())?;
                assert!(!battle.advance_victory_fade()?);
            }
            let revival = battle.step(Default::default())?;
            assert!(revival.actors[ally.index()].available());
            assert!(revival.actors[ally.index()].hp > 0);
            assert_eq!(battle.recognize_result(), None);
            assert!(revival.combat_active && !revival.enemy_defeat_started);
            assert!(battle.transition().is_none());
            // A boss effect that started on this update keeps playing after the cover is removed.
            assert_eq!(
                revival
                    .enemy_presentation
                    .unwrap()
                    .feedback
                    .map(|trail| trail.alpha),
                (delay > DEFEAT_DELAY).then_some(176)
            );
            assert_eq!(battle.step(Default::default())?.clock, BattleClock::Running);

            battle.actors[ally.index()].hp = 0;
            battle.enter_death(ally, &mut Vec::new());
            assert_eq!(battle.recognize_result(), Some(BattleResult::Victory));
        }
        Ok(())
    }

    #[test]
    fn defeating_the_boss_first_leaves_the_later_victory_fade_running() -> Result<()> {
        let mut battle = prepared_enemy(None, true)?.finish()?;
        battle.actors[1].availability = ActorAvailability::Dead;
        battle.actors[1].hp = 0;
        assert!(!battle.step(BattleInput::default())?.enemy_defeat_started);
        battle.actors[2].availability = ActorAvailability::Dead;
        battle.actors[2].hp = 0;
        assert_eq!(battle.recognize_result(), Some(BattleResult::Victory));
        battle.begin_transition(crate::TransitionKind::FadeOut, [255; 3], 6)?;
        for tick in 1..=DEFEAT_DELAY + 2 {
            let frame = battle.step(BattleInput::default())?;
            assert_eq!(frame.clock, BattleClock::Running);
            assert!(!battle.advance_victory_fade()?);
            assert_eq!(battle.transition().unwrap().alpha, tick * 6);
        }
        Ok(())
    }

    #[test]
    fn entrance_launches_and_landing_follow_the_battle_clock() -> Result<()> {
        let entrance = Entrance {
            ticks: 300,
            gravity: crate::movement::GRAVITY,
            letterbox: 0,
            show_party: true,
            show_hud: true,
            hide_combat_indicators: true,
            flash: None,
            reveal_at: None,
            launches: vec![(0, 18.), (15, 18.)],
            cues: vec![
                (1, EntranceCue::Height(1000.)),
                (86, EntranceCue::Vertical(14.)),
            ],
            camera: resonance_content::battle_enemy::EntranceCamera {
                radius: 1750.,
                height_radius: 1200.,
                focus_height: 120.,
                focus_height_step: 0.,
                yaw: 180.,
                yaw_step: 0.01,
                maximum_yaw: None,
                elevation: 20.,
                elevation_step: -0.01,
                minimum_elevation: 16.5,
            },
            staging: None,
        };
        let mut battle = prepared_enemy(Some(OpeningDefinition::Entrance(entrance)), false)?
            .with_entry()
            .finish()?;
        for update in 1..=301 {
            let frame = battle.step(BattleInput::default())?;
            let presentation = frame.enemy_presentation.as_ref().unwrap();
            assert!(!presentation.hide_party && !presentation.hide_hud);
            assert_eq!(presentation.hide_combat_indicators, update <= 300);
            let expected = match update {
                1 => Some(1000.),
                41 => Some(1290.),
                42 => Some(1282.),
                85 | 86 | 115 | 241 => Some(0.),
                87 => Some(14.),
                100 => Some(105.),
                _ => None,
            };
            if let Some(height) = expected {
                assert_eq!(
                    frame.actors[1].position[1], height,
                    "entrance update {update}"
                );
            }
            assert_eq!(
                battle.phase(),
                if update <= 300 {
                    BattlePhase::Entry
                } else {
                    BattlePhase::Combat
                }
            );
            assert_eq!(frame.combat_active, update > 300);
            if update == 42 {
                let paused = battle.step(BattleInput {
                    paused: true,
                    ..Default::default()
                })?;
                assert_eq!(paused.update, frame.update);
                assert_eq!(paused.actors[1].position, frame.actors[1].position);
            }
        }
        Ok(())
    }
}
