use super::*;
use crate::{ArteFamily, Element};
const BASE: TechniqueId = TechniqueId(0);
const VARIANT: TechniqueId = TechniqueId(1);

fn pair(mode: Control, uses: u16, learn: bool) -> Result<PreparedBattle> {
    let mut prepared = delay::controlled_prepared(mode, 1, 7);
    prepared.actors[0].equipment.base_element = Some(Element::Fire);
    let setup = &mut prepared.resources.actor_setup[0];
    let mut table = tests::learning_catalogue(3, &[0, 1, 2]);
    table.elemental_learning = learn;
    table.rules[2].capabilities.spell = true;
    table.link_elemental(0, 1, Element::Fire);
    for (row, id, family) in [
        (0, BASE, ArteFamily::Basic),
        (1, VARIANT, ArteFamily::Advanced),
    ] {
        let arte = &mut setup.techniques[row];
        arte.catalogue = id;
        arte.capabilities.offensive = true;
        arte.capabilities.family = Some(family);
        table.rules[row].capabilities = arte.capabilities;
    }
    setup.techniques[1].element = Some(Element::Fire);
    let variant = Arc::make_mut(&mut prepared.resources.actions.entries[ALTERNATE.0]);
    variant.tp_cost = 12;
    cast_mut(variant).duration_override = Some(3);
    cast_mut(variant).recovery = 5;
    let learner = table.member(CASTER, &[BASE.0], &[(BASE.0, uses), (VARIANT.0, 49)])?;
    prepared
        .with_technique_learning_members(vec![learner])?
        .with_elemental_variants([(BASE, Element::Fire, VARIANT, 200)])
}

#[track_caller]
fn assert_counts(battle: &Battle, uses: u16, variants: u16) {
    assert_eq!(battle.technique_uses(CASTER, BASE), Some(uses));
    assert_eq!(battle.technique_uses(CASTER, VARIANT), Some(variants));
}

fn queue_attack(battle: &mut Battle) -> Result<()> {
    assert!(battle.queue_technique_target(CASTER, CAST, TARGET)?);
    assert!(battle.request_queued_technique(CASTER, &mut vec![])?);
    Ok(())
}

#[test]
fn cast_checks_the_selected_spells_combo_family_in_either_form() -> Result<()> {
    for battle_form in [false, true] {
        let mut prepared = pair(Manual, 199, true)?;
        prepared.resources.actor_setup[0].battle_form = battle_form;
        let mut battle = prepared.finish()?;
        battle.runtime[0].combo.history.basic = true;
        assert!(battle.action_family_available(CASTER, CAST));
        battle.actors[0].equipment.base_element = None;
        assert!(!battle.action_family_available(CASTER, CAST));
    }
    Ok(())
}

#[test]
fn queued_cast_counts_both_uses_only_at_commit_and_learns_the_resolved_spell() -> Result<()> {
    for (uses, learn, expected) in [
        (198, true, CAST),
        (199, false, ALTERNATE),
        (199, true, ALTERNATE),
    ] {
        let mut battle = pair(Auto, uses, learn)?.finish()?;
        assert!(battle.queue_technique_target(CASTER, CAST, TARGET)?);
        assert!(!battle.technique_queue_admitted(CASTER, ALTERNATE));
        let frame = battle.play(BEGIN)?;
        assert_eq!(
            battle.casting_remaining(CASTER),
            Some(if expected == CAST { 1 } else { 3 })
        );
        assert_eq!(battle.pending_technique(CASTER), Some(CAST));
        assert_counts(&battle, uses, 49);
        assert_eq!(battle.actors[0].tp, 7);
        // The chant, announcement and release keep the admitted spell after expiry.
        battle.actors[0].equipment.base_element = None;
        assert_cast_release(&mut battle, frame, expected)?;
        assert_eq!(battle.pending_technique(CASTER), None);
        assert_counts(&battle, uses + 1, 49 + u16::from(expected == ALTERNATE));
        let acquired = learn && expected == ALTERNATE;
        assert_eq!(battle.technique_is_current(CASTER, VARIANT), Some(acquired));
        assert_eq!(battle.actors[0].tp, if acquired { 7 } else { 0 });
        if acquired {
            battle.actors[0].tp = 12;
            let frame = battle.step(action_input(CASTER, ALTERNATE, TARGET))?;
            assert_cast_release(&mut battle, frame, ALTERNATE)?;
            assert_eq!(battle.actors[0].tp, 0);
            assert_counts(&battle, 200, 51);
        }
    }
    Ok(())
}

#[test]
fn interruption_leaves_both_counts_untouched_and_storage_commits_once() -> Result<()> {
    let mut prepared = pair(Manual, 199, false)?;
    prepared.resources.actor_setup[0].spell_charge = Some(crate::SpellChargeDefinition {
        automatic: false,
        enabled: true,
    });
    let mut battle = prepared.finish()?;
    let id = battle.play(BEGIN)?.actions[0].0;
    let mut interrupted = battle.clone();
    interrupted.step_interrupt(id)?;
    assert_eq!(interrupted.actors[0].tp, 7);
    assert_counts(&interrupted, 199, 49);

    step_idle(&mut battle, 3)?;
    let mut input = ControlInput::neutral(CASTER);
    input.attack.pressed = true;
    battle.step(input.into())?;
    assert_eq!(battle.actors[0].stored_spell, Some(ALTERNATE));
    assert_eq!(battle.actors[0].tp, 0);
    assert_counts(&battle, 200, 50);
    Ok(())
}

