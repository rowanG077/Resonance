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

pub(super) fn enter_recovery(battle: &mut Battle) -> BattleFrame {
    battle.idle().unwrap();
    let frame = battle.play(Start(0, NORMAL.0, 1)).unwrap();
    assert_eq!(frame.actors[CASTER].activity, Recovering);
    frame
}

fn prime(battle: &mut Battle) {
    battle.play(BEGIN).unwrap();
    battle.play(Store(false)).unwrap();
}

pub(super) fn store(battle: &mut Battle) {
    prime(battle);
    battle.play(Store(true)).unwrap();
    assert_eq!(battle.actors[CASTER].stored_spell, Some(CAST));
}

fn stored() -> Battle {
    let mut battle = charged(Manual, 0);
    store(&mut battle);
    battle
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

commands! {
    storing_requires_a_fresh_own_attack_and_commits_payment_and_use_once(
        b[CASTER] = charged(mode, 0); mode in [Manual, SemiAuto]
    ) {
        { prime(b); } [owner] => [owner.stored_spell => None];
        {
            let mut other = Store(true).for_actor(ActorId(2));
            other.controllers.push(Store(false).for_actor(CASTER).controllers[0]);
        } other [owner] => [owner.stored_spell => None];
        { let tp = owner.tp; } Store(true) [live] -> frame[published] => [
            published.stored_spell => Some(CAST), live.stored_spell => Some(CAST),
            b.spell_account() => (tp - 7, 50), frame.release_count() => 0,
        ];
    }

    finisher_replacement_releases_despite_hold_and_storage_input(
        b[CASTER] = {
            let mut prepared = charged_prepared(Manual, 1);
            prepared.actors[CASTER].overlimit = OverLimit::active(1000)?;
            let setup = &mut prepared.resources.actor_setup[CASTER];
            add_finisher(setup, 49, CastReplacementTrigger::SpendOverlimit);
            prepared.finish()?
        }
    ) {
        { prime(b); } Store(true) [owner] -> frame => [
            frame.release_count() > 0, owner.stored_spell => None, !owner.overlimit.is_active(),
        ];
    }
}

fn learnable_charge() -> Battle {
    let mut prepared = charged_prepared(Manual, 0);
    casting_definition(&mut prepared).recovery = 3;
    let cast = prepared.spell_variant(LEARNED, 67, 9);
    let spell = Arc::make_mut(&mut cast.release);
    spell.projectiles.truncate(2);
    spell.duration = spell.projectiles.last().unwrap().at;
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
    cue_values!(frame.cues, Cue::Released { action, .. }
        => battle.volleys[action].definition.projectiles.len())
    .collect()
}

#[test]
fn external_acquisition_during_chant_keeps_the_selected_spell() -> Result<()> {
    for stored in [false, true] {
        let mut battle = learnable_charge();
        battle.actors[0].tp = 7;
        prime(&mut battle);
        battle.record_technique_acquisition(CASTER, TechniqueId(67))?;
        let frame = if stored {
            battle.play(Store(true))?;
            assert_eq!(battle.actors[CASTER].stored_spell, Some(CAST));
            let released = enter_recovery(&mut battle);
            assert_eq!(battle.actors[CASTER].stored_spell, None);
            released
        } else {
            battle.idle()?
        };
        observe!(
            released_shots(&battle, &frame) => [3], battle.spell_account() => (0, 50),
            battle.technique_acquisitions().len() => 1,
            battle.technique_acquisitions()[0].catalogue => TechniqueId(67),
        );
        battle.play(Wait(32))?;
        let next = Start(CASTER.0, LEARNED.0, TARGET.0);
        assert!(battle.play(next.clone())?.cues.contains(&UNAFFORDABLE));
        battle.actors[CASTER].tp = 9;
        battle.play(next)?;
        let mut released = Vec::new();
        battle.visit([Wait(6)], |b, frame| {
            released.extend(released_shots(b, &frame))
        })?;
        observe!(
            released => [2], battle.actors[CASTER].tp => 0,
            battle.technique_uses(CASTER, TechniqueId(67)) => Some(1),
            battle.technique_acquisitions().len() => 1,
        );
    }
    Ok(())
}

fn lucky(battle: &mut Battle) {
    let equipment = &mut battle.actors[CASTER].equipment;
    equipment.casting.lucky_magic = true;
    equipment.luck = 999;
}

scenarios! {
    storing_rechecks_tp_before_counting_or_learning(battle = learnable_charge()) {
        {
            prime(battle);
            battle.actors[CASTER].tp = 6;
            lucky(battle);
            let frame = battle.play(Store(true))?;
        } => [
            battle.actors[CASTER].stored_spell => None, battle.spell_account() => (6, 49),
            battle.technique_acquisitions().is_empty(), frame.cues.contains(&UNAFFORDABLE),
        ];
    }
    lucky_storage_waives_payment_but_counts_the_use_once(battle = charged(Manual, 0)) {
        {
            lucky(battle);
            let tp = battle.actors[CASTER].tp;
            store(battle);
        } => [battle.spell_account() => (tp, 50)];
        { enter_recovery(battle); } => [
            battle.actors[CASTER].stored_spell => None, battle.spell_account() => (tp, 50),
        ];
    }
    storage_survives_interruption_death_and_revival(battle = stored()) {
        { super::targets::fall(battle, CASTER); } => [battle.actors[CASTER].stored_spell => Some(CAST)];
        { tests::revive(battle, CASTER, 50, &mut vec![])?; } =>
            [battle.actors[CASTER].stored_spell => Some(CAST)];
        { battle.discharge_stored_spell(ActionId(900), CASTER, &mut vec![])?; } =>
            [battle.actors[CASTER].stored_spell => None];
    }
}

#[test]
fn stored_release_uses_current_target_without_another_payment() {
    let mut prepared = charged_prepared(Manual, 0);
    cast_traits(&mut prepared, CASTER).requires_overlimit = true;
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
    assert_eq!(battle.spell_account(), (0, 50));
    assert_cue!(frame.cues, Cue::Released { slot: Primary, .. });
    assert_eq!(battle.volleys.values().next().unwrap().target, ActorId(2));
}

#[test]
fn occupied_primary_preserves_stored_charge_and_live_action_state() -> Result<()> {
    let mut battle = stored();
    assert!(battle.dispatch_spell(CASTER, CAST, Primary, None, &mut vec![])?);
    battle.actors[0].casting_state.power_percent = 147;
    let cost = battle.spell_account();
    for (stored, power, releases) in [(Some(CAST), 147, 0), (None, 100, 1)] {
        let mut cues = vec![];
        if stored.is_none() {
            battle.volleys.clear();
        }
        battle.discharge_stored_spell(ActionId(900), CASTER, &mut cues)?;
        let caster = &battle.actors[CASTER];
        observe!(
            caster.stored_spell => stored, caster.casting_state.power_percent => power,
            battle.spell_account() => cost, count_cues!(cues, Cue::Released { .. }) => releases,
        );
        assert!(stored.is_none() || cues.is_empty());
    }
    Ok(())
}

fn revenge() -> (Battle, ControlInput) {
    let mut prepared = charged_prepared(Manual, 0);
    prepared.actors[0].equipment.spell_revenge = true;
    let caps = cast_traits(&mut prepared, CASTER);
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

resonance_content::scenarios! {
    setup {
        let (mut battle, input) = revenge();
        let actor = input.actor;
    }

    spell_revenge_checks_activation_before_using_the_counter {
        let caps = &mut battle.prepared.actor_setup[0].techniques[0].capabilities;
        caps.hp_below_percent = Some(50);
        caps.requires_overlimit = true;
        let tp = battle.actors[0].tp;
        let mut cues = vec![];
        for (activate, hp, spent) in [(false, 49, false), (true, 50, false), (false, 49, true)] {
            if activate {
                battle.actors[CASTER].overlimit = OverLimit::active(100)?;
            }
            battle.actors[CASTER].hp = hp;
            battle.try_spell_revenge(actor, &[input], &mut cues)?;
            assert_eq!(battle.actors[CASTER].reaction.spell_revenge_used, spent);
            assert!(spent || cues.is_empty());
        }
        observe!(
            battle.spell_active(actor, Secondary), !battle.actors[CASTER].overlimit.is_active(),
            battle.spell_account() => (tp, 49),
        );
    }

    counter_release_has_an_independent_slot_and_commits_only_after_admission {
        assert!(battle.dispatch_spell(actor, CAST, Primary, None, &mut vec![])?);
        let tp = battle.actors[0].tp;
        let mut cues = vec![];
        battle.try_spell_revenge(actor, &[input], &mut cues)?;
        assert!(battle.spell_active(actor, Primary));
        assert!(battle.spell_active(actor, Secondary));
        assert!(battle.actors[0].reaction.spell_revenge_used);
        assert_eq!(battle.spell_account(), (tp, 49));
        battle.actors[0].reaction.spell_revenge_used = false;
        battle.actors[0].casting_state.power_percent = 145;
        cues.clear();
        battle.try_spell_revenge(actor, &[input], &mut cues)?;
        assert!(!battle.actors[0].reaction.spell_revenge_used);
        assert_eq!(battle.actors[0].casting_state.power_percent, 145);
        assert!(cues.is_empty());
        battle.interrupt_actor(actor, &mut cues);
    } => [battle.spell_active(actor, Secondary)];
}
