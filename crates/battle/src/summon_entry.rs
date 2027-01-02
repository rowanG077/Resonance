//! A summon restores the interrupted formation before its released spell begins.
use crate::prelude::*;
use crate::{CameraPose, EffectAppearance, MotionBinding, PreparedSpell, SpellSlot};
#[cfg(test)]
use resonance_content::observe;

const RESUME_AGE: u16 = 110;
const FLASH_AGE: u16 = 120;
const HANDOFF_AGE: u16 = 151;
const CASTER_RECOVERY: u32 = 210;
const ENEMY_RECOVERY: u32 = 120;
const RESUME_CLIP: u16 = 12;
const ENEMY_RESUME_CLIP: u16 = 3;
const RECOVERY_IDLE_BLEND: u8 = 16;

#[derive(Debug, Clone, Copy)]
pub struct SummonEntryDefinition {
    pub effect: EffectAppearance,
    pub sound: Option<Sound>,
}

/// Drawing retains the final zero-opacity flash request before the scene disappears.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SummonFrame {
    pub owner: Option<ActorId>,
    pub age: Option<u16>,
    pub hide_hud: bool,
    pub generation: u64,
    pub dissolve: u8,
    pub flash: u8,
    pub flash_active: bool,
}

use crate::action_scene::Placement;

#[derive(Clone)]
struct Entry {
    actor: ActorId,
    target: ActorId,
    parent: Option<crate::ActionId>,
    spell: Arc<PreparedSpell>,
    placements: Vec<Placement>,
    camera: CameraPose,
    resume: MotionBinding,
    age: u16,
    dissolve: u8,
}

#[derive(Clone, Copy)]
enum FlashPhase {
    Rising,
    Hold(u8),
    Falling,
}

#[derive(Clone, Copy)]
struct Flash {
    opacity: u8,
    phase: FlashPhase,
}

impl Flash {
    fn tick(&mut self, entering: bool) -> bool {
        match self.phase {
            FlashPhase::Rising if self.opacity == u8::MAX => {
                if !entering {
                    self.phase = FlashPhase::Hold(16);
                }
            }
            FlashPhase::Rising => self.opacity = self.opacity.saturating_add(8),
            FlashPhase::Hold(1) => self.phase = FlashPhase::Falling,
            FlashPhase::Hold(ticks) => self.phase = FlashPhase::Hold(ticks - 1),
            FlashPhase::Falling if self.opacity == 0 => return false,
            FlashPhase::Falling => self.opacity = self.opacity.saturating_sub(8),
        }
        true
    }
}

#[derive(Default, Clone)]
pub(crate) struct State {
    entry: Option<Entry>,
    generation: u64,
    flash: Option<Flash>,
}

impl State {
    pub(crate) fn active(&self) -> bool {
        self.entry.is_some()
    }

    pub(crate) fn owner(&self) -> Option<ActorId> {
        self.entry.as_ref().map(|entry| entry.actor)
    }

    pub(crate) fn camera(&self) -> Option<CameraPose> {
        self.entry.as_ref().map(|entry| entry.camera)
    }

    pub(crate) fn frame(&self) -> Option<SummonFrame> {
        (self.entry.is_some() || self.flash.is_some()).then(|| SummonFrame {
            owner: self.owner(),
            age: self
                .entry
                .as_ref()
                .and_then(|entry| entry.age.checked_sub(1)),
            hide_hud: self.entry.as_ref().is_some_and(|entry| entry.age != 0),
            generation: self.generation,
            dissolve: self.entry.as_ref().map_or(0, |entry| entry.dissolve),
            flash: self.flash.map_or(0, |flash| flash.opacity),
            flash_active: self.flash.is_some(),
        })
    }

    pub(crate) fn tick_flash(&mut self) {
        if let Some(flash) = &mut self.flash
            && !flash.tick(self.entry.is_some())
        {
            self.flash = None;
        }
    }
}