#[test]
fn repeat_discount_uses_the_resolved_spell_and_base_price_even_after_expiry() -> Result<()> {
    let mut battle = pair(Manual, 199, false)?.finish()?;
    battle.actors[0].equipment.casting.reducer = true;
    battle.actors[0].tp = 5;
    battle.actors[0].casting_state.previous_spell = Some(CAST);
    assert!(!battle.technique_queue_admitted(CASTER, CAST));
    battle.actors[0].casting_state.previous_spell = Some(ALTERNATE);
    assert_eq!(battle.technique_tp_cost(CASTER, CAST), Some(5));
    let frame = battle.play(BEGIN)?;
    battle.actors[0].equipment.base_element = None;
    assert_cast_release(&mut battle, frame, ALTERNATE)?;
    assert_eq!(battle.actors[0].tp, 0);
    Ok(())
}

#[test]
fn overlimit_finisher_replaces_the_command_before_the_elemental_change() -> Result<()> {
    let mut prepared = pair(Auto, 199, true)?;
    let output = prepared.resources.actions.insert(tests::cast(1, 5));
    let setup = &mut prepared.resources.actor_setup[0];
    let mut finisher = setup.techniques[0];
    finisher.capabilities.family = Some(ArteFamily::Finisher);
    finisher.action = output;
    finisher.catalogue = TechniqueId(2);
    setup.techniques.push(finisher);
    setup.cast_replacements.push(CastReplacement {
        input: CAST,
        output,
        required_uses: vec![(BASE, 199)],
        trigger: CastReplacementTrigger::SpendOverlimit,
    });
    prepared.actors[0].overlimit = OverLimit::active(1000)?;
    let mut battle = prepared.finish()?;
    assert!(battle.queue_technique_target(CASTER, CAST, TARGET)?);
    let frame = battle.play(BEGIN)?;
    assert_cast_release(&mut battle, frame, output)?;
    assert_eq!(battle.pending_technique(CASTER), None);
    assert!(!battle.actors[0].overlimit.is_active());
    assert_eq!(battle.actors[0].tp, 2);
    assert_counts(&battle, 199, 49);
    assert_eq!(battle.technique_uses(CASTER, finisher.catalogue), Some(1));
    Ok(())
}

#[test]
fn elemental_cure_can_target_a_petrified_ally_before_it_is_learned() -> Result<()> {
    let mut prepared = pair(Auto, 199, false)?;
    for row in &mut prepared.resources.actor_setup[0].techniques {
        row.capabilities.target = TechniqueTarget::Ally;
        row.capabilities.offensive = false;
        row.capabilities.healing = true;
    }
    for (key, benefit) in [(CAST, heal(20)), (ALTERNATE, RecoveryBenefit::Cleanse)] {
        let cast = cast_mut(Arc::make_mut(
            &mut prepared.resources.actions.entries[key.0],
        ));
        let spell = Arc::make_mut(&mut cast.release);
        spell.projectiles.clear();
        spell.recovery = vec![recovery(1, RecoveryTargets::Target, benefit)];
    }
    let ally = ActorId(2);
    let mut battle = prepared.finish()?;
    battle.enter_petrified(ally, &mut Vec::new());
    battle.actors[0].equipment.base_element = None;
    assert!(!battle.queue_technique_target(CASTER, CAST, ally)?);
    battle.actors[0].equipment.base_element = Some(Element::Fire);
    assert!(battle.queue_technique_target(CASTER, CAST, ally)?);
    assert!(battle.request_queued_technique(CASTER, &mut Vec::new())?);
    step_idle(&mut battle, 9)?;
    assert!(battle.actor(ally)?.available());
    assert_eq!(battle.actors[0].tp, 0);
    assert_eq!(battle.pending_technique(CASTER), None);
    Ok(())
}

#[test]
fn queued_spell_keeps_the_selected_spells_dagger_reach_during_approach() -> Result<()> {
    // At 100 units the caster is in ordinary reach (120) but outside dagger reach (80).
    for (uses, base_weapon, variant_weapon, moving) in [
        (198, true, false, true),
        (199, true, false, false),
        (199, false, true, true),
    ] {
        let mut prepared = pair(Auto, uses, false)?;
        prepared.actors[0].equipment.dagger_reach = true;
        prepared.actors[1].position = [0., 0., 100.];
        let spells = &mut prepared.resources.actor_setup[0].techniques;
        for (row, weapon) in spells.iter_mut().zip([base_weapon, variant_weapon]) {
            row.player_range = [0., 120.];
            row.capabilities.uses_weapon_reach = weapon;
        }
        let mut battle = prepared.finish()?;
        queue_attack(&mut battle)?;
        assert_eq!(battle.approach_moving(0), moving);
        battle.idle()?;
        assert_eq!(battle.approach_moving(0), moving);
        battle.idle()?;
        assert_eq!(battle.casting_remaining(CASTER).is_some(), !moving);
    }
    Ok(())
}

#[test]
fn queued_spell_rechecks_reach_when_the_enchantment_expires() -> Result<()> {
    for form in [false, true] {
        let mut prepared = pair(Auto, 199, false)?;
        let setup = &mut prepared.resources.actor_setup[0];
        setup.battle_form = form;
        setup.techniques[0].player_range = [0., 50.];
        setup.techniques[1].player_range = [0., 800.];
        prepared.actors[1].position = [0., 0., 400.];
        let mut battle = prepared.finish()?;
        queue_attack(&mut battle)?;
        assert!(battle.approach_within_range(0));
        battle.actors[0].equipment.base_element = None;
        battle.idle()?;
        assert!(battle.approach_moving(0));
        assert_eq!(battle.casting_remaining(CASTER), None);
        assert_eq!(battle.pending_technique(CASTER), Some(CAST));
    }
    Ok(())
}
