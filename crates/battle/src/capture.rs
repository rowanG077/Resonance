//! A captured actor follows one body attachment until release or interruption.
#[cfg(test)]
use crate::ResourceId;
use crate::{ActionId, ActorId, Battle, MeleeAnchor, state::ActorTask};
use anyhow::{Context, Result};
use resonance_content::requirements;

const INTERRUPTED_HITSTUN: u16 = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Link {
    captor: ActorId,
    action: ActionId,
    anchor: MeleeAnchor,
    placed: bool,
    hidden: bool,
    release_kind: crate::RecoilKind,
    release_hitstun: Option<u16>,
}

#[derive(Debug, Default, Clone)]
pub(crate) struct State {
    held_by: Option<Link>,
    held_victim: Option<ActorId>,
}

impl State {
    pub(crate) fn retain_recoil(&mut self, kind: crate::RecoilKind) {
        if let Some(link) = &mut self.held_by {
            link.release_kind = kind;
        }
    }
}

impl Battle {
    fn capture_running(&self, captor: ActorId, action: ActionId) -> bool {
        self.actor_sequence(captor)
            .is_some_and(|(id, sequence)| *id == action && sequence.running())
    }

    fn capture_link(&self, victim: ActorId) -> Option<Link> {
        self.runtime[victim].capture.held_by
    }

    fn held_link_mut(&mut self, captor: ActorId) -> Option<&mut Link> {
        let victim = self.held_victim(captor)?;
        self.runtime[victim].capture.held_by.as_mut()
    }

    pub(crate) fn held_victim(&self, captor: ActorId) -> Option<ActorId> {
        self.runtime[captor].capture.held_victim
    }

    /// Contact can start a capture after this update's attachment visit.
    pub(crate) fn placed_captor(&self, victim: ActorId) -> Option<ActorId> {
        let link = self.capture_link(victim)?;
        link.placed.then_some(link.captor)
    }

    pub(crate) fn is_captured(&self, victim: ActorId) -> bool {
        self.capture_link(victim).is_some()
    }

    #[cfg(feature = "test-support")]
    pub fn fixture_capture(&self, victim: ActorId) -> Option<(ActorId, bool)> {
        self.capture_link(victim)
            .map(|link| (link.captor, link.hidden))
    }

    pub(crate) fn capture_contact(
        &mut self,
        captor: ActorId,
        victim: ActorId,
        action: ActionId,
        anchor: MeleeAnchor,
    ) -> Result<()> {
        if self.held_victim(captor).is_some()
            || self.is_captured(victim)
            || !self.capture_running(captor, action)
        {
            return Ok(());
        }
        requirements!("capture requires an initialized hurt reaction" =>
            captor != victim, matches!(self.runtime[victim].task(), ActorTask::Hurt { .. })
        );
        let models = self
            .models
            .as_ref()
            .context("capture has no model playback")?;
        let body = models
            .definition(captor)
            .context("capture has no body model")?;
        requirements!("capture requires a body attachment" => anchor.resource == body.resource);
        models.anchor(captor, anchor)?;
        let link = Link {
            captor,
            action,
            anchor,
            placed: false,
            hidden: false,
            release_kind: self.actors[victim].reaction.recoil.kind,
            release_hitstun: None,
        };
        self.runtime[captor].capture.held_victim = Some(victim);
        self.runtime[victim].capture.held_by = Some(link);
        self.actors[victim].reaction.recoil.kind = crate::RecoilKind::Normal;
        Ok(())
    }

    /// Use the completed model pose. Neither hurt timing nor velocity advances here.
    pub(crate) fn follow_capture(
        &mut self,
        victim: ActorId,
        placements: &[Option<resonance_content::animation::Matrix>],
    ) -> Result<bool> {
        let Some(link) = self.capture_link(victim) else {
            return Ok(false);
        };
        requirements!("nonreciprocal capture" => self.held_victim(link.captor) == Some(victim));
        if !self.actors[link.captor].available() || !self.capture_running(link.captor, link.action)
        {
            self.interrupt_capture(link.captor);
            return Ok(false);
        }
        let placement = placements
            .get(link.captor.index())
            .copied()
            .flatten()
            .context("capture lost captor placement")?;
        let mut position = self
            .models
            .as_ref()
            .context("capture lost model playback")?
            .anchor_at(link.captor, link.anchor, Some(placement))?;
        position[1] -= self.actors[victim].body.center_offset[1];
        self.actors[victim].position = position;
        if let Some(hitstun) = link.release_hitstun {
            self.release_captured(link.captor, hitstun);
        } else if let Some(link) = &mut self.runtime[victim].capture.held_by {
            link.placed = true;
        }
        Ok(true)
    }

    pub(crate) fn captured_visibility(&mut self, captor: ActorId, visible: bool) {
        if let Some(link) = self.held_link_mut(captor) {
            link.hidden = !visible;
        }
    }

