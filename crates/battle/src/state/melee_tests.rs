use super::*;
use crate::{
    ActionDefinition, Armor, AttackEvent as Event, ContactSource, HitRule, HitShape, NormalAttack,
    Power, PreparedAttack,
    Side::{Enemy, Party},
    tests::{
        action_request, actor, actor_with_collider, assert_cue, assign_action, attack, cast,
        cast_mut, count_cues, cue_values, fixed_melee, hit, prepare_actors, prepared_action,
        scenario::Step::{Pause, Start, Tick, Wait},
    },
};
use resonance_content::observe;

const OWNER: ActorId = ActorId(0);
const TARGET: ActorId = ActorId(1);
const ATTACK: ActionKey = ActionKey(0);

fn strike() -> HitRule {
    HitRule {
        power: Power::Fixed(5),
        ..hit()
    }
}

fn contact(at: u16, duration: u16, hit: HitRule) -> (u16, Event) {
    (at, Event::strike(fixed_melee(hit, 30., 30.), duration))
}

fn candidate(
    actors: impl IntoIterator<Item = impl Into<Actor>>,
    end: u16,
    events: impl Into<Vec<(u16, Event)>>,
) -> PreparedBattle {
    let actors = actors.into_iter().map(|actor| {
        let mut actor = actor.into();
        actor.body.collider = Some(crate::Collider::sphere(1.));
        actor
    });
    prepared_action(actors, ActionDefinition::timeline(end, 0, events))
}

fn duel(response: ActionKey) -> BattleInput {
    BattleInput {
        actions: vec![
            OWNER.request(ATTACK, TARGET),
            TARGET.request(response, OWNER),
        ],
        ..Default::default()
    }
}

fn start_blend(battle: &mut Battle) -> Result<ActionId> {
    let id = battle.play(Start(0, 0, 1))?.first_start(OWNER);
    battle.sequence_mut(&id).unwrap().begin_pose_blend(3);
    Ok(id)
}

#[test]
fn contact_recovery_respects_success_capacity_and_small_hits() -> Result<()> {
    use crate::{Affinity, ProtectionMode};
    for (case, arte, tp, expected) in [
        ("hit", false, 0, 1),
        ("hit", false, 39, 40),
        ("hit", false, 40, 40),
        ("hit", true, 0, 0),
        ("armor", false, 0, 1),
        ("avoid", false, 0, 0),
        ("absorb", false, 0, 0),
        ("immune", false, 0, 0),
        ("guard", false, 0, 0),
        ("break", false, 0, 1),
        ("lethal", false, 0, 1),
    ] {
        let mut owner = actor(Party);
        owner.tp = tp;

        let mut target = actor_with_collider(Enemy, 1.);
        target.facing_direction = [0., 0., -1.];
        target.heading = 180.;
        let mut rule = HitRule { arte, ..strike() };
        match case {
            "armor" => target.reaction.armor.threshold = 1,
            "avoid" => {
                target.side = Party;
                owner.side = Enemy;
                target.reaction.protection.mode = ProtectionMode::Recovery;
            }
            "absorb" => target.equipment.affinities[0] = Affinity::Absorb,
            "immune" => target.equipment.affinities[0] = Affinity::Immune,
            "guard" | "break" => {
                target.guard.active = true;
                target.guard.break_pressure = 10;
                rule.breaks_guard = case == "break";
            }
            "lethal" => target.hp = 1,
            _ => {}
        }
        let mut battle = prepare_actors([owner, target], 1).finish()?;
        let cues = battle.resolve_test_melee(OWNER, ActionId(1), rule, 30.)?;
        assert_cue!(cues, Cue::Hit { .. });
        assert_eq!(battle.actors[0].tp, expected, "{case} arte={arte} tp={tp}");
    }
    for (kind, percent, hp, tp) in [
        (crate::RecoveryKind::Hp, 10, 51, 0),
        (crate::RecoveryKind::Tp, 3, 50, 1),
    ] {
        let mut owner = actor(Party);
        owner.tp = 0;
        owner.position = [10., 0., 0.];
        owner.body.center_offset = [0., 15., 0.];
        let label_position = owner.condition_label_origin();
        let drain = Event::Drain {
            kind,
            percent,
            ex_bonus: 0,
        };
        let hit = HitRule {
            arte: true,
            ..strike()
        };
        let mut battle =
            candidate([owner, actor(Enemy)], 6, [contact(1, 1, hit), (3, drain)]).finish()?;
        let mut cues = battle.record([Start(0, 0, 1), Wait(8)])?;
        cues.retain(|cue| matches!(cue, Cue::ConditionLabel { .. } | Cue::EffectNotice { .. }));
        assert_eq!(
            cues,
            [Cue::ConditionLabel {
                actor: ActorId(0),
                position: label_position,
                kind: crate::conditions::ConditionLabel::Drain(kind),
            }]
        );
        observe!(battle.actors[1].hp => 45, (battle.actors[0].hp, battle.actors[0].tp) => (hp, tp));
    }
    Ok(())
}