impl Battle {
    pub(crate) fn begin_summon_entry(
        &mut self,
        definition: SummonEntryDefinition,
        spell: Arc<PreparedSpell>,
        actor: ActorId,
        target: ActorId,
        parent: Option<crate::ActionId>,
    ) -> Result<bool> {
        if self.summon_entry.active() || self.unison.active() {
            return Ok(false);
        }
        (spell.transition_ticks == 0).require("summon callback has an ordinary prelude")?;
        let caster = self.actor(actor)?;
        (caster.side == Side::Party && caster.available())
            .require("summon caster is unavailable")?;
        self.actor(target)?;
        let model = self
            .models
            .definition(actor)
            .context("summon entry has no caster model")?;
        model
            .motions
            .contains_key(&RESUME_CLIP)
            .require("summon concluding motion is not prepared")?;
        let resume = model.binding(RESUME_CLIP);
        let [x, y, z] = caster.position;
        let vertical: f32 = 875. - 75.;
        let distance: f32 = 2250.;
        let camera = CameraPose {
            eye: [x, y + 875., z + distance],
            focus: [x, y + 75., z],
            radius: distance.hypot(vertical),
            pitch: vertical.atan2(distance).to_degrees(),
            yaw: 90.,
        };
        let placements = self.formation(None);
        let generation = self
            .summon_entry
            .generation
            .checked_add(1)
            .context("summon scene generation overflow")?;
        self.items.pending = None;
        self.target_selector = None;
        self.command_target = None;
        self.timed_hold = None;
        if let Some(camera) = &mut self.camera {
            camera.clear_scene();
        }
        for id in self.actor_ids() {
            if id != actor {
                self.interrupt_actor(id);
            }
            let owner = &mut self.actors[id];
            owner.input = Default::default();
            owner.hit_stop = 0;
            if owner.overlimit.is_active() {
                owner.overlimit = Default::default();
            }
            owner.guard.active = false;
            owner.guard.recovery = 0;
        }
        self.retire_scene_attacks();
        self.models.clear_draw_movement();
        self.cues.push(Cue::ClearEffects);
        let caster = &self.actors[actor];
        let effect = definition
            .effect
            .at(actor, actor, caster.position, caster.heading)
            .with_element(caster.spell_element(spell.element));
        self.cues.push(Cue::Effect(
            effect.tracked(crate::EffectFollow::Actor(actor), 1.),
        ));
        if let Some(sound) = definition.sound {
            self.cues.push(Cue::sound(actor, sound, caster.position, 1));
        }
        self.summon_entry = State {
            entry: Some(Entry {
                actor,
                target,
                parent,
                spell,
                placements,
                camera,
                resume,
                age: 0,
                dissolve: u8::MAX,
            }),
            generation,
            flash: None,
        };
        Ok(true)
    }

    /// The restore update initializes the active callback without revisiting ordinary casting.
    pub(crate) fn advance_summon_entry(&mut self) -> Result<()> {
        let Some(mut entry) = self.summon_entry.entry.take() else {
            return Ok(());
        };
        entry.dissolve = entry.dissolve.saturating_sub(10);
        match entry.age {
            0 => self.cues.push(Cue::StageTint(crate::StageTint {
                color: [12; 3],
                duration: 150,
            })),
            RESUME_AGE => self.request_pose(
                entry.actor,
                Some(entry.resume),
                crate::Pose {
                    rate: 0.4,
                    ..Default::default()
                },
            ),
            FLASH_AGE => {
                self.summon_entry.flash = Some(Flash {
                    opacity: 0,
                    phase: FlashPhase::Rising,
                })
            }
            _ => {}
        }
        if entry.age == HANDOFF_AGE {
            self.restore_summon_actors(entry.actor, &entry.placements);
            if let Some(action) = entry.parent {
                self.cues.push(Cue::Completed { action });
            }
            self.release_volley(
                entry.spell,
                entry.actor,
                entry.target,
                SpellSlot::Primary,
                entry.parent,
            )?
            .context("summon callback slot is occupied")?;
            self.advance_volleys(crate::state::VolleyPass::All)?;
        } else {
            entry.age += 1;
            self.summon_entry.entry = Some(entry);
        }
        Ok(())
    }

