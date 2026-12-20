use super::*;
use crate::{
    ArteFamily::{Advanced, Arcane},
    AttackEvent,
    NormalAttack::{AerialSlash, AerialThrust, Low, Rising, Thrust},
    TechniqueId,
};
use resonance_content::battle_action::Command;

#[path = "combo_tests/aerial_spell.rs"]
mod aerial_spell;

#[test]
fn normal_weapon_mask_follows_a_link_but_ends_before_a_same_tick_restart() -> Result<()> {
    let mut setup = prepared(Manual);
    let slot = Some(crate::WeaponSlot(0));
    let hide = Command::WeaponVisibility(vec![(slot, false)]);
    setup.attack_mut(0).events.push((0, hide.into()));
    setup.attack_mut(3).recovery = 3;
    let mut battle = setup.finish()?;
    let mut body = model_definition(7, [(0, 100.)]);
    crate::tests::attach_weapon(&mut body, slot, true);
    battle.show_owner(body)?;
    let first = battle.normal()?;
    assert!(!battle.model_step(Tick, false)?.weapons[0].draw_visible());

    let mut linked = battle.clone();
    let next = linked.press_attack([80, 0], ActionKey(3))?;
    assert!(!linked.model_step(Tick, false)?.weapons[0].draw_visible());
    linked.idle_until(100, |b, _| b.action_recovery_remaining(next).is_some())?;
    assert!(!linked.model_step(Tick, false)?.weapons[0].draw_visible());
    linked.idle_until(16, |b, _| b.action_age(next).is_none())?;
    assert!(linked.model_step(Tick, false)?.weapons[0].draw_visible());

    let restart = battle.step(BattleInput {
        interrupt: vec![first],
        actions: vec![PLAYER.request(ActionKey(3), FIRST)],
        ..Default::default()
    })?;
    assert_eq!(
        battle.action_definition(restart.first_start(PLAYER)),
        Some(ActionKey(3))
    );
    assert!(battle.model_step(Tick, false)?.weapons[0].draw_visible());
    Ok(())
}

scenarios! {
    normal_combo_uses_the_actors_authored_direction_and_fallback(
        @owned mut setup = prepared(Manual);
        (directions, fallback, expected) in [
            (1 << Thrust as u8, Some(Low), Some(Thrust)),
            (0, Some(Low), Some(Low)), (0, None, None),
        ]
    ) {
        {
            let control = setup.resources.control_mut(0);
            let neutral = &mut control.normals[NormalAttack::Neutral as usize];
            neutral.continuation = NormalContinuation {
                directions, fallback, ..Default::default()
            };
            let mut b = setup.finish()?;
            b.normal()?;
            b.step(input([0, -80], true))?;
        } => [b.runtime[PLAYER].combo.buffered => expected.map(BufferedAction::Normal)];
    }
}

fn shared_prepared(mode: Control) -> PreparedBattle {
    let mut prepared = shortcuts_prepared(mode);
    for row in &mut prepared.resources.actions.entries[7..] {
        crate::tests::attack_mut(row).replace_track(crate::PreparedAttack {
            chain_at: Some(3),
            recovery: 4,
            ..crate::tests::attack(12)
        });
    }
    // Three distinct no-EX families and one descriptor without a family bit.
    let families = [Some(Basic), Some(Advanced), Some(Arcane), None];
    for row in &mut prepared.resources.actor_setup[0].techniques {
        row.capabilities.family = families[row.action.0 - ARTE.0];
        row.capabilities.offensive = true;
        row.capabilities.target = Enemy;
    }
    prepared.resources.actor_setup[0].companion = Some(companion_policy(2));
    crate::companion::tests::inert_decision(&mut prepared, PLAYER);
    prepared
        .trained(PLAYER, &[1, 35, 34, 4], &[(1, 49), (35, 49), (34, 49)])
        .unwrap()
}

fn linked(action: ActionKey) -> Cue {
    Cue::TechniqueLinked {
        actor: PLAYER,
        action,
    }
}

fn shared_fixture(mode: Control) -> Battle {
    shared_prepared(mode).finish().unwrap()
}

impl Battle {
    #[track_caller]
    fn swing(&self) -> (ActionId, &crate::action::Sequence) {
        let seq = self.actor_sequence(PLAYER).expect("active player action");
        let id = seq.id;
        assert!(matches!(seq.definition, crate::ActionDefinition::Attack(_)));
        (id, seq)
    }

    fn until_age(&mut self, age: u32) -> Result<()> {
        for _ in 0..100 {
            if self.swing().1.age >= age {
                return Ok(());
            }
            self.idle()?;
        }
        anyhow::bail!("player did not reach age {age}")
    }

    /// The input may be buffered before the link. The following visit consumes it.
    fn press_for_link(&mut self, input: BattleInput, age: u32) -> Result<()> {
        self.step(input)?;
        self.until_age(age)?;
        self.idle()?;
        Ok(())
    }

    fn normal(&mut self) -> Result<ActionId> {
        // Begin with an existing normal. Learning first becomes eligible for its successor.
        let learning = self.runtime[PLAYER].repertoire.training.take();
        let started = self.start_actor_command(PLAYER.request(ActionKey(0), FIRST));
        self.runtime[PLAYER].repertoire.training = learning;
        started?;
        self.first_pose()
    }

    fn martial(&mut self, action: ActionKey) -> Result<ActionId> {
        self.start_actor_command(PLAYER.request(action, FIRST))?;
        self.first_pose()
    }

    fn first_pose(&mut self) -> Result<ActionId> {
        let id = self.swing().0;
        self.until_age(1)?;
        Ok(id)
    }
}