#[derive(Debug, Clone, Copy)]
enum Counter {
    Attack { interrupted: bool },
    Spell { threshold: Option<u8>, spent: u8 },
}

fn armor_case(counter: Counter, protected: u16) -> Result<()> {
    use Counter::*;
    let mut enemy = actor_with_collider(Enemy, 1.);
    let mut hit = HitRule {
        armor_damage: 1,
        ..strike()
    };
    let (strikes, response, ticks) = match counter {
        Attack { interrupted } => {
            enemy.reaction.armor.base = 1;
            let attack = |events| {
                ActionDefinition::attack(
                    PreparedAttack {
                        events,
                        recovery: 2,
                        ..attack(40)
                    },
                    0,
                )
            };
            let strikes = if interrupted {
                [2, 5, 8].map(|at| contact(at, 1, hit)).into()
            } else {
                vec![]
            };
            (
                attack(strikes),
                attack(vec![(0, Event::Armor(2)), contact(30, 1, hit)]),
                100,
            )
        }
        Spell { threshold, spent } => {
            enemy.reaction.armor = Armor {
                base: 6,
                threshold: 6,
                received: spent,
            };
            enemy.guard.auto_disabled = true;
            hit.hitstun = 30;
            let events = (0..=protected)
                .map(|i| contact(2 + i * 5, 1, hit))
                .collect::<Vec<_>>();
            let mut spell = cast(300, 0);
            cast_mut(&mut spell).armor = threshold;
            (ActionDefinition::timeline(80, 0, events), spell, 200)
        }
    };
    let base = enemy.reaction.armor.base;
    let mut prepared = prepared_action([actor_with_collider(Party, 1.), enemy], strikes);
    let response = prepared.bind_action(TARGET, response);
    let mut battle = prepared.finish()?;
    let first = battle.step(duel(response))?;
    let action = first.first_start(TARGET);
    let breaking = !matches!(counter, Attack { interrupted: false });
    if matches!(counter, Attack { .. }) {
        assert_eq!(battle.actors[TARGET].reaction.armor.threshold, 2);
    }
    let (mut hits, mut cancelled) = (0, false);
    for _ in 0..ticks {
        let frame = battle.idle()?;
        for result in frame.hits_on(TARGET) {
            hits += 1;
            assert_eq!(
                result.protection == crate::HitProtection::Armored,
                hits <= protected
            );
            if matches!(counter, Attack { .. }) {
                assert_eq!(result.hp_change, -5);
            }
        }
        if frame.cues.contains(&Cue::Interrupted { action }) {
            assert_eq!(hits, protected + 1);
            cancelled = true;
        }
        if matches!(counter, Spell { .. }) {
            assert_cue!(not frame.cues, Cue::Released { action:id, .. } if *id == action);
        } else if !breaking && battle.activity(TARGET) == Activity::Recovering {
            assert_eq!(battle.actors[TARGET].reaction.armor.threshold, 0);
        }
    }
    assert_eq!(cancelled, breaking, "{counter:?}, protected {protected}");
    observe!(format_args!("{counter:?}, protected {protected}");
        hits => if breaking { protected + 1 } else { 0 };
        battle.actors[TARGET].reaction.armor => Armor { base, threshold: base, received: 0 };
    );
    if matches!(counter, Attack { .. }) {
        observe!(format_args!("{counter:?}, protected {protected}");
            battle.actors[OWNER].hp => if breaking { 50 } else { 45 };
            battle.actors[TARGET].hp => if breaking { 35 } else { 50 };
            battle.activity(TARGET) => Activity::Idle;
        );
    }
    Ok(())
}

#[test]
fn native_armor_survives_two_hits_then_cancels_later_work_and_clears_on_recovery() -> Result<()> {
    for interrupted in [false, true] {
        armor_case(Counter::Attack { interrupted }, 2)?;
    }
    Ok(())
}

