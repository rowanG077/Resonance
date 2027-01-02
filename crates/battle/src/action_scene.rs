//! A prepared action reserves admissions using the existing action lifetime.
use crate::{ActionId, Activity, Actor, ActorId, Battle, Cue, Side};

/// A cinematic restores either the Unison plane or the natural floor (including
/// hover height). Free runners resume facing their opponent in both cases.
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
    ) {
        self.request_timed_hold(hold_ticks, None);
        self.cues.push(Cue::Cutin {
            action,
            scene,
            image,
            duration,
        });
    }

    pub(crate) fn formation(&self, unison_height: Option<f32>) -> Vec<Placement> {
        self.actor_ids()
            .map(|id| {
                let actor = &self.actors[id];
                let [x, _, z] = actor.position;
                let height = unison_height.unwrap_or(if actor.movement.flying {
                    actor.movement.hover_height
                } else {
                    crate::movement::GROUND_TOLERANCE
                });
                let mut saved = Placement {
                    position: [x, height, z],
                    heading: actor.heading,
                    aim: unison_height.map(|_| (actor.facing_direction, actor.opponent())),
                };
                if actor.movement.locomotion == crate::Locomotion::FreeRun {
                    let target = actor.opponent();
                    let facing = self.direction_to(id, target);
                    saved.heading = facing[0].atan2(facing[2]).to_degrees();
                    saved.aim = Some((facing, target));
                }
                saved
            })
            .collect()
    }

    pub(crate) fn restore_placement(&mut self, id: ActorId, saved: Placement) -> &mut Actor {
        let actor = &mut self.actors[id];
        actor.position = saved.position;
        actor.heading = saved.heading;
        actor.movement.forward = 0.;
        actor.movement.vertical = 0.;
        actor.movement.acceleration = 0.;
        if let Some((facing, target)) = saved.aim {
            actor.move_and_face(facing);
            actor.target = Some(target);
        } else {
            actor.facing_direction = crate::direction_from_heading(saved.heading);
        }
        actor
    }

    pub(crate) fn retire_scene_attacks(&mut self) {
        for action in std::mem::take(&mut self.volleys).into_keys() {
            self.cues.push(Cue::Interrupted { action });
        }
        self.discard_projectiles(|_| true);
        self.retire_weapon_flights();
    }

    pub(crate) fn martial_scene_owners(&self) -> impl Iterator<Item = ActorId> {
        self.actor_ids()
            .filter(|&id| self.runtime[id].martial_scene.is_some())
    }

    /// Actors currently holding martial or spell scene reservations.
    pub fn scene_owners(&self) -> impl Iterator<Item = ActorId> {
        self.martial_scene_owners().chain(
            self.volleys
                .values()
                .filter_map(|volley| volley.scene_owner()),
        )
    }

    pub(crate) fn action_scene_blocks(&self, actor: ActorId) -> bool {
        self.scene_owners().any(|owner| {
            actor != owner
                && (self.actors[owner].side == Side::Party
                    || self.actors[actor].side == Side::Enemy)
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
        debug_assert!(self.runtime[owner].martial_scene.is_none());
        self.runtime[owner].martial_scene = Some(action);
        self.enter_scene(owner, protection);
    }

    pub(crate) fn enter_scene(&mut self, owner: ActorId, protection: u16) {
        self.finisher_ready_at = self.update + 2;
        self.target_selector = None;
        self.command_target = None;
        if self.actors[owner].side != Side::Party {
            return;
        }
        for id in self.actor_ids() {
            // Native scene entry drops queued party techniques, without
            // interrupting the action or spell that is already running.
            if self.actors[id].side != Side::Party {
                continue;
            }
            self.clear_technique_command(id);
            if self.actors[id].available()
                && !matches!(
                    self.activity(id),
                    Activity::Hurt | Activity::KnockedDown | Activity::GettingUp
                )
            {
                self.actors[id]
                    .reaction
                    .protection
                    .protect_transition(u32::from(protection));
            }
        }
    }

    pub(crate) fn end_action_scene(&mut self, owner: ActorId, action: ActionId) {
        let scene = &mut self.runtime[owner].martial_scene;
        if *scene == Some(action) {
            *scene = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use resonance_content::battle_action::Command as Op;

    use crate::tests::prelude::*;
    use crate::{
        ActionDefinition, ActionRequest, AttackEntry, AttackEvent, BattleInput, EntryCondition,
        HitRule, ProtectionMode, Rejection,
        Side::{Enemy, Party},
        tests,
    };

    const RESERVE: AttackEvent = AttackEvent::Command(Op::ActionScene {
        party_protection: 30,
    });

    fn request(actor: u8, action: usize, target: u8) -> ActionRequest {
        ActorId(actor).request(ActionKey(action), ActorId(target))
    }

    /// Requests are admitted in order during the same visit.
    #[track_caller]
    fn competing(
        battle: &mut Battle,
        requests: [ActionRequest; 2],
        rejected: u8,
        reason: Rejection,
    ) -> Result<()> {
        let frame = battle.step(BattleInput {
            actions: requests.into(),
            ..Default::default()
        })?;
        let expected = Cue::Rejected {
            actor: ActorId(rejected),
            reason,
        };
        assert!(
            frame.cues.contains(&expected),
            "missing {expected:?} in {:?}",
            frame.cues
        );
        Ok(())
    }

    fn scene(end_at: u16) -> ActionDefinition {
        let mut action = ActionDefinition::timeline(end_at, 0, [(0, RESERVE)]);
        tests::attack_mut(&mut action).recovery = 3;
        action
    }

    fn fixture(entry: Option<AttackEntry>) -> Result<Battle> {
        let mut first = scene(6);
        tests::attack_mut(&mut first).entry = entry;
        let cue = AttackEvent::sound(Some(Sound::Cue(77)));
        let ordinary = ActionDefinition::timeline(3, 5, [(2, cue)]);
        let mut prepared = tests::prepare_actors([Party, Party, Enemy, Enemy], 3);
        for action in [first, ordinary, scene(30)] {
            let key = prepared.resources.actions.insert(action);
            for actor in 0..4 {
                tests::assign_action(&mut prepared, actor, key);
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
                alternate: scene(12).track(),
            }))?;
            battle.actors[0].position[1] = height;
            battle.actors[0].equip_ex([Ex::AerialArte]);
            battle.actors[0].equipment.luck = luck;
            competing(
                &mut battle,
                [request(0, 0, 2), request(1, 1, 2)],
                1,
                Rejection::Busy,
            )?;
            assert_eq!(battle.scene_owners().collect::<Vec<_>>(), [ActorId(0)]);
            let sequence = battle.actor_sequence(ActorId(0)).unwrap();
            let crate::ActionDefinition::Attack(track) = &sequence.definition else {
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
            alternate: tests::attack(6).into(),
        }));
        let error = result.err().expect("expected incompatible tracks to fail");
        assert!(format!("{error:#}").contains("agree on scene protection"));
    }

    #[test]
    fn action_visibility_restores_the_carried_weapon_after_interruption() -> Result<()> {
        let slot = Some(crate::WeaponSlot(0));
        let hide = || AttackEvent::Command(Op::ActionWeaponVisibility(vec![(slot, false)]));
        let mut prepared = tests::prepare_actors([Party, Enemy], 3);
        for events in [
            vec![(0, hide())],
            vec![(0, hide()), (0, AttackEvent::RestoreWeapons)],
            vec![(0, hide()), (0, Op::Stun.into())],
        ] {
            prepared.bind_action(ActorId(0), ActionDefinition::timeline(20, 0, events));
        }
        let mut body = tests::model_definition(7, [(0, 30.)]);
        tests::attach_weapon(&mut body, slot, true);
        let mut battle = prepared.finish()?;
        battle.show_owner(body)?;
        let frame = battle.model_step(Start(0, 0, 1), false)?;
        resonance_content::observe!(frame.weapons.len() => 1, !frame.weapons[0].visible);
        let mut owner = frame.first_start(ActorId(0));
        // Release the previous rig before a successor can borrow the same slot.
        for (next, visible) in [(0, false), (1, true), (2, true)] {
            let frame = battle.model_step(
                BattleInput {
                    interrupt: vec![owner],
                    actions: vec![request(0, next, 1)],
                    ..Default::default()
                },
                false,
            )?;
            owner = frame.first_start(ActorId(0));
            assert_eq!(frame.weapons[0].visible, visible);
        }
        assert!(battle.model_step(Tick, false)?.weapons[0].visible);
        Ok(())
    }

    resonance_content::scenarios! {
        setup { let mut battle = fixture(None)?; }
        concurrent_scene_admission_preserves_in_flight_work_and_releases_on_recovery {
            battle.start_admitted_action(request(1, 1, 2))?;
            let peer_tp = battle.actors[2].tp;
            competing(
                &mut battle,
                [request(0, 0, 2), request(2, 1, 0)],
                2,
                Rejection::Busy,
            )?;
            assert_eq!(battle.actors[2].tp, peer_tp);
            assert!(!battle.command_admission_allowed());
            assert_eq!(
                battle.actors[1].reaction.protection.mode,
                ProtectionMode::Escape
            );
            tests::assert_cue!(battle.record([Wait(8)])?, Cue::Sound { sound: Sound::Cue(77), .. });
            assert!(battle.martial_scene_owners().next().is_none());
            assert!(battle.command_admission_allowed());
        }

        failed_scene_admission_does_not_reserve_the_next_concurrent_request {
            battle.actors[0].availability = crate::ActorAvailability::Petrified;
            competing(
                &mut battle,
                [request(0, 0, 2), request(1, 0, 2)],
                0,
                Rejection::Petrified,
            )?;
            assert_eq!(battle.martial_scene_owners().next(), Some(ActorId(1)));
        }

        enemy_scene_blocks_direct_martial_finishers_but_allows_ordinary_attacks {
            let finisher = request(0, 2, 2);
            battle.play(Start(2, 2, 0))?;
            assert_eq!(battle.admit_command(finisher, None, false).err(), Some(Rejection::Busy));
            assert_eq!(battle.admit_command(request(0, 1, 2), None, false).err(), None);
            battle.play(Wait(32))?;
            assert_eq!(battle.admit_command(finisher, None, false).err(), None);
        }
    }

    fn melee(mut hit: HitRule) -> AttackEvent {
        hit.power = crate::Power::Fixed(1);
        hit.element = crate::HitElement::Neutral;
        AttackEvent::strike(tests::fixed_melee(hit, 5., 5.), 1)
    }

    fn combo(battle: &mut Battle, trace: impl IntoIterator<Item = (u32, i32)>) -> Result<()> {
        battle.trace(
            trace.into_iter().map(|(ticks, hits)| (Wait(ticks), hits)),
            |b, _| b.actors[0].reaction.combo_hits,
        )
    }

    fn enemy_scene(enemy: u8, first: HitRule, at: u16, follow: AttackEvent) -> Result<Battle> {
        let mut prepared = crate::mobility::tests::prepared();
        prepared.resources.actor_setup[0].contact_recovery = true;
        let victim = &mut prepared.actors[0];
        victim.control = crate::Control::Manual;
        victim.body.collider = Some(crate::Collider::sphere(1.));
        victim.tp = 0;
        victim.equip_ex([Ex::DamageTp]);
        prepared.actors[1].position = prepared.actors[0].position;
        prepared.actors.swap(1, usize::from(enemy));
        prepared.actors[0].target = Some(ActorId(1));
        prepared.actors[1].target = Some(ActorId(0));
        prepared.resources.actor_setup.swap(1, usize::from(enemy));
        let scene =
            ActionDefinition::timeline(at + 20, 0, [(0, RESERVE), (0, melee(first)), (at, follow)]);
        let action = prepared.resources.actions.insert(scene);
        tests::assign_action(&mut prepared, usize::from(enemy), action);
        let mut battle = prepared.finish()?;
        battle.play(Start(enemy, action.0, 1 - enemy))?;
        Ok(battle)
    }

    #[test]
    fn scene_keeps_one_combo_until_the_last_hit_in_either_actor_order() -> Result<()> {
        for enemy in [0, 1] {
            let victim = usize::from(1 - enemy);
            let mut battle = enemy_scene(enemy, Default::default(), 10, melee(Default::default()))?;
            battle.play(Wait(10))?;
            assert_eq!(battle.actors[victim].reaction.combo_hits, 2);
            assert_eq!(battle.actors[victim].tp, 0);
            battle.play(Wait(10))?;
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
            battle.rules_mut().actor_setup[0].techniques[2]
                .capabilities
                .requires_overlimit = true;
            let actions = &mut battle.rules_mut().actions.entries;
            tests::attack_mut(&mut actions[1]).events = vec![(
                0,
                melee(HitRule {
                    hitstun: 10,
                    ..Default::default()
                }),
            )];
            tests::attack_mut(&mut actions[2])
                .events
                .push((18, melee(Default::default())));

            battle.play(Start(opener, 1, 2))?;
            battle.play(Wait(5))?;
            assert_eq!(battle.actors[2].reaction.combo_hits, 1);
            battle.actors[0].overlimit = crate::OverLimit::active(100)?;
            battle.play(Start(0, 2, 2))?;
            battle.play(Wait(18))?;
            assert_eq!(battle.actors[2].reaction.combo_hits, hits);
        }
        Ok(())
    }

    #[test]
    fn enemy_scene_requires_its_own_hit_to_delay_recovery() -> Result<()> {
        let suppressed = HitRule {
            suppress_reaction: true,
            ..Default::default()
        };
        let mut battle = enemy_scene(1, suppressed, 20, melee(Default::default()))?;
        battle.emit(
            Arc::new(tests::contact_projectile(false, false)),
            ActionId(u64::MAX),
            ActorId(1),
            ActorId(0),
            battle.actors[0].position,
        )?;
        combo(&mut battle, [(2, 1), (10, 0)])
    }

    #[test]
    fn stagger_holds_get_up_for_the_scene_projectile_until_interruption_or_contact() -> Result<()> {
        let mut stagger = HitRule {
            stagger: u8::MAX,
            ..Default::default()
        };
        stagger.knock_down = true;
        let mut shot = tests::contact_projectile(false, false);
        let hit = &mut shot.volume().hit;
        hit.power = crate::Power::Fixed(1);
        hit.hits_down = true;
        let shot = Arc::new(shot);
        let mut battle = enemy_scene(1, stagger, 90, AttackEvent::projectile(shot.clone()))?;
        let victim = ActorId(0);
        let mut input = crate::ControlInput::neutral(victim);
        input.guard.pressed = true;
        input.guard.held = true;
        let frame = battle.step(input.into())?;
        assert!(!frame.cues.contains(&Cue::Breakfall { actor: victim }));
        let mut interrupted = battle.clone();
        interrupted.interrupt_actor(ActorId(1));
        interrupted.play(Wait(12))?;
        assert_eq!(interrupted.actors[0].reaction.combo_hits, 0);

        battle.play(Wait(85))?;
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
        combo(&mut battle, [(4, 1), (1, 2), (10, 0)])
    }

    #[test]
    fn stun_expiry_waits_for_the_last_scene_hit() -> Result<()> {
        let stun = HitRule {
            stun_chance: 100,
            ..Default::default()
        };
        let mut battle = enemy_scene(1, stun, 190, melee(Default::default()))?;
        battle.play(Wait(189))?;
        assert_eq!(battle.activity(ActorId(0)), crate::Activity::Stunned);
        combo(&mut battle, [(1, 2), (10, 0)])
    }

    #[test]
    fn lethal_enemy_scene_finishes_before_defeat_even_if_retreat_comes_due() -> Result<()> {
        let mut initial = fixture(None)?;
        initial.play(Start(2, 0, 0))?;
        for victim in [ActorId(0), ActorId(1)] {
            initial.actors[victim].hp = 0;
            initial.enter_death(victim);
        }
        let lethal_tick = initial.ledger.elapsed_ticks;
        for after_ticks in [lethal_tick, lethal_tick + 4] {
            let mut battle = initial.clone();
            let enemy = battle.rules_mut().actor_setup[2]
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
                battle.idle()?;
            }
            assert_eq!(battle.recognize_result(), Some(crate::BattleResult::Defeat));
        }
        Ok(())
    }

    #[test]
    fn enemy_reservation_keeps_party_admissions_and_all_termination_paths_release() -> Result<()> {
        for termination in 0..3 {
            let mut battle = fixture(None)?;
            battle.start_admitted_action(request(2, 2, 0))?;
            assert!(battle.action_scene_blocks(ActorId(3)));
            assert!(!battle.action_scene_blocks(ActorId(0)));
            assert!(battle.start_actor_command(request(0, 1, 2))?);
            let scene = battle.runtime[ActorId(2)].martial_scene.unwrap();
            assert!(battle.start_actor_command(request(1, 0, 2))?);
            battle.play(Wait(10))?;
            assert!(battle.command_admission_allowed());
            assert_eq!(battle.martial_scene_owners().count(), 1);
            assert!(battle.action_scene_blocks(ActorId(3)));
            assert!(!battle.start_actor_command(request(3, 0, 0))?);
            match termination {
                0 => battle.interrupt_actor(ActorId(2)),
                1 => {
                    battle.defeat_actor(ActorId(2));
                }
                _ => battle.set_task(ActorId(2), crate::state::ActorTask::None),
            }
            assert!(
                battle.martial_scene_owners().next().is_none(),
                "termination{termination}"
            );
            battle.start_admitted_action(request(3, 0, 0))?;
            battle.end_action_scene(ActorId(3), scene);
            assert_eq!(battle.martial_scene_owners().next(), Some(ActorId(3)));
        }
        Ok(())
    }
}