fn form_battle(
    mode: Control,
    trigger: crate::MartialTrigger,
) -> Result<(Battle, [crate::PreparedTechnique; 3])> {
    let mut prepared = shared_prepared(mode);
    prepared.actors[0].equipment.base_element = Some(crate::Element::Fire);
    let setup = &mut prepared.resources.actor_setup[0];
    setup.battle_form = true;
    let [base, variant, output] = setup.techniques.get_disjoint_mut([0, 1, 2]).unwrap();
    base.player_range = [0., 25.];
    variant.player_range = base.player_range;
    variant.element = Some(crate::Element::Fire);
    output.capabilities.family = Some(crate::ArteFamily::Finisher);
    output.capabilities.requires_overlimit = true;
    setup.martial_finishers.push(crate::MartialFinisher {
        trigger,
        output: output.action,
        learn_on_victory: None,
    });
    let substitution = (base.catalogue, crate::Element::Fire, variant.catalogue, 50);
    let artes = [*base, *variant, *output];
    prepared.action_mut(artes[2].action.0).set_cost(20);
    let battle = prepared.with_elemental_variants([substitution])?.finish()?;
    Ok((battle, artes))
}

resonance_content::scenarios! {
    setup { let actor = PLAYER; }
    reselecting_a_form_arte_uses_the_finishers_reach_and_fixed_cost {
        let (mut battle, [base, variant, finisher]) = form_battle(
            SemiAuto,
            crate::MartialTrigger::Replace(vec![TechniqueId(1)]),
        )?;
        let command = assigned(base.catalogue);
        battle.step(command.into())?;
        assert!(battle.approach_moving(crate::ActorId(0)));
        battle.actors[0].overlimit = crate::OverLimit::active(100)?;

        // An uninterrupted approach keeps its original short-range arte.
        let mut ordinary = battle.clone();
        wait_for_action(&mut ordinary, variant.action)?;
        assert_eq!(ordinary.actors[0].tp, 36);
        assert!(ordinary.actors[0].overlimit.is_active());

        ordinary.actors[0].tp = 19;
        assert_eq!(ordinary.technique_tp_cost(actor, base.action), Some(4));

        // Neither a free arte nor a TP discount changes the price of a form finisher.
        battle.actors[0].equip_ex([Ex::TpCostReduction]);
        battle.runtime[0].free_arte_pending = true;
        for remaining in [20, 0] {
            battle.actors[0].overlimit = crate::OverLimit::active(100)?;
            assert!(!battle.technique_queue_admitted(actor, finisher.action));
            assert_eq!(battle.technique_tp_cost(actor, base.action), Some(20));
            battle.step(command.into())?;
            assert!(battle.approach_within_range(crate::ActorId(0)));
            wait_for_action(&mut battle, finisher.action)?;
            assert!(!battle.actors[0].overlimit.is_active());
            battle.play(Wait(20))?;
            assert_eq!(battle.actors[0].tp, remaining);
        }
        assert_eq!(battle.technique_uses(actor, base.catalogue), Some(49));
        assert_eq!(battle.technique_uses(actor, finisher.catalogue), Some(51));
    }

    form_follow_up_requires_contact_and_held_attack_after_the_elemental_variant {
        let (mut initial, [base, variant, finisher]) = form_battle(
            Manual,
            crate::MartialTrigger::FollowUp {
                after: vec![TechniqueId(35)],
                hold_attack: true,
            },
        )?;
        initial.actors[0].overlimit = crate::OverLimit::active(100)?;
        initial.martial(base.action)?;
        initial.until_age(3)?;
        assert_eq!(initial.swing().1.action, variant.action);
        for (hit, held) in [(false, true), (true, false), (true, true)] {
            let mut battle = initial.clone();
            if hit {
                battle.confirm_actor_contact(actor);
            }
            let frame = battle.step(player_buttons(held, false, false, [0; 2]))?;
            let linked = hit && held;
            let cue = Cue::TechniqueLinked {
                actor,
                action: finisher.action,
            };
            assert_eq!(frame.cues.contains(&cue), linked);
            let expected = if linked { finisher } else { variant };
            assert_eq!(battle.swing().1.action, expected.action);
            assert_eq!(battle.actors[0].overlimit.is_active(), !linked);
            battle.idle()?;
            assert_eq!(battle.actors[0].tp, if linked { 16 } else { 36 });
        }
    }
}

commands! {
    buffered_arte_keeps_its_action_during_hit_stop_and_pays_once(
        b = shared_fixture(mode);
        (mode, cursed) in [(Manual, false), (SemiAuto, false), (Manual, true)]
    ) {
        {
            let old = b.normal()?;
            b.actors[0].equip_ex([Ex::Flash]);
            b.actors[0].hit_stop = 3;
            let age = b.swing().1.age;
        } player_arte(Some(TechniqueId(35)), [0, 80]) => [
            b.swing().1.age => age,
            b.runtime[0].combo.buffered => Some(BufferedAction::Technique(ActionKey(8))),
        ];
        {
            if cursed {
                let curse = crate::damage::certain_condition(crate::conditions::Condition::Curse);
                b.actors[PLAYER].conditions.apply_hit(curse);
            }
            b.until_age(15)?;
            let before = b.actors[PLAYER].tp;
        } Tick -> decision => [
            decision.highlighted_weapon_trails.contains(PLAYER) => !cursed,
            decision.cues.contains(&linked(ActionKey(8))) => !cursed,
        ];
        {
            if cursed {
                assert!(b.runtime[PLAYER].sequence(old).is_some());
                assert_eq!(b.actors[0].tp, before);
                assert_eq!(b.technique_uses(PLAYER, TechniqueId(35)), Some(49));
                continue;
            }
        } => [
            b.runtime[PLAYER].sequence(old).is_none(), b.swing().1.action => ActionKey(8),
            b.swing().1.age => 0, b.technique_uses(PLAYER, TechniqueId(34)) => Some(49),
            b.technique_uses(PLAYER, TechniqueId(35)) => Some(50), b.actors[0].tp => before,
            b.actors[0].reaction.protection.mode => crate::ProtectionMode::Armor,
            b.pending_technique(PLAYER) => None, b.actors[0].proficiency => 1,
        ];
        Tick => [b.actors[0].tp => before - 4, b.actors[0].proficiency => 1];
    }
}