#[test]
fn spell_row_armor_exposes_the_correct_contact_and_restores_idle_armor() -> Result<()> {
    for (threshold, spent, protected) in [
        (Some(0), 0, 0),
        (Some(4), 0, 4),
        (Some(5), 0, 5),
        (Some(4), 3, 4),
        (None, 3, 3),
    ] {
        armor_case(Counter::Spell { threshold, spent }, protected)?;
    }
    Ok(())
}

#[test]
fn contact_enters_hurt_and_cancels_pending_attack_events() -> Result<()> {
    let hit = HitRule {
        hitstun: 2,
        ..strike()
    };
    let pass = resonance_content::battle_action::Command::PassThrough {
        enabled: true,
        duration: 0,
    };
    let sound = Event::sound(Some(crate::Sound::Stream(1)));
    let mut prepared = candidate(
        [Party, Enemy],
        20,
        [
            (0, pass.into()),
            contact(1, 1, hit),
            contact(3, 1, hit),
            (3, sound),
        ],
    );
    assign_action(&mut prepared, 1, ATTACK);
    let mut battle = prepared.finish()?;
    battle.step(duel(ATTACK))?;
    assert!(battle.bypasses_body_collision(ActorId(1)));
    battle.actors[1].hit_stop = 3;
    let frame = battle.idle()?;
    observe!("interrupted attack";
        recipients(&frame.cues) => [ActorId(1)];
        frame.cues.contains(&Cue::Interrupted { action: ActionId(2) });
        frame.actors[1].activity => Activity::Hurt;
        !battle.bypasses_body_collision(ActorId(1));
        frame.actors[1].hit_stop => 0;
        frame.actors[1].reaction.combo_hits => 1;
        frame.actors[1].reaction.combo_damage => 5;
        frame.actors[1].hp => 45;
        frame.actors[1].movement.braking => 0.275;
        battle.sequence(&ActionId(2)).is_none();
    );
    battle.trace(std::iter::repeat_n((Tick, (50, 0)), 6), |_, frame| {
        (
            frame.actors[OWNER].hp,
            count_cues!(frame.cues, Cue::Sound { actor: TARGET, .. }),
        )
    })?;
    observe!(battle.actors[1].hp => 40, battle.activity(ActorId(1)) => Activity::Idle);
    Ok(())
}

fn recipients(cues: &[Cue]) -> Vec<ActorId> {
    cue_values!(cues, Cue::Hit {source: ContactSource::Melee {..}, actor,..} => *actor).collect()
}

#[test]
fn mystic_combo_needs_a_contact_tick_after_the_blend() -> anyhow::Result<()> {
    for (duration, rearm, pending) in [(3, true, false), (4, true, true), (4, false, false)] {
        let mut prepared = candidate([Party, Enemy], 6, [contact(1, duration, strike())]);
        prepared.attack_mut(0).rearm_on_blend = rearm;
        let mut battle = prepared.finish()?;
        let caps = &mut battle.prepared.actor_setup[0].techniques[0].capabilities;
        caps.family = Some(crate::ArteFamily::Finisher);
        caps.requires_overlimit = true;
        battle.actors[0].overlimit = crate::OverLimit::active(100)?;
        start_blend(&mut battle)?;
        observe!(format_args!("{duration} ticks, rearm {rearm}");
            recipients(&battle.idle()?.cues) => [ActorId(1)];
            battle.pending_mystic_combo(ActorId(1), &Default::default()).is_some() => pending;
        );
    }
    Ok(())
}

#[test]
fn attack_controls_blend_rehits_for_both_party_members_and_forms() -> anyhow::Result<()> {
    for (form, rearm) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut shot = crate::ProjectileDefinition::default();
        shot.motion.origin = crate::ProjectileOrigin::ContactFloor;
        let events = [contact(1, 5, strike()), (5, Event::projectile(shot.into()))];
        let mut prepared = candidate([Party, Enemy], 6, events);
        prepared.resources.actor_setup[0].battle_form = form;
        prepared.attack_mut(0).rearm_on_blend = rearm;
        let mut battle = prepared.finish()?;
        let id = start_blend(&mut battle)?;
        let cues = battle.record([Wait(7)])?;
        let hits = recipients(&cues).len();
        let shots = count_cues!(cues,Cue::ProjectileStarted {action,..} if *action==id);
        assert_eq!(hits, if rearm { 2 } else { 1 }, "form={form}");
        assert_eq!(shots, 1, "form={form}, rearm={rearm}");
    }
    Ok(())
}

