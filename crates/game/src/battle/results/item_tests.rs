//! Result preparation, equipment, and reward feedback through CPU fixtures.
use resonance_battle::ControllerPort;
mod equipment_model;
use super::*;
use crate::menu::MenuAction;
use resonance_battle::{
    BattleInput,
    item::{Provider, Release},
};
use resonance_content::diagnostics::Diagnostics;
use resonance_events::party::MonsterKnowledge;

use super::test_support::*;

#[test]
fn grade_shop_large_stacks_allow_item_use_and_magic_lens() -> Result<()> {
    let mut fixture = native_fixture(
        &[1],
        |party, session, menus| {
            party
                .new_game_plus
                .benefits
                .insert(resonance_content::grade::Benefit::ThirtyItems);
            stock_items(party, session, menus, &[(1, 30), (37, 30)])
        },
        |actors, _| native_battle(actors),
    )?;
    let candidate = &mut fixture.candidate;
    let (gel, gel_id) = native_item_with_id(&candidate.session, 1)?;
    let (lens, lens_id) = native_item_with_id(&candidate.session, 37)?;
    let user = candidate.setup.actors[0].0;
    let enemy = candidate.setup.enemies[0].actor;
    let use_gel = use_on_self(user, gel_id);
    let scan = Release {
        user,
        target: enemy,
        item: lens_id,
    };
    for count in [30, 21, 20] {
        candidate.party.items.insert(gel.clone(), count);
        candidate.party.items.insert(lens.clone(), count);
        candidate.acquire_item(use_gel)?.consume();
        let mut loan = candidate.acquire_scan(scan)?;
        loan.scan();
        loan.consume();
        assert_eq!(candidate.party.items[&gel], count - 1);
        assert_eq!(candidate.party.items[&lens], count - 1);
    }
    candidate.party.new_game_plus.benefits.clear();
    candidate.party.items.insert(gel.clone(), 21);
    candidate.party.items.insert(lens.clone(), 21);
    assert!(candidate.acquire_item(use_gel).is_err());
    assert!(candidate.acquire_scan(scan).is_err());
    Ok(())
}

#[test]
fn candidate_item_loans_preserve_authoritative_storage() -> Result<()> {
    let Scenario {
        mut candidate,
        field,
        ..
    } = native_fixture(
        &[4, 1],
        |party, session, menus| stock_items(party, session, menus, &[(1, 2), (37, 4)]),
        |actors, _| native_battle(actors),
    )?;
    let (gel, gel_id) = native_item_with_id(&candidate.session, 1)?;
    let (lens, lens_id) = native_item_with_id(&candidate.session, 37)?;
    let user = candidate.actor_for(4)?;
    let ordinary = candidate.actor_for(1)?;
    for actor in [user, ordinary] {
        drop(candidate.acquire_item(use_on_self(actor, gel_id))?);
        assert_eq!(candidate.party.items[&gel], 2);
    }
    let item = use_on_self(user, gel_id);
    for remaining in [Some(1), None] {
        let mut loan = candidate.acquire_item(item)?;
        loan.record_gel_use();
        loan.consume();
        assert_eq!(candidate.party.items.get(&gel).copied(), remaining);
        assert!(candidate.party.battles.battle_gel_used);
    }
    assert_eq!(candidate.party.found_items, field.found_items);
    assert_eq!(candidate.party.recent_items, field.recent_items);
    assert_eq!(candidate.party.battles.items, field.battles.items);
    let before = serde_json::to_value(&candidate.party)?;
    assert!(candidate.acquire_item(item).is_err());
    assert_eq!(serde_json::to_value(&candidate.party)?, before);

    let enemy = &candidate.setup.enemies[0];
    let monster = enemy.reward.monster.clone();
    let scan = |user, target| Release {
        user,
        target,
        item: lens_id,
    };
    let enemy = enemy.actor;
    // Neither invalid mapping nor missing quantity may create a knowledge row.
    for (request, in_stock) in [
        (scan(enemy, enemy), true),
        (scan(ordinary, user), true),
        (scan(ordinary, enemy), false),
    ] {
        if !in_stock {
            candidate.party.items.remove(&lens);
        }
        let before = serde_json::to_value(&candidate.party)?;
        assert!(candidate.acquire_scan(request).is_err(), "{request:?}");
        assert_eq!(serde_json::to_value(&candidate.party)?, before);
    }
    candidate.party.items.insert(lens.clone(), 4);
    candidate.party.monsters.insert(
        monster.clone(),
        MonsterKnowledge {
            drops: [true, false],
            steal: true,
            variant: 3,
            ..Default::default()
        },
    );
    for (actor, learned, location) in [
        (ordinary, true, false),
        (user, true, true),
        (user, false, true),
    ] {
        let mut loan = candidate.acquire_scan(scan(actor, enemy))?;
        assert_eq!(loan.scan(), learned, "scan by {actor:?}");
        loan.consume();
        assert!(candidate.party.monsters[&monster].scanned);
        assert_eq!(candidate.party.monsters[&monster].location, location);
    }
    let knowledge = &candidate.party.monsters[&monster];
    assert_eq!(knowledge.drops, [true, false]);
    assert!(knowledge.steal);
    assert_eq!(knowledge.variant, 3);
    assert_eq!(candidate.party.battles.items, field.battles.items);
    Ok(())
}

