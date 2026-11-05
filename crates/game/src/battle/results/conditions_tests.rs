//! Active conditions, saved ailments and Over Limit cross different lifecycle boundaries.
use super::test_support::{
    Scenario, defeat, give_item, native_battle, native_fixture, native_item_id, native_key,
    prepared_fixture_with_party, preserves, refresh_equipment, release, step,
};
use super::*;
use resonance_battle::{
    OverLimit, Side,
    conditions::{
        Condition::{AttackUp, Enchanted, Paralysis, PoisonMild, PoisonSevere},
        Conditions, Layers,
    },
    item::Release,
};
use resonance_events::party::Poison;

impl Scenario {
    fn poisoned(&self, character: &CharacterKey) -> Result<bool> {
        Ok(self
            .candidate
            .victory_context(&self.battle)?
            .party
            .iter()
            .find(|member| &member.character == character)
            .context("missing poison participant")?
            .poisoned)
    }

    fn from_save(formation: &[u8], saved: Party) -> Result<Self> {
        native_fixture(
            formation,
            |party, _, _| {
                *party = saved;
                Ok(())
            },
            |actors, _| native_battle(actors),
        )
    }
}

#[test]
#[ignore = "requires cooked party/profile/equipment assets; CPU only"]
fn strategy_and_equipment_preserve_live_conditions_and_enchantment() -> Result<()> {
    const WATER_ENCHANTMENT_ITEM: u16 = 44;
    let mut f = prepared_fixture_with_party(&[4, 1], 2, &[], |party, session, _| {
        party.members[3].ailments.paralysis = true;
        party.members[3]
            .queued_buffs
            .insert(resonance_events::party::StatBuff::AttackUp);
        give_item(party, session, WATER_ENCHANTMENT_ITEM, 1)?;
        Ok(())
    })?;
    let actor = f.leader();
    let initial = f.actor(actor).conditions.clone();
    f.advance_until(600, |f| {
        Ok(f.battle.phase() != BattlePhase::Entry
            && f.actor(actor).conditions.remaining(Paralysis) < initial.remaining(Paralysis))
    })?;
    // A live water enchantment must survive the same menu round trip as saved ailments.
    let item = native_item_id(&f.candidate.session, WATER_ENCHANTMENT_ITEM)?;
    f.use_item(actor, item)?;
    let before = f.actor(actor).conditions.clone();
    for condition in [Paralysis, AttackUp] {
        assert!(before.remaining(condition).unwrap() > 0);
        assert!(before.remaining(condition) < initial.remaining(condition));
    }
    assert!(before.base().contains(Enchanted));
    let elements = f.actor(actor).elements;
    assert_eq!(elements.enchantment, Some(resonance_battle::Element::Water));
    for page in [crate::menu::Page::Strategy, crate::menu::Page::Equip] {
        if page == crate::menu::Page::Strategy {
            f.open(page, 0)?;
            f.candidate.finish_strategy(&mut f.battle)?;
        } else {
            refresh_equipment(&mut f.candidate, &mut f.battle)?;
        }
        assert_eq!(f.actor(actor).conditions, before, "{page:?}");
        assert_eq!(f.actor(actor).elements, elements, "{page:?}");
    }
    step(&mut f.candidate, &mut f.battle)?;
    for condition in [Paralysis, AttackUp] {
        assert_eq!(
            f.actor(actor).conditions.remaining(condition),
            before.remaining(condition).map(|ticks| ticks - 1)
        );
    }
    Ok(())
}

#[test]
fn petrification_and_vitals_commit_without_actor_models() -> Result<()> {
    let mut fixture = native_fixture(
        &[1, 3],
        |party, _, _| {
            party.members[2].ailments.petrified = true;
            Ok(())
        },
        |mut actors, _| {
            actors[0].hp -= 1;
            native_battle(actors)
        },
    )?;
    fixture.candidate.sync_party(&fixture.battle)?;
    let saved = fixture.candidate.escape_save(&mut fixture.battle)?;
    assert!(saved.members[2].ailments.petrified);
    assert_eq!(saved.members[0].hp, fixture.field.members[0].hp - 1);
    let next = Scenario::from_save(&[1, 3], saved)?;
    assert_eq!(
        next.battle.actors()[1].availability,
        ActorAvailability::Petrified
    );
    Ok(())
}