scenarios! {
    normal_input_chains_at_the_next_eligible_link(
        @owned mut setup = shared_prepared(Manual);
        (retry, cutoff, pressed_at, chained_at) in [
            // The input deadline is inclusive and can fall before the first link.
            (None, Some(9), 9, Some(15)),
            (None, Some(9), 10, None),
            (None, Some(9), 15, None),
            // A press between the first and second links waits for the second.
            (Some(20), None, 1, Some(15)),
            (Some(20), None, 15, Some(15)),
            (Some(20), None, 16, Some(20)),
            (Some(20), Some(17), 17, Some(20)),
            (Some(20), Some(17), 18, None),
            (Some(20), None, 20, Some(20)),
            (Some(20), None, 21, Some(21)),
            // Only presses strictly between the two ends of the pose blend wait.
            (None, None, 24, Some(24)),
            (None, Some(25), 25, Some(27)),
            (None, None, 26, Some(27)),
            (None, None, 27, Some(27)),
        ]
    ) {
        {
            let attack = setup.attack_mut(0);
            attack.chain_retry_at = retry;
            attack.combo_input_until = cutoff;
            attack.events.push((24, AttackEvent::Pose(crate::tests::attack_pose(0, 39, 0.25, 3))));
            let mut b = setup.finish()?;
            let parent = b.normal()?;
            b.until_age(pressed_at)?;
            let Some(chained_at) = chained_at else {
                b.step(strike())?;
                assert!(b.runtime[PLAYER].combo.buffered.is_none());
                assert!(b.runtime[PLAYER].sequence(parent).is_some());
                continue;
            };
            for age in pressed_at..=chained_at {
                assert_eq!(b.action_age(parent), Some(age));
                b.step(input([0; 2], age == pressed_at))?;
            }
            let (_, next) = b.swing();
        } => [
            b.runtime[PLAYER].sequence(parent).is_none(),
            (next.action, next.age) => (ActionKey(4), 0),
        ];
    }

    recovery_discards_player_combo_edges_until_a_fresh_attack_can_start(
        @owned mut setup = shared_prepared(mode);
        (mode, opener, technique, press_remaining) in [
            (Manual, 0, false, 5), (Manual, 0, true, 0), (Manual, 7, true, 5),
            (SemiAuto, 0, true, 5), (SemiAuto, 0, false, 0),
        ]
    ) {
        {
            let attack = setup.attack_mut(opener);
            attack.end_at = 17;
            attack.recovery = 5;
            let mut b = setup.finish()?;
            let parent = if opener == 0 { b.normal()? } else { b.martial(ActionKey(opener))? };
            b.until_age(17)?;
            b.idle()?;
            let next_action = b.next_action;
            for remaining in (0..=5).rev() {
                assert_eq!(b.action_recovery_remaining(parent), Some(remaining));
                let pressed = remaining == press_remaining;
                b.step(if technique {
                    player_arte(pressed.then_some(TechniqueId(35)), [0, 80])
                } else {
                    input([0, 80], pressed)
                })?;
                assert!(b.runtime[PLAYER].combo.buffered.is_none());
            }
        } => [b.runtime[PLAYER].sequence(parent).is_none(), b.next_action => next_action];
        {
            b.idle()?;
            let fresh = b.press_attack([0; 2], ActionKey(0))?;
        } => [b.action_definition(fresh) => Some(ActionKey(0))];
    }
}

commands! {
    chained_normal_accepts_technique_after_its_first_pose_and_chains_families(
        b[PLAYER] = shared_fixture(Manual)
    ) {
        strike() -> f => [f.actions.is_empty()];
        {
            b.idle()?;
            b.until_age(1)?;
            b.press_for_link(input([80, 0], true), 15)?;
            let normal = b.swing().0;
        } => [b.swing().1.age => 0];
        {
            for percent in [0, 100] {
                for (attack, arte) in [(true, false), (false, true)] {
                    let mut early = b.clone();
                    early.actors[PLAYER].haste = crate::ActionRate::new(percent, 1);
                    early.step(player_buttons(attack, arte, false, [0; 2]))?;
                    assert!(early.runtime[PLAYER].combo.buffered.is_none());
                }
            }
            let owner = &mut b.actors[PLAYER];
            let entry = owner.position;
            owner.movement.forward = 2.;
            owner.movement.forward_step = 3.;
        } Tick [a] => [a.position => entry, a.movement.forward_step => 3.];
        arte_input(1) [a] => [(a.position[0] - (entry[0] + 2.)).abs() <= 0.001];
        {
            b.until_age(15)?;
            let milestone = crate::TitleMilestone::NormalChain(3);
            for (third, contact, qualified) in [
                (Thrust, false, false), (NormalAttack::Finisher, true, false), (Thrust, true, true),
            ] {
                let mut linked = b.clone();
                linked.runtime[PLAYER].combo.normal_kinds |= 1 << third as u8;
                if contact { linked.confirm_actor_contact(PLAYER); }
                linked.idle()?;
                let titles = &linked.ledger.achievements[PLAYER].title_milestones;
                let earned = titles.iter().any(|&(e, _, manual)| manual && e.reaches(milestone));
                assert_eq!(earned, qualified, "{third:?} contact {contact}");
            }
        } Tick => [b.runtime[PLAYER].sequence(normal).is_none(), b.swing().1.action => ARTE];
        {
            let first = b.swing().0;
            b.until_age(1)?;
            b.press_for_link(player_arte(Some(TechniqueId(35)), [0, 80]), 3)?;
        } [a] => [
            b.runtime[PLAYER].sequence(first).is_none(), b.swing().1.action => ActionKey(8),
            b.technique_uses(PLAYER, TechniqueId(1)) => Some(50),
            b.technique_uses(PLAYER, TechniqueId(35)) => Some(50), a.tp => 36,
        ];
        Tick [a] => [a.tp => 32];
    }
}

