//! Stored-spell casting, interruption, and release.
use super::*;
use crate::{SpellSlot, TechniqueId};

pub(super) fn charged(mode: Control, duration: u16) -> Battle {
    charged_prepared(mode, duration).finish().unwrap()
}

pub(super) fn charged_prepared(mode: Control, duration: u16) -> PreparedBattle {
    let mut prepared = delay::controlled_prepared(mode, duration, CASTER_TP);
    let normal = &mut prepared.resources.actions.entries[NORMAL.0];
    *crate::tests::attack_mut(Arc::make_mut(normal)) = crate::PreparedAttack {
        recovery: 5,
        ..crate::tests::attack(0)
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
    with_training(prepared, &[66], &[(66, 49)]).unwrap()
}

fn attack(actor: ActorId, pressed: bool) -> BattleInput {
    let mut input = crate::ControlInput::neutral(actor);
    input.attack.held = true;
    input.attack.pressed = pressed;
    input.technique.held = true;
    BattleInput::from(input)
}

pub(super) fn enter_recovery(battle: &mut Battle) -> crate::BattleFrame {
    battle.step(BattleInput::default()).unwrap();
    let frame = battle
        .step(action_input(ActorId(0), NORMAL, ActorId(1)))
        .unwrap();
    assert_eq!(frame.actors[0].activity, crate::Activity::Recovering);
    frame
}

pub(super) fn store(battle: &mut Battle) -> crate::BattleFrame {
    battle.step(request()).unwrap();
    battle.step(attack(ActorId(0), false)).unwrap();
    let frame = battle.step(attack(ActorId(0), true)).unwrap();
    assert_eq!(battle.actors[0].stored_spell, Some(CAST));
    frame
}

#[test]
fn automatic_storage_requires_enabled_policy_and_an_offensive_spell() {
    for (automatic, offensive) in [(false, true), (true, false), (true, true)] {
        let mut prepared = charged_prepared(Control::Auto, 0);
        prepared.resources.actor_setup[0]
            .spell_charge
            .as_mut()
            .unwrap()
            .automatic = automatic;
        casting_definition(&mut prepared)
            .threat
            .as_mut()
            .unwrap()
            .offensive = offensive;
        prepared.technique_learning_members.clear();
        let mut battle = prepared.finish().unwrap();
        let mut expected = battle.random;
        for _ in 0..8 {
            let store = automatic && offensive && expected.next_u16() & 1 != 0;
            assert_eq!(
                battle.store_cast_requested(ActorId(0), CAST).unwrap(),
                store
            );
        }
    }
}

#[test]
fn storing_requires_a_fresh_own_attack_and_commits_payment_and_use_once() {
    for mode in [Control::Manual, Control::SemiAuto] {
        {
            let mut battle = charged(mode, 0);
            battle.step(request()).unwrap();
            battle.step(attack(ActorId(0), false)).unwrap();
            assert_eq!(battle.actors[0].stored_spell, None);
            let mut other = attack(ActorId(2), true);
            other
                .controllers
                .push(attack(ActorId(0), false).controllers[0]);
            battle.step(other).unwrap();
            assert_eq!(battle.actors[0].stored_spell, None);
            let tp = battle.actors[0].tp;
            let frame = battle.step(attack(ActorId(0), true)).unwrap();
            assert_eq!(frame.actors[0].stored_spell, Some(CAST));
            assert_eq!(battle.actors[0].stored_spell, Some(CAST));
            assert_eq!(battle.actors[0].tp, tp - 7);
            assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(66)), Some(50));

            assert!(
                !frame
                    .cues
                    .iter()
                    .any(|cue| matches!(cue, Cue::Released { .. }))
            );
        }
    }
}

#[test]
fn finisher_replacement_releases_despite_hold_and_storage_input() -> Result<()> {
    let mut prepared = charged_prepared(Control::Manual, 1);
    prepared.actors[0].overlimit = crate::OverLimit::active(1000)?;
    let setup = &mut prepared.resources.actor_setup[0];
    add_finisher(setup, 49, CastReplacementTrigger::SpendOverlimit);
    let mut battle = prepared.finish()?;
    battle.step(request())?;
    battle.step(attack(ActorId(0), false))?;
    let frame = battle.step(attack(ActorId(0), true))?;
    assert!(
        frame
            .cues
            .iter()
            .any(|cue| matches!(cue, Cue::Released { .. }))
    );
    assert_eq!(battle.actors[0].stored_spell, None);
    assert!(!battle.actors[0].overlimit.is_active());
    Ok(())
}