#[test]
fn melee_windows_expire_and_rearm_without_repeating_targets() -> Result<()> {
    let distant = actor(Enemy).at([1000., 0., 0.]);
    let window = |at, trail| {
        let mut hit = fixed_melee(strike(), 30., 30.);
        let melee = Arc::make_mut(&mut hit);
        melee.trail = trail;
        melee.attachments = crate::MeleeVolume::BodyCenter;
        melee.shape = HitShape::Sphere;
        (at, Event::strike(hit, 2))
    };
    let events = [window(1, None), window(4, Some(crate::WeaponSlot(0)))];
    let mut battle = candidate([actor(Party), actor(Enemy), distant], 6, events).finish()?;
    let targets = |_: &Battle, frame: &BattleFrame| recipients(&frame.cues);
    battle.trace([(Start(0, 0, 1), vec![]), (Tick, vec![TARGET])], targets)?;
    let id = battle.snapshot().actions[0].0;
    let age = battle.action_age(id);
    battle.trace([(Pause, vec![])], targets)?;
    observe!(battle.action_age(id) => age, recipients(&battle.idle()?.cues).is_empty());
    // The first window lasted two updates. A late entrant must wait for the next one.
    battle.actors[2].position = [10., 0., 0.];
    assert!(recipients(&battle.idle()?.cues).is_empty());
    // One contact can hit one actor per update. The renewed window admits
    // each victim once across its two updates.
    for expected in [ActorId(1), ActorId(2)] {
        let frame = battle.idle()?;
        assert_eq!(recipients(&frame.cues), [expected]);
        let duration = cue_values!(frame.cues,Cue::WeaponTrail{
            actor: OWNER, slot: crate::WeaponSlot(0), duration,..} => duration.after_countdown())
        .next()
        .expect("active contact samples its ribbon");
        assert_eq!([0, 8].map(|remaining| duration.apply(remaining)), [1, 8]);
    }
    let frame = battle.idle()?;
    assert!(recipients(&frame.cues).is_empty());
    assert_cue!(not frame.cues, Cue::WeaponTrail { .. });
    assert_eq!((battle.actors[1].hp, battle.actors[2].hp), (40, 45));
    // Compressed action ticks resolve independently, so a second window cannot be lost.
    for (percent, expected_hits) in [(0, 1), (100, 2)] {
        let mut prepared = candidate([Party, Enemy], 6, [0, 1].map(|at| contact(at, 1, strike())));
        prepared.actors[0].haste = crate::ActionRate::new(percent, 10);
        prepared.actors[0].conditions.apply_stat_condition(
            crate::conditions::Condition::AttackUp,
            10,
            10,
            false,
        );
        let mut battle = prepared.finish()?;
        let frame = battle.play(Start(0, 0, 1))?;
        observe!(format_args!("haste {percent}%");
            recipients(&frame.cues).len() => expected_hits;
            battle.actors[0].haste.remaining() => 9;
            battle.actors[0].conditions.remaining(crate::conditions::Condition::AttackUp) =>
                Some(9);
        );
        battle.apply_cure(ActorId(0), crate::conditions::Cure::All, &mut vec![]);
        assert_eq!(battle.actors[0].haste.remaining(), 0);
    }
    Ok(())
}

