use super::*;
use crate::{ArteFamily, Element, Ex};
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
    let variant = prepared.action_mut(ALTERNATE.0);
    variant.set_cost(12);
    cast_mut(variant).duration_override = Some(3);
    cast_mut(variant).recovery = 5;
    let learner = table.member(&[BASE.0], &[(BASE.0, uses), (VARIANT.0, 49)])?;
    prepared.resources.actor_setup[CASTER].repertoire = crate::learning::Repertoire::new(learner);
    prepared.with_elemental_variants([(BASE, Element::Fire, VARIANT, 200)])
}

impl Battle {
    fn elemental_account(&self) -> (u16, u16, u16) {
        let [base, variant] = [BASE, VARIANT].map(|id| self.technique_uses(CASTER, id).unwrap());
        (self.actors[CASTER].tp, base, variant)
    }
}

fn queue_attack(battle: &mut Battle) -> Result<()> {
    assert!(battle.queue_technique_target(CASTER, CAST, TARGET)?);
    assert!(battle.request_queued_technique(CASTER)?);
    Ok(())
}

commands! {
    queued_cast_counts_both_uses_only_at_commit_and_learns_the_resolved_spell(
        b = pair(Auto, uses, learn)?.finish()?;
        (uses, learn, expected, ticks, after, acquired) in [
            (198, true,  CAST,      1, (0, 199, 49), false),
            (199, false, ALTERNATE, 3, (0, 200, 50), false),
            (199, true,  ALTERNATE, 3, (7, 200, 50), true),
        ]
    ) {
        => [b.queue_technique_target(CASTER, CAST, TARGET)?, !b.technique_queue_admitted(CASTER, ALTERNATE)];
        BEGIN -> frame => [
            b.casting_remaining(CASTER) => Some(ticks), b.pending_technique(CASTER) => Some(CAST),
            b.elemental_account() => (7, uses, 49),
        ];
        {
            // The chant, announcement and release keep the admitted spell after expiry.
            b.actors[CASTER].equipment.base_element = None;
            assert_cast_release(b, frame, expected)?;
        } => [
            b.pending_technique(CASTER) => None, b.elemental_account() => after,
            b.technique_is_current(CASTER, VARIANT) => Some(acquired),
        ];
        {
            if !acquired { continue; }
            b.actors[CASTER].tp = 12;
            let learned = b.play(CASTER.request(ALTERNATE, TARGET))?;
            assert_cast_release(b, learned, ALTERNATE)?;
        } => [b.elemental_account() => (0, 200, 51)];
    }

    interruption_leaves_both_counts_untouched_and_storage_commits_once(
        b[CASTER] = {
            let mut setup = pair(Manual, 199, false)?;
            setup.resources.actor_setup[CASTER].spell_charge =
                Some(crate::SpellChargeDefinition { automatic: false, enabled: true });
            setup.finish()?
        }
    ) {
        {
            let id = b.play(BEGIN)?.actions[0].0;
            let mut interrupted = b.clone();
            interrupted.play(Interrupt(id))?;
        } => [interrupted.elemental_account() => (7, 199, 49)];
        {
            let mut press = ControlInput::neutral(CASTER);
            press.attack.pressed = true;
        } Wait(3), press [owner] => [owner.stored_spell => Some(ALTERNATE), b.elemental_account() => (0, 200, 50)];
    }

    repeat_discount_uses_the_resolved_spell_and_base_price_even_after_expiry(
        b = pair(Manual, 199, false)?.finish()?
    ) {
        {
            let owner = &mut b.actors[CASTER];
            owner.equip_ex([Ex::Reducer]);
            owner.tp = 5;
            owner.casting_state.previous_spell = Some(CAST);
        } => [!b.technique_queue_admitted(CASTER, CAST)];
        { b.actors[CASTER].casting_state.previous_spell = Some(ALTERNATE); } =>
            [b.technique_tp_cost(CASTER, CAST) => Some(5)];
        {
            let frame = b.play(BEGIN)?;
            b.actors[CASTER].equipment.base_element = None;
            assert_cast_release(b, frame, ALTERNATE)?;
        } => [b.actors[CASTER].tp => 0];
    }
}

