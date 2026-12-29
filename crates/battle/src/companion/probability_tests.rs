use super::*;

#[test]
fn automatic_combo_previews_luck_after_sampling_and_spell_retries() -> Result<()> {
    use crate::ArteFamily::{Advanced, Basic};
    use crate::action_selection::BufferedAction;
    let owner = ActorId(2);
    let mut prepared = prepared_combo_arte(false)?;
    let equipment = &mut prepared.actors[2].equipment;
    equipment.base_element = Some(crate::Element::Ice);
    equipment.luck = 400;
    let setup = &mut prepared.resources.actor_setup[2];
    setup.companion.as_mut().unwrap().initial_policy = [1, 1, 6];
    setup.techniques[0].capabilities.family = Some(Advanced);
    let base = setup.techniques[0];
    let actions = &mut prepared.resources.actions;
    crate::tests::attack_mut(Arc::make_mut(&mut actions.entries[base.action.0])).entry =
        Some(crate::AttackEntry {
            condition: crate::EntryCondition::Lucky {
                minimum_uses: 1,
                luck_divisor: 8u16.try_into()?,
            },
            alternate: Arc::new(crate::tests::action(3)),
        });
    let mut variant = base;
    variant.catalogue = TechniqueId(11);
    variant.action = actions.insert(crate::tests::action(10));
    variant.element = equipment.base_element;
    variant.capabilities.family = Some(Basic);
    setup.techniques.push(variant);
    let spell = actions.insert(crate::tests::cast(1, 0));
    setup
        .techniques
        .push(technique(spell, 12, spell_capabilities(false)));
    let mut battle = prepared
        .with_elemental_variants([(base.catalogue, crate::Element::Ice, variant.catalogue, 1)])?
        .finish()?;
    // Only the lucky Advanced attack can follow a Basic. The first two seeds
    // straddle the 50% threshold in opposite directions. The third picks a
    // spell before the retry makes the attack eligible.
    battle.runtime[2].combo.history.basic = true;
    for (seed, samples) in [(1, 0), (6, 1), (0, 2)] {
        battle.set_technique_enabled(owner, spell, samples == 2)?;
        battle.random = crate::Random::new(seed);
        let mut expected = battle.random;
        for _ in 0..samples {
            expected.next_u16();
        }
        assert_eq!(battle.advance_ai_combo(owner, None)?, samples > 0);
        assert_eq!(battle.random, expected);
        if samples > 0 {
            assert_eq!(
                battle.runtime[2].combo.buffered,
                Some(BufferedAction::Technique(base.action))
            );
            assert!(battle.chain_technique_available(owner, base.action, None));
            let (action, alternate) = battle.elemental_action(owner, base.action);
            assert_eq!(action, base.action);
            assert!(alternate.is_some());
            expected.next_u16();
            assert_eq!(battle.random, expected);
        }
    }
    // A direct order has no sampling step. Preview must leave the roll for admission.
    for (luck, allowed) in [(0, false), (800, true)] {
        battle.actors[2].equipment.luck = luck;
        let mut random = battle.random;
        assert_eq!(
            battle.chain_descriptor_available(owner, base.action, None),
            allowed
        );
        assert_eq!(battle.random, random);
        let (action, alternate) = battle.elemental_action(owner, base.action);
        assert_eq!(action == base.action, allowed);
        assert_eq!(alternate.is_some(), allowed);
        random.next_u16();
        assert_eq!(battle.random, random);
    }
    Ok(())
}

#[test]
fn combo_probability_gate_preserves_short_circuit_draw_order() -> Result<()> {
    // Level, completed normal links, TP, throwing, seed, observed residues,
    // admission. Residues exercise both sides of each probability boundary.
    for (level, links, tp, throwing, seed, residues, admitted) in [
        (30, 2, 100, false, 0, &[][..], true),
        (30, 2, 30, false, 52, &[(100, 24)][..], true),
        (30, 2, 30, false, 11, &[(100, 25)][..], false),
        (15, 0, 100, false, 0, &[(8, 0)][..], true),
        (15, 0, 100, false, 14, &[(8, 1)][..], false),
        (30, 0, 100, false, 0, &[][..], false),
        (30, 0, 100, true, 0, &[][..], true),
        (30, 2, 30, true, 158, &[(100, 49)][..], true),
        (30, 2, 30, true, 3462, &[(100, 50), (100, 24)][..], true),
        (
            30,
            2,
            30,
            true,
            220734,
            &[(100, 50), (100, 25), (100, 49)][..],
            true,
        ),
        (
            30,
            2,
            30,
            true,
            586229,
            &[(100, 50), (100, 25), (100, 50)][..],
            false,
        ),
        (15, 0, 30, true, 484, &[(100, 50), (8, 0)][..], true),
        (
            15,
            0,
            30,
            true,
            113054,
            &[(100, 50), (8, 1), (100, 49)][..],
            true,
        ),
        (
            15,
            0,
            30,
            true,
            280646,
            &[(100, 50), (8, 1), (100, 50)][..],
            false,
        ),
    ] {
        let mut prepared = prepared_combo_arte(false)?;
        prepared.actors[2].equipment.stats.level = level;
        prepared.actors[2].equipment.max_tp = 100;
        prepared.actors[2].tp = tp;
        let definition = prepared.resources.actor_setup[2]
            .companion
            .as_mut()
            .unwrap();
        definition.tactics.throws = throwing.then(crate::tests::companion_throws);
        definition.limits[5].tp_reserve_percent = 30;
        let mut battle = prepared.finish()?;
        battle.runtime[2].combo.normal_links = links;
        let mut random = crate::Random::new(seed);
        let mut expected = random;
        for &(modulus, residue) in residues {
            assert_eq!(expected.next_u16() % modulus, residue, "seed {seed}");
        }
        let strategy = battle.prepared.actor_setup[2]
            .companion
            .as_ref()
            .unwrap()
            .resolve([1, 6, 2])?;
        assert_eq!(
            selector(&battle, ActorId(2), &mut random, Some(strategy)).offensive_combo_admitted(
                Some(crate::control::NormalState::Attack(if throwing {
                    NormalAttack::Thrust
                } else {
                    NormalAttack::Neutral
                }))
            ),
            admitted,
            "seed {seed}, level {level}, links {links}, TP {tp}, throwing {throwing}"
        );
        assert_eq!(
            random.state(),
            expected.state(),
            "seed {seed}: draw count/order"
        );
    }
    Ok(())
}