#[test]
fn controlled_candidate_actor_identities_share_one_species_knowledge_row() -> Result<()> {
    let Scenario { mut candidate, .. } = native_fixture(
        &[4, 1],
        |party, session, menus| stock_items(party, session, menus, &[(37, 4)]),
        |mut actors, setup| {
            duplicate_enemy(&mut actors, setup)?;
            native_battle(actors)
        },
    )?;
    let (lens, lens_id) = native_item_with_id(&candidate.session, 37)?;
    let first = candidate.setup.enemies[0].actor;
    let second = candidate.setup.enemies[1].actor;
    let monster = candidate.setup.enemies[0].reward.monster.clone();
    assert_ne!(first, second);
    let raine = candidate.setup.actors[0].0;
    let lloyd = candidate.setup.actors[1].0;
    let rows = candidate.party.monsters.len();
    assert!(!candidate.party.monsters.contains_key(&monster));
    for (user, target, learned) in [
        (lloyd, first, true),
        (raine, second, true),
        (raine, first, false),
        (lloyd, second, false),
    ] {
        let mut loan = candidate.acquire_scan(Release {
            user,
            target,
            item: lens_id,
        })?;
        assert_eq!(loan.scan(), learned);
        loan.consume();
        assert_eq!(candidate.party.monsters.len(), rows + 1);
    }
    assert!(candidate.party.monsters[&monster].scanned);
    assert!(candidate.party.monsters[&monster].location);
    assert!(!candidate.party.items.contains_key(&lens));
    Ok(())
}

#[test]
#[ignore = "requires current Items/profile/script publications; CPU only"]
fn synchronous_item_release_spends_once_and_finish_maps_usage_to_character() -> Result<()> {
    let mut f = Scenario::active(&[4, 1], 2)?;
    let (gel, gel_id) = f.item(1)?;
    let user = f.leader();
    let raine = native_key::<CharacterEntry>(&f.candidate.session, 4)?;
    assert_eq!(f.candidate.setup.actors[0].1, raine);
    let lloyd = native_key::<CharacterEntry>(&f.candidate.session, 1)?;
    let hp = f.actor(user).hp;
    let grade = f.battle.ledger().grade();
    f.use_item(user, gel_id)?;
    assert_eq!(f.actor(user).hp, hp); // Full-vitals gel still spends.
    assert_eq!(f.candidate.party.items[&gel], 1);
    assert_eq!(f.candidate.party.battles.items, f.field.battles.items);
    assert_eq!(f.battle.ledger().items[user.index()], 1);
    assert_eq!(f.battle.ledger().grade(), grade - 5);
    assert!(!f.battle.is_diagnostic());
    let outcome = escape(&mut f.candidate, &mut f.battle)?;
    let completed = f.candidate.finish(&f.battle, &outcome)?;
    assert_eq!(completed.party.items[&gel], 1);
    assert!(completed.party.battles.battle_gel_used);
    assert_eq!(
        completed.party.battles.items[&raine],
        f.field.battles.items.get(&raine).copied().unwrap_or(0) + 1
    );
    assert_eq!(
        completed.party.battles.items.get(&lloyd),
        f.field.battles.items.get(&lloyd)
    );
    assert_eq!(completed.party.battles.kills, f.field.battles.kills);
    assert_eq!(completed.party.battles.deaths, f.field.battles.deaths);
    assert_eq!(f.field.items[&gel], 2);
    Ok(())
}

