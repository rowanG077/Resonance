use super::*;
use crate::conditions::{Condition, Conditions};
use crate::{
    Activity, Actor,
    damage::damage_result,
    tests::{actor, actor_with_collider, assert_cue, prepare_actors},
};

fn battle(actors: Vec<Actor>) -> Battle {
    prepare_actors(actors, 1).finish().unwrap()
}

#[track_caller]
fn assert_one_skill_label(cues: &[Cue]) {
    let labels = cues
        .iter()
        .filter(|cue| matches!(cue, Cue::ExSkillLabel { .. }));
    assert_eq!(labels.count(), 1, "{cues:?}");
}

fn finish_hurt(battle: &mut Battle, actor: ActorId) -> Result<Vec<Cue>> {
    let mut cues = vec![];
    battle.idle_until(60, |state, frame| {
        cues.extend_from_slice(&frame.cues);
        state.actor_command_ready(actor)
    })?;
    Ok(cues)
}

fn rule() -> crate::HitRule {
    let mut hit = crate::tests::hit();
    hit.arte = true;
    hit.power = crate::Power::Fixed(7);
    hit.guard.enabled = false;
    hit
}

#[test]
fn melee_contact_counts_once_and_applies_retaliation_only_to_survivors() -> Result<()> {
    for (initial, hp) in [(7_u8, 50), (u8::MAX, 50), (7, 1)] {
        let owner = actor(Side::Party);

        let mut victim = actor_with_collider(Side::Enemy, 2.);
        victim.reaction.contributor_hits = vec![initial];
        victim.hp = hp;
        victim.equipment.luck = u16::MAX;
        victim.equipment.reaction_ex.aid_revenge = true;
        victim.equipment.reaction_ex.reflect_damage = true;
        let mut battle = battle(vec![owner, victim]);
        let cues = battle.resolve_test_melee(ActorId(0), crate::ActionId(1), rule(), 20.)?;
        assert_eq!(
            battle.actors[1].reaction.contributor_hits[0],
            initial.saturating_add(1)
        );
        if hp == 1 {
            assert_eq!(battle.activity(ActorId(1)), Activity::Defeated);
            assert_eq!(battle.actors[0].hp, 50);
            assert_cue!(not cues, Cue::ExSkillLabel { .. });
        } else {
            assert_eq!(battle.actors[1].reaction.combo_hits, 1);
            assert_eq!(battle.actors[1].hp, hp - 7 + 20);
            assert_eq!(battle.actors[0].hp, 43);
        }
        assert_eq!(
            cues.iter().filter(|c| matches!(c, Cue::Hit { .. })).count(),
            1
        );
    }
    Ok(())
}

#[test]
fn reflection_uses_actual_damage_and_never_defeats_or_revives_the_attacker() -> Result<()> {
    for (hp, received, expected) in [
        (0, 20, 0),
        (1, 20, 1),
        (10, 20, 1),
        (100_000, 20, 99_980),
        (100_000, 65_535, 34_465),
    ] {
        let mut attacker = actor(Side::Enemy);
        attacker.hp = hp;
        attacker.equipment.max_hp = 100_000;
        if hp == 0 {
            attacker.availability = crate::ActorAvailability::Dead;
        }
        let mut defender = actor(Side::Party);
        defender.equipment.reaction_ex.reflect_damage = true;
        defender.equipment.luck = u16::MAX;
        let mut battle = battle(vec![attacker, defender]);
        let mut result = damage_result(65_535);
        result.hp_change = -received;
        let mut cues = vec![];
        battle.contact_retaliation(ActorId(0), ActorId(1), result, &mut cues)?;
        assert_eq!(battle.actors[0].hp, expected);
        if expected == hp {
            assert!(cues.is_empty());
            assert_ne!(battle.activity(ActorId(0)), Activity::Hurt);
        } else {
            assert!(cues.contains(&Cue::IncidentalDamage {
                actor: ActorId(0),
                amount: hp - expected
            }));
            assert_eq!(battle.activity(ActorId(0)), Activity::Hurt);
        }
    }
    Ok(())
}