scenarios! {
    cast_checks_the_selected_spells_combo_family_in_either_form(
        @owned mut setup = pair(Manual, 199, true)?; battle_form in [false, true]
    ) {
        {
            setup.resources.actor_setup[CASTER].battle_form = battle_form;
            let mut b = setup.finish()?;
            b.runtime[CASTER].combo.history.basic = true;
        } => [b.action_family_available(CASTER, CAST)];
        { b.actors[CASTER].equipment.base_element = None; } => [!b.action_family_available(CASTER, CAST)];
    }

    overlimit_finisher_replaces_the_command_before_the_elemental_change(
        @owned mut prepared = pair(Auto, 199, true)?
    ) {
        {
            let output = prepared.resources.actions.insert(tests::cast(1, 5));
            let setup = &mut prepared.resources.actor_setup[CASTER];
            let mut finisher = setup.techniques[0];
            finisher.capabilities.family = Some(ArteFamily::Finisher);
            finisher.action = output;
            finisher.catalogue = TechniqueId(2);
            setup.techniques.push(finisher);
            setup.cast_replacements.push(CastReplacement {
                input: CAST, output, required_uses: vec![(BASE, 199)],
                trigger: CastReplacementTrigger::SpendOverlimit,
            });
            prepared.actors[CASTER].overlimit = OverLimit::active(1000)?;
            let mut b = prepared.finish()?;
            assert!(b.queue_technique_target(CASTER, CAST, TARGET)?);
            let frame = b.play(BEGIN)?;
            assert_cast_release(&mut b, frame, output)?;
        } => [
            b.pending_technique(CASTER) => None, !b.actors[CASTER].overlimit.is_active(),
            b.elemental_account() => (2, 199, 49), b.technique_uses(CASTER, finisher.catalogue) => Some(1),
        ];
    }
}

resonance_content::scenarios! {
    setup { let mut prepared = pair(Auto, 199, false)?; }

    elemental_cure_can_target_a_petrified_ally_before_it_is_learned {
        for row in &mut prepared.resources.actor_setup[0].techniques {
            row.capabilities.target = TechniqueTarget::Ally;
            row.capabilities.offensive = false;
            row.capabilities.healing = true;
        }
        for (key, benefit) in [
            (CAST, heal(20)),
            (ALTERNATE, crate::conditions::Cure::Ailments.into()),
        ] {
            let cast = cast_mut(prepared.action_mut(key.0));
            let spell = Arc::make_mut(&mut cast.release);
            spell.projectiles.clear();
            spell.recovery = vec![recovery(1, RecoveryTargets::Target, benefit)];
        }
        let ally = ActorId(2);
        let mut battle = prepared.finish()?;
        battle.enter_petrified(ally);
        battle.actors[0].equipment.base_element = None;
        assert!(!battle.queue_technique_target(CASTER, CAST, ally)?);
        battle.actors[0].equipment.base_element = Some(Element::Fire);
        assert!(battle.queue_technique_target(CASTER, CAST, ally)?);
        assert!(battle.request_queued_technique(CASTER)?);
        battle.play(Wait(9))?;
    } => [
        battle.actor(ally)?.available(),
        battle.actors[0].tp => 0, battle.pending_technique(CASTER) => None,
    ];

    queued_spell_rechecks_reach_when_the_enchantment_expires(form in [false, true]) {
        let setup = &mut prepared.resources.actor_setup[0];
        setup.battle_form = form;
        setup.techniques[0].player_range = [0., 50.];
        setup.techniques[1].player_range = [0., 800.];
        prepared.actors[1].position = [0., 0., 400.];
        let mut battle = prepared.finish()?;
        queue_attack(&mut battle)?;
        assert!(battle.approach_within_range(crate::ActorId(0)));
        battle.actors[0].equipment.base_element = None;
        battle.idle()?;
    } => [
        battle.approach_moving(crate::ActorId(0)),
        battle.casting_remaining(CASTER) => None, battle.pending_technique(CASTER) => Some(CAST),
    ];
}

scenarios! {
    // At 100 units the caster is in ordinary reach (120) but outside dagger reach (80).
    queued_spell_keeps_the_selected_spells_dagger_reach_during_approach(
        @owned mut setup = pair(Auto, uses, false)?;
        (uses, weapon, moving) in [
            (198, [true, false], true), (199, [true, false], false), (199, [false, true], true),
        ]
    ) {
        {
            setup.actors[CASTER].equipment.dagger_reach = true;
            setup.actors[TARGET].position = [0., 0., 100.];
            for (row, weapon) in setup.resources.actor_setup[CASTER].techniques.iter_mut().zip(weapon) {
                row.player_range = [0., 120.];
                row.capabilities.uses_weapon_reach = weapon;
            }
            let mut b = setup.finish()?;
            queue_attack(&mut b)?;
        } => [b.approach_moving(CASTER) => moving];
        { b.idle()?; } => [b.approach_moving(CASTER) => moving];
        { b.idle()?; } => [b.casting_remaining(CASTER).is_some() => !moving];
    }
}