fn final_contact(survives: bool, pause: bool) -> Result<Battle> {
    let mut setup = shared_prepared(Auto);
    let mut hit = crate::tests::fixed_hit(5);
    hit.overlimit_pause = pause;
    let mut contact = crate::tests::fixed_melee(hit, 10., 1.);
    Arc::make_mut(&mut contact).attachments = crate::MeleeVolume::Fixed([0., 0., 20.]);
    setup.attack_mut(0).replace_track(crate::PreparedAttack {
        chain_at: Some(15),
        recovery_pose: Some(crate::tests::attack_pose(0, 34, 0.4, 1)),
        recovery: 4,
        events: vec![(15, AttackEvent::Contact(contact))],
        ..attack(15)
    });
    let opponent = &mut setup.actors[SECOND];
    opponent.body.collider = Some(crate::Collider::sphere(1.));
    opponent.hp = if survives { 50 } else { 5 };
    if pause {
        opponent.overlimit = crate::OverLimit::active(100)?;
        setup.resources.actor_setup[SECOND].overlimit_gain = 1;
    }
    setup.finish()
}

scenarios! {
    linked_arte_samples_its_first_input_against_the_selected_track(
        @owned mut setup = shared_prepared(Manual);
        (stop, lucky) in [(0, false), (2, false), (0, true), (2, true)]
    ) {
        {
            use crate::{EntryCondition::*, tests::attack_mut};
            setup.actors[PLAYER].equipment.luck = 800;
            let action = setup.action_mut(ARTE.0);
            let mut alternate = action.clone();
            // Only the selected track accepts the first combo input.
            let condition = if lucky {
                attack_mut(action).chain_at = None;
                Lucky { minimum_uses: 0, luck_divisor: 8u16.try_into()? }
            } else {
                attack_mut(&mut alternate).chain_at = None;
                Airborne
            };
            attack_mut(action).entry = Some(crate::AttackEntry {
                condition, alternate: alternate.track(),
            });
            let mut b = setup.finish()?;
            b.normal()?;
            b.press_for_link(arte_input(1), 15)?;
        } => [b.swing().1.action => ARTE, b.swing().1.age => 0];
        {
            b.actors[PLAYER].hit_stop = stop;
            b.press_for_link(player_arte(Some(TechniqueId(35)), [0, 80]), 3)?;
        } => [b.swing().1.action => ActionKey(8)];
    }

    queued_combo_revalidates_target_and_cost_after_final_contacts(
        b = final_contact(survives, pause)?;
        (affordable, survives, pause, hp) in [
            (false, true, false, 45), (true, true, false, 45),
            (true, false, false, 0), (true, true, true, 48),
        ]
    ) {
        { let parent = b.normal()?; } => [b.queue_technique_target(PLAYER, ARTE, SECOND)?];
        {
            b.actors[PLAYER].tp = if affordable { 40 } else { 0 };
            b.until_age(15)?;
            b.actors[SECOND].position = b.actors[PLAYER].position;
            b.actors[SECOND].position[0] += 20.;
            let frame = b.idle()?;
            assert_cue!(frame.cues, Cue::Hit {
                actor: SECOND, source: crate::ContactSource::Melee { action, .. }, ..
            } if *action == parent);
        } => [
            b.actors[SECOND].hp => hp,
            !pause || (b.is_paused() && frame.clock == crate::BattleClock::Running),
            b.actors[FIRST].available(),
        ];
        {
            let starts = affordable && survives;
            // The outgoing normal recovers only when the link is declined.
            let recovers = frame.model_requests.iter().any(|request| matches!(request,
                crate::ModelRequest::Play {
                    actor: PLAYER, motion: MotionBinding { clip: 34, .. }, ..
                }
            ));
        } => [
            recovers => !starts,
            b.technique_uses(PLAYER, TechniqueId(1)) => Some(if starts { 50 } else { 49 }),
            b.swing().1.action => if starts { ARTE } else { ActionKey(0) },
            b.actors[PLAYER].tp => if affordable { 40 } else { 1 },
        ];
        {
            if starts {
                assert_eq!(b.swing().1.target, SECOND);
                let next = b.idle()?;
                assert_eq!(next.clock.paused(), pause);
                if pause {
                    assert_eq!(next.actions, frame.actions);
                }
                b.until_age(1)?;
                assert_eq!(b.actors[PLAYER].tp, 36);
            } else if !survives {
                assert!(!frame.cues.contains(&Cue::Completed { action: parent }));
            }
        } => [b.pending_technique(PLAYER) => (!starts && survives).then_some(ARTE)];
    }

    martial_follow_up_uses_the_proficiency_of_the_current_use(
        @owned mut setup = shared_prepared(Manual).trained(PLAYER, &[1, 35, 34, 4], &[(1, uses)])?;
        // Late takeoff isolates the opening age. Earlier takeoff straddles the movement update.
        (uses, takeoff, input_at, decision_at, links) in [
            (198, 9, 1, 8, true), (199, 9, 1, 3, true), (198, 5, 5, 8, false),
            (199, 5, 5, 5, true), (199, 5, 6, 6, false),
        ]
    ) {
        {
            let launch = Command::Move { forward: Some(1.5), vertical: Some(24.) };
            setup.attack_mut(ARTE.0).events.extend([
                (0, Command::Braking(0.55).into()),
                (0, AttackEvent::DelayChainBelowProficiency { minimum: 4, ticks: 5 }),
                (takeoff, launch.into()),
            ]);
            let mut b = setup.finish()?;
            let parent = b.martial(ARTE)?;
            let tp = b.actors[PLAYER].tp;
            for age in 1..=decision_at {
                assert_eq!(b.swing().0, parent);
                b.step(player_arte((age == input_at).then_some(TechniqueId(35)), [0, 80]))?;
            }
        } => [
            b.swing().1.action => if links { ActionKey(8) } else { ARTE },
            b.actors[PLAYER].airborne() => !links, b.actors[PLAYER].tp => tp,
        ];
        {
            let decision_x = b.actors[PLAYER].position[0];
            b.idle()?;
            if links && decision_at == takeoff {
                assert_eq!((decision_x, b.actors[PLAYER].position[0]), (1.5, 2.45));
            }
        } => [
            b.actors[PLAYER].tp => if links { tp - 4 } else { tp },
            b.technique_uses(PLAYER, TechniqueId(1)) => Some(uses + 1),
        ];
    }

    only_explicitly_capable_techniques_chain_without_contact(
        @owned mut setup = shared_prepared(Auto); permitted in [false, true]
    ) {
        {
            let row = &mut setup.resources.actor_setup[PLAYER].techniques[3];
            row.capabilities.chains_without_contact = permitted;
            let mut b = setup.finish()?;
            b.martial(ActionKey(10))?;
        } => [b.queue_technique(PLAYER, ActionKey(8))?];
        {
            b.until_age(3)?;
            b.idle()?;
        } => [b.swing().1.action => ActionKey(if permitted { 8 } else { 10 })];
    }
}

