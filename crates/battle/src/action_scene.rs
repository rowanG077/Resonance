//! A prepared action reserves admissions using the existing action lifetime.
use crate::{ActionId, ActorId, Battle, Side};

#[derive(Debug, Clone, Copy)]
pub(crate) struct Reservation {
    pub action: ActionId,
    pub owner: ActorId,
}

impl Battle {
    /// Actors currently holding martial or spell scene reservations.
    pub fn scene_owners(&self) -> impl Iterator<Item = ActorId> {
        self.action_scenes.iter().map(|scene| scene.owner).chain(
            self.volleys
                .values()
                .filter_map(|volley| volley.scene_owner()),
        )
    }

    pub(crate) fn action_scene_blocks(&self, actor: ActorId) -> bool {
        self.scene_owners().any(|owner| {
            actor != owner
                && (self.actors[owner.index()].side == Side::Party
                    || self.actors[actor.index()].side == Side::Enemy)
        })
    }

    pub(crate) fn stored_cast_blocked(&self) -> bool {
        self.update < self.finisher_ready_at
            || self.scene_owners().next().is_some()
            // Actors run before volleys. On the first update after a transition,
            // the opening spell will establish its reservation later this tick.
            || self.volleys.values().any(|volley| {
                volley.definition.reservation.is_some()
                    && volley.age == u32::from(volley.definition.transition_ticks) + 1
            })
    }

    pub(crate) fn begin_action_scene(&mut self, action: ActionId, owner: ActorId, protection: u16) {
        self.action_scenes.push(Reservation { action, owner });
        self.enter_scene(owner, protection);
    }

    pub(crate) fn enter_scene(&mut self, owner: ActorId, protection: u16) {
        self.finisher_ready_at = self.update + 2;
        self.target_selector = None;
        self.command_target = None;
        if self.actors[owner.index()].side != Side::Party {
            return;
        }
        for index in 0..self.actors.len() {
            let id = ActorId(index as u8);
            // Native scene entry drops queued party techniques, without
            // interrupting the action or spell that is already running.
            if self.actors[index].side == Side::Party {
                self.clear_technique_command(id);
            }
            if self.actors[index].side == Side::Party
                && self.actors[index].available()
                && !matches!(
                    self.activity(id),
                    crate::Activity::Hurt
                        | crate::Activity::KnockedDown
                        | crate::Activity::GettingUp
                )
            {
                self.actors[index]
                    .reaction
                    .protection
                    .protect_transition(u32::from(protection));
            }
        }
    }

    pub(crate) fn end_action_scene(&mut self, action: ActionId) {
        self.action_scenes.retain(|scene| scene.action != action);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ActionKey, ActionRequest, ActorSetup, AttackEntry, AttackEvent, BattleInput, Cue,
        EntryCondition, PreparedBattle, ProtectionMode, Rejection, Sound,
    };
    use anyhow::Result;

    fn request(actor: u8, action: usize, target: u8) -> ActionRequest {
        ActionRequest {
            actor: ActorId(actor),
            action: ActionKey(action),
            target: ActorId(target),
        }
    }
    fn fixture() -> Result<Battle> {
        fixture_with_entry(|_| {})
    }

    fn fixture_with_entry(entry: impl FnOnce(&mut crate::ActionDefinition)) -> Result<Battle> {
        let mut scene = crate::tests::action(6);
        crate::tests::attack_mut(&mut scene).recovery = 3;
        crate::tests::attack_mut(&mut scene).events = vec![(
            0,
            AttackEvent::ActionScene {
                party_protection: 30,
            },
        )];
        let mut first = scene.clone();
        entry(&mut first);
        let mut ordinary = crate::tests::action(3);
        ordinary.tp_cost = 5;
        crate::tests::attack_mut(&mut ordinary).events =
            vec![(2, AttackEvent::sound(Some(Sound::Cue(77))))];
        let mut prepared = PreparedBattle::new(
            [Side::Party, Side::Party, Side::Enemy, Side::Enemy]
                .into_iter()
                .map(|side| (crate::tests::actor(side), ActorSetup::default()))
                .collect(),
            vec![first, ordinary, {
                crate::tests::attack_mut(&mut scene).end_at = 30;
                scene
            }]
            .into(),
            3,
        )?;
        for actor in 0..4 {
            for action in 0..3 {
                crate::tests::assign_action(&mut prepared, actor, ActionKey(action));
            }
        }
        prepared.finish()
    }

