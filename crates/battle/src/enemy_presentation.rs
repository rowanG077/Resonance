//! Optional enemy opening shots and final-enemy voice holds share the battle clock.
use crate::{
    Actor, ActorId, AttackPose, Battle, BattleClock, CameraPose, Cue, Side, UnisonFeedback,
};
use crate::{
    CommonPose::Idle, EffectAppearance, ModelRequest as Model, Sound, TransitionFrame,
    VoicePriority, attack::PlayPose,
};
use anyhow::Result;
use resonance_content::battle_enemy::{self as enemy, EntranceCue};
use resonance_content::requirements;

type Presentation = enemy::Presentation<ActorId, Sound, EffectAppearance, AttackPose>;
type OpeningDefinition = enemy::Opening<ActorId, Sound, EffectAppearance, AttackPose>;
type Entrance = enemy::Entrance<ActorId, Sound, EffectAppearance, AttackPose>;

// Scene time is measured in fixed battle updates, independently of audio playback.
const OPENING_TAIL: u16 = 30;
const DEFEAT_DELAY: u8 = 10;
const DEFEAT_FEEDBACK_TAIL: u16 = 60;
const DISSOLVE_STEP: u8 = 8;

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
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
}

#[derive(Clone)]
struct Opening {
    actor: ActorId,
    definition: OpeningDefinition,
    anchor: [f32; 3],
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
        mut definitions: Vec<EnemyPresentation>,
        entry: bool,
    ) -> Self {
        let first = actors.iter().position(|a| a.side == Side::Enemy);
        let opening = definitions.iter_mut().find_map(|p| {
            let i = p.actor.index();
            if !entry || Some(i) != first {
                return None;
            }
            let definition = p.definition.opening.take()?;
            let mut anchor = actors[i].effect_origin();
            let mut party_anchor = [0.; 3];
            if let OpeningDefinition::Entrance(e) = &definition
                && let Some(stage) = &e.staging
            {
                // The speaker takes slot zero. Everyone else keeps formation order.
                let speaker = stage.character.index();
                let mut positions = stage.party_positions.iter().copied();
                party_anchor = positions.next().expect("prepared entrance positions");
                actors[speaker].position = party_anchor;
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
            Some(Opening {
                actor: p.actor,
                definition,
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
            if !actors[enemy.actor].available() {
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
        Some(CameraPose::from_horizontal(eye, focus, yaw, horizontal))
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
        let Some(opening) = &self.opening else {
            return Some(frame);
        };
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
        self.feedback = self.feedback.and_then(|f| {
            let mut next = f.advance()?;
            // A shorter zoom inherits any larger expansion until its own release.
            if f.remaining > 0 {
                next.expansion = next.expansion.max(f.expansion);
            }
            Some(next)
        });
    }
}

impl crate::PreparedBattle {
    pub fn with_enemy_presentations(mut self, definitions: Vec<EnemyPresentation>) -> Result<Self> {
        let mut seen = crate::ActorSet::default();
        let on_side =
            |id: ActorId, side| self.actors.get(id.index()).is_some_and(|a| a.side == side);
        let party = self.actors.iter().filter(|a| a.side == Side::Party).count();
        for p in &definitions {
            let d = &p.definition;
            requirements!("enemy presentation requires distinct enemy actors" =>
                on_side(p.actor, Side::Enemy), !seen.contains(p.actor)
            );
            seen.insert(p.actor);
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
            requirements!("invalid enemy presentation timing or motion" =>
                d.defeat.ticks <= u16::MAX - DEFEAT_FEEDBACK_TAIL, valid
            );
            let Some(OpeningDefinition::Entrance(e)) = &d.opening else {
                continue;
            };
            for &(tick, cue) in &e.cues {
                use EntranceCue::*;
                match cue {
                    AnimationRate(rate) => {
                        requirements!("invalid entrance animation rate {rate} at update {tick}" =>
                            resonance_content::battle_action::valid_animation_rate(rate)
                        );
                    }
                    PartyPose(_) | PartyVoice(_) | PartyActiveExpression => {
                        requirements!("entrance cue at update {tick} requires a party speaker" =>
                            e.staging.is_some()
                        );
                    }
                    _ => {}
                }
            }
            if let Some(stage) = &e.staging {
                requirements!("entrance conversation requires its party speaker" =>
                    on_side(stage.character, Side::Party)
                );
                let positions = &stage.party_positions;
                let shots = &stage.shots;
                let mut coords = positions.iter().flatten().chain(&stage.enemy_position);
                requirements!("invalid entrance conversation staging" =>
                    positions.len() >= party, coords.all(|x| x.is_finite()),
                    stage.enemy_heading.is_none_or(f32::is_finite),
                    shots.first().is_some_and(|(at, _)| *at == 0),
                    shots.windows(2).all(|pair| pair[0].0 < pair[1].0),
                    shots.iter().all(|(at, _)| *at < e.ticks)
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
                self.runtime[camera.definition.leader].target,
            )?;
        }
        Ok(())
    }

    fn advance_entrance(&mut self, opening: &Opening, e: &Entrance, cues: &mut Vec<Cue>) {
        use EntranceCue::*;
        let id = opening.actor;
        let age = opening.age;
        let speaker = || {
            e.staging
                .as_ref()
                .expect("prepared entrance speaker")
                .character
        };
        if age == 0 {
            if e.staging.is_some() {
                self.request_common(speaker(), Idle);
            }
            self.actors[id].movement.gravity = e.gravity;
            // Entrance cues and motion completion select the pose throughout the shot.
            if let Some(models) = &mut self.models {
                models.preserve_pose_through(id, self.update + u64::from(e.ticks));
            }
        }
        // Movement owns the pose until replaced. Otherwise grounded enemies
        // blend back to idle after the entrance pose finishes.
        if e.launches.is_empty()
            && !self.actors[id].airborne()
            && let Some(motion) = self.models.as_ref().and_then(|m| m.entrance_idle(id))
        {
            self.request_pose(id, Some(motion), crate::Pose::new(0., 0.5, true, 15));
        }
        let actor = &mut self.actors[id];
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
                Pose(pose) | PartyPose(pose) => {
                    let actor = if matches!(event, PartyPose(_)) {
                        speaker()
                    } else {
                        id
                    };
                    models.push(Model::Play {
                        actor,
                        motion: pose.clip,
                        pose: pose.playback(),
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
                Sound(sound) => cues.push(Cue::sound(id, sound, actor.position, 2)),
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
                if let Some(stage) = opening.entrance().and_then(|e| e.staging.as_ref()) {
                    self.request_common(stage.character, Idle);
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
                        cues.push(announcement(id, sound, self.actors[id].audio_position()));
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
    use crate::BattleClock::{DefeatHold, Held, Running};
    use crate::tests::scenario::Step::{Pause, Tick, Wait};
    use crate::{
        ActorAvailability, BattlePhase, BattleResult, PreparedBattle,
        Side::{Enemy as Opponent, Party},
        Sound,
        tests::{assert_cue, count_cues, cue_values, prepare_actors},
    };
    use resonance_content::{battle_voice::TimedVoice, observe};
    const BOSS: ActorId = ActorId(1);
    const ALLY: ActorId = ActorId(2);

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
        let shot = |party, lateral, lateral_step| EntranceShot {
            party,
            camera,
            lateral,
            lateral_step,
            vertical: 0.,
            vertical_step: 0.,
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
                    EntranceCue::Pose(crate::tests::attack_pose(0, 27, 0.2, 10)),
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
                character: ActorId(1),
                party_positions: vec![[-300., 0., 0.], [-450., 0., 200.]],
                enemy_position: [300., 0., 0.],
                enemy_heading: None,
                hide_party_at: Some(550),
                fallback: None,
                shots: vec![
                    (0, shot(true, 20., -0.25)),
                    (301, shot(false, 20., -0.25)),
                    (551, shot(false, 0., 0.)),
                ],
            }),
        };
        // The speaker is not necessarily the controlled or first party member.
        let prepare = |entrance| {
            let opening = OpeningDefinition::Entrance(entrance);
            prepare_actors([Party, Party, Opponent], 1)
                .with_enemy_presentations(vec![presentation(2, Some(opening), None, 0)])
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
            let mut frame = battle.idle()?;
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
            voices.extend(cue_values!(
                frame.cues,
                Cue::Voice { actor, sound, centered: true, .. } => (update, *actor, *sound)
            ));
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
                let paused = battle.play(Pause)?;
                observe!(paused.update => frame.update, paused.cues.is_empty());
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

    fn presentation(
        actor: u8,
        opening: Option<OpeningDefinition>,
        sound: Option<Sound>,
        ticks: u16,
    ) -> EnemyPresentation {
        EnemyPresentation {
            actor: ActorId(actor),
            definition: Presentation {
                conversation: None,
                opening,
                defeat: TimedVoice { sound, ticks },
            },
        }
    }

    fn prepared_enemy(
        opening: Option<OpeningDefinition>,
        companion: bool,
    ) -> Result<PreparedBattle> {
        let sides = [Party, Opponent]
            .into_iter()
            .chain(companion.then_some(Opponent));
        let scene = presentation(1, opening, Some(Sound::Stream(8)), DEFEAT_VOICE_TICKS);
        prepare_actors(sides, 1).with_enemy_presentations(vec![scene])
    }

    fn announced_entry() -> Result<Battle> {
        let voice = TimedVoice {
            sound: Some(Sound::Stream(7)),
            ticks: 2,
        };
        prepared_enemy(Some(OpeningDefinition::Voice(voice)), false)?
            .with_entry()
            .finish()
    }

    fn victory_fade(b: &mut Battle) -> Result<()> {
        b.begin_transition(crate::TransitionKind::FadeOut, [255; 3], 6)
    }

    fn simultaneous_attacks(delay: u8, voice_ticks: u16) -> Result<Battle> {
        let mut b = prepared_enemy(None, false)?.finish()?;
        b.enemy_presentation.enemies[0].voice_ticks = voice_ticks;
        for owner in [0_u8, 1] {
            let mut shot = crate::tests::contact_projectile(false, false);
            shot.contact.as_mut().unwrap().hit.power = crate::Power::Fixed(100);
            if owner == 1 {
                shot.active = Some([1 + u32::from(delay); 2]);
            }
            b.actors[ActorId(owner)].body.collider = Some(crate::Collider::sphere(1.));
            crate::tests::fire(&mut b, shot, u64::from(owner) + 1, owner, [0.; 3])?;
        }
        Ok(b)
    }

    fn defeat(b: &mut Battle, who: ActorId) {
        b.actors[who].hp = 0;
        b.enter_death(who, &mut Vec::new());
    }

    fn released_resurrection(delay: u8) -> Result<Battle> {
        use crate::{PreparedSpell, RecoveryBenefit::Resurrect, RecoveryTargets::SceneTarget};
        use crate::{
            SpellOrigin::SceneGround, SpellSlot::Primary, TargetPolicy::NearestIncapacitated,
        };
        let mut b = prepared_enemy(None, true)?.finish()?;
        defeat(&mut b, ALLY);
        let target = b.decision_target_pool(BOSS, NearestIncapacitated, true)?;
        assert_eq!(target, Some(ALLY));
        let at = 2 + u16::from(delay);
        let mut spell = PreparedSpell::new(SceneGround { toward_caster: 0. }, at);
        spell.transition_ticks = 1;
        spell.recovery.push(crate::tests::recovery(
            at,
            SceneTarget,
            Resurrect { percent: 30 },
        ));
        b.release_volley(spell.into(), BOSS, ALLY, Primary, None, &mut Vec::new())?;
        // Let the spell place its scene, then defeat its caster before the revival pulse.
        b.play(Wait(3))?;
        defeat(&mut b, BOSS);
        Ok(b)
    }

    crate::tests::scenario::commands! {
        enemy_opening_and_final_voice_hold_pause_and_finish_once(b = announced_entry()?) {
            {} => [b.phase() => BattlePhase::Entry, b.snapshot().enemy_presentation.unwrap().hide_party];
            Pause -> paused => [paused.update => 0, paused.cues.is_empty()];
            Tick -> first => [
                count_cues!(first.cues, Cue::Voice { centered: true, .. }) => 1,
            ];
            {
                let resume = 2 + OPENING_TAIL + 1;
                for update in 2..=resume {
                    let frame = b.idle()?;
                    assert_eq!(frame.combat_active, update == resume);
                    assert_cue!(not frame.cues, Cue::Voice { .. });
                }
            } => [b.phase() => BattlePhase::Combat, !b.snapshot().enemy_presentation.unwrap().hide_party];
            {
                b.actors[BOSS].availability = ActorAvailability::Dead;
                b.actors[BOSS].hp = 0;
            } => [!b.snapshot().enemy_defeat_started, b.recognize_result() => None, b.victory_pending()];
            {
                victory_fade(b)?;
                for visit in 1..=DEFEAT_DELAY {
                    assert_eq!(b.idle()?.clock, Running);
                    if visit > 1 {
                        assert!(!b.advance_victory_fade()?);
                    }
                }
            } Tick -> start => [
                start.clock => Running, b.is_paused(), !b.advance_victory_fade()?,
                b.transition().unwrap().alpha => 54,
            ];
            {
                let before = b.snapshot().enemy_presentation;
            } Pause -> menu => [menu.clock => Held, menu.enemy_presentation => before];
            {
                for _ in 0..DEFEAT_VOICE_TICKS {
                    let frame = b.idle()?;
                    observe!(frame.clock => DefeatHold, !b.advance_victory_fade()?,
                        b.transition().unwrap().alpha => 54);
                    assert_cue!(not frame.cues, Cue::Voice { .. });
                }
                // The fade resumes before the actors' next running update.
            } Tick -> release => [
                release.clock => DefeatHold, !b.is_paused(), !b.advance_victory_fade()?,
                b.transition().unwrap().alpha => 60, b.idle()?.clock => Running,
            ];
        }

        double_knockouts_resolve_as_defeat_after_the_boss_performance(
            b = simultaneous_attacks(delay, voice_ticks)?;
            (delay, voice_ticks) in [
                (0, DEFEAT_VOICE_TICKS), (1, DEFEAT_VOICE_TICKS), (5, DEFEAT_VOICE_TICKS),
                (DEFEAT_DELAY + 1, DEFEAT_VOICE_TICKS), (DEFEAT_DELAY + 1, 0)
            ]
        ) {
            {
                b.idle()?;
            } Tick -> ko => [!ko.actors[BOSS].available(), ko.actors[0].available() => (delay != 0)];
            {
                for tick in 1..=DEFEAT_DELAY + 1 {
                    assert_eq!(b.recognize_result(), None);
                    if tick == 1 && delay != 0 {
                        assert!(b.victory_pending());
                        victory_fade(b)?;
                    }
                    let f = b.idle()?;
                    observe!(format_args!("boss defeat tick {tick}");
                        f.clock => Running;
                        f.actors[0].available() => (tick < delay);
                        b.transition().is_some() => (tick < delay);
                    );
                    if tick < delay {
                        assert!(!b.advance_victory_fade()?);
                    } else {
                        // The boss still gets its own effect on the hold's first update.
                        let feedback = f.enemy_presentation.unwrap().feedback.map(|trail| trail.alpha);
                        let visible = tick > DEFEAT_DELAY && voice_ticks != 0;
                        observe!(f.recognized_result => None, feedback => visible.then_some(176));
                    }
                }
                if voice_ticks != 0 {
                    for _ in 0..=voice_ticks {
                        observe!(b.recognize_result() => None, b.idle()?.clock => DefeatHold);
                    }
                }
            } => [b.recognize_result() => Some(BattleResult::Defeat)];
        }

        released_resurrection_returns_a_pending_victory_to_combat(
            b = released_resurrection(delay)?; delay in [2, DEFEAT_DELAY + 1]
        ) {
            {} => [b.recognize_result() => None, b.victory_pending()];
            {
                victory_fade(b)?;
                for _ in 1..delay {
                    b.idle()?;
                    assert!(!b.advance_victory_fade()?);
                }
                let f = b.idle()?;
                // Effects started on the revival update outlive the cover.
                let feedback = f.enemy_presentation.unwrap().feedback.map(|trail| trail.alpha);
            } => [
                f.actors[ALLY].available(), f.actors[ALLY].hp > 0, b.recognize_result() => None,
                f.combat_active && !f.enemy_defeat_started, b.transition().is_none(),
                feedback => (delay > DEFEAT_DELAY).then_some(176), b.idle()?.clock => Running,
            ];
            { defeat(b, ALLY); } => [b.recognize_result() => Some(BattleResult::Victory)];
        }

        defeating_the_boss_first_leaves_the_later_victory_fade_running(
            b = prepared_enemy(None, true)?.finish()?
        ) {
            {
                b.actors[BOSS].availability = ActorAvailability::Dead;
                b.actors[BOSS].hp = 0;
            } => [!b.idle()?.enemy_defeat_started];
            {
                b.actors[ALLY].availability = ActorAvailability::Dead;
                b.actors[ALLY].hp = 0;
            } => [b.recognize_result() => Some(BattleResult::Victory)];
            {
                victory_fade(b)?;
                for tick in 1..=DEFEAT_DELAY + 2 {
                    observe!(b.idle()?.clock => Running, !b.advance_victory_fade()?,
                        b.transition().unwrap().alpha => tick * 6);
                }
            } => [b.transition().unwrap().alpha => (DEFEAT_DELAY + 2) * 6];
        }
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
            let frame = battle.idle()?;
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
            use BattlePhase::{Combat, Entry};
            assert_eq!(battle.phase(), if update <= 300 { Entry } else { Combat });
            assert_eq!(frame.combat_active, update > 300);
            if update == 42 {
                let paused = battle.play(Pause)?;
                assert_eq!(paused.update, frame.update);
                assert_eq!(paused.actors[1].position, frame.actors[1].position);
            }
        }
        Ok(())
    }
}
