use super::*;
use crate::{ArteFamily, Element, TechniqueTarget};

const CASTER: ActorId = ActorId(0);
const BASE: TechniqueId = TechniqueId(0);
const VARIANT: TechniqueId = TechniqueId(1);

fn pair(mode: Control, uses: u16, learn: bool) -> Result<PreparedBattle> {
    let mut prepared = delay::controlled_prepared(mode, 1, 7);
    prepared.actors[0].equipment.base_element = Some(Element::Fire);
    let setup = &mut prepared.resources.actor_setup[0];
    let mut table = crate::tests::learning_catalogue(3, &[0, 1, 2]);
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

#[test]
fn cast_checks_the_selected_spells_combo_family_in_either_form() -> Result<()> {
    for battle_form in [false, true] {
        let mut prepared = pair(Control::Manual, 199, true)?;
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
        let mut battle = pair(Control::Auto, uses, learn)?.finish()?;
        assert!(battle.queue_technique_target(CASTER, CAST, ActorId(1))?);
        assert!(!battle.technique_queue_admitted(CASTER, ALTERNATE));
        let frame = battle.step(request())?;
        assert_eq!(
            battle.casting_remaining(CASTER),
            Some(if expected == CAST { 1 } else { 3 })
        );
        assert_eq!(battle.pending_technique(CASTER), Some(CAST));
        assert_eq!(battle.technique_uses(CASTER, BASE), Some(uses));
        assert_eq!(battle.technique_uses(CASTER, VARIANT), Some(49));
        assert_eq!(battle.actors[0].tp, 7);
        // The chant, announcement and release keep the admitted spell after expiry.
        battle.actors[0].equipment.base_element = None;
        assert_cast_release(&mut battle, frame, expected)?;
        assert_eq!(battle.pending_technique(CASTER), None);
        assert_eq!(battle.technique_uses(CASTER, BASE), Some(uses + 1));
        assert_eq!(
            battle.technique_uses(CASTER, VARIANT),
            Some(49 + u16::from(expected == ALTERNATE))
        );
        let acquired = learn && expected == ALTERNATE;
        assert_eq!(battle.technique_is_current(CASTER, VARIANT), Some(acquired));
        assert_eq!(battle.actors[0].tp, if acquired { 7 } else { 0 });
        if acquired {
            battle.actors[0].tp = 12;
            let frame = battle.step(action_input(CASTER, ALTERNATE, ActorId(1)))?;
            assert_cast_release(&mut battle, frame, ALTERNATE)?;
            assert_eq!(battle.actors[0].tp, 0);
            assert_eq!(battle.technique_uses(CASTER, BASE), Some(200));
            assert_eq!(battle.technique_uses(CASTER, VARIANT), Some(51));
        }
    }
    Ok(())
}

#[test]
fn interruption_leaves_both_counts_untouched_and_storage_commits_once() -> Result<()> {
    let mut prepared = pair(Control::Manual, 199, false)?;
    prepared.resources.actor_setup[0].spell_charge = Some(crate::SpellChargeDefinition {
        automatic: false,
        enabled: true,
    });
    let mut battle = prepared.finish()?;
    let id = battle.step(request())?.actions[0].0;
    let mut interrupted = battle.clone();
    interrupted.step(BattleInput {
        interrupt: vec![id],
        ..Default::default()
    })?;
    assert_eq!(interrupted.actors[0].tp, 7);
    assert_eq!(interrupted.technique_uses(CASTER, BASE), Some(199));
    assert_eq!(interrupted.technique_uses(CASTER, VARIANT), Some(49));

    crate::tests::step_idle(&mut battle, 3)?;
    let mut input = crate::ControlInput::neutral(CASTER);
    input.attack.pressed = true;
    battle.step(input.into())?;
    assert_eq!(battle.actors[0].stored_spell, Some(ALTERNATE));
    assert_eq!(battle.actors[0].tp, 0);
    assert_eq!(battle.technique_uses(CASTER, BASE), Some(200));
    assert_eq!(battle.technique_uses(CASTER, VARIANT), Some(50));
    Ok(())
}

#[test]
fn repeat_discount_uses_the_resolved_spell_and_base_price_even_after_expiry() -> Result<()> {
    let mut battle = pair(Control::Manual, 199, false)?.finish()?;
    battle.actors[0].equipment.casting.reducer = true;
    battle.actors[0].tp = 5;
    battle.actors[0].casting_state.previous_spell = Some(CAST);
    assert!(!battle.technique_queue_admitted(CASTER, CAST));
    battle.actors[0].casting_state.previous_spell = Some(ALTERNATE);
    assert_eq!(battle.technique_tp_cost(CASTER, CAST), Some(5));
    let frame = battle.step(request())?;
    battle.actors[0].equipment.base_element = None;
    assert_cast_release(&mut battle, frame, ALTERNATE)?;
    assert_eq!(battle.actors[0].tp, 0);
    Ok(())
}

#[test]
fn overlimit_finisher_replaces_the_command_before_the_elemental_change() -> Result<()> {
    let mut prepared = pair(Control::Auto, 199, true)?;
    let output = prepared.resources.actions.insert(crate::tests::cast(1, 5));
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
    prepared.actors[0].overlimit = crate::OverLimit::active(1000)?;
    let mut battle = prepared.finish()?;
    assert!(battle.queue_technique_target(CASTER, CAST, ActorId(1))?);
    let frame = battle.step(request())?;
    assert_cast_release(&mut battle, frame, output)?;
    assert_eq!(battle.pending_technique(CASTER), None);
    assert!(!battle.actors[0].overlimit.is_active());
    assert_eq!(battle.actors[0].tp, 2);
    assert_eq!(battle.technique_uses(CASTER, BASE), Some(199));
    assert_eq!(battle.technique_uses(CASTER, VARIANT), Some(49));
    assert_eq!(battle.technique_uses(CASTER, finisher.catalogue), Some(1));
    Ok(())
}

#[test]
fn elemental_cure_can_target_a_petrified_ally_before_it_is_learned() -> Result<()> {
    let mut prepared = pair(Control::Auto, 199, false)?;
    for row in &mut prepared.resources.actor_setup[0].techniques {
        row.capabilities.target = TechniqueTarget::Ally;
        row.capabilities.offensive = false;
        row.capabilities.healing = true;
    }
    for (key, benefit) in [
        (CAST, SpellBenefit::Hp(20)),
        (
            ALTERNATE,
            SpellBenefit::Cure(crate::conditions::Cure::Ailments),
        ),
    ] {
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
    crate::tests::step_idle(&mut battle, 9)?;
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
        let mut prepared = pair(Control::Auto, uses, false)?;
        prepared.actors[0].equipment.dagger_reach = true;
        prepared.actors[1].position = [0., 0., 100.];
        let spells = &mut prepared.resources.actor_setup[0].techniques;
        for (row, weapon) in spells.iter_mut().zip([base_weapon, variant_weapon]) {
            row.player_range = [0., 120.];
            row.capabilities.uses_weapon_reach = weapon;
        }
        let mut battle = prepared.finish()?;
        assert!(battle.queue_technique_target(CASTER, CAST, ActorId(1))?);
        assert!(battle.request_queued_technique(CASTER, &mut vec![])?);
        assert_eq!(battle.approach_moving(0), moving);
        battle.step(Default::default())?;
        assert_eq!(battle.approach_moving(0), moving);
        battle.step(Default::default())?;
        assert_eq!(battle.casting_remaining(CASTER).is_some(), !moving);
    }
    Ok(())
}

#[test]
fn queued_spell_rechecks_reach_when_the_enchantment_expires() -> Result<()> {
    for form in [false, true] {
        let mut prepared = pair(Control::Auto, 199, false)?;
        let setup = &mut prepared.resources.actor_setup[0];
        setup.battle_form = form;
        setup.techniques[0].player_range = [0., 50.];
        setup.techniques[1].player_range = [0., 800.];
        prepared.actors[1].position = [0., 0., 400.];
        let mut battle = prepared.finish()?;
        assert!(battle.queue_technique_target(CASTER, CAST, ActorId(1))?);
        assert!(battle.request_queued_technique(CASTER, &mut vec![])?);
        assert!(battle.approach_within_range(0));
        battle.actors[0].equipment.base_element = None;
        battle.step(Default::default())?;
        assert!(battle.approach_moving(0));
        assert_eq!(battle.casting_remaining(CASTER), None);
        assert_eq!(battle.pending_technique(CASTER), Some(CAST));
    }
    Ok(())
}