    #[test]
    fn both_entry_choices_reserve_the_scene_before_competing_admissions() -> Result<()> {
        for lucky in [true, false] {
            let mut battle = fixture_with_entry(|entry| {
                let variants = [entry.clone().into(), entry.clone().into()];
                let condition = if lucky {
                    EntryCondition::Lucky {
                        minimum_uses: 0,
                        luck_divisor: std::num::NonZeroU16::MIN,
                    }
                } else {
                    EntryCondition::Airborne
                };
                let attack = crate::tests::attack_mut(entry);
                attack.events.clear();
                attack.entry = Some(AttackEntry {
                    condition,
                    variants,
                });
            })?;
            let frame = battle.step(BattleInput {
                actions: vec![request(0, 0, 2), request(1, 1, 2)],
                ..Default::default()
            })?;
            assert!(frame.cues.iter().any(|cue| matches!(
                cue,
                Cue::Rejected {
                    actor: ActorId(1),
                    reason: Rejection::Busy
                }
            )));
            assert_eq!(battle.scene_owners().collect::<Vec<_>>(), [ActorId(0)]);
        }
        Ok(())
    }

    #[test]
    fn inconsistent_scene_entries_fail_during_preparation() {
        let result = fixture_with_entry(|entry| {
            let variants = [entry.clone().into(), crate::tests::action(6).into()];
            let attack = crate::tests::attack_mut(entry);
            attack.events.clear();
            attack.entry = Some(AttackEntry {
                condition: EntryCondition::Airborne,
                variants,
            });
        });
        let error = result.err().expect("expected incompatible tracks to fail");
        assert!(format!("{error:#}").contains("agree on scene protection"));
    }

    #[test]
    fn action_visibility_restores_the_carried_weapon_after_interruption() -> Result<()> {
        use std::sync::Arc;
        let mut action = crate::tests::action(20);
        crate::tests::attack_mut(&mut action).events = vec![(
            0,
            AttackEvent::ActionWeaponVisibility(vec![(Some(crate::WeaponSlot(0)), false)]),
        )];
        let mut body = crate::tests::model_definition(7, [(0, 30.)]);
        body.weapons.push(Arc::new(crate::WeaponDefinition {
            slot: Some(crate::WeaponSlot(0)),
            initially_visible: true,
            attachment: Some(0),
            effect_interval: None,
            layers: vec![crate::WeaponLayerDefinition {
                resource: crate::ResourceId(8),
                skeleton: body.skeleton.clone(),
                motions: body.motions.clone(),
                playback: crate::WeaponPlayback::Rigid,
                secondary_motion: vec![],
                texture_animation: None,
            }],
            links: vec![],
        }));
        let mut battle = PreparedBattle::new(
            [Side::Party, Side::Enemy]
                .into_iter()
                .map(|side| (crate::tests::actor(side), ActorSetup::default()))
                .collect(),
            vec![action].into(),
            3,
        )?
        .finish()?;
        battle.set_models(crate::tests::models(
            battle.actors(),
            [Some(Arc::new(body)), None],
        )?);
        battle.start_admitted_action(request(0, 0, 1), &mut vec![])?;
        let mut frame = battle.step(BattleInput::default())?;
        battle.advance_models(&mut frame, crate::BattleClock::Running, false)?;
        assert_eq!(frame.weapons.len(), 1);
        assert!(!frame.weapons[0].visible);
        battle.interrupt_actor(ActorId(0), &mut vec![]);
        let mut frame = battle.publish(vec![]);
        battle.advance_models(&mut frame, crate::BattleClock::Running, false)?;
        assert!(frame.weapons[0].visible);
        Ok(())
    }