#[test]
#[ignore = "requires current Items/profile/script publications; CPU only"]
fn all_divide_and_hourglass_inventory_return_queues_selected_user_and_spends_at_release()
-> Result<()> {
    use crate::battle::command::{self, Input, InputKind, View};

    fn visit(owner: &mut command::Owner, f: &mut Scenario, input: Input) -> Result<command::Step> {
        owner.step_with_candidate(input, None, &mut f.battle, &mut f.candidate)
    }

    let pad = |input| Input {
        controller: ControllerPort::Three,
        ..input
    };
    for item in [38, 39] {
        let mut f = prepared_fixture_with_party(&[4, 1], 2, &[], |party, session, _| {
            party.items.clear();
            give_item(party, session, item, 2)
        })?;
        let item_key = native_item(&f.candidate.session, item)?;
        let ui_item = f.candidate.menus.item_ui_handle(&item_key)?;
        f.enter()?;
        let user = f.leader();
        let menu_actor = f.candidate.setup.actors[1].0;
        assert_ne!(user, menu_actor);
        assert!(f.battle.can_queue_item(user)?);
        let random = f.battle.random_state();
        let grade = f.battle.ledger().grade();
        let party_before = serde_json::to_value(&f.candidate.party)?;
        let mut owner = command::Owner::default();
        let admission = command::Admission {
            actor: menu_actor,
            controller: ControllerPort::Three,
            enabled: 0xff,
        };
        let opened = owner.step_with_candidate(
            pad(Input::open()),
            Some(admission),
            &mut f.battle,
            &mut f.candidate,
        )?;
        assert!(opened.paused);
        assert_eq!(owner.controller(), Some(ControllerPort::Three));
        assert!(matches!(owner.frame().unwrap().view, View::Strip));
        for _ in 0..2 {
            visit(&mut owner, &mut f, pad(Input::step(-1)))?;
        }
        let confirm = pad(Input::confirm());
        visit(&mut owner, &mut f, confirm)?;
        let frame = owner.frame().unwrap();
        assert_eq!(frame.actor, menu_actor);
        assert!(matches!(
            frame.view,
            View::User(actors) if actors[0].actor == user && actors[0].eligible
        ));
        let strip = f.candidate.command_script().unwrap();
        assert_eq!(strip.ui.get("menu::battle_state::actor", 0), 0);
        let entered = visit(&mut owner, &mut f, confirm)?;
        assert!(entered.events.contains(&command::Event::Cue(2)));
        assert!(entered.paused);
        assert_eq!(owner.input_kind(), InputKind::SharedMenu);
        assert!(matches!(owner.frame().unwrap().view, View::Inventory(_)));
        assert_eq!(f.battle.pending_item(), None);

        let mut ready = false;
        for _ in 0..20 {
            let opened = visit(&mut owner, &mut f, Input::default())?;
            assert!(opened.paused);
            let View::Inventory(list) = owner.frame().unwrap().view else {
                panic!("item{item} lost inventory during opening");
            };
            assert_eq!(list.rows.len(), 1);
            assert_eq!(list.rows[0].id, ui_item);
            assert_eq!(f.battle.pending_item(), None);
            let strip = f.candidate.command_script().unwrap();
            if strip.ui.get("menu::items_state::page_fade", 255) == 0 {
                ready = true;
                break;
            }
        }
        assert!(ready, "item inventory should finish opening");
        // Shared inventory accepts the merged menu action from another pad.
        let accepted = visit(&mut owner, &mut f, Input::shared(MenuAction::Confirm))?;
        assert!(accepted.events.contains(&command::Event::Cue(2)));
        assert!(accepted.paused);
        assert_eq!(f.battle.pending_item(), None);
        let mut closed = false;
        for _ in 0..20 {
            let returned = visit(&mut owner, &mut f, Input::default())?;
            if owner.controller().is_none() {
                assert!(returned.paused);
                assert_eq!(returned.events, [command::Event::VoiceStreamsPaused(false)]);
                assert!(owner.frame().is_none());
                closed = true;
                break;
            }
            assert!(returned.paused);
            assert!(matches!(owner.frame().unwrap().view, View::Inventory(_)));
            assert_eq!(f.battle.pending_item(), None);
        }
        assert!(closed, "item selection should finish its transition");
        let request = use_on_self(user, ui_item);
        assert_eq!(f.battle.pending_item(), Some(request));
        assert_eq!(f.battle.random_state(), random);
        assert_eq!(f.battle.ledger().grade(), grade);
        assert_eq!(serde_json::to_value(&f.candidate.party)?, party_before);
        assert!(!f.battle.all_divide_active());
        assert_eq!(f.battle.hourglass_remaining(), 0);

        let resumed = visit(&mut owner, &mut f, Input::default())?;
        assert!(!resumed.paused);
        assert!(owner.frame().is_none());
        assert_eq!(f.battle.pending_item(), Some(request));
        finish_release(&mut f.candidate, &mut f.battle, 300)?;
        assert_eq!(f.battle.pending_item(), None);
        assert_eq!(f.candidate.party.items[&item_key], 1);
        assert_eq!(f.field.items[&item_key], 2);
        assert_eq!(f.candidate.party.battles.items, f.field.battles.items);
        assert_eq!(f.battle.ledger().items[user.index()], 1);
        assert_eq!(f.battle.ledger().items[menu_actor.index()], 0);
        assert_eq!(f.battle.ledger().grade(), grade - 5);
        assert_eq!(f.battle.all_divide_active(), item == 38);
        assert_eq!(f.battle.hourglass_remaining() > 0, item == 39);
        assert!(!f.battle.is_diagnostic());
        for _ in 0..10 {
            step(&mut f.candidate, &mut f.battle)?;
        }
        assert_eq!(f.candidate.party.items[&item_key], 1);
        assert_eq!(f.battle.ledger().items[user.index()], 1);
    }
    Ok(())
}