#[test]
fn saved_poison_roundtrips_through_completion_and_fresh_entry() -> Result<()> {
    let mut f = native_fixture(
        &[4, 1],
        |party, _, _| {
            party.members[3].ailments.poison = Poison::Both;
            Ok(())
        },
        |actors, _| native_battle(actors),
    )?;
    assert!(f.battle.ledger().achievements[0].poisoned_at_entry);
    assert!(!f.battle.ledger().achievements[1].poisoned_at_entry);
    let original = serde_json::to_value(&f.field)?;
    let saved = f.candidate.escape_save(&mut f.battle)?;
    assert_eq!(saved.members[3].ailments.poison, Poison::Both);
    assert_eq!(serde_json::to_value(&f.field)?, original);
    let next = Scenario::from_save(&[4, 1], saved)?;
    let actor = &next.battle.actors()[0];
    assert_eq!(actor.conditions.base().intersection(POISON), POISON);
    assert_eq!(actor.conditions.periodic_effects().len(), 2);
    assert_eq!(actor.availability, ActorAvailability::Active);
    assert!(next.poisoned(&native_key(&next.candidate.session, 4)?)?);
    assert!(!next.battle.actors()[1].conditions.base().intersects(POISON));
    Ok(())
}

#[test]
#[ignore = "requires composed Poison/Petrify/Items/profile/script publications; CPU only"]
fn real_panacea_and_miracle_clear_saved_poison_through_candidate_item_and_finish() -> Result<()> {
    // Both inventory policies reach the shared cure and persistent handoff.
    for selector in [10, 12] {
        let (user_slot, target_slot) = (0, 1);
        let mut f = prepared_fixture_with_party(&[4, 1], 2, &[], |party, _, _| {
            party.members[0].ailments.poison = Poison::Both;
            Ok(())
        })?;
        f.enter()?;
        let (user, user_character) = f.candidate.setup.actors[user_slot].clone();
        let (target, character) = f.candidate.setup.actors[target_slot].clone();
        let (key, item) = f.item(selector)?;
        give_item(&mut f.candidate.party, &f.candidate.session, selector, 1)?;
        let uses = |party: &Party| {
            party
                .battles
                .items
                .get(&user_character)
                .copied()
                .unwrap_or(0)
        };
        let poison = |party: &Party| {
            party
                .member(&character)
                .expect("missing participant")
                .ailments
                .poison
        };
        let before = uses(&f.candidate.party);
        let target_before = f.actor(target).clone();
        assert!(f.battle.item_target_eligible(item, target)?);
        release(
            &mut f.candidate,
            &mut f.battle,
            Release { user, target, item },
        )?;
        assert!(!f.battle.is_diagnostic());
        let current = f.actor(target);
        assert!(!current.conditions.base().intersects(POISON));
        assert_eq!(current.tp, target_before.tp);
        assert!(current.hp <= target_before.hp);
        assert!(!f.battle.item_target_eligible(item, target)?);
        assert!(!f.poisoned(&character)?);
        assert!(f.battle.ledger().achievements[target.index()].poisoned_at_entry);
        assert!(!f.candidate.party.items.contains_key(&key));
        assert_eq!(f.battle.ledger().items[user.index()], 1);
        assert_eq!(uses(&f.candidate.party), before);
        f.candidate.sync_party(&f.battle)?;
        assert_eq!(poison(&f.candidate.party), Poison::None);
        let saved = f.candidate.escape_save(&mut f.battle)?;
        assert_eq!(uses(&saved), before + 1);
        assert_eq!(poison(&saved), Poison::None);
        assert_eq!(poison(&f.field), Poison::Both);
    }
    Ok(())
}