fn learnable_charge() -> Battle {
    let mut prepared = charged_prepared(Control::Manual, 0);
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
    let mut data = crate::tests::learning_catalogue(68, &[66, 67]);
    for definition in &mut data.rules[66..] {
        definition.capabilities.spell = true;
        definition.required_level = 1;
        definition.action_range = 100.;
    }
    data.rules[66].learning.technical_successor = Some(crate::tests::arte_key(67));
    data.rules[67].learning.parent = Some(crate::tests::arte_key(66));
    data.rules[67].learning.parent_uses = 50;
    let member = crate::learning::LearningCatalogue::new(Arc::new(data.build()))
        .unwrap()
        .prepare_member(crate::learning::LearningEntry {
            character: crate::tests::learning_owner(),
            level: 1,
            balance: 0,
            angel_progress: 1,
            current: [TechniqueId(66)].into(),
            counts: [(TechniqueId(66), 49)].into(),
        })
        .unwrap();
    prepared
        .with_technique_learning_members(vec![crate::learning::TechniqueLearningMember {
            actor: ActorId(0),
            member,
        }])
        .unwrap()
        .finish()
        .unwrap()
}

#[test]
fn external_acquisition_during_chant_keeps_the_selected_spell() {
    for stored in [false, true] {
        let mut battle = learnable_charge();
        battle.actors[0].tp = 7;
        battle.step(request()).unwrap();
        battle.step(attack(ActorId(0), false)).unwrap();
        battle
            .record_technique_acquisition(ActorId(0), TechniqueId(67))
            .unwrap();
        let mut frame = battle
            .step(if stored {
                attack(ActorId(0), true)
            } else {
                BattleInput::default()
            })
            .unwrap();
        if stored {
            assert_eq!(battle.actors[0].stored_spell, Some(CAST));
            frame = enter_recovery(&mut battle);
            assert_eq!(battle.actors[0].stored_spell, None);
        }
        let released: Vec<_> = frame
            .cues
            .iter()
            .filter_map(|cue| match cue {
                Cue::Released { action, .. } => {
                    Some(battle.volleys[action].definition.projectiles.len())
                }
                _ => None,
            })
            .collect();
        assert_eq!(released, [3]);
        assert_eq!(battle.actors[0].tp, 0);
        assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(66)), Some(50));
        assert_eq!(battle.technique_acquisitions().len(), 1);
        assert_eq!(
            battle.technique_acquisitions()[0].catalogue,
            TechniqueId(67)
        );
        crate::tests::step_idle(&mut battle, 32).unwrap();
        let next = || action_input(ActorId(0), LEARNED, ActorId(1));
        assert!(battle.step(next()).unwrap().cues.contains(&Cue::Rejected {
            actor: ActorId(0),
            reason: crate::Rejection::InsufficientTp,
        }));
        battle.actors[0].tp = 9;
        battle.step(next()).unwrap();
        let mut released = Vec::new();
        for _ in 0..6 {
            let frame = battle.step(BattleInput::default()).unwrap();
            released.extend(frame.cues.iter().filter_map(|cue| match cue {
                Cue::Released { action, .. } => {
                    Some(battle.volleys[action].definition.projectiles.len())
                }
                _ => None,
            }));
        }
        assert_eq!(released, [2]);
        assert_eq!(battle.actors[0].tp, 0);
        assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(67)), Some(1));
        assert_eq!(battle.technique_acquisitions().len(), 1);
    }
}

#[test]
fn storing_rechecks_tp_before_counting_or_learning() {
    let mut battle = learnable_charge();
    battle.step(request()).unwrap();
    battle.step(attack(ActorId(0), false)).unwrap();
    battle.actors[0].tp = 6;
    battle.actors[0].equipment.casting.lucky_magic = true;
    battle.actors[0].equipment.luck = 999;
    let frame = battle.step(attack(ActorId(0), true)).unwrap();
    assert_eq!(battle.actors[0].stored_spell, None);
    assert_eq!(battle.actors[0].tp, 6);
    assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(66)), Some(49));
    assert!(battle.technique_acquisitions().is_empty());
    assert!(frame.cues.iter().any(|cue| matches!(
        cue,
        Cue::Rejected {
            actor: ActorId(0),
            reason: crate::Rejection::InsufficientTp
        }
    )));
}

#[test]
fn lucky_storage_waives_payment_but_counts_the_use_once() {
    let mut battle = charged(Control::Manual, 0);
    battle.actors[0].equipment.casting.lucky_magic = true;
    battle.actors[0].equipment.luck = 999;
    let tp = battle.actors[0].tp;
    store(&mut battle);
    assert_eq!(battle.actors[0].tp, tp);
    assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(66)), Some(50));
    enter_recovery(&mut battle);
    assert_eq!(battle.actors[0].stored_spell, None);
    assert_eq!(battle.actors[0].tp, tp);
    assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(66)), Some(50));
}

#[test]
fn stored_release_uses_current_target_without_another_payment() {
    let mut prepared = charged_prepared(Control::Manual, 0);
    prepared.resources.actor_setup[0].techniques[0]
        .capabilities
        .requires_overlimit = true;
    prepared.actors[0].overlimit = crate::OverLimit::active(100).unwrap();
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
    assert_eq!(battle.actors[0].tp, 0);
    assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(66)), Some(50));
    assert!(frame.cues.iter().any(|cue| matches!(
        cue,
        Cue::Released {
            slot: SpellSlot::Primary,
            ..
        }
    )));
    assert_eq!(battle.volleys.values().next().unwrap().target, ActorId(2));
}

