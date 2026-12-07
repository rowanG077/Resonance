use super::*;
use crate::Side::{Enemy, Party};
use crate::conditions::{Condition, Conditions};
use crate::tests::scenario::Step::Wait;
use crate::{
    Activity, Actor,
    damage::damage_result,
    tests::{actor, actor_with_collider, assert_cue, count_cues, cue_values, prepare_actors},
};
use resonance_content::observe;
use resonance_content::scenarios;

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
    actor.equipment.reaction_ex.reflect_damage = true;
    actor
}

fn contributor(hp: i32, max_tp: u16) -> Actor {
    let mut party = actor(Party);
    party.set_test_vitals((hp, 1000), (0, max_tp));
    party.equipment.reaction_ex.combo_hp = true;
    party.equipment.reaction_ex.combo_tp = true;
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
            victim.reaction.contributor_hits = vec![initial];
            victim.hp = hp;
            victim.equipment.reaction_ex.aid_revenge = true;
            let mut b = battle([actor(Party), victim]);
            let mut rule = crate::tests::hit();
            rule.arte = true;
            rule.power = crate::Power::Fixed(7);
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
            b.actors[1].reaction.contributor_hits[0] => initial.saturating_add(1),
            b.actors[0].hp => if hp == 1 { 50 } else { 43 },
            count_cues!(cues, Cue::Hit { .. }) => 1,
        ];
    }
}

scenarios! {
    setup {
        let defender = reflecting(actor(Party));
        let mut cues = vec![];
    }

    reflection_uses_actual_damage_and_never_defeats_or_revives_the_attacker(
        (hp, received, expected) in [
            (0, 20, 0), (1, 20, 1), (10, 20, 1),
            (100_000, 20, 99_980), (100_000, 65_535, 34_465),
        ]
    ) {
        let mut attacker = actor(Enemy);
        attacker.hp = hp;
        attacker.equipment.max_hp = 100_000;
        if hp == 0 {
            attacker.availability = crate::ActorAvailability::Dead;
        }
        let mut b = battle([attacker, defender]);
        let mut hit = damage_result(65_535);
        hit.hp_change = -received;
        b.contact_retaliation(OWNER, VICTIM, hit, &mut cues)?;
        if expected == hp {
            assert!(cues.is_empty());
        } else {
            let reflected = Cue::IncidentalDamage { actor: OWNER, amount: hp - expected };
            assert!(cues.contains(&reflected));
        }
    } => [b.actors[0].hp => expected, b.activity(OWNER) == Activity::Hurt => hp != expected];

    retaliation_heals_immediately_and_its_projectile_survives_interruption {
        let mut defender = defender;
        defender.equipment.reaction_ex.hammer_revenge = true;
        defender.equipment.reaction_ex.aid_revenge = true;
        defender.attack_power = 185;
        defender.tp = 7;
        let attacker = actor_with_collider(Enemy, 2.).at([90., 0., 0.]);
        // Gameplay needs no effect bank or actor-specific projectile definition.
        let mut b = battle([attacker, defender, actor(Enemy)]);
        b.runtime[1].target = ActorId(2);
        b.contact_retaliation(OWNER, VICTIM, damage_result(10), &mut cues)?;
        assert_eq!(b.actors[0].hp, 40);
        assert_eq!(b.activity(OWNER), Activity::Hurt);
        assert_eq!(b.actors[1].vitals(), (70, 7));
        assert_cue!(cues, Cue::Recovered { actor: VICTIM, applied: 20, .. });
        assert_cue!(cues, Cue::HammerRevenge { projectile }
            if b.projectiles.contains_key(projectile));
        b.begin_hurt(VICTIM, 3, &mut cues);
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
    party.equipment.recovery.boost = true;
    party.equipment.recovery.lucky = true; // Lucky does not alter combo recovery.
    let mut victim = actor(Enemy);
    victim.tp = 0;
    victim.equipment.max_tp = 1000;
    victim.equipment.reaction_ex.damage_tp = true;
    victim.reaction.combo_damage = 333;
    victim.reaction.combo_hits = 10;
    victim.reaction.contributor_hits = vec![10]; // The boost raises HP recovery from 5% to 6%.
    let mut battle = battle([party, victim]);
    battle.set_diagnostics(resonance_content::diagnostics::Diagnostics::new(false));

    battle.begin_hurt(ActorId(1), 1, &mut vec![]);
    let cues = finish_hurt(&mut battle, |b| {
        observe!(
            b.actors[0].vitals() => (110, 50),
            b.actors[1].tp => 9,
            b.actors[1].reaction.contributor_hits => vec![0; b.actors.len()],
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
    party.equipment.reaction_ex.follow_up = true;
    party.equipment.reaction_ex.down_tp = true;
    party.equipment.luck = u16::MAX;
    party.tp = 0;
    party.equipment.max_tp = 19; // A 5% recovery rounds up to one TP.
    let mut battle = battle([party, actor(Enemy)]);
    let mut cues = vec![];
    for _ in 0..2 {
        battle.initialize_knockdown_window(ActorId(0), &mut cues);
        observe!(battle.actors[0].reaction.stagger.window => 6, battle.actors[0].tp => 1);
    }
    assert_eq!(count_cues!(cues, Cue::ExSkillLabel { .. }), 1, "{cues:?}");
    Ok(())
}

#[test]
fn held_hurt_defers_recovery_then_large_tp_recovery_caps_at_capacity() -> Result<()> {
    let mut victim = actor(Enemy);
    victim.equipment.reaction_ex.damage_tp = true;
    victim.reaction.combo_damage = 2_000_000;
    victim.tp = 6000;
    victim.equipment.max_tp = 7000;
    let mut battle = battle([actor(Party), victim]);
    battle.begin_hurt(ActorId(1), 1, &mut vec![]);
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
    dead.hp = 0;
    dead.availability = crate::ActorAvailability::Dead;
    let mut enemy = actor(Enemy);
    enemy.reaction.contributor_hits = vec![2, 254];
    let mut battle = battle([party, dead, enemy]);
    let mut cues = vec![];
    battle.finish_combo_recovery(ActorId(2), &mut cues);
    observe!(battle.actors[0].vitals() => (700, 1), battle.actors[1].vitals() => (0, 0));
    let recovery = Cue::recovered(OWNER, RecoveryKind::Hp, (10, 0), false);
    assert!(cues.contains(&recovery), "{cues:?}");
    assert_eq!(count_cues!(cues, Cue::ExSkillLabel { .. }), 1, "{cues:?}");
    Ok(())
}