#[test]
#[ignore = "requires current Items/profile/script publications; CPU only"]
fn diagnostic_after_successful_item_cannot_produce_a_committable_candidate() -> Result<()> {
    let mut f = Scenario::active(&[4, 1], 2)?;
    let (gel, gel_id) = f.item(1)?;
    let raine = native_key::<CharacterEntry>(&f.candidate.session, 4)?;
    let user = f.leader();
    f.use_item(user, gel_id)?;
    assert_eq!(f.candidate.party.items[&gel], 1);
    assert_eq!(f.battle.ledger().items[user.index()], 1);
    // A second use is queued against a stale quantity. The live core must
    // cancel at preflight, mark the skipped simulation diagnostic and continue.
    f.advance_until(300, |f| f.battle.can_queue_item(user))?;
    f.candidate.party.items.remove(&gel);
    let diagnostics = Diagnostics::new(false);
    f.battle.set_diagnostics(diagnostics.clone());
    f.use_item(user, gel_id)?;
    assert!(f.battle.is_diagnostic());
    assert!(!diagnostics.entries().is_empty());
    assert_eq!(f.battle.ledger().items[user.index()], 1);
    let outcome = escape(&mut f.candidate, &mut f.battle)?;
    assert_eq!(
        f.candidate
            .finish(&f.battle, &outcome)
            .err()
            .unwrap()
            .to_string(),
        "diagnostic battle cannot commit its candidate"
    );
    assert_eq!(f.field.items[&gel], 2);
    assert_eq!(f.field.battles.items.get(&raine).copied().unwrap_or(0), 0);
    Ok(())
}

#[test]
#[ignore = "requires current Conditions/items/profile/script publications; CPU only"]
fn live_item_conditions_export_base_only() -> Result<()> {
    use resonance_battle::{
        Element,
        conditions::{
            Condition::{Enchanted, Flare, PhysicalProtection, Quartz},
            ConditionSet,
        },
    };
    let mut f = Scenario::active(&[4, 1], 2)?;
    let user = f.leader();
    for original in [14, 18, 44] {
        let item = native_item_id(&f.candidate.session, original)?;
        give_item(&mut f.candidate.party, &f.candidate.session, original, 1)?;
        f.advance_until(300, |f| f.battle.can_queue_item(user))?;
        f.use_item(user, item)?;
    }
    let actor = f.actor(user);
    assert_eq!(f.battle.ledger().achievements[user.index()].potions, 2);
    let effects = ConditionSet::of(&[Flare, PhysicalProtection, Quartz, Enchanted]);
    assert_eq!(actor.conditions.base().intersection(effects), effects);
    assert_eq!(actor.elements.enchantment, Some(Element::Water));
    assert_eq!(
        f.candidate.conditions(&f.battle)[0],
        actor.conditions.effective()
    );
    let raine = f.member_index(4)?;
    f.candidate.party.members[raine].ailments.paralysis = true; // Controlled stale saved data.
    f.candidate.sync_party(&f.battle)?;
    assert_eq!(
        f.candidate.party.members[raine].ailments,
        Default::default()
    );

    Ok(())
}

