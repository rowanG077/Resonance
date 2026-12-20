use super::*;
use crate::Side::{Enemy, Party};
use crate::damage::damage_result;
use crate::tests::prelude::*;

fn battle(actors: impl IntoIterator<Item = Actor>) -> Battle {
    prepare_actors(actors, 1).finish().unwrap()
}

/// Recovery belongs to the transition out of hurt. Check both the vitals
/// and the absence of another award when idle resumes.
fn finish_hurt(battle: &mut Battle, check: impl Fn(&Battle)) -> Result<Vec<Cue>> {
    let mut cues = vec![];
    battle.idle_until(60, |state, frame| {
        cues.extend_from_slice(&frame.cues);
        state.actor_command_ready(VICTIM)
    })?;
    assert_eq!(battle.activity(VICTIM), Activity::Idle);
    check(battle);
    let repeated = battle.idle()?;
    assert_cue!(not repeated.cues, Cue::Recovered { .. } | Cue::ExSkillLabel { .. });
    check(battle);
    Ok(cues)
}

fn reflecting(mut actor: Actor) -> Actor {
    actor.equipment.luck = u16::MAX;
    actor.equip_ex([Ex::ReflectDamage]);
    actor
}

fn contributor(hp: i32, max_tp: u16) -> Actor {
    let mut party = actor(Party);
    party.set_test_vitals((hp, 1000), (0, max_tp));
    party.equip_ex([Ex::ComboHp, Ex::ComboTp]);
    party
}

const OWNER: ActorId = ActorId(0);
const VICTIM: ActorId = ActorId(1);

scenarios! {
    melee_contact_counts_once_and_applies_retaliation_only_to_survivors(
        @owned mut victim = reflecting(actor_with_collider(Enemy, 2.));
        (initial, hp) in [(7_u8, 50), (u8::MAX, 50), (7, 1)]
    ) {
        {
            victim.hp = hp;
            victim.equip_ex([Ex::AidRevenge]);
            let mut b = battle([actor(Party), victim]);
            b.contributor_hits_mut(VICTIM)[0] = initial;
            let mut rule = crate::tests::fixed_hit(7);
            rule.arte = true;
            rule.bypass_guard = true;
            let cues = b.resolve_test_melee(OWNER, crate::ActionId(1), rule, 20.)?;
            if hp == 1 {
                assert_eq!(b.activity(VICTIM), Activity::Defeated);
                assert_cue!(not cues, Cue::ExSkillLabel { .. });
            } else {
                assert_eq!(b.actors[1].reaction.combo_hits, 1);
                assert_eq!(b.actors[1].hp, hp - 7 + 20);
            }
        } => [
            b.contributor_hits(VICTIM)[0] => initial.saturating_add(1),
            b.actors[0].hp => if hp == 1 { 50 } else { 43 },
            count_cues!(cues, Cue::Hit { .. }) => 1,
        ];
    }
}

scenarios! {
    setup {
        let defender = reflecting(actor(Party));
    }

    reflection_uses_actual_damage_and_never_defeats_or_revives_the_attacker(
        (hp, received, expected) in [
            (0, 20, 0), (1, 20, 1), (10, 20, 1),
            (100_000, 20, 99_980), (100_000, 65_535, 34_465),
        ]
    ) {
        let mut attacker = actor(Enemy);
        attacker.set_test_hp(hp, 100_000);
        if hp == 0 {
            attacker.availability = crate::ActorAvailability::Dead;
        }
        let mut b = battle([attacker, defender]);
        let mut hit = damage_result(65_535);
        hit.hp_change = -received;
        b.contact_retaliation(OWNER, VICTIM, hit)?;
        if expected == hp {
            assert!(b.cues.is_empty());
        } else {
            let reflected = Cue::IncidentalDamage { actor: OWNER, amount: hp - expected };
            assert!(b.cues.contains(&reflected));
        }
    } => [b.actors[0].hp => expected, b.activity(OWNER) == Activity::Hurt => hp != expected];

    retaliation_heals_immediately_and_its_projectile_survives_interruption {
        let mut defender = defender;
        defender.equip_ex([Ex::HammerRevenge, Ex::AidRevenge]);
        defender.attack_power = 185;
        defender.tp = 7;
        let attacker = actor_with_collider(Enemy, 2.).at([90., 0., 0.]);
        // Gameplay needs no effect bank or actor-specific projectile definition.
        let mut b = battle([attacker, defender, actor(Enemy)]);
        b.actors[1].target = Some(ActorId(2));
        b.contact_retaliation(OWNER, VICTIM, damage_result(10))?;
        assert_eq!(b.actors[0].hp, 40);
        assert_eq!(b.activity(OWNER), Activity::Hurt);
        assert_eq!(b.actors[1].vitals(), (70, 7));
        assert_cue!(b.cues, Cue::Recovered { actor: VICTIM, applied: 20, .. });
        assert_cue!(b.cues, Cue::HammerRevenge { projectile }
            if b.projectiles.contains_key(projectile));
        b.begin_hurt(VICTIM, 3);
        assert_eq!(b.idle()?.projectiles.len(), 1);
        let shot = b.projectiles.values().next().unwrap();
        assert_eq!(shot.frame.owner, VICTIM);
        assert_eq!(shot.frame.target, OWNER);
        assert_eq!(shot.attack_power, 185);
        let id = shot.frame.id;
        assert!(shot.frame.position[1] > b.actors[0].effect_origin()[1]);
        let cues = b.record([Wait(40)])?;
        let contacts: Vec<_> = cue_values!(cues, Cue::Hit { source, actor, .. }
            if *source == crate::ContactSource::Projectile(id) => *actor).collect();
    } => [
        contacts => [OWNER], b.projectiles.is_empty(),
        b.actors[0].hp < 40, b.actors[1].hp => 70,
    ];
}