    #[test]
    fn concurrent_scene_admission_preserves_in_flight_work_and_releases_on_recovery() -> Result<()>
    {
        let mut battle = fixture()?;
        battle.start_admitted_action(request(1, 1, 2), &mut vec![])?;
        let peer_tp = battle.actors[2].tp;
        let frame = battle.step(BattleInput {
            actions: vec![request(0, 0, 2), request(2, 1, 0)],
            ..Default::default()
        })?;
        assert!(frame.cues.iter().any(|cue| matches!(
            cue,
            Cue::Rejected {
                actor: ActorId(2),
                reason: Rejection::Busy
            }
        )));
        assert_eq!(battle.actors[2].tp, peer_tp);
        assert!(!battle.command_admission_allowed());
        assert_eq!(
            battle.actors[1].reaction.protection.mode,
            ProtectionMode::Escape
        );
        let mut prior_sound = false;
        for _ in 0..8 {
            let frame = battle.step(BattleInput::default())?;
            prior_sound |= frame.cues.iter().any(|cue| {
                matches!(
                    cue,
                    Cue::Sound {
                        sound: Sound::Cue(77),
                        ..
                    }
                )
            });
        }
        assert!(prior_sound);
        assert!(battle.action_scenes.is_empty());
        assert!(battle.command_admission_allowed());
        Ok(())
    }

    #[test]
    fn failed_scene_admission_does_not_reserve_the_next_concurrent_request() -> Result<()> {
        let mut battle = fixture()?;
        battle.actors[0].availability = crate::ActorAvailability::Petrified;
        let frame = battle.step(BattleInput {
            actions: vec![request(0, 0, 2), request(1, 0, 2)],
            ..Default::default()
        })?;
        assert!(frame.cues.iter().any(|cue| matches!(
            cue,
            Cue::Rejected {
                actor: ActorId(0),
                reason: Rejection::Petrified
            }
        )));
        assert_eq!(battle.action_scenes[0].owner, ActorId(1));
        Ok(())
    }

    #[test]
    fn enemy_reservation_keeps_party_admissions_and_all_termination_paths_release() -> Result<()> {
        for termination in 0..3 {
            let mut battle = fixture()?;
            battle.start_admitted_action(request(2, 2, 0), &mut vec![])?;
            assert!(battle.action_scene_blocks(ActorId(3)));
            assert!(!battle.action_scene_blocks(ActorId(0)));
            assert!(battle.start_actor_command(request(0, 1, 2), &mut vec![])?);
            let scene = battle.action_scenes[0];
            assert!(battle.start_actor_command(request(1, 0, 2), &mut vec![])?);
            for _ in 0..10 {
                battle.step(BattleInput::default())?;
            }
            assert!(battle.command_admission_allowed());
            assert_eq!(battle.action_scenes.len(), 1);
            assert!(battle.action_scene_blocks(ActorId(3)));
            assert!(!battle.start_actor_command(request(3, 0, 0), &mut vec![])?);
            match termination {
                0 => battle.interrupt_actor(ActorId(2), &mut vec![]),
                1 => {
                    battle.defeat_actor(ActorId(2), &mut vec![]);
                }
                _ => battle.set_task(2, crate::state::ActorTask::None),
            }
            assert!(battle.action_scenes.is_empty(), "termination{termination}");
            battle.start_admitted_action(request(3, 0, 0), &mut vec![])?;
            battle.end_action_scene(scene.action);
            assert_eq!(battle.action_scenes[0].owner, ActorId(3));
        }
        Ok(())
    }
}