#[test]
#[ignore = "requires current party/profile/script publications; CPU only"]
fn colette_critical_up_activation_and_finish_preserve_discovery_once() -> Result<()> {
    use resonance_content::ex_skills::Key;

    let recipe = Key::new("ex-skills/critical-up")?;
    let equipped = [
        Some(Key::new("ex-skills/strong")?),
        Some(Key::new("ex-skills/tough")?),
        None,
        None,
    ];
    for (remembered, recent) in [(false, false), (true, false), (true, true)] {
        let mut f = prepared_fixture_with_party(&[2, 1], 2, &[], |party, session, _| {
            let index = native_member(party, session, 2)?;
            let member = &mut party.members[index];
            member.ex_gems = [1, 1, 0, 0];
            member.ex_skills = equipped.clone();
            if remembered {
                member.compound_ex_skills.insert(recipe.clone());
            }
            if recent {
                member.recent_compound_ex_skills.insert(recipe.clone());
            }
            Ok(())
        })?;
        let owner = native_key::<CharacterEntry>(&f.candidate.session, 2)?;
        let member_index = f.member_index(2)?;
        let field_before = serde_json::to_value(&f.field)?;
        assert_eq!(
            f.candidate.new_ex_skills,
            if remembered {
                BTreeSet::new()
            } else {
                [owner.clone()].into()
            }
        );
        let check_discovery = |party: &Party| {
            let member = &party.members[member_index];
            assert!(member.compound_ex_skills.contains(&recipe));
            assert_eq!(
                member.recent_compound_ex_skills.contains(&recipe),
                !remembered || recent
            );
        };
        check_discovery(&f.candidate.party);
        assert_eq!(
            f.field.members[member_index]
                .compound_ex_skills
                .contains(&recipe),
            remembered
        );
        let colette = f.candidate.actor_for(2)?;
        let equipment = f.field.members[member_index]
            .equipment_traits(&f.candidate.menus)
            .critical_chance_bonus;
        assert_eq!(
            f.actor(colette).equipment.damage.critical_chance_bonus,
            equipment.saturating_add(5).min(100)
        );
        f.advance_until(300, |f| Ok(f.battle.phase() != BattlePhase::Entry))?;
        let restored = f.candidate.escape_save(&mut f.battle)?;
        check_discovery(&restored);
        assert_eq!(restored.members[member_index].ex_skills, equipped);
        assert_eq!(serde_json::to_value(&f.field)?, field_before);
    }
    Ok(())
}