#[test]
fn occupied_primary_preserves_stored_charge_and_live_action_state() -> Result<()> {
    let mut battle = charged(Control::Manual, 0);
    store(&mut battle);
    assert!(battle.dispatch_spell(ActorId(0), CAST, SpellSlot::Primary, None, &mut vec![])?);
    battle.actors[0].casting_state.power_percent = 147;
    let tp = battle.actors[0].tp;
    let uses = battle.technique_uses(ActorId(0), TechniqueId(66));
    let mut cues = vec![];
    battle.discharge_stored_spell(ActionId(900), ActorId(0), &mut cues)?;
    assert_eq!(battle.actors[0].stored_spell, Some(CAST));
    assert_eq!(battle.actors[0].casting_state.power_percent, 147);
    assert_eq!(battle.actors[0].tp, tp);
    assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(66)), uses);
    assert!(cues.is_empty());
    battle.volleys.clear();
    battle.discharge_stored_spell(ActionId(900), ActorId(0), &mut cues)?;
    assert_eq!(battle.actors[0].stored_spell, None);
    assert_eq!(battle.actors[0].casting_state.power_percent, 100);
    assert_eq!(battle.actors[0].tp, tp);
    assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(66)), uses);
    assert_eq!(
        cues.iter()
            .filter(|cue| matches!(cue, Cue::Released { .. }))
            .count(),
        1
    );
    Ok(())
}

#[test]
fn storage_survives_interruption_death_and_revival() {
    let mut battle = charged(Control::Manual, 0);
    store(&mut battle);
    battle.actors[0].hp = 0;
    battle.enter_death(ActorId(0), &mut vec![]);
    assert_eq!(battle.actors[0].stored_spell, Some(CAST));
    crate::tests::revive(&mut battle, ActorId(0), 50, &mut vec![]).unwrap();
    assert_eq!(battle.actors[0].stored_spell, Some(CAST));
    battle
        .discharge_stored_spell(ActionId(900), ActorId(0), &mut vec![])
        .unwrap();
    assert_eq!(battle.actors[0].stored_spell, None);
}

fn revenge() -> (Battle, crate::ControlInput) {
    let mut prepared = charged_prepared(Control::Manual, 0);
    prepared.actors[0].equipment.spell_revenge = true;
    let caps = &mut prepared.resources.actor_setup[0].techniques[0].capabilities;
    caps.family = Some(crate::ArteFamily::Basic);
    caps.spell = true;
    caps.target = crate::TechniqueTarget::Ally;
    let mut battle = prepared.finish().unwrap();
    battle.begin_hurt(ActorId(0), 15, &mut vec![]);
    battle.actors[0].reaction.recoil.kind = crate::RecoilKind::Down;
    let mut input = crate::ControlInput::neutral(ActorId(0));
    input.assigned_arte = Some(TechniqueId(66));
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
    battle.actors[0].hp = 49;
    battle.try_spell_revenge(actor, &[input], &mut cues)?;
    assert!(cues.is_empty());
    assert!(!battle.actors[0].reaction.spell_revenge_used);
    battle.actors[0].overlimit = crate::OverLimit::active(100)?;
    battle.actors[0].hp = 50;
    battle.try_spell_revenge(actor, &[input], &mut cues)?;
    assert!(cues.is_empty());
    assert!(!battle.actors[0].reaction.spell_revenge_used);
    battle.actors[0].hp = 49;
    battle.try_spell_revenge(actor, &[input], &mut cues)?;
    assert!(battle.spell_active(actor, SpellSlot::Secondary));
    assert!(battle.actors[0].reaction.spell_revenge_used);
    assert!(!battle.actors[0].overlimit.is_active());
    assert_eq!(battle.actors[0].tp, tp);
    assert_eq!(battle.technique_uses(actor, TechniqueId(66)), Some(49));
    Ok(())
}

#[test]
fn counter_release_has_an_independent_slot_and_commits_only_after_admission() -> Result<()> {
    let (mut battle, input) = revenge();
    let actor = input.actor;
    assert!(battle.dispatch_spell(actor, CAST, SpellSlot::Primary, None, &mut vec![])?);
    let tp = battle.actors[0].tp;
    let mut cues = vec![];
    battle.try_spell_revenge(actor, &[input], &mut cues)?;
    assert!(battle.spell_active(actor, SpellSlot::Primary));
    assert!(battle.spell_active(actor, SpellSlot::Secondary));
    assert!(battle.actors[0].reaction.spell_revenge_used);
    assert_eq!(battle.actors[0].tp, tp);
    assert_eq!(battle.technique_uses(actor, TechniqueId(66)), Some(49));
    battle.actors[0].reaction.spell_revenge_used = false;
    battle.actors[0].casting_state.power_percent = 145;
    cues.clear();
    battle.try_spell_revenge(actor, &[input], &mut cues)?;
    assert!(!battle.actors[0].reaction.spell_revenge_used);
    assert_eq!(battle.actors[0].casting_state.power_percent, 145);
    assert!(cues.is_empty());
    battle.interrupt_actor(actor, &mut cues);
    assert!(battle.spell_active(actor, SpellSlot::Secondary));
    Ok(())
}