fn regal_fixture(mode: Control) -> Battle {
    let mut prepared = shared_prepared(mode);
    let rows = &mut prepared.resources.actor_setup[0].techniques;
    for (row, (catalogue, family)) in rows.iter_mut().zip([
        (176, crate::RegalArteFamily::AntiAir),
        (177, crate::RegalArteFamily::Ground),
        (185, crate::RegalArteFamily::Aerial),
    ]) {
        row.capabilities = TechniqueCapabilities {
            regal_family: Some(family),
            offensive: true,
            target: Enemy,
            ..Default::default()
        };
        row.catalogue = TechniqueId(catalogue);
    }
    prepared = prepared
        .trained(PLAYER, &[176, 177, 185], &[(176, 49), (177, 49), (185, 49)])
        .unwrap();
    prepared.finish().unwrap()
}

commands! {
    requested_chain_bypasses_enabled_but_requires_current_membership_without_payment(
        b = regal_fixture(Auto); learned in [false, true]
    ) {
        {} => [b.queue_technique(PLAYER, ARTE)?];
        {
            b.runtime[PLAYER].repertoire.set_enabled(ARTE, false);
            if !learned {
                b.runtime[PLAYER].repertoire.training.as_mut().unwrap().forget(TechniqueId(176))?;
            }

            let selected = b.queue_pending_technique_chain(PLAYER)?;
        } => [
            selected => Some(learned), b.pending_technique(PLAYER) => Some(ARTE),
            b.actors[0].tp => 40, b.technique_uses(PLAYER, TechniqueId(176)) => Some(49),
        ];
    }
    automatic_arte_does_not_fall_back_to_a_normal(
        b = shared_fixture(Auto); action in [ARTE, ActionKey(10)]
    ) {
        { b.normal()?; } => [b.queue_technique(PLAYER, action)?];
        {
            b.until_age(15)?;
            b.confirm_actor_contact(PLAYER);
        } Tick => [b.swing().1.action => action];
        {
            b.until_age(3)?;
            let old = b.swing().0;

            for action in (7..11).map(ActionKey) {
                b.runtime[PLAYER].repertoire.set_enabled(action, false);
            }
            b.confirm_actor_contact(PLAYER);
        } Tick => [b.runtime[PLAYER].sequence(old).is_some()];
    }
}

fn learning(mut setup: PreparedBattle, seed: u64, current: &[u16]) -> Result<PreparedBattle> {
    let mut table = crate::tests::learning_catalogue(35, &[1, 34]);
    table.rules[1].required_level = 1;
    table.rules[1].learning.technical_successor = Some(crate::tests::arte_key(34));
    table.rules[34].required_level = 1;
    table.rules[34].learning.parent = Some(crate::tests::arte_key(1));
    table.rules[34].learning.parent_uses = 50;
    let learner = table.member(current, &[(1, 49), (34, 49)])?;
    setup.random_seed = seed;
    setup.resources.technique_mut(0, ARTE).catalogue = TechniqueId(1);
    setup.resources.actor_setup[PLAYER].repertoire = crate::learning::Repertoire::new(learner);
    Ok(setup)
}

fn dormant_arte() -> Result<Battle> {
    learning(shared_prepared(Manual), 6, &[34])?.finish()
}

