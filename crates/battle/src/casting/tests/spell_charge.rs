//! Stored-spell casting, interruption, and release.
use super::*;
use SpellSlot::{Primary, Secondary};

pub(super) fn charged(mode: Control, duration: u16) -> Battle {
    charged_prepared(mode, duration).finish().unwrap()
}

pub(super) fn charged_prepared(mode: Control, duration: u16) -> PreparedBattle {
    let mut prepared = delay::controlled_prepared(mode, duration, CASTER_TP);
    *prepared.attack_mut(NORMAL.0) = crate::PreparedAttack {
        recovery: 5,
        ..tests::attack(0)
    };
    let cast = casting_definition(&mut prepared);
    cast.threat = Some(crate::CastingThreat {
        offensive: true,
        element: None,
    });
    prepared.resources.actor_setup[0].spell_charge = Some(crate::SpellChargeDefinition {
        automatic: true,
        enabled: true,
    });
    prepared.trained(CASTER, &[66], &[(66, 49)]).unwrap()
}

fn attack(actor: ActorId, pressed: bool) -> BattleInput {
    let mut input = ControlInput::neutral(actor);
    input.attack.held = true;
    input.attack.pressed = pressed;
    input.technique.held = true;
    BattleInput::from(input)
}

pub(super) fn enter_recovery(battle: &mut Battle) -> BattleFrame {
    battle.idle().unwrap();
    let frame = battle.play(Start(0, NORMAL.0, 1)).unwrap();
    assert_eq!(frame.actors[0].activity, Recovering);
    frame
}
fn prime(battle: &mut Battle) {
    battle.play(BEGIN).unwrap();
    battle.step(attack(CASTER, false)).unwrap();
}

pub(super) fn store(battle: &mut Battle) -> BattleFrame {
    prime(battle);
    let frame = battle.step(attack(CASTER, true)).unwrap();
    assert_eq!(battle.actors[0].stored_spell, Some(CAST));
    frame
}

#[test]
fn automatic_storage_requires_enabled_policy_and_an_offensive_spell() {
    for (automatic, offensive) in [(false, true), (true, false), (true, true)] {
        let mut prepared = charged_prepared(Auto, 0);
        let setup = &mut prepared.resources.actor_setup[0];
        setup.spell_charge.as_mut().unwrap().automatic = automatic;
        let cast = casting_definition(&mut prepared);
        cast.threat.as_mut().unwrap().offensive = offensive;
        prepared.technique_learning_members.clear();
        let mut battle = prepared.finish().unwrap();
        let mut expected = battle.random;
        for _ in 0..8 {
            let store = automatic && offensive && expected.next_u16() & 1 != 0;
            assert_eq!(battle.store_cast_requested(CASTER, CAST).unwrap(), store);
        }
    }
}

#[test]
fn storing_requires_a_fresh_own_attack_and_commits_payment_and_use_once() {
    for mode in [Manual, SemiAuto] {
        let mut battle = charged(mode, 0);
        prime(&mut battle);
        assert_eq!(battle.actors[0].stored_spell, None);
        let mut other = attack(ActorId(2), true);
        other.controllers.push(attack(CASTER, false).controllers[0]);
        battle.step(other).unwrap();
        assert_eq!(battle.actors[0].stored_spell, None);
        let tp = battle.actors[0].tp;
        let frame = battle.step(attack(CASTER, true)).unwrap();
        assert_eq!(frame.actors[0].stored_spell, Some(CAST));
        assert_eq!(battle.actors[0].stored_spell, Some(CAST));
        assert_cast_use(&battle, tp - 7, 50);

        assert_eq!(frame.release_count(), 0);
    }
}

#[test]
fn finisher_replacement_releases_despite_hold_and_storage_input() -> Result<()> {
    let mut prepared = charged_prepared(Manual, 1);
    prepared.actors[0].overlimit = OverLimit::active(1000)?;
    let setup = &mut prepared.resources.actor_setup[0];
    add_finisher(setup, 49, CastReplacementTrigger::SpendOverlimit);
    let mut battle = prepared.finish()?;
    prime(&mut battle);
    let frame = battle.step(attack(CASTER, true))?;
    assert!(frame.release_count() > 0);
    assert_eq!(battle.actors[0].stored_spell, None);
    assert!(!battle.actors[0].overlimit.is_active());
    Ok(())
}