    pub(crate) fn capture_hidden(&self, victim: ActorId) -> bool {
        self.capture_link(victim).is_some_and(|link| link.hidden)
    }

    pub(crate) fn captured_velocity(
        &mut self,
        captor: ActorId,
        forward: Option<f32>,
        vertical: Option<f32>,
    ) {
        let Some(victim) = self.held_victim(captor) else {
            return;
        };
        let movement = &mut self.actors[victim].movement;
        if let Some(value) = forward {
            movement.forward = value;
        }
        if let Some(value) = vertical {
            movement.vertical = value;
        }
    }

    /// Finish following this update's attachment before applying the release impulse.
    pub(crate) fn request_capture_release(&mut self, captor: ActorId, hitstun: u16) {
        if let Some(link) = self.held_link_mut(captor) {
            link.release_hitstun = Some(hitstun);
        }
    }

    fn release_captured(&mut self, captor: ActorId, hitstun: u16) {
        let Some(victim) = self.runtime[captor].capture.held_victim.take() else {
            return;
        };
        let link = self.runtime[victim].capture.held_by.take();
        let origin = self.actors[captor].position;
        let actor = &mut self.actors[victim];
        if let Some(link) = link {
            actor.reaction.recoil.kind = link.release_kind;
        }
        actor.reaction.direction =
            crate::distance::planar_direction(actor.position, origin, actor.reaction.direction);
        actor.movement.acceleration = 0.;
        actor.movement.gravity = crate::movement::GRAVITY;
        self.set_task(
            victim.index(),
            ActorTask::Hurt {
                remaining: u32::from(hitstun),
            },
        );
        // Clamp the release point without integrating the authored impulse twice.
        self.constrain_actor(victim.index(), None);
    }

    pub(crate) fn interrupt_capture(&mut self, captor: ActorId) {
        self.release_captured(captor, INTERRUPTED_HITSTUN);
    }