scenarios! {
    adjacent_arte_grades_skip_their_direct_upgrade(
        @owned mut setup = learning(shared_prepared(Manual), 0, &[1, 34])?;
        (from, to, allowed) in [
            (Basic, Advanced, false), (Advanced, Arcane, false),
            (Basic, Arcane, true), (Arcane, Advanced, true),
        ]
    ) {
        {
            let upgrade = ActionKey(9);
            for (action, family) in [(ARTE, from), (upgrade, to)] {
                setup.resources.technique_mut(0, action).capabilities.family = Some(family);
            }
            let mut b = setup.finish()?;
            b.actors[PLAYER].equip_ex([Ex::SuperChain]);
            b.martial(ARTE)?;
        } => [b.chain_descriptor_available(PLAYER, upgrade, b.random, None) => allowed];
    }

    resolved_local_and_assist_commands_reject_dormant_techniques(local = dormant_arte()?) {
        {
            let dormant = TechniqueId(1);
            let before = local.actors[PLAYER].tp;
            local.step(player_arte(Some(dormant), [0; 2]))?;
        } => [local.activity(PLAYER) => Activity::Idle, local.actors[PLAYER].tp => before];
        {
            // A manual issuer cannot queue an unlearned arte for the Auto recipient.
            let mut setup = shared_prepared(Auto);
            let mut issuer = setup.actors[PLAYER].clone();
            issuer.control = Manual;
            issuer.control_slot = ControllerPort::Two;
            issuer.position[0] = -200.;
            setup.actors[SECOND] = issuer;
            setup.resources.actor_setup[SECOND] = setup.resources.actor_setup[PLAYER].clone();
            setup.actors[SECOND].target = Some(FIRST);
            let mut b = learning(setup, 6, &[34])?.finish()?;
            b.consume_assist_input(SECOND, PLAYER, dormant)?;
        } => [
            b.cues.is_empty(), b.pending_technique(PLAYER) => None,
            b.ledger.achievements[SECOND].assist_commands => 0,
        ];
        { b.consume_assist_input(SECOND, PLAYER, TechniqueId(34))?; } => [
            b.cues.contains(&Cue::TechniqueQueued { actor: PLAYER }),
            b.ledger.achievements[SECOND].assist_commands => 1,
        ];
    }

    learning_on_a_link_keeps_the_requested_technique_for_its_flash(
        b = learning(shared_prepared(Manual), 0, &[1])?.finish()?
    ) {
        {
            b.normal()?;
            b.step(arte_input(1))?;
            b.until_age(15)?;
            // The next learning roll succeeds after this fiftieth use.
            b.random = crate::Random::new(17);
            let frame = b.idle()?;
            assert_cue!(frame.cues, Cue::Started {
                actor: PLAYER, definition: Some(ActionKey(9)), ..
            });
        } => [
            b.technique_acquisitions()[0].action => ActionKey(9), frame.cues.contains(&linked(ARTE)),
        ];
    }

    rejected_or_interrupted_normal_chain_does_not_attempt_learning(
        b = dormant_arte()?; interrupt in [false, true]
    ) {
        {
            let old = b.normal()?;
            b.until_age(15)?;
            if interrupt {
                b.actors[0].hit_stop = 2;
                b.step(input([80, 0], true))?;
                b.play(Interrupt(old))?;
                assert!(b.runtime[PLAYER].sequence(old).is_none());
            } else {
                b.actors[0].equipment.normal_combo_limit = 1;
                b.step(input([80, 0], true))?;
                assert_eq!(b.swing().0, old);
            }
        } => [
            b.technique_acquisitions().is_empty(),
            b.technique_uses(PLAYER, TechniqueId(1)) => Some(49), b.actors[0].tp => 40,
        ];
    }
    buffered_normal_chain_starts_once_without_payment(
        b = learning(shared_prepared(Manual), 0, &[1, 34])?.finish()?
    ) {
        {
            let first = b.drive_until(
                17,
                |_, visit| if visit == 0 { strike() } else { BattleInput::default() },
                |_, frame| frame.started_actions(PLAYER).next().is_some(),
            )?;
            let initial: Vec<_> = first.started_actions(PLAYER).collect();
            assert_eq!(initial.len(), 1, "expected one opening attack");
        } => [b.swing().1.action => ActionKey(0)];
        {
            b.until_age(1)?;
            let chained = b.starts_during(PLAYER, [input([80, 0], true).into(), Wait(32)])?;
            assert_eq!(chained.len(), 1, "expected one successor");
        } => [
            b.sequence(&initial[0]).is_none(), b.swing().0 => chained[0].0,
            b.swing().1.action => ActionKey(3), b.swing().1.target => FIRST,
            b.technique_acquisitions().is_empty(),
            b.technique_uses(PLAYER, TechniqueId(1)) => Some(49), b.actors[0].tp => 40,
        ];
    }
}