#[test]
fn stealing_consumes_each_enemy_once_even_when_inventory_is_full() -> Result<()> {
    use resonance_battle::item::{StealRequest, Stolen};
    let Scenario { mut candidate, .. } = native_fixture(
        &[2],
        |party, session, menus| {
            party.items.clear();
            party.found_items.clear();
            party.recent_items.clear();
            let item = native_item(session, 10)?;
            menus.items.get_mut(&item).unwrap().category =
                symphonia_constants::ItemCategory::Unclassified;
            menus.presentation.items = Some(resonance_content::menu_data::ItemCaptions {
                items: [(
                    item,
                    Some(resonance_content::menu_data::ItemText {
                        name: "Panacea Bottle".into(),
                        description: Default::default(),
                        details: Default::default(),
                    }),
                )]
                .into(),
                item_categories: vec![],
                inventory_categories: vec![],
                item_group_prompt: None,
                item_bottle_count: None,
            });
            Ok(())
        },
        |mut actors, setup| {
            setup.enemies[0].steal = Some(native_item(native_session(), 10)?);
            setup.enemies[0].steal_chance = 21;
            duplicate_enemy(&mut actors, setup)?;
            native_battle(actors)
        },
    )?;
    let item = native_item(&candidate.session, 10)?;
    let first = candidate.setup.enemies[0].actor;
    let second = candidate.setup.enemies[1].actor;
    let monster = candidate.setup.enemies[0].reward.monster.clone();
    let drops = candidate.setup.enemies[0].reward.drops.clone();
    let user = ActorId::from_index(0)?;
    let attempt = |target, adjusted_roll, guaranteed| StealRequest {
        user,
        target,
        adjusted_roll,
        guaranteed,
        gald: false,
    };
    let miss = attempt(first, 21, false);
    let hit = attempt(first, 12, false);
    let already_taken = attempt(first, 0, true);
    let guaranteed = attempt(first, 21, true);
    let other = attempt(second, 21, true);
    assert!(candidate.steal(miss)?.is_none());
    assert!(candidate.party.items.is_empty());
    assert!(candidate.steal(hit)?.is_some());
    assert_eq!(candidate.party.items[&item], 1);
    assert!(candidate.party.found_items.contains(&item));
    assert_eq!(candidate.party.recent_items[0], item);
    assert!(candidate.party.monsters[&monster].steal);
    assert!(candidate.steal(already_taken)?.is_none());
    candidate.party.items.insert(item.clone(), 20);
    candidate.party.found_items.clear();
    candidate.party.recent_items.clear();
    assert!(candidate.steal(other)?.is_some());
    assert_eq!(candidate.party.items[&item], 20);
    assert!(candidate.party.found_items.is_empty() && candidate.party.recent_items.is_empty());
    candidate.party.items.remove(&item);
    assert!(candidate.steal(other)?.is_none());
    assert_eq!(candidate.setup.enemies[0].reward.drops, drops);
    // A guaranteed attempt cannot create an absent steal item.
    candidate.stolen_enemies.clear();
    Arc::get_mut(&mut candidate.setup).unwrap().enemies[0].steal = None;
    assert!(candidate.steal(guaranteed)?.is_none());
    // Rover can take Gald without an item; capacity still consumes the attempt.
    Arc::get_mut(&mut candidate.setup).unwrap().enemies[0]
        .reward
        .gald = 127;
    candidate.party.gald = 99_999_995;
    let rover = StealRequest {
        gald: true,
        ..guaranteed
    };
    assert_eq!(candidate.steal(rover)?, Some(Stolen::Gald(12)));
    assert_eq!(candidate.party.gald, 99_999_999);
    assert!(candidate.steal(rover)?.is_none());
    assert_eq!(candidate.setup.enemies[0].reward.gald, 127);

    candidate.stolen_enemies.remove(&second);
    Arc::get_mut(&mut candidate.setup).unwrap().enemies[1]
        .reward
        .gald = 127;
    candidate.party.gald = 500;
    candidate.party.items.insert(item.clone(), 20);
    assert_eq!(
        candidate.steal(StealRequest {
            target: second,
            ..rover
        })?,
        Some(Stolen::ItemAndGald("Panacea Bottle".into(), 12))
    );
    assert_eq!(candidate.party.gald, 512);
    assert_eq!(candidate.party.items[&item], 20);
    Ok(())
}

#[test]
#[ignore = "requires current Items/profile/script publications; CPU only"]
fn hourglass_stage_sample_survives_lifecycle_release_and_expiry() -> Result<()> {
    let mut f = prepared_fixture_with_party(&[1], 2, &[], |party, session, _| {
        party.items.clear();
        give_item(party, session, 39, 1)
    })?;
    let (hourglass, id) = f.item(39)?;
    f.enter()?;
    let user = f.leader();
    f.battle.queue_item(use_on_self(user, id))?;
    let mut released = false;
    let mut expired = false;
    for _ in 0..700 {
        let before = f.battle.hourglass_remaining();
        let frame = f.visit(Default::default(), &mut Display)?;
        assert_eq!(f.battle.phase(), resonance_battle::BattlePhase::Combat);
        let after = f.battle.hourglass_remaining();
        assert_eq!(frame.hourglass_remaining, after);
        match (before, after) {
            (0, 300) => {
                assert!(!released, "the item released more than once");
                assert_eq!(f.battle.snapshot().hourglass_remaining, 300);
                assert!(!f.candidate.party.items.contains_key(&hourglass));
                released = true;
            }
            (1, 0) => {
                assert!(released);
                assert_eq!(f.battle.snapshot().hourglass_remaining, 0);
                expired = true;
            }
            _ if expired => {
                assert_eq!(frame.hourglass_remaining, 0);
                assert!(!f.battle.is_diagnostic());
                return Ok(());
            }
            _ => {}
        }
    }
    anyhow::bail!("Hourglass lifecycle fixture did not release and expire")
}