#[test]
fn combo_commits_after_final_contacts_and_loses_to_interruption() -> Result<()> {
    let mut final_damage = Vec::new();
    for (chain, incoming) in [(false, false), (true, false), (true, true)] {
        let mut owner = actor(Party);
        owner.control = crate::Control::Manual;
        owner.equipment.stats.slash = 100;
        owner.movement.turning_disabled = true;
        let mut prepared = prepare_actors([owner, actor(Enemy), actor(Enemy)], 1);
        for actor in &mut prepared.actors {
            actor.body.collider = Some(crate::Collider::sphere(1.));
            actor.hp = 2000;
            actor.equipment.max_hp = 2000;
        }
        let hit = HitRule {
            power: Power::Normal,
            ..strike()
        };
        let mut next = attack(0);
        next.recovery = 1;
        let mut controls = prepared.controls(5., next.clone());
        Arc::make_mut(&mut controls).turn_ticks = 1;
        let successor = controls.normals[NormalAttack::Thrust as usize].action;
        *prepared.attack_mut(0) = PreparedAttack {
            events: vec![contact(1, 3, hit)],
            recovery: 2,
            chain_at: Some(3),
            ..attack(3)
        };
        next.events = vec![contact(0, 1, strike())];
        let counter = prepared
            .resources
            .actions
            .insert(ActionDefinition::attack(next, 0));
        if incoming {
            assign_action(&mut prepared, 2, counter);
        }
        prepared.actors[0].equipment.normal_combo_limit = 2;
        prepared.resources.actor_setup[0].control = Some(controls);
        let mut battle = prepared.finish()?;
        battle.actors[2].position = [1000., 0., 0.];

        let attack = crate::ControlInput {
            attack: crate::tests::button(true),
            stick: [0, -80],
            ..crate::ControlInput::neutral(OWNER)
        };
        let id = battle.play(Start(0, 0, 1))?.first_start(OWNER);
        battle.idle_until(30, |battle, _| battle.action_age(id) == Some(3))?;
        let first_hp = battle.actors[1].hp;
        assert!(first_hp < 2000);
        battle.actors[2].position = [0.; 3];

        let mut input = BattleInput::default();
        if chain {
            input.controllers.push(attack);
        }
        if incoming {
            input.actions.push(action_request(2, counter, 0));
        }
        let frame = battle.step(input)?;
        assert_eq!(
            battle.actors[1].hp, first_hp,
            "the final update must remember previously struck targets"
        );
        final_damage.push(2000 - battle.actors[2].hp);
        let successors = frame
            .started_actions(ActorId(0))
            .filter(|action| battle.action_definition(*action) == Some(successor))
            .count();
        assert_eq!(successors, usize::from(chain && !incoming));
        if incoming {
            assert_eq!(battle.activity(ActorId(0)), Activity::Hurt);
        }
        assert_cue!(not battle.record([Wait(8)])?, Cue::Started { actor: OWNER, .. });
    }
    assert!(final_damage[0] > 0);
    assert_eq!(
        final_damage,
        vec![final_damage[0]; 3],
        "the final contact uses the retiring action's power"
    );
    Ok(())
}

#[test]
fn queued_strikes_keep_prior_hits_and_survive_the_owners_defeat() -> Result<()> {
    for prior_hit in [false, true] {
        let mut actors = vec![actor(Party), actor(Enemy)];
        for actor in &mut actors {
            actor.hp = 5;
        }
        if prior_hit {
            actors[0].position[0] = 1000.;
            actors.push(actor(Party));
        }
        let hit = contact(0, if prior_hit { 2 } else { 1 }, strike());
        let mut prepared = candidate(actors, 0, [hit]);
        assign_action(&mut prepared, 1, ATTACK);
        let mut battle = prepared.finish()?;
        let frame = if prior_hit {
            assert_eq!(recipients(&battle.play(Start(1, 0, 0))?.cues), [ActorId(2)]);
            battle.actors[0].position = [0.; 3];
            battle.play(Start(0, 0, 1))?
        } else {
            battle.step(duel(ATTACK))?
        };
        assert_eq!(recipients(&frame.cues), [ActorId(1), ActorId(0)]);
        assert_eq!((frame.actors[0].hp, frame.actors[1].hp), (0, 0));
        if prior_hit {
            assert_eq!(
                frame.actors[2].hp, 45,
                "defeat cannot rearm an already submitted strike"
            );
        }
        observe!(frame.outcome.is_none(), frame.recognized_result => None);
        let frame = battle.idle()?;
        assert_eq!(
            frame.recognized_result,
            Some(if prior_hit {
                BattleResult::Victory
            } else {
                BattleResult::Defeat
            })
        );
    }
    Ok(())
}

#[test]
fn projectile_can_clash_with_an_already_submitted_melee_origin_without_consuming_it() -> Result<()>
{
    let mut battle = candidate([Party, Enemy], 2, [contact(0, 1, strike())]).finish()?;
    let mut projectile = crate::tests::contact_projectile(true, true);
    projectile.clamp_ground = false;
    let contact = projectile.contact.as_mut().unwrap();
    contact.hit = strike();
    contact.hit.cooldown = 1;
    contact.radius = 30.;
    contact.height = 30.;
    contact.shape = HitShape::Box;
    crate::tests::fire(&mut battle, projectile, 9, 1, [0.; 3])?;
    battle.idle()?;
    let frame = battle.play(Start(0, 0, 1))?;
    assert_eq!(recipients(&frame.cues), [ActorId(1)]);
    assert_cue!(
        frame.cues,
        Cue::ProjectileClashed {
            other: ContactSource::Melee {
                actor: OWNER,
                action: ActionId(1)
            },
            ..
        }
    );
    observe!(frame.projectiles[0].disarmed, frame.actors[0].hp => 50);
    Ok(())
}