#[test]
fn retaliation_heals_immediately_and_its_projectile_survives_interruption() -> Result<()> {
    let mut defender = actor(Side::Party);
    defender.equipment.luck = u16::MAX;
    defender.equipment.reaction_ex = ContactEx {
        hammer_revenge: true,
        aid_revenge: true,
        reflect_damage: true,
        ..Default::default()
    };
    defender.attack_power = 185;
    defender.tp = 7;
    let mut attacker = actor_with_collider(Side::Enemy, 2.);
    attacker.position = [90., 0., 0.];
    // Gameplay needs no effect bank or actor-specific projectile definition.
    let mut battle = battle(vec![attacker, defender, actor(Side::Enemy)]);
    battle.runtime[1].target = ActorId(2);
    let mut cues = vec![];
    battle.contact_retaliation(ActorId(0), ActorId(1), damage_result(10), &mut cues)?;
    assert_eq!(battle.actors[0].hp, 40);
    assert_eq!(battle.activity(ActorId(0)), Activity::Hurt);
    assert_eq!(battle.actors[1].hp, 70);
    assert_eq!(battle.actors[1].tp, 7);
    assert_cue!(
        cues,
        Cue::Recovered {
            actor: ActorId(1),
            applied: 20,
            ..
        }
    );
    assert_cue!(cues, Cue::HammerRevenge { projectile } if battle.projectiles.contains_key(projectile));
    battle.begin_hurt(ActorId(1), 3, &mut cues);
    let frame = battle.idle()?;
    assert_eq!(frame.projectiles.len(), 1);
    let projectile = battle.projectiles.values().next().unwrap();
    assert_eq!(projectile.frame.owner, ActorId(1));
    assert_eq!(projectile.frame.target, ActorId(0));
    assert_eq!(projectile.attack_power, 185);
    let id = projectile.frame.id;
    assert!(projectile.frame.position[1] > battle.actors[0].effect_origin()[1]);
    let mut contacts = vec![];
    for _ in 0..40 {
        for cue in battle.idle()?.cues {
            if let Cue::Hit { source, actor, .. } = cue
                && source == crate::ContactSource::Projectile(id)
            {
                contacts.push(actor);
            }
        }
    }
    assert_eq!(contacts, [ActorId(0)]);
    assert!(battle.projectiles.is_empty());
    assert!(battle.actors[0].hp < 40);
    assert_eq!(battle.actors[1].hp, 70);
    Ok(())
}

#[test]
fn hurt_exit_recovers_attributed_vitals_and_clears_contributions() -> Result<()> {
    let mut party = actor(Side::Party);
    party.set_test_vitals((50, 1000), (0, 1000));
    party.equipment.recovery.boost = true;
    party.equipment.recovery.lucky = true; // Lucky does not alter combo recovery.
    party.equipment.reaction_ex.combo_hp = true;
    party.equipment.reaction_ex.combo_tp = true;
    let mut victim = actor(Side::Enemy);
    victim.tp = 0;
    victim.equipment.max_tp = 1000;
    victim.equipment.reaction_ex.damage_tp = true;
    victim.reaction.combo_damage = 333;
    victim.reaction.combo_hits = 10;
    victim.reaction.contributor_hits = vec![10]; // The boost raises HP recovery from 5% to 6%.
    let mut battle = battle(vec![party, victim]);
    battle.set_diagnostics(resonance_content::diagnostics::Diagnostics::new(false));

    battle.begin_hurt(ActorId(1), 1, &mut vec![]);
    let check_recovery = |battle: &Battle| {
        assert_eq!(battle.actors[0].vitals(), (110, 50));
        assert_eq!(battle.actors[1].tp, 9);
    };
    let cues = finish_hurt(&mut battle, ActorId(1))?;
    check_recovery(&battle);
    assert_eq!(
        battle.actors[1].reaction.contributor_hits,
        vec![0; battle.actors.len()]
    );
    assert_eq!(battle.activity(ActorId(1)), Activity::Idle);
    let mut labels: Vec<_> = cues
        .iter()
        .filter_map(|cue| match cue {
            Cue::ExSkillLabel { actor, .. } => Some(*actor),
            _ => None,
        })
        .collect();
    labels.sort();
    assert_eq!(labels, [ActorId(0), ActorId(1)]);
    let repeated = battle.idle()?;
    assert_cue!(not repeated.cues, Cue::Recovered { .. } | Cue::ExSkillLabel { .. });
    check_recovery(&battle);
    assert!(!battle.is_diagnostic());

    Ok(())
}

