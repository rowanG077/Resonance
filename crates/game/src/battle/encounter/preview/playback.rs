//! A single action runs against a passive target. Keeping the
//! simulation local preserves the game's pose, projectile and effect clocks
//! without access to the encounter, inventory, sound mixer or save data.
use super::{ARTE_HEIGHT, ArteFrame, Common, action::PreparedAction};
use crate::battle::{contact_audio::ContactAudio, feedback::CastingFeedback};
use anyhow::{Result, ensure};
use resonance_battle::{
    ActionDefinition, ActionDefinitions, ActionExecution, ActionRequest, Actor, ActorId,
    ActorSetup, AttackEvent, Battle, BattleClock, BattleFrame, Collider, Control, Cue, Effects,
    EquipmentAttributes, ModelDefinition, Models, OverLimit, PreparedBattle, PreparedSpell,
    PreparedTechnique, RegalArteFamily, Side, Sound, TechniqueId, TechniqueTarget,
    VERTICAL_FOV_DEGREES,
};
use resonance_content::{arte, battle_audio};
use std::sync::Arc;

const TARGET_DISTANCE: f32 = 220.;
const CHANT_TICKS: u32 = 45;
const TAIL_TICKS: u32 = 30;
// Bound the work for actions which wait for a live input.
const MAX_LOOP_TICKS: u32 = 900;

// Convert the battle camera's distance to an orthographic shot with some
// headroom above the caster. Wide volleys also need room on either side
// of the stage, even when the spell doesn't specify its own camera.
fn spell_height(spell: &PreparedSpell) -> f32 {
    let distance = spell.camera.map_or(0., |c| c.bounds.minimum_distance);
    let height = 2. * distance * (VERTICAL_FOV_DEGREES.to_radians() * 0.5).tan();
    let radius = spell
        .projectiles
        .iter()
        .map(|shot| {
            let [x, _, z] = shot.origin_offset;
            x.hypot(z)
        })
        .fold(0., f32::max);
    (height * 1.15).max(radius).max(480.)
}

#[derive(Clone)]
struct Stage {
    battle: Battle,
    effects: Effects,
}

#[derive(Clone)]
pub(super) struct Timeline {
    initial: Arc<Stage>,
    pub(super) spell_framing: Option<(f32, f32)>,
    playing: Stage,
    start: ActionRequest,
    show_target: bool,
    cast: Option<CastingFeedback>,
    contacts: Option<ContactAudio>,
    pub(super) period: u32,
    elapsed: u64,
    pub(super) frame: BattleFrame,
}

impl Timeline {
    pub(super) fn new(
        common: &Common,
        mut actor: Actor,
        definition: Arc<ModelDefinition>,
        key: &arte::document::Key,
        prepared: PreparedAction,
        opponent: Option<(Actor, Arc<ModelDefinition>)>,
        cancelled: &impl Fn() -> bool,
    ) -> Result<(Self, battle_audio::Selection)> {
        let diagnostics = common.files.diagnostics();
        let mut audio = prepared.audio;
        let banks = prepared.resources.prepare_effects(
            &common.effect_programs,
            &mut |id| {
                common
                    .audio
                    .collect(&mut audio, diagnostics, Sound::Cue(id))
            },
            diagnostics,
        )?;
        let effects = Effects::new(banks, None, 1, diagnostics.clone())?;
        let catalogue = &common.rules.techniques;
        let rule = catalogue.definition(key)?;
        let capabilities = rule.capabilities;
        let mut execution = prepared.execution;
        let show_target = opponent.is_some();
        let (mut target, mut target_model) = if let Some((actor, model)) = opponent {
            (actor, Some(model))
        } else {
            let mut target = Actor::new(
                Side::Enemy,
                Control::Enemy,
                EquipmentAttributes::new(9999, 0, Default::default()),
            );
            target.body.center_offset[1] = 70.;
            target.body.collider = Some(Collider::standing(30., 140.));
            (target, None)
        };
        if let ActionExecution::Attack(attack) = &mut execution {
            // These callbacks require a learned guard or the inventory. Their
            // gesture and effect cues are separate events on the same timeline.
            attack.events.retain(|(_, event)| {
                !matches!(event, AttackEvent::SpecialGuard | AttackEvent::Steal(_))
            });
        }
        let mut height = None;
        if let ActionExecution::Casting(cast) = &mut execution {
            let cast = Arc::make_mut(cast);
            if capabilities.target == TechniqueTarget::Enemy {
                height = Some(spell_height(&cast.release));
            }
            let chant = cast
                .duration_override
                .unwrap_or(CHANT_TICKS)
                .min(CHANT_TICKS);
            cast.duration_override = Some(chant);
            cast.fixed_timing = true;
            cast.recovery = cast.recovery.min(TAIL_TICKS);
            // A summon restores every participant's pose at the handoff.
            // An invisible target shares the caster's rig for this callback.
            if cast.release.summon.is_some() {
                target_model.get_or_insert_with(|| definition.clone());
                actor.overlimit = OverLimit::active(1000)?;
            }
        }
        // Supply the required starting stance without borrowing a character's
        // actual vitals, position or Over Limit state.
        actor.movement.direction = actor.facing_direction;
        actor.movement.gravity = -1.;
        actor.movement.braking = 0.55;
        actor.equipment.max_hp = 100;
        actor.hp = if capabilities.hp_below_percent.is_some() {
            1
        } else {
            50
        };
        if capabilities.regal_family == Some(RegalArteFamily::Aerial) {
            actor.position[1] = 180.;
        }
        if capabilities.requires_overlimit {
            actor.overlimit = OverLimit::active(1000)?;
        }
        let range = TARGET_DISTANCE * (height.unwrap_or(ARTE_HEIGHT) / ARTE_HEIGHT);
        let distance = rule.action_range.clamp(130., range);
        // Field-wide effects are authored around world zero. Straddle it
        // while keeping the same apparent separation as the camera pulls back.
        if height.is_some() {
            actor.position[2] = -distance * 0.5;
        }
        let spell_framing = height.map(|h| (h, actor.position[2]));
        target.position[2] = actor.position[2] + distance;
        target.heading = 180.;
        target.facing_direction = [0., 0., -1.];
        target.movement.direction = target.facing_direction;
        target.movement.gravity = -1.;
        target.movement.braking = 0.55;
        target.equipment.max_hp = 9999;
        target.hp = target.equipment.max_hp;
        target.equipment.stats.evasion = 0;
        target.guard.auto_disabled = true;
        target.one_damage_per_hit = true;
        target.movement.steering.push_immovable = true;

        let mut actions = ActionDefinitions::default();
        let action = actions.insert(ActionDefinition {
            normal: None,
            execution,
            tp_cost: 0,
        });
        let setup = ActorSetup {
            techniques: vec![PreparedTechnique {
                action,
                catalogue: TechniqueId(u16::try_from(catalogue.entries().resolve(key)?)?),
                capabilities,
                element: rule.element,
                player_range: [0., range],
                ai_range: [0., range],
            }],
            ..Default::default()
        };
        let start = ActionRequest {
            action,
            actor: ActorId::from_index(0)?,
            target: ActorId::from_index(usize::from(
                capabilities.target == TechniqueTarget::Enemy,
            ))?,
        };
        let mut battle = PreparedBattle::new(
            vec![(actor, setup), (target, ActorSetup::default())],
            actions,
            1,
        )?
        .finish()?;
        battle.set_diagnostics(diagnostics.clone());
        battle.set_models(Models::new(
            battle.actors(),
            vec![Some(definition), target_model],
            Default::default(),
            diagnostics.clone(),
        )?);
        // Measure the isolated action on the loader, before its first draw.
        // This includes hit-stop, landings and summon transitions. Sprite and
        // particle simulation has no effect on the action clock.
        let mut probe = battle.clone();
        let mut duration = 0;
        while duration < MAX_LOOP_TICKS {
            ensure!(!cancelled(), "menu preview cancelled");
            let frame = step(&mut probe, start, duration)?;
            duration += 1;
            if frame.actions.is_empty() {
                break;
            }
        }
        let playing = Stage { battle, effects };
        let timeline = Self {
            initial: Arc::new(playing.clone()),
            spell_framing,
            playing,
            start,
            show_target,
            cast: prepared.cast,
            contacts: prepared.contacts,
            period: duration + TAIL_TICKS,
            elapsed: 0,
            frame: BattleFrame::default(),
        };
        Ok((timeline, audio))
    }