#[test]
fn hurt_exit_recovers_attributed_vitals_and_clears_contributions() -> Result<()> {
    let mut party = contributor(50, 1000);
    party.equip_ex([Ex::Boost, Ex::LuckyRecovery]); // Lucky does not alter combo recovery.
    let mut victim = actor(Enemy);
    victim.set_test_tp(0, 1000);
    victim.equip_ex([Ex::DamageTp]);
    victim.reaction.combo_damage = 333;
    victim.reaction.combo_hits = 10;
    let mut battle = battle([party, victim]);
    battle.contributor_hits_mut(VICTIM)[0] = 10; // Boost HP recovery from 5% to 6%.
    battle.set_diagnostics(resonance_content::diagnostics::Diagnostics::new(false));

    battle.begin_hurt(ActorId(1), 1);
    let cues = finish_hurt(&mut battle, |b| {
        observe!(
            b.actors[0].vitals() => (110, 50),
            b.actors[1].tp => 9,
            b.contributor_hits(VICTIM) => vec![0; b.actors.len()],
        );
    })?;
    let mut labels: Vec<_> = cue_values!(cues, Cue::ExSkillLabel { actor, .. } => *actor).collect();
    labels.sort();
    observe!(labels => [ActorId(0), ActorId(1)], !battle.is_diagnostic());

    Ok(())
}

#[test]
fn knockdown_initialization_applies_follow_up_and_down_tp_once() -> Result<()> {
    let mut party = actor(Party);
    party.reaction.combo_hits = 120;
    party.equip_ex([Ex::FollowUp, Ex::DownTp]);
    party.equipment.luck = u16::MAX;
    party.tp = 0;
    party.equipment.max_tp = 19; // A 5% recovery rounds up to one TP.
    let mut battle = battle([party, actor(Enemy)]);
    for _ in 0..2 {
        battle.initialize_knockdown_window(ActorId(0));
        observe!(battle.actors[0].reaction.stagger.window => 6, battle.actors[0].tp => 1);
    }
    assert_eq!(
        count_cues!(battle.cues, Cue::ExSkillLabel { .. }),
        1,
        "{:?}",
        battle.cues
    );
    Ok(())
}

#[test]
fn held_hurt_defers_recovery_then_large_tp_recovery_caps_at_capacity() -> Result<()> {
    let mut victim = actor(Enemy).with_ex([Ex::DamageTp]);
    victim.reaction.combo_damage = 2_000_000;
    victim.set_test_tp(6000, 7000);
    let mut battle = battle([actor(Party), victim]);
    battle.begin_hurt(ActorId(1), 1);
    battle.actors[1].hit_stop = 1;
    let cues = battle.idle()?.cues;
    observe!(battle.actors[1].tp => 6000, cues.is_empty());
    let cues = finish_hurt(&mut battle, |b| {
        assert_eq!(b.actors[1].tp, b.actors[1].equipment.max_tp);
    })?;
    assert_eq!(count_cues!(cues, Cue::Recovered { .. }), 1);
    Ok(())
}

#[test]
fn combo_recovery_preserves_weak_above_cap_skips_defeated_and_has_minimum_one() -> Result<()> {
    let mut party = contributor(700, 19);
    party.conditions = Conditions::from_base(Condition::Weak.into());
    let mut dead = party.clone();
    dead.mark_dead();
    let mut battle = battle([party, dead, actor(Enemy)]);
    battle.contributor_hits_mut(ActorId(2))[..2].copy_from_slice(&[2, 254]);
    battle.finish_combo_recovery(ActorId(2));
    observe!(battle.actors[0].vitals() => (700, 1), battle.actors[1].vitals() => (0, 0));
    let recovery = Cue::recovered(OWNER, RecoveryKind::Hp, (10, 0), false);
    assert!(battle.cues.contains(&recovery), "{:?}", battle.cues);
    assert_eq!(
        count_cues!(battle.cues, Cue::ExSkillLabel { .. }),
        1,
        "{:?}",
        battle.cues
    );
    Ok(())
}