    pub(crate) fn release_capture_links(&mut self, actor: ActorId) {
        self.interrupt_capture(actor);
        if let Some(link) = self.capture_link(actor) {
            self.interrupt_capture(link.captor);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ActionDefinition, ContactSource, Cue, HitRule, Side,
        model::tests::{anchor, linear_track, swing},
        tests::{
            actor, actor_with_collider, assert_cue, hit, model_definition, prepare_actors,
            scenario::Step::Start,
        },
    };
    use std::sync::Arc;

    const VICTIM: ActorId = ActorId(0);
    const CAPTOR: ActorId = ActorId(1);

    fn capture_battle(guarded: bool, hand: MeleeAnchor) -> Result<Battle> {
        let mut target = actor_with_collider(Side::Party, 60.).at([20., 0., 0.]);
        target.control = crate::Control::Manual;
        target.guard.active = guarded;
        target.guard.break_pressure = 10;
        target.facing_direction = [0., 0., -1.];
        target.body.center_offset[1] = 12.;
        let mut prepared = prepare_actors([target, actor(Side::Enemy)], 1);
        let mut model = model_definition(7, [(0, 10.)]);
        // Model Z is battle height; model Y points along negative battle Z.
        let track = [[20., 0., 50.], [40., 0., 50.]];
        model.add_bone("hold", 0, track[0]);
        model.clip_mut(0).tracks.push(linear_track(1, 10., track));
        model.sole_points = Some(Arc::from([(0, [0., 0., -5.])]));
        let mut victim = model_definition(8, [(0, 10.)]);
        victim.sole_points = Some(Arc::from([(0, [0., 0., -60.])]));
        victim.add_bone("reception", 0, [0., 0., 12.]);
        victim.reception_spheres = Some(vec![crate::BodySphere {
            bone: 1,
            radius: 0.,
        }]);
        victim.attach_layer(0, 0, victim.rigid_layer(1))?;

        let contact = |capture, radius| {
            let mut rule = HitRule {
                power: crate::Power::Fixed(5),
                arte: true,
                prevents_defeat: true,
                ..hit()
            };
            rule.hitstun = 12;
            rule.capture = capture;
            rule.launch = !capture;
            swing(vec![hand], 1, radius, 0., rule)
        };
        let events = [
            (0, contact(true, 60.)),
            (
                1,
                resonance_content::battle_action::Command::CapturedVisibility(false).into(),
            ),
            // Narrow enough that the previous update's reception point misses.
            (2, contact(false, 0.25)),
            (
                3,
                resonance_content::battle_action::Command::ReleaseCaptured { hitstun: 30 }.into(),
            ),
        ];
        prepared.bind_action(CAPTOR, ActionDefinition::timeline(30, 0, events));
        let mut battle = prepared.finish()?;
        battle.show_models([(VICTIM, victim), (CAPTOR, model)])?;
        Ok(battle)
    }

    fn visible(battle: &mut Battle, expected: bool) -> Result<()> {
        let mut frame = battle.snapshot();
        battle.advance_models(&mut frame, crate::BattleClock::Held, false)?;
        let body = &frame.models[0];
        let weapon = &frame.weapons[0];
        assert_eq!((body.actor, weapon.owner), (VICTIM, VICTIM));
        assert_eq!((body.visible, weapon.visible), (expected, expected));
        assert_eq!(weapon.world, body.world);
        if battle.placed_captor(VICTIM) == Some(CAPTOR) {
            let mut placement = battle.models().unwrap().body_placements()[VICTIM.index()].unwrap();
            // The hand's lift takes precedence over the victim's deeper sole.
            placement[3][1] += 5.;
            assert_eq!(
                body.world, placement,
                "the victim follows the current hand pose"
            );
        } else {
            assert_eq!(body.world[3][1], 60.);
        }
        Ok(())
    }

    fn check_released(battle: &mut Battle) -> Result<()> {
        visible(battle, true)?;
        assert!(!battle.is_captured(VICTIM));
        assert_eq!(battle.held_victim(CAPTOR), None);
        Ok(())
    }

    #[test]
    fn capture_requires_a_hurt_contact_and_preserves_the_victim_until_release() -> Result<()> {
        let hand = anchor(ResourceId(7), 1);
        let hand_at = |battle: &Battle| {
            let [x, y, z] = battle.models().unwrap().anchor(CAPTOR, hand)?;
            Ok::<_, anyhow::Error>([x, y - 12., z])
        };
        for (guarded, reflected) in [(true, false), (false, false), (false, true)] {
            let mut battle = capture_battle(guarded, hand)?;
            let frame = battle.play(Start(1, 0, 0))?;
            assert_cue!(
                frame.cues,
                Cue::Hit {
                    source: ContactSource::Melee { .. },
                    actor: VICTIM,
                    ..
                }
            );
            assert_eq!(battle.is_captured(VICTIM), !guarded);
            if guarded {
                battle.captured_visibility(CAPTOR, false);
                visible(&mut battle, true)?;
                continue;
            }
            assert_eq!(battle.held_victim(CAPTOR), Some(VICTIM));
            assert_eq!(battle.placed_captor(VICTIM), None);
            visible(&mut battle, true)?;
            let hurt_time = |battle: &Battle| match battle.runtime[VICTIM].task() {
                ActorTask::Hurt { remaining } => *remaining,
                _ => panic!("capture did not retain hurt"),
            };
            let before = hurt_time(&battle);
            battle.actors[VICTIM].hit_stop = 4;
            battle.captured_velocity(CAPTOR, Some(6.), Some(16.));
            let previous = hand_at(&battle)?;
            battle.idle()?;
            let current = hand_at(&battle)?;
            assert!(current[0] > previous[0]);
            let actor = &battle.actors[VICTIM];
            assert_eq!(actor.position, current);
            let motion = &actor.movement;
            resonance_content::observe!(
                (actor.hit_stop, motion.forward, motion.vertical) => (4, 6., 16.),
                hurt_time(&battle) => before,
                battle.is_captured(VICTIM),
                battle.placed_captor(VICTIM) => Some(CAPTOR),
            );
            visible(&mut battle, false)?;
            if reflected {
                let actor = &mut battle.actors[VICTIM];
                actor.equipment.reaction_ex.reflect_damage = true;
                actor.equipment.luck = u16::MAX;
            }
            battle.idle()?;
            let actor = &battle.actors[VICTIM];
            assert_eq!(actor.reaction.combo_hits, 2);
            if reflected {
                assert_eq!(actor.reaction.recoil.kind, crate::RecoilKind::Launched);
                assert_eq!((actor.movement.forward, actor.movement.vertical), (0., 0.));
                assert_eq!(battle.activity(CAPTOR), crate::Activity::Hurt);
                check_released(&mut battle)?;
                continue;
            }
            assert_eq!(actor.reaction.recoil.kind, crate::RecoilKind::Normal);
            assert_eq!((actor.movement.forward, actor.movement.vertical), (6., 16.));
            let position = actor.position;
            visible(&mut battle, false)?;
            battle.captured_visibility(CAPTOR, true);
            visible(&mut battle, true)?;
            battle.captured_visibility(CAPTOR, false);
            battle.idle()?;
            check_released(&mut battle)?;
            let released = &battle.actors[VICTIM];
            assert_ne!(released.position, position);
            assert_eq!(released.position, hand_at(&battle)?);
            assert_eq!(released.movement.vertical, 16.);
            assert_eq!(released.reaction.recoil.kind, crate::RecoilKind::Launched);
            let (&action, _) = battle.actor_sequence(CAPTOR).unwrap();
            battle.capture_contact(CAPTOR, VICTIM, action, hand)?;
            assert_eq!(battle.placed_captor(VICTIM), None);
            battle.captured_visibility(CAPTOR, false);
            visible(&mut battle, false)?;
            battle.enter_death(CAPTOR, &mut Vec::new());
            check_released(&mut battle)?;
        }
        Ok(())
    }
}