scenarios! {
    slasher_needs_super_blast_to_link_an_arte_past_the_third_normal(
        @owned mut setup = shortcuts_prepared(Manual);
        (count, super_blast, links) in [
            (3, false, true), (3, true, true), (4, false, false), (4, true, true),
        ]
    ) {
        {
            use NormalAttack::Neutral;
            let profile = &mut setup.resources.actor_setup[PLAYER];
            profile.battle_form = true;
            profile.arte_chain_limit = Some(3);
            let gear = &mut setup.actors[PLAYER].equipment;
            gear.normal_combo_limit = 6;
            gear.ex.set(Ex::SuperBlast, super_blast);
            let mut b = setup.finish()?;
            let normals = [(0, Neutral), (80, Low), (0, Neutral), (80, Low)];
            for (x, kind) in normals.into_iter().take(count) {
                b.press_attack([x, 0], ActionKey(kind as usize))?;
            }
            let before = b.actors[PLAYER].tp;
            b.until_age(15)?;
            let frame = b.step(arte_input(1))?;
        } => [frame.cues.contains(&linked(ARTE)) => links];
        { b.idle()?; } => [b.actors[PLAYER].tp => before - if links { 4 } else { 0 }];
    }

    rising_normal_buffers_a_grounded_press_until_the_airborne_link(
        @owned mut setup = prepared(Manual);
        (enabled, expected) in [(false, AerialSlash), (true, AerialThrust)]
    ) {
        {
            use serde_json::json;
            let mut rule = json!({
                "action":"battle/artes/rising", "reach":[120,0],
                "continuation":{"directions":["aerial-thrust"],"fallback":"aerial-slash"}
            });
            if enabled {
                rule["buffer_aerial_input"] = json!(true);
            }
            let rising = &mut setup.resources.control_mut(0).normals[Rising as usize];
            *rising = NormalControl::bind(&serde_json::from_value(rule)?, rising.action);
            let launch = Command::Move { forward: None, vertical: Some(20.) };
            setup.attack_mut(Rising as usize).events.push((12, launch.into()));
            let mut b = setup.finish()?;
            b.press_attack([0, 80], ActionKey(Rising as usize))?;
        } => [!b.actors[PLAYER].airborne()];
        { b.press_attack([0, -80], ActionKey(expected as usize))?; } =>
            [b.actors[PLAYER].airborne()];
    }

    rising_normal_links_before_touchdown_and_counts_an_interrupted_link_on_landing(
        b = shared_fixture(Manual)
    ) {
        {
            b.press_attack([0, 80], ActionKey(Rising as usize))?;
            b.until_age(15)?;
            let owner = &mut b.actors[0];
            owner.set_vertical_motion(37., -18.);
            owner.movement.airborne_action = true;

            let parent = b.swing().0;
            for (attack, recovery) in [(false, 17), (true, 21)] {
                let mut landing = b.clone();
                landing.actors[0].position[1] = 1.;
                let frame = landing.step(player_buttons(attack, false, false, [0, -80]))?;
                assert_eq!(frame.actors[0].position[1], 0.);
                assert_eq!(landing.action_recovery_remaining(parent), Some(recovery));
                assert!(frame.started_actions(PLAYER).next().is_none());
            }

            b.step(input([0, -80], true))?;
            let (id, successor) = b.swing();
        } => [
            successor.normal => Some(NormalState::Attack(AerialThrust)),
            successor.age => 0,
        ];
        { let entry = b.actors[0].position; } => [entry[1] => 19.];
        { b.idle()?; } => [b.action_age(id) => Some(1), b.actors[0].position => entry];
        { b.idle()?; } =>
            [b.activity(PLAYER) => Activity::Recovering, b.actors[0].position[1] => 0.];
    }
}

scenarios! {
    sky_combo_allows_airborne_normals_to_continue_rising(
        b = shared_fixture(mode);
        (mode, enabled, contact_age, expect_chain) in [
            (Manual, false, 14, false), (Manual, true, 14, true), (Auto, false, 14, false),
            (Auto, true, 14, true), (Auto, true, 16, false),
        ]
    ) {
        {
            for row in &b.prepared.actor_setup[PLAYER].techniques {
                b.runtime[PLAYER].repertoire.set_enabled(row.action, false);
            }
            b.actors[PLAYER].equipment.ex.set(Ex::SkyCombo, enabled);
            let slash = &mut b.rules_mut().control_mut(0).normals[AerialSlash as usize];
            slash.continuation.fallback = Some(AerialThrust);
            b.actors[PLAYER].position[1] = 400.;
            b.start_control_normal(PLAYER, AerialSlash)?;
            let id = b.swing().0;
            b.until_age(contact_age)?;
            b.actors[PLAYER].set_vertical_motion(100., -9.);
            b.confirm_actor_contact(PLAYER);
            b.step(strike())?;
            b.idle()?;
        } => [b.runtime[PLAYER].sequence(id).is_none() => expect_chain];
        {
            if expect_chain {
                let height = b.actors[PLAYER].position[1];
                b.idle()?;
                assert_eq!(b.actors[PLAYER].position[1], height);
                b.idle()?;
                assert!(b.actors[PLAYER].movement.vertical > 0.);
                assert!(b.actors[PLAYER].position[1] > height);
            }
            b.actors[PLAYER].control = Manual;
            if b.activity(PLAYER) != Activity::Idle {
                b.until_activity(PLAYER, Activity::Idle, 200)?;
            }
        } => [b.actors[PLAYER].position[1] => 0.];
        {
            // A fresh grounded attack must not inherit aerial lift.
            b.press_attack([0; 2], ActionKey(0))?;
            b.idle()?;
        } => [b.actors[PLAYER].position[1] => 0.];
    }

    combo_force_retains_more_power_and_flash_protects_the_successor(
        @owned mut powers = Vec::new(); power in [100, 1]
    ) {
        {
            use crate::ProtectionMode;
            for boosted in [false, true] {
                let mut b = shared_fixture(Manual);
                let ex = &mut b.actors[PLAYER].equipment.ex;
                ex.insert(Ex::Flash);
                ex.set(Ex::ComboForce, boosted);
                let id = b.normal()?;
                b.actors[PLAYER].attack_power = power;
                b.step(strike())?;
                assert_eq!(b.actors[PLAYER].attack_power, power);
                assert_eq!(b.actors[PLAYER].reaction.protection.mode, ProtectionMode::None);
                b.until_age(15)?;
                b.idle()?;
                assert!(b.runtime[PLAYER].sequence(id).is_none());
                assert_eq!(b.actors[PLAYER].reaction.protection.mode, ProtectionMode::Armor);
                powers.push(b.actors[PLAYER].attack_power);
            }
        } => [powers[0] > 0, powers[1] > powers[0]];
    }

    counter_combo_trait_allows_the_buffered_attack_to_continue(b = shared_fixture(Manual)) {
        {
            let id = b.normal()?;
            b.actors[0].control_ex_state.counter_active = true;
            b.press_for_link(strike(), 15)?;
        } => [b.runtime[PLAYER].sequence(id).is_some(), b.actors[0].attack_power => 100];
        {
            b.actors[0].equip_ex([Ex::CounterCombo]);
            b.idle()?;
        } => [b.runtime[PLAYER].sequence(id).is_none(), b.actors[0].attack_power < 100];
    }
}