fn learnable_charge() -> Battle {
    let mut prepared = charged_prepared(Manual, 0);
    casting_definition(&mut prepared).recovery = 3;
    let mut learned = prepared.resources.actions.entries[0].as_ref().clone();

    learned.tp_cost = 9;
    let cast = cast_mut(&mut learned);
    let spell = Arc::make_mut(&mut cast.release);
    spell.projectiles.truncate(2);
    spell.duration = spell.projectiles.last().unwrap().at;
    prepared.resources.actions.entries.push(Arc::new(learned));
    prepared.resources.actor_setup[0]
        .techniques
        .push(casting_technique(LEARNED, 67));
    let mut data = tests::learning_catalogue(68, &[66, 67]);
    for definition in &mut data.rules[66..] {
        definition.capabilities.spell = true;
        definition.required_level = 1;
        definition.action_range = 100.;
    }
    data.rules[66].learning.technical_successor = Some(tests::arte_key(67));
    data.rules[67].learning.parent = Some(tests::arte_key(66));
    data.rules[67].learning.parent_uses = 50;
    let learner = data.member(CASTER, &[66], &[(66, 49)]).unwrap();
    prepared
        .with_technique_learning_members(vec![learner])
        .unwrap()
        .finish()
        .unwrap()
}

fn released_shots(battle: &Battle, frame: &BattleFrame) -> Vec<usize> {
    frame
        .cues
        .iter()
        .filter_map(|cue| match cue {
            Cue::Released { action, .. } => {
                Some(battle.volleys[action].definition.projectiles.len())
            }
            _ => None,
        })
        .collect()
}

#[test]
fn external_acquisition_during_chant_keeps_the_selected_spell() -> Result<()> {
    for stored in [false, true] {
        let mut battle = learnable_charge();
        battle.actors[0].tp = 7;
        prime(&mut battle);
        battle.record_technique_acquisition(CASTER, TechniqueId(67))?;
        let step = if stored {
            Input(attack(CASTER, true))
        } else {
            Tick
        };
        let mut frame = battle.play(step)?;
        if stored {
            assert_eq!(battle.actors[0].stored_spell, Some(CAST));
            frame = enter_recovery(&mut battle);
            assert_eq!(battle.actors[0].stored_spell, None);
        }
        assert_eq!(released_shots(&battle, &frame), [3]);
        assert_cast_use(&battle, 0, 50);
        assert_eq!(battle.technique_acquisitions().len(), 1);
        let acquired = &battle.technique_acquisitions()[0];
        assert_eq!(acquired.catalogue, TechniqueId(67));
        step_idle(&mut battle, 32)?;
        let next = || action_input(CASTER, LEARNED, TARGET);
        let rejected = battle.step(next())?;
        assert!(rejected.cues.contains(&UNAFFORDABLE));
        battle.actors[0].tp = 9;
        battle.step(next()).unwrap();
        let mut released = Vec::new();
        for _ in 0..6 {
            let frame = battle.idle().unwrap();
            released.extend(released_shots(&battle, &frame));
        }
        assert_eq!(released, [2]);
        assert_eq!(battle.actors[0].tp, 0);
        assert_eq!(battle.technique_uses(CASTER, TechniqueId(67)), Some(1));
        assert_eq!(battle.technique_acquisitions().len(), 1);
    }
    Ok(())
}

#[test]
fn storing_rechecks_tp_before_counting_or_learning() {
    let mut battle = learnable_charge();
    prime(&mut battle);
    battle.actors[0].tp = 6;
    battle.actors[0].equipment.casting.lucky_magic = true;
    battle.actors[0].equipment.luck = 999;
    let frame = battle.step(attack(CASTER, true)).unwrap();
    assert_eq!(battle.actors[0].stored_spell, None);
    assert_cast_use(&battle, 6, 49);
    assert!(battle.technique_acquisitions().is_empty());
    assert!(frame.cues.contains(&UNAFFORDABLE));
}

#[test]
fn lucky_storage_waives_payment_but_counts_the_use_once() {
    let mut battle = charged(Manual, 0);
    battle.actors[0].equipment.casting.lucky_magic = true;
    battle.actors[0].equipment.luck = 999;
    let tp = battle.actors[0].tp;
    store(&mut battle);
    assert_cast_use(&battle, tp, 50);
    enter_recovery(&mut battle);
    assert_eq!(battle.actors[0].stored_spell, None);
    assert_cast_use(&battle, tp, 50);
}

#[test]
fn stored_release_uses_current_target_without_another_payment() {
    let mut prepared = charged_prepared(Manual, 0);
    prepared
        .resources
        .technique_mut(0, CAST)
        .capabilities
        .requires_overlimit = true;
    prepared.actors[0].overlimit = OverLimit::active(100).unwrap();
    prepared.actors[2].side = Side::Enemy;
    prepared.actors[2].control = Control::Enemy;
    prepared.resources.actor_setup[2] = crate::ActorSetup::default();
    let mut battle = prepared.finish().unwrap();
    store(&mut battle);
    assert!(!battle.actors[0].overlimit.is_active());
    battle.actors[0].tp = 0;
    battle.runtime[0].target = ActorId(2);
    let frame = enter_recovery(&mut battle);
    assert_eq!(battle.actors[0].stored_spell, None);
    assert_cast_use(&battle, 0, 50);
    assert_cue!(frame.cues, Cue::Released { slot: Primary, .. });
    assert_eq!(battle.volleys.values().next().unwrap().target, ActorId(2));
}