    fn restore_summon_actors(&mut self, caster: ActorId, placements: &[Placement]) {
        for (id, &saved) in self.actor_ids().zip(placements) {
            let actor = self.restore_placement(id, saved);
            actor.movement.restore_gravity();
            actor.movement.airborne_action = false;
            actor.input = Default::default();
            actor.reaction.protection = Default::default();
            if !actor.available() {
                continue;
            }
            if id == caster || actor.side == Side::Enemy {
                use crate::{Pose, state::ActorTask};
                let mut idle_pose = None;
                if let Some(model) = self.models.definition(id) {
                    idle_pose = model.idle_motions[0].map(|clip| {
                        (
                            model.binding(clip),
                            Pose::new(0., 0.5, true, RECOVERY_IDLE_BLEND),
                        )
                    });
                    if id != caster && model.motions.contains_key(&ENEMY_RESUME_CLIP) {
                        self.request_pose(
                            id,
                            Some(model.binding(ENEMY_RESUME_CLIP)),
                            Pose::default(),
                        );
                    }
                }
                // Restoration includes the first recovery visit.
                let duration = if id == caster {
                    CASTER_RECOVERY
                } else {
                    ENEMY_RECOVERY
                };
                self.set_task(
                    id,
                    ActorTask::Recovering {
                        remaining: duration - 1,
                        idle_pose,
                    },
                );
            } else {
                // Keep an existing idle pose continuous across restoration.
                actor.movement.locomotion = crate::Locomotion::Idle;
                self.runtime[id].idle_timer = 0;
                self.set_task(id, crate::state::ActorTask::None);
            }
            let actor = &mut self.actors[id];
            actor.movement.integrate(&mut actor.position);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::prelude::*;
    use crate::tests::{attack, button, free_run, prepared, scenario::Step::Hold};
    use crate::{BattleClock, ModelDefinition};

    #[test]
    fn entry_holds_combat_restores_formation_and_releases_once_across_flash_tail() -> Result<()> {
        let ally = ActorId(2);
        let mut setup = prepared([Side::Party, Side::Enemy, Side::Party], 0);
        setup.actors[ally].control = Control::Manual;
        setup.resources.actor_setup[ally].control = Some(setup.controls(5., attack(90)));
        let mut battle = setup.finish()?;
        battle.actors[ally].position = [-300., 0., 0.];
        battle.play(Hold(free_run(ally, [0, 70]), 8))?;
        let z = battle.actors[ally].position[2];
        assert!(z < -20.);
        battle.actors[0].position = [-100., 90., 20.];
        battle.actors[1].position = [300., 400., -20.];
        battle.actors[1].movement.flying = true;
        battle.actors[1].movement.hover_height = 180.;
        battle.actors[0].overlimit = crate::OverLimit::active(200)?;
        battle.actors[ally].overlimit = crate::OverLimit::new(400)?;
        let vitality: Vec<_> = battle
            .actors
            .iter()
            .map(|actor| (actor.hp, actor.tp))
            .collect();
        let model = Arc::new(ModelDefinition {
            idle_motions: [Some(0); 2],
            ..model_definition(7, [0, 3, 12].map(|clip| (clip, 500.)))
        });
        battle.show_models_with(
            battle.actor_ids().map(move |id| (id, Arc::clone(&model))),
            battle.diagnostics.clone(),
        )?;
        let mut spell = crate::tests::volley();
        spell.duration = 500;
        spell.projectiles.truncate(1);
        spell.projectiles[0].at = 400;
        assert!(battle.begin_summon_entry(
            SummonEntryDefinition {
                effect: EffectAppearance::fixture(1, 36),
                sound: None,
            },
            Arc::new(spell),
            ActorId(0),
            ActorId(1),
            None
        )?);
        assert!(matches!(battle.cues.first(), Some(Cue::ClearEffects)));
        assert_eq!(battle.actors[0].overlimit.remaining(), 0);
        assert_eq!(battle.actors[ally].overlimit.charge(), 400);
        assert!(!battle.command_admission_allowed());
        let birth = battle.snapshot().summon.unwrap();
        observe!((birth.age, birth.hide_hud, birth.dissolve) => (None, false, 255));
        let mut releases = 0;
        for age in 0..=HANDOFF_AGE {
            let mut frame = battle.idle()?;
            let clock = frame.clock;
            battle.advance_models(&mut frame, clock, false)?;
            releases += frame.release_count();
            assert_eq!(frame.clock, BattleClock::SummonTransition);
            if age < HANDOFF_AGE {
                let scene = frame.summon.unwrap();
                assert_eq!(scene.age, Some(age));
                assert!(scene.hide_hud);
                assert_eq!(frame.models.iter().filter(|model| model.visible).count(), 1);
                assert_eq!(battle.actors[0].position, [-100., 90., 20.]);
                assert!(battle.volleys.is_empty());
            }
            if age == RESUME_AGE {
                assert_eq!(battle.motion(ActorId(0)).clip, 12);
            }
            if age == FLASH_AGE {
                assert_eq!(battle.play(Pause)?.summon, frame.summon);
            }
        }
        observe!(
            releases => 1,
            battle.actors.iter().map(|actor| (actor.hp, actor.tp)).collect::<Vec<_>>() => vitality,
            battle.actors[0].position => [-100., 0.1, 20.],
            battle.actors[1].position => [300., 180., -20.],
            battle.actors[ally].position => [-300., 0.1, z],
        );
        for (actor, duration) in [(ActorId(0), CASTER_RECOVERY), (ActorId(1), ENEMY_RECOVERY)] {
            assert!(
                matches!(
                    battle.runtime[actor].task(),
                    crate::state::ActorTask::Recovering { remaining, .. } if *remaining == duration - 1
                ),
                "{actor:?} must start recovery on the handoff frame"
            );
        }
        assert_eq!(battle.activity(ally), Activity::Idle);
        let handed_off = battle.snapshot().summon.unwrap();
        observe!((handed_off.owner, handed_off.hide_hud, handed_off.flash) => (None, false, 248));
        let start = battle.actors[0].position;
        battle.actors[0].movement.vertical = 8.;
        for age in 152..=202 {
            let mut frame = battle.idle()?;
            assert_eq!(frame.release_count(), 0, "flash tail at age {age}");
            if age == 152 {
                assert_eq!(frame.summon.unwrap().flash, 255);
                let clock = frame.clock;
                battle.advance_models(&mut frame, clock, false)?;
                assert_ne!(frame.actors[0].position, start);
                for (coordinate, expected) in frame.models[0].world[3].iter().zip(start) {
                    assert!((coordinate - expected).abs() < 0.0001);
                }
            }
            if age == 201 {
                assert_eq!(frame.summon.unwrap().flash, 0);
            }
            if age == 202 {
                assert!(frame.summon.is_none());
            }
        }
        let toward = battle.direction_to(ally, ActorId(1));
        let mut attack = crate::ControlInput::neutral(ally);
        attack.attack = button(true);
        battle.play(attack)?;
        battle.until_activity(ally, Activity::Action, 15)?;
        assert_vector_close(battle.actors[ally].facing_direction, toward, 0.001);
        battle.invalidate();
        assert!(battle.snapshot().summon.is_none());
        Ok(())
    }
}