scenarios! {
    landing_carries_only_techniques_still_waiting_for_the_aerial_chain_opening(
        @owned mut p = shared_prepared(Manual);
        (jump_combo, technique, chain_at, successor, tp_cost) in [
            (false, false, 15, None, 0), (true, false, 15, Some(ActionKey(0)), 0),
            (false, true, 15, None, 0), (false, true, 90, Some(ARTE), 4),
        ]
    ) {
        {
            p.attack_mut(5).chain_at = Some(chain_at);
            p.actors[PLAYER].equipment.ex.set(Ex::JumpCombo, jump_combo);
            let mut b = p.finish()?;
            b.drive_until(12, |_, _| input([0, 80], false), |b, _| {
                b.activity(PLAYER) == Activity::Jumping && b.actors[PLAYER].position[1] > 0.1
            })?;
            let tp = b.actors[PLAYER].tp;
            b.drive_until(12, |_, i| input([0; 2], i == 0), |b, frame| {
                frame.started_actions(PLAYER).any(|id| b.action_definition(id) == Some(ActionKey(5)))
            })?;
            // Submit the assigned arte on the last airborne input visit.
            let on_descent = |b: &Battle, _| {
                let a = &b.actors[PLAYER];
                let dy = a.movement.vertical;
                let press = technique && dy < 0. && a.position[1] + dy <= 0.1;
                player_buttons(false, press, false, [0; 2])
            };
            let mut next = vec![];
            let landing = b.drive_until(60, on_descent, |b, f| {
                next.extend(f.started_actions(PLAYER).map(|id| b.action_definition(id).unwrap()));
                f.actors[PLAYER].activity == Activity::Recovering || !next.is_empty()
            })?;
        } => [landing.actors[PLAYER].position[1] <= 0.1];
        {
            let inputs = (0..60).map(|i| input([0; 2], !technique && i == 0));
            let started = b.starts_during(PLAYER, inputs)?;
            next.extend(started.into_iter().map(|(_, key)| key.unwrap()));
        } => [
            next.as_slice() => successor.as_slice(), b.actors[PLAYER].tp => tp - tp_cost,
            technique || jump_combo || b.activity(PLAYER) == Activity::Idle,
        ];
    }
    elemental_combo_checks_the_executed_family_and_repeated_attack(
        @owned mut p = shared_prepared(Manual);
        (form, family, ability_plus) in [
            (false, Advanced, false), (false, Basic, true), (true, Advanced, false), (true, Basic, true),
        ]
    ) {
        {
            let ice = crate::Element::Ice;
            let equipment = &mut p.actors[PLAYER].equipment;
            equipment.base_element = Some(ice);
            equipment.ex.set(Ex::AbilityPlus, ability_plus);
            let setup = &mut p.resources.actor_setup[PLAYER];
            setup.battle_form = form;
            setup.techniques[0].capabilities.family = Some(family);
            setup.techniques[1].capabilities.family = Some(Basic);
            setup.techniques[1].element = Some(ice);
            let base = setup.techniques[0];
            let variant = setup.techniques[1];
            let rules = [(base.catalogue, ice, variant.catalogue, 1)];
            let mut b = p.with_elemental_variants(rules)?.finish()?;
            let old = b.martial(base.action)?;
        } => [b.swing().1.action => variant.action];
        {
            let tp = b.actors[PLAYER].tp;
            b.press_for_link(arte_input(1), 3)?;
        } => [
            b.runtime[PLAYER].sequence(old).is_some(), b.actors[PLAYER].tp => tp,
            b.technique_uses(PLAYER, base.catalogue) => Some(50),
            b.technique_uses(PLAYER, variant.catalogue) => Some(50),
        ];
        // Removing the element makes the same shortcut a different, legal follow-up.
        { b.actors[PLAYER].equipment.base_element = None; }
            => [b.chain_technique_available(PLAYER, base.action, None)];
    }
}

#[test]
fn committed_family_chains_obey_ability_plus_and_super_chain() -> Result<()> {
    let mut p = shared_prepared(Manual);
    let techniques = &mut p.resources.actor_setup[PLAYER].techniques;
    techniques[1].capabilities.family = Some(Basic);
    techniques[3].capabilities.family = Some(Advanced);
    let battle = p.finish()?;
    for (actions, ability_plus, super_chain, last_allowed) in [
        (&[7, 7][..], true, false, false),
        (&[7, 8], false, false, false),
        (&[7, 8], true, false, true),
        (&[7, 8, 7], true, false, false),
        (&[9, 10], false, false, false),
        (&[9, 10, 7], false, true, true),
    ] {
        let mut b = battle.clone();
        let ex = &mut b.actors[PLAYER].equipment.ex;
        ex.set(Ex::AbilityPlus, ability_plus);
        ex.set(Ex::SuperChain, super_chain);
        b.martial(ActionKey(actions[0]))?;
        for (index, &key) in actions.iter().enumerate().skip(1) {
            let old = b.swing().0;
            let tp = b.actors[PLAYER].tp;
            let id = b
                .learned_technique(PLAYER, ActionKey(key))
                .unwrap()
                .catalogue;
            b.press_for_link(player_arte(Some(id), [0; 2]), 3)?;
            let allowed = index + 1 < actions.len() || last_allowed;
            assert_eq!(
                b.runtime[PLAYER].sequence(old).is_none(),
                allowed,
                "{actions:?}"
            );
            assert_eq!(b.actors[PLAYER].tp, tp);
            if allowed {
                b.until_age(1)?;
                assert_eq!(b.actors[PLAYER].tp, tp - 4);
            }
        }
    }
    Ok(())
}
