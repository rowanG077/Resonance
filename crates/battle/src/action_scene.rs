//! A prepared action reserves admissions using the existing action lifetime.
use crate::{ActionId, Activity, Actor, ActorId, Battle, Cue, Side};

#[derive(Debug, Clone, Copy)]
pub(crate) struct Reservation {
    pub action: ActionId,
    pub owner: ActorId,
    /// The scene itself has added a hit to its target's combo.
    pub hit_target: bool,
}

/// A cinematic returns actors to either the Unison plane with their saved aim
/// or the natural floor (including hover height) facing their saved heading.
#[derive(Clone, Copy)]
pub(crate) struct Placement {
    position: [f32; 3],
    heading: f32,
    aim: Option<([f32; 3], ActorId)>,
}

impl Cue {
    pub(crate) fn effect_notice(actor: ActorId, text: &str, duration: u16) -> Self {
        Self::EffectNotice {
            actor,
            text: text.to_owned(),
            duration,
        }
    }
}

impl Battle {
    pub(crate) fn cutin(
        &mut self,
        action: ActionId,
        scene: crate::ArteScene,
        image: u8,
        duration: u16,
        hold_ticks: u16,
    ) -> Cue {
        self.request_timed_hold(hold_ticks, None);
        Cue::Cutin {
            action,
            scene,
            image,
            duration,
        }
    }

    pub(crate) fn formation(&self, unison_height: Option<f32>) -> Vec<Placement> {
        self.actors
            .iter()
            .zip(&self.runtime)
            .map(|(actor, state)| {
                let [x, _, z] = actor.position;
                let height = unison_height.unwrap_or(if actor.movement.flying {
                    actor.movement.hover_height
                } else {
                    crate::movement::GROUND_TOLERANCE
                });
                Placement {
                    position: [x, height, z],
                    heading: actor.heading,
                    aim: unison_height.map(|_| (actor.facing_direction, state.target)),
                }
            })
            .collect()
    }

    pub(crate) fn restore_placement(&mut self, index: usize, saved: Placement) -> &mut Actor {
        let actor = &mut self.actors[index];
        actor.position = saved.position;
        actor.heading = saved.heading;
        actor.movement.forward = 0.;
        actor.movement.vertical = 0.;
        actor.movement.acceleration = 0.;
        if let Some((facing, target)) = saved.aim {
            actor.facing_direction = facing;
            actor.movement.direction = facing;
            self.runtime[index].target = target;
        } else {
            actor.facing_direction = crate::direction_from_heading(saved.heading);
        }
        actor
    }