    pub(super) fn sample(
        &mut self,
        tick: u32,
        mut visit: impl FnMut(&mut BattleFrame) -> Result<()>,
    ) -> Result<ArteFrame> {
        // Tick zero already shows the first pose. Catch up across loop
        // boundaries but do not replay entire missed performances on a seek.
        let period = u64::from(self.period);
        let to = u64::from(tick) + 1;
        if to < self.elapsed || to - self.elapsed >= period {
            self.elapsed = u64::from(tick - tick % self.period);
        }
        while self.elapsed < to {
            let age = (self.elapsed % period) as u32;
            if age == 0 {
                self.playing = (*self.initial).clone();
            }
            let mut frame = step(&mut self.playing.battle, self.start, age)?;
            let events = frame.cues.len();
            if let Some(cast) = &self.cast {
                for index in 0..events {
                    if let Cue::Casting {
                        actor,
                        source,
                        phase,
                        ..
                    } = frame.cues[index]
                        && let Some(cues) = cast.resolve(&frame, actor, source, phase, None)
                    {
                        frame.cues.extend(cues.sound);
                        frame.cues.extend(cues.voice);
                        frame.cues.extend(cues.effect);
                    }
                }
            }
            if let Some(contacts) = &self.contacts {
                for index in 0..events {
                    if let Some(sound) = contacts.impact_sound(&frame, &frame.cues[index]) {
                        frame.cues.push(sound);
                    }
                }
            }
            let cues = self
                .playing
                .effects
                .advance(&frame, frame.clock.feedback_paused())?;
            frame.cues.extend(cues);
            if !self.show_target {
                frame.models.retain(|model| model.actor == self.start.actor);
                frame
                    .weapons
                    .retain(|weapon| weapon.owner == self.start.actor);
            }
            self.elapsed += 1;
            self.frame = frame;
            visit(&mut self.frame)?;
        }
        Ok((
            self.frame.models.clone(),
            self.frame.weapons.clone(),
            self.playing.effects.frames(),
        ))
    }
}

fn step(battle: &mut Battle, start: ActionRequest, elapsed: u32) -> Result<BattleFrame> {
    let input = if elapsed == 0 {
        start.into()
    } else {
        Default::default()
    };
    let mut frame = battle.step(input)?;
    ensure!(
        !frame
            .cues
            .iter()
            .any(|cue| matches!(cue, Cue::Rejected { .. })),
        "selected menu arte could not start"
    );
    let clock = frame.clock;
    battle.advance_models(&mut frame, clock, clock == BattleClock::Running)?;
    Ok(frame)
}