#[test]
fn results_query_and_reward_grade_read_effective_poison_but_export_reads_base() -> Result<()> {
    for (base, intrinsic, equipment_overlay, query, grade, saved) in [
        (None, None, false, false, 400, Poison::None),
        (Some(PoisonMild), None, false, true, 300, Poison::Mild),
        (None, Some(PoisonSevere), false, true, 300, Poison::None),
        (None, None, true, true, 300, Poison::None),
    ] {
        let layers = Layers {
            base: base.map(Into::into).unwrap_or_default(),
            intrinsic: intrinsic.map(Into::into).unwrap_or_default(),
            equipment_overlay: if equipment_overlay {
                POISON
            } else {
                Default::default()
            },
            ..Default::default()
        };
        let mut f = native_fixture(
            &[4, 1],
            |_, _, _| Ok(()),
            |mut actors, _| {
                for actor in &mut actors {
                    actor.hp = if actor.side == Side::Enemy {
                        0
                    } else {
                        actor.equipment.max_hp
                    };
                    actor.tp = actor.equipment.max_tp;
                }
                native_battle(actors)
            },
        )?;
        let (id, character) = f.candidate.setup.actors[0].clone();
        f.victory()?;
        let battle = &mut f.battle;
        let actor = battle.actors()[id.index()].clone();
        battle.refresh_result_member_conditions(
            id,
            actor.hp,
            actor.equipment.max_hp,
            actor.tp,
            actor.equipment.max_tp,
            actor.overlimit,
            actor.is_petrified(),
            Conditions::new(layers),
        )?;
        assert_eq!(f.poisoned(&character)?, query);
        f.award()?;
        assert_eq!(f.candidate.results.as_ref().unwrap().grade, grade);
        assert_eq!(
            f.candidate
                .party
                .member(&character)
                .context("result member is missing")?
                .ailments
                .poison,
            saved
        );
        assert_eq!(f.actor(id).conditions.layers(), layers);
    }
    Ok(())
}

#[test]
fn construct_rewards_keeps_partial_charge_and_clears_full_or_active_overlimit() -> Result<()> {
    // Gauge at reward entry, remaining live charge, saved percentage.
    let gauges = [
        (OverLimit::new(999)?, 999, 99),
        (OverLimit::new(1000)?, 0, 0),
        (OverLimit::active(1250)?, 0, 0),
        (OverLimit::active(17)?, 0, 0),
    ];
    let mut f = native_fixture(
        &[4, 1, 2, 3],
        |_, _, _| Ok(()),
        |mut actors, _| {
            defeat(&mut actors, Side::Enemy);
            native_battle(actors)
        },
    )?;
    f.victory()?;
    for (slot, (gauge, _, _)) in gauges.iter().enumerate() {
        let id = f.candidate.setup.actors[slot].0;
        let actor = f.actor(id).clone();
        f.battle.refresh_result_member(
            id,
            actor.hp,
            actor.equipment.max_hp,
            actor.tp,
            actor.equipment.max_tp,
            *gauge,
            actor.is_petrified(),
            actor.conditions.layers(),
        )?;
    }
    f.award()?;
    for ((id, character), (_, live, saved)) in f.candidate.setup.actors.iter().zip(gauges) {
        let gauge = f.actor(*id).overlimit;
        assert_eq!(gauge.charge(), live, "{character}");
        assert!(!gauge.is_active());
        let member = f
            .candidate
            .party
            .member(character)
            .context("missing recipient")?;
        assert_eq!(member.overlimit, saved, "{character}");
    }
    assert!(
        preserves!(f.candidate.construct_rewards(&mut f.battle);
            f.battle.random_state(), f.party_value()?,
        )
        .is_err()
    );
    let restored: Party = serde_json::from_value(f.party_value()?)?;
    assert_eq!(restored.members[1].overlimit, 0);
    assert!(f.field.members.iter().all(|member| member.overlimit == 0));
    Ok(())
}