#[test]
fn occupied_primary_preserves_stored_charge_and_live_action_state() -> Result<()> {
    let mut battle = charged(Manual, 0);
    store(&mut battle);
    assert!(battle.dispatch_spell(CASTER, CAST, Primary, None, &mut vec![])?);
    battle.actors[0].casting_state.power_percent = 147;
    let tp = battle.actors[0].tp;
    let uses = battle.technique_uses(CASTER, BASE_TECHNIQUE);
    for (stored, power) in [(Some(CAST), 147), (None, 100)] {
        let mut cues = vec![];
        if stored.is_none() {
            battle.volleys.clear();
        }
        battle.discharge_stored_spell(ActionId(900), CASTER, &mut cues)?;
        assert_eq!(battle.actors[0].stored_spell, stored);
        assert_eq!(battle.actors[0].casting_state.power_percent, power);
        assert_eq!(battle.actors[0].tp, tp);
        assert_eq!(battle.technique_uses(CASTER, BASE_TECHNIQUE), uses);
        if stored.is_some() {
            assert!(cues.is_empty());
        } else {
            let releases = cues
                .iter()
                .filter(|cue| matches!(cue, Cue::Released { .. }));
            assert_eq!(releases.count(), 1);
        }
    }
    Ok(())
}

#[test]
fn storage_survives_interruption_death_and_revival() -> Result<()> {
    let mut battle = charged(Manual, 0);
    store(&mut battle);
    battle.actors[0].hp = 0;
    battle.enter_death(CASTER, &mut vec![]);
    assert_eq!(battle.actors[0].stored_spell, Some(CAST));
    tests::revive(&mut battle, CASTER, 50, &mut vec![])?;
    assert_eq!(battle.actors[0].stored_spell, Some(CAST));
    battle.discharge_stored_spell(ActionId(900), CASTER, &mut vec![])?;
    assert_eq!(battle.actors[0].stored_spell, None);
    Ok(())
}

fn revenge() -> (Battle, ControlInput) {
    let mut prepared = charged_prepared(Manual, 0);
    prepared.actors[0].equipment.spell_revenge = true;
    let caps = &mut prepared.resources.technique_mut(0, CAST).capabilities;
    caps.family = Some(crate::ArteFamily::Basic);
    caps.spell = true;
    caps.target = TechniqueTarget::Ally;
    let mut battle = prepared.finish().unwrap();
    battle.begin_hurt(CASTER, 15, &mut vec![]);
    battle.actors[0].reaction.recoil.kind = crate::RecoilKind::Down;
    let mut input = ControlInput::neutral(CASTER);
    input.assigned_arte = Some(BASE_TECHNIQUE);
    (battle, input)
}

#[test]
fn spell_revenge_checks_activation_before_using_the_counter() -> Result<()> {
    let (mut battle, input) = revenge();
    let actor = input.actor;
    let caps = &mut battle.prepared.actor_setup[0].techniques[0].capabilities;
    caps.hp_below_percent = Some(50);
    caps.requires_overlimit = true;
    let tp = battle.actors[0].tp;
    let mut cues = vec![];
    for (active, hp) in [(false, 49), (true, 50)] {
        if active {
            battle.actors[0].overlimit = OverLimit::active(100)?;
        }
        battle.actors[0].hp = hp;
        battle.try_spell_revenge(actor, &[input], &mut cues)?;
        assert!(cues.is_empty());
        assert!(!battle.actors[0].reaction.spell_revenge_used);
    }
    battle.actors[0].hp = 49;
    battle.try_spell_revenge(actor, &[input], &mut cues)?;
    assert!(battle.spell_active(actor, Secondary));
    assert!(battle.actors[0].reaction.spell_revenge_used);
    assert!(!battle.actors[0].overlimit.is_active());
    assert_cast_use(&battle, tp, 49);
    Ok(())
}

#[test]
fn counter_release_has_an_independent_slot_and_commits_only_after_admission() -> Result<()> {
    let (mut battle, input) = revenge();
    let actor = input.actor;
    assert!(battle.dispatch_spell(actor, CAST, Primary, None, &mut vec![])?);
    let tp = battle.actors[0].tp;
    let mut cues = vec![];
    battle.try_spell_revenge(actor, &[input], &mut cues)?;
    assert!(battle.spell_active(actor, Primary));
    assert!(battle.spell_active(actor, Secondary));
    assert!(battle.actors[0].reaction.spell_revenge_used);
    assert_cast_use(&battle, tp, 49);
    battle.actors[0].reaction.spell_revenge_used = false;
    battle.actors[0].casting_state.power_percent = 145;
    cues.clear();
    battle.try_spell_revenge(actor, &[input], &mut cues)?;
    assert!(!battle.actors[0].reaction.spell_revenge_used);
    assert_eq!(battle.actors[0].casting_state.power_percent, 145);
    assert!(cues.is_empty());
    battle.interrupt_actor(actor, &mut cues);
    assert!(battle.spell_active(actor, Secondary));
    Ok(())
}