#[test]
fn knockdown_initialization_applies_follow_up_and_down_tp_once() -> Result<()> {
    let mut party = actor(Side::Party);
    party.reaction.combo_hits = 120;
    party.equipment.reaction_ex.follow_up = true;
    party.equipment.reaction_ex.down_tp = true;
    party.equipment.luck = u16::MAX;
    party.tp = 0;
    party.equipment.max_tp = 19; // A 5% recovery rounds up to one TP.
    let mut battle = battle(vec![party, actor(Side::Enemy)]);
    let mut cues = vec![];
    for _ in 0..2 {
        battle.initialize_knockdown_window(0, &mut cues);
        assert_eq!(battle.actors[0].reaction.stagger.window, 6);
        assert_eq!(battle.actors[0].tp, 1);
    }
    assert_one_skill_label(&cues);
    Ok(())
}

#[test]
fn held_hurt_defers_recovery_then_large_tp_recovery_caps_at_capacity() -> Result<()> {
    let mut victim = actor(Side::Enemy);
    victim.equipment.reaction_ex.damage_tp = true;
    victim.reaction.combo_damage = 2_000_000;
    victim.tp = 6000;
    victim.equipment.max_tp = 7000;
    let mut battle = battle(vec![actor(Side::Party), victim]);
    battle.begin_hurt(ActorId(1), 1, &mut vec![]);
    battle.actors[1].hit_stop = 1;
    let cues = battle.idle()?.cues;
    assert_eq!(battle.actors[1].tp, 6000);
    assert!(cues.is_empty());
    let cues = finish_hurt(&mut battle, ActorId(1))?;
    assert_eq!(battle.actors[1].tp, battle.actors[1].equipment.max_tp);
    assert_eq!(battle.activity(ActorId(1)), Activity::Idle);
    assert_eq!(
        cues.iter()
            .filter(|cue| matches!(cue, Cue::Recovered { .. }))
            .count(),
        1
    );
    let repeated = battle.idle()?;
    assert_cue!(not repeated.cues, Cue::Recovered { .. } | Cue::ExSkillLabel { .. });
    Ok(())
}

#[test]
fn combo_recovery_preserves_weak_above_cap_skips_defeated_and_has_minimum_one() -> Result<()> {
    let mut party = actor(Side::Party);
    party.set_test_vitals((700, 1000), (0, 19));
    party.conditions = Conditions::from_base(Condition::Weak.into());
    party.equipment.reaction_ex.combo_hp = true;
    party.equipment.reaction_ex.combo_tp = true;
    let mut dead = party.clone();
    dead.hp = 0;
    dead.availability = crate::ActorAvailability::Dead;
    let mut enemy = actor(Side::Enemy);
    enemy.reaction.contributor_hits = vec![2, 254];
    let mut battle = battle(vec![party, dead, enemy]);
    let mut cues = vec![];
    battle.finish_combo_recovery(ActorId(2), &mut cues);
    assert_eq!(battle.actors[0].vitals(), (700, 1));
    assert_eq!(battle.actors[1].vitals(), (0, 0));
    assert!(
        cues.contains(&Cue::recovered(
            ActorId(0),
            RecoveryKind::Hp,
            (10, 0),
            false
        )),
        "{cues:?}"
    );
    assert_one_skill_label(&cues);
    Ok(())
}