    pub(crate) fn retire_scene_attacks(&mut self, cues: &mut Vec<Cue>) {
        for action in std::mem::take(&mut self.volleys).into_keys() {
            cues.push(Cue::Interrupted { action });
        }
        for projectile in self.projectiles.keys().copied().collect::<Vec<_>>() {
            self.expire_projectile(projectile, cues);
        }
        self.retire_weapon_flights();
    }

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
        self.action_scenes.push(Reservation {
            action,
            owner,
            hit_target: false,
        });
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
            if self.actors[index].side != Side::Party {
                continue;
            }
            self.clear_technique_command(id);
            if self.actors[index].available()
                && !matches!(
                    self.activity(id),
                    Activity::Hurt | Activity::KnockedDown | Activity::GettingUp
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
    use crate::tests::step_idle;
    use crate::{
        ActionKey, ActionRequest, ActorSetup, AttackEntry, AttackEvent, BattleInput, Cue,
        EntryCondition, PreparedBattle, ProtectionMode, Rejection, Sound,
    };
    use anyhow::Result;
    use std::sync::Arc;

    fn request(actor: u8, action: usize, target: u8) -> ActionRequest {
        ActionRequest {
            actor: ActorId(actor),
            action: ActionKey(action),
            target: ActorId(target),
        }
    }

    fn scene(end_at: u16) -> crate::ActionDefinition {
        let mut attack = crate::tests::attack(end_at);
        attack.recovery = 3;
        attack.events.push((
            0,
            AttackEvent::ActionScene {
                party_protection: 30,
            },
        ));
        crate::ActionDefinition::attack(attack, 0)
    }

    fn fixture(entry: Option<AttackEntry>) -> Result<Battle> {
        let mut first = scene(6);
        crate::tests::attack_mut(&mut first).entry = entry;
        let mut ordinary = crate::tests::action(3);
        ordinary.tp_cost = 5;
        crate::tests::attack_mut(&mut ordinary).events =
            vec![(2, AttackEvent::sound(Some(Sound::Cue(77))))];
        let mut prepared = PreparedBattle::new(
            [Side::Party, Side::Party, Side::Enemy, Side::Enemy]
                .into_iter()
                .map(|side| (crate::tests::actor(side), ActorSetup::default()))
                .collect(),
            vec![first, ordinary, scene(30)].into(),
            3,
        )?;
        for actor in 0..4 {
            for action in 0..3 {
                crate::tests::assign_action(&mut prepared, actor, ActionKey(action));
            }
        }
        prepared.resources.actor_setup[0].techniques[0]
            .capabilities
            .aerial = true;
        prepared.resources.actor_setup[0].techniques[2]
            .capabilities
            .family = Some(crate::ArteFamily::Finisher);
        prepared.finish()
    }

    #[test]
    fn both_entry_choices_reserve_the_scene_before_competing_admissions() -> Result<()> {
        let lucky = EntryCondition::Lucky {
            minimum_uses: 0,
            luck_divisor: std::num::NonZeroU16::MIN,
        };
        for (condition, height, luck, expected_end) in [
            (EntryCondition::Airborne, 0., 0, 6),
            (EntryCondition::Airborne, 100., 0, 12),
            (lucky, 0., 0, 6),
            (lucky, 0., 100, 12),
        ] {
            let mut battle = fixture(Some(AttackEntry {
                condition,
                alternate: scene(12).into(),
            }))?;
            battle.actors[0].position[1] = height;
            battle.actors[0].equipment.combo_traits.aerial_arte = true;
            battle.actors[0].equipment.luck = luck;
            let frame = battle.step(BattleInput {
                actions: vec![request(0, 0, 2), request(1, 1, 2)],
                ..Default::default()
            })?;
            assert!(frame.cues.contains(&Cue::Rejected {
                actor: ActorId(1),
                reason: Rejection::Busy,
            }));
            assert_eq!(battle.scene_owners().collect::<Vec<_>>(), [ActorId(0)]);
            let sequence = battle.sequence(&battle.action_scenes[0].action).unwrap();
            let crate::ActionExecution::Attack(track) = &sequence.definition.execution else {
                panic!("expected scene attack");
            };
            assert_eq!(
                track.end_at, expected_end,
                "{condition:?} at {height} with luck {luck}"
            );
        }
        Ok(())
    }

    #[test]
    fn inconsistent_scene_entries_fail_during_preparation() {
        let result = fixture(Some(AttackEntry {
            condition: EntryCondition::Airborne,
            alternate: crate::tests::action(6).into(),
        }));
        let error = result.err().expect("expected incompatible tracks to fail");
        assert!(format!("{error:#}").contains("agree on scene protection"));
    }

    #[test]
    fn action_visibility_restores_the_carried_weapon_after_interruption() -> Result<()> {
        let mut action = crate::tests::action(20);
        crate::tests::attack_mut(&mut action).events = vec![(
            0,
            AttackEvent::ActionWeaponVisibility(vec![(Some(crate::WeaponSlot(0)), false)]),
        )];
        let mut body = crate::tests::model_definition(7, [(0, 30.)]);
        crate::tests::attach_weapon(&mut body, Some(crate::WeaponSlot(0)), true);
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
        let mut battle = fixture(None)?;
        battle.start_admitted_action(request(1, 1, 2), &mut vec![])?;
        let peer_tp = battle.actors[2].tp;
        let frame = battle.step(BattleInput {
            actions: vec![request(0, 0, 2), request(2, 1, 0)],
            ..Default::default()
        })?;
        assert!(frame.cues.contains(&Cue::Rejected {
            actor: ActorId(2),
            reason: Rejection::Busy,
        }));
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
        let mut battle = fixture(None)?;
        battle.actors[0].availability = crate::ActorAvailability::Petrified;
        let frame = battle.step(BattleInput {
            actions: vec![request(0, 0, 2), request(1, 0, 2)],
            ..Default::default()
        })?;
        assert!(frame.cues.contains(&Cue::Rejected {
            actor: ActorId(0),
            reason: Rejection::Petrified,
        }));
        assert_eq!(battle.action_scenes[0].owner, ActorId(1));
        Ok(())
    }

    #[test]
    fn enemy_scene_blocks_direct_martial_finishers_but_allows_ordinary_attacks() -> Result<()> {
        let mut battle = fixture(None)?;
        let finisher = request(0, 2, 2);
        battle.step(request(2, 2, 0).into())?;
        assert_eq!(battle.action_rejection(finisher)?, Some(Rejection::Busy));
        assert_eq!(battle.action_rejection(request(0, 1, 2))?, None);
        step_idle(&mut battle, 32)?;
        assert_eq!(battle.action_rejection(finisher)?, None);
        Ok(())
    }

    fn melee(reaction: crate::ReactionRule) -> AttackEvent {
        AttackEvent::Contact {
            definition: Arc::new(crate::MeleeDefinition {
                hit: crate::HitRule {
                    power: crate::Power::Fixed(1),
                    reaction,
                    ..crate::tests::hit()
                },
                volume: crate::MeleeVolume::Fixed {
                    offset: [0.; 3],
                    radius: 5.,
                    half_height: 5.,
                },
                trail: None,
            }),
            duration: 1,
        }
    }

    fn enemy_scene(
        enemy: u8,
        first: crate::ReactionRule,
        at: u16,
        follow: AttackEvent,
    ) -> Result<Battle> {
        let mut prepared = crate::mobility::tests::prepared();
        prepared.resources.actor_setup[0].contact_recovery = true;
        let victim = &mut prepared.actors[0];
        victim.control = crate::Control::Manual;
        victim.body.collider = Some(crate::Collider::sphere(1.));
        victim.tp = 0;
        victim.equipment.reaction_ex.damage_tp = true;
        prepared.actors[1].position = prepared.actors[0].position;
        prepared.actors.swap(1, usize::from(enemy));
        prepared.resources.actor_setup.swap(1, usize::from(enemy));
        let mut scene = crate::tests::action(at + 20);
        crate::tests::attack_mut(&mut scene).events = vec![
            (
                0,
                AttackEvent::ActionScene {
                    party_protection: 30,
                },
            ),
            (0, melee(first)),
            (at, follow),
        ];
        let action = prepared.resources.actions.insert(scene);
        crate::tests::assign_action(&mut prepared, usize::from(enemy), action);
        let mut battle = prepared.finish()?;
        battle.step(request(enemy, action.0, 1 - enemy).into())?;
        Ok(battle)
    }

    #[test]
    fn scene_keeps_one_combo_until_the_last_hit_in_either_actor_order() -> Result<()> {
        for enemy in [0, 1] {
            let victim = usize::from(1 - enemy);
            let mut battle = enemy_scene(enemy, Default::default(), 10, melee(Default::default()))?;
            step_idle(&mut battle, 10)?;
            assert_eq!(battle.actors[victim].reaction.combo_hits, 2);
            assert_eq!(battle.actors[victim].tp, 0);
            step_idle(&mut battle, 10)?;
            assert_eq!(battle.actors[victim].reaction.combo_hits, 0);
            // Damage TP pays out once, while the scene is still playing.
            assert_eq!(battle.actors[victim].tp, 1);
            assert_eq!(battle.scene_owners().next(), Some(ActorId(enemy)));
        }
        Ok(())
    }

    #[test]
    fn party_finisher_preserves_its_owners_combo_until_the_first_scene_hit() -> Result<()> {
        for (opener, hits) in [(0, 2), (1, 1)] {
            let mut battle = fixture(None)?;
            battle.actors[2].body.collider = Some(crate::Collider::sphere(1.));
            battle.prepared.actor_setup[0].techniques[2]
                .capabilities
                .requires_overlimit = true;
            let actions = &mut battle.prepared.actions.entries;
            crate::tests::attack_mut(Arc::make_mut(&mut actions[1])).events = vec![(
                0,
                melee(crate::ReactionRule {
                    hitstun: 10,
                    ..Default::default()
                }),
            )];
            crate::tests::attack_mut(Arc::make_mut(&mut actions[2]))
                .events
                .push((18, melee(Default::default())));

            battle.step(request(opener, 1, 2).into())?;
            step_idle(&mut battle, 5)?;
            assert_eq!(battle.actors[2].reaction.combo_hits, 1);
            battle.actors[0].overlimit = crate::OverLimit::active(100)?;
            battle.step(request(0, 2, 2).into())?;
            step_idle(&mut battle, 18)?;
            assert_eq!(battle.actors[2].reaction.combo_hits, hits);
        }
        Ok(())
    }

    #[test]
    fn enemy_scene_requires_its_own_hit_to_delay_recovery() -> Result<()> {
        let suppressed = crate::ReactionRule {
            suppress: true,
            ..Default::default()
        };
        let mut battle = enemy_scene(1, suppressed, 20, melee(Default::default()))?;
        battle.emit(
            Arc::new(crate::tests::contact_projectile(false, false)),
            ActionId(u64::MAX),
            ActorId(1),
            ActorId(0),
            battle.actors[0].position,
        )?;
        step_idle(&mut battle, 2)?;
        assert_eq!(battle.actors[0].reaction.combo_hits, 1);
        step_idle(&mut battle, 10)?;
        assert_eq!(battle.actors[0].reaction.combo_hits, 0);
        Ok(())
    }

    #[test]
    fn stagger_holds_get_up_for_the_scene_projectile_until_interruption_or_contact() -> Result<()> {
        let mut stagger = crate::ReactionRule {
            stagger: u8::MAX,
            ..Default::default()
        };
        stagger.recoil.knock_down = true;
        let mut shot = crate::tests::contact_projectile(false, false);
        let hit = &mut shot.contact.as_mut().unwrap().hit;
        hit.power = crate::Power::Fixed(1);
        hit.reaction.hits_down = true;
        let shot = Arc::new(shot);
        let mut battle = enemy_scene(1, stagger, 90, AttackEvent::Projectile(shot.clone()))?;
        let victim = ActorId(0);
        let mut input = crate::ControlInput::neutral(victim);
        input.guard.pressed = true;
        input.guard.held = true;
        let frame = battle.step(input.into())?;
        assert!(!frame.cues.contains(&Cue::Breakfall { actor: victim }));
        let mut interrupted = battle.clone();
        interrupted.interrupt_actor(ActorId(1), &mut vec![]);
        step_idle(&mut interrupted, 12)?;
        assert_eq!(interrupted.actors[0].reaction.combo_hits, 0);

        step_idle(&mut battle, 85)?;
        assert_eq!(battle.activity(victim), crate::Activity::KnockedDown);
        assert_eq!(battle.actors[0].reaction.stagger.window, 0);
        // An older shot by the same actor still sees normal down protection.
        battle.emit(
            shot,
            ActionId(u64::MAX),
            ActorId(1),
            victim,
            battle.actors[0].position,
        )?;
        step_idle(&mut battle, 4)?;
        assert_eq!(battle.actors[0].reaction.combo_hits, 1);
        battle.step(BattleInput::default())?;
        assert_eq!(battle.actors[0].reaction.combo_hits, 2);
        step_idle(&mut battle, 10)?;
        assert_eq!(battle.actors[0].reaction.combo_hits, 0);
        Ok(())
    }

    #[test]
    fn stun_expiry_waits_for_the_last_scene_hit() -> Result<()> {
        let stun = crate::ReactionRule {
            stun_chance: 100,
            ..Default::default()
        };
        let mut battle = enemy_scene(1, stun, 190, melee(Default::default()))?;
        step_idle(&mut battle, 189)?;
        assert_eq!(battle.activity(ActorId(0)), crate::Activity::Stunned);
        battle.step(BattleInput::default())?;
        assert_eq!(battle.actors[0].reaction.combo_hits, 2);
        step_idle(&mut battle, 10)?;
        assert_eq!(battle.actors[0].reaction.combo_hits, 0);
        Ok(())
    }

    #[test]
    fn lethal_enemy_scene_finishes_before_defeat_even_if_retreat_comes_due() -> Result<()> {
        let mut initial = fixture(None)?;
        initial.step(request(2, 0, 0).into())?;
        for victim in [ActorId(0), ActorId(1)] {
            initial.actors[victim.index()].hp = 0;
            initial.enter_death(victim, &mut vec![]);
        }
        let lethal_tick = initial.ledger.elapsed_ticks;
        for after_ticks in [lethal_tick, lethal_tick + 4] {
            let mut battle = initial.clone();
            let enemy = battle.prepared.actor_setup[2]
                .enemy_decision
                .as_mut()
                .unwrap();
            enemy.behavior = Some(crate::EnemyBehavior::Retreat {
                hp_percent: 0,
                after_ticks,
            });
            for _ in 0..12 {
                if battle.scene_owners().next().is_none() {
                    break;
                }
                assert_eq!(battle.recognize_result(), None);
                battle.step(BattleInput::default())?;
            }
            assert_eq!(battle.recognize_result(), Some(crate::BattleResult::Defeat));
        }
        Ok(())
    }

    #[test]
    fn enemy_reservation_keeps_party_admissions_and_all_termination_paths_release() -> Result<()> {
        for termination in 0..3 {
            let mut battle = fixture(None)?;
            battle.start_admitted_action(request(2, 2, 0), &mut vec![])?;
            assert!(battle.action_scene_blocks(ActorId(3)));
            assert!(!battle.action_scene_blocks(ActorId(0)));
            assert!(battle.start_actor_command(request(0, 1, 2), &mut vec![])?);
            let scene = battle.action_scenes[0];
            assert!(battle.start_actor_command(request(1, 0, 2), &mut vec![])?);
            crate::tests::step_idle(&mut battle, 10)?;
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
