//! Result preparation, equipment, and reward feedback through CPU fixtures.
use super::{test_support::*, *};
mod equipment_model;
use resonance_battle::item::Provider;
use resonance_events::party::MonsterKnowledge;

#[test]
fn grade_shop_large_stacks_allow_item_use_and_magic_lens() -> Result<()> {
    let mut native = Native::new(&[1])?;
    native
        .party
        .new_game_plus
        .benefits
        .insert(resonance_content::grade::Benefit::ThirtyItems);
    native.stock(&[(1, 30), (37, 30)])?;
    let mut fixture = native.start()?;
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
        candidate.acquire_item(use_gel, false)?.consume(false);
        candidate.acquire_item(scan, true)?.consume(false);
        assert_eq!(candidate.party.items[&gel], count - 1);
        assert_eq!(candidate.party.items[&lens], count - 1);
    }
    candidate.party.new_game_plus.benefits.clear();
    candidate.party.items.insert(gel.clone(), 21);
    candidate.party.items.insert(lens.clone(), 21);
    assert!(candidate.acquire_item(use_gel, false).is_err());
    assert!(candidate.acquire_item(scan, true).is_err());
    Ok(())
}

resonance_content::scenarios! {
    setup { let mut native = Native::new(&[4, 1])?; }

    candidate_item_loans_preserve_authoritative_storage {
        native.stock(&[(1, 2), (37, 4)])?;
        let Scenario {
            mut candidate,
            field,
            ..
        } = native.start()?;
        let (gel, gel_id) = native_item_with_id(&candidate.session, 1)?;
        let (lens, lens_id) = native_item_with_id(&candidate.session, 37)?;
        let user = candidate.actor_for(4)?;
        let ordinary = candidate.actor_for(1)?;
        for actor in [user, ordinary] {
            drop(candidate.acquire_item(use_on_self(actor, gel_id), false)?);
            assert_eq!(candidate.party.items[&gel], 2);
        }
        let item = use_on_self(user, gel_id);
        for remaining in [Some(1), None] {
            candidate.acquire_item(item, false)?.consume(true);
            assert_eq!(candidate.party.items.get(&gel).copied(), remaining);
            assert!(candidate.party.battles.battle_gel_used);
        }
        assert_eq!(candidate.party.found_items, field.found_items);
        assert_eq!(candidate.party.recent_items, field.recent_items);
        assert_eq!(candidate.party.battles.items, field.battles.items);
        let before = serde_json::to_value(&candidate.party)?;
        assert!(candidate.acquire_item(item, false).is_err());
        assert_eq!(serde_json::to_value(&candidate.party)?, before);

        let enemy = &candidate.setup.enemies[0];
        let monster = enemy.reward.monster.clone();
        let scan = |user, target| Release {
            user,
            target,
            item: lens_id,
        };
        let enemy = enemy.actor;
        drop(candidate.acquire_item(scan(user, enemy), true)?);
        assert!(!candidate.party.monsters.contains_key(&monster));
        assert_eq!(candidate.party.items[&lens], 4);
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
            assert!(
                candidate.acquire_item(request, true).is_err(),
                "{request:?}"
            );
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
            let loan = candidate.acquire_item(scan(actor, enemy), true)?;
            assert_eq!(loan.consume(false), learned, "scan by {actor:?}");
            assert!(candidate.party.monsters[&monster].scanned);
            assert_eq!(candidate.party.monsters[&monster].location, location);
        }
        let knowledge = &candidate.party.monsters[&monster];
    } => [
        knowledge.drops => [true, false],
        knowledge.steal,
        knowledge.variant => 3,
        candidate.party.battles.items => field.battles.items,
    ];

    controlled_candidate_actor_identities_share_one_species_knowledge_row {
        native.stock(&[(37, 4)])?;
        // A second spawn shares the first enemy’s species.
        native.bindings.push(Default::default());
        let Scenario { mut candidate, .. } = native.start()?;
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
            let request = Release {
                user,
                target,
                item: lens_id,
            };
            let loan = candidate.acquire_item(request, true)?;
            assert_eq!(loan.consume(false), learned);
            assert_eq!(candidate.party.monsters.len(), rows + 1);
        }
    } => [
        candidate.party.monsters[&monster].scanned,
        candidate.party.monsters[&monster].location,
        !candidate.party.items.contains_key(&lens),
    ];
}

resonance_content::scenarios! {
    setup {
        let mut f = Scenario::active(&[4, 1], 2)?;
        let user = f.leader();
    }

    #[ignore = "requires current Items/profile/script publications; CPU only"]
    synchronous_item_release_spends_once_and_finish_maps_usage_to_character {
        let (gel, gel_id) = f.item(1)?;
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
        let outcome = f.candidate.finish_as_escaped(&mut f.battle)?;
        let completed = f.candidate.finish(&f.battle, &outcome)?;
        assert_eq!(completed.party.items[&gel], 1);
        assert!(completed.party.battles.battle_gel_used);
        assert_eq!(
            completed.party.battles.items[&raine],
            f.field.battles.items.get(&raine).copied().unwrap_or(0) + 1
        );
        observe!("unrelated counters after gel use";
            completed.party.battles.items.get(&lloyd) => f.field.battles.items.get(&lloyd);
            completed.party.battles.kills => f.field.battles.kills;
            completed.party.battles.deaths => f.field.battles.deaths;
            f.field.items[&gel] => 2;
        );
    }

    #[ignore = "requires current Items/profile/script publications; CPU only"]
    diagnostic_after_successful_item_cannot_produce_a_committable_candidate {
        let (gel, gel_id) = f.item(1)?;
        let raine = native_key::<CharacterEntry>(&f.candidate.session, 4)?;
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
        let outcome = f.candidate.finish_as_escaped(&mut f.battle)?;
        assert_eq!(
            f.candidate
                .finish(&f.battle, &outcome)
                .err()
                .unwrap()
                .to_string(),
            "diagnostic battle cannot commit its candidate"
        );
    } => [
        f.field.items[&gel] => 2,
        f.field.battles.items.get(&raine).copied().unwrap_or(0) => 0,
    ];

    #[ignore = "requires current Conditions/items/profile/script publications; CPU only"]
    live_item_conditions_export_base_only {
        use resonance_battle::{
            Element,
            conditions::{
                Condition::{Enchanted, Flare, PhysicalProtection, Quartz},
                ConditionSet,
            },
        };
        for original in [14, 18, 44] {
            let item = native_item_id(&f.candidate.session, original)?;
            give_item(&mut f.candidate.party, &f.candidate.session, original, 1)?;
            f.advance_until(300, |f| f.battle.can_queue_item(user))?;
            f.use_item(user, item)?;
        }
        let actor = f.actor(user);
        assert_eq!(f.battle.ledger().achievements[user].potions, 2);
        let effects = ConditionSet::of(&[Flare, PhysicalProtection, Quartz, Enchanted]);
        observe!("temporary combat buffs";
            actor.conditions.base().intersection(effects) => effects;
            actor.elements.enchantment => Some(Element::Water);
            f.candidate.conditions(&f.battle)[0] => actor.conditions.effective();
        );
        let raine = f.member_index(4)?;
        f.candidate.party.members[raine].ailments.paralysis = true; // Controlled stale saved data.
        f.candidate.sync_party(&f.battle)?;
        assert_eq!(
            f.candidate.party.members[raine].ailments,
            Default::default()
        );
    }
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
        let mut installed = Installed::new(&[4, 1], 2, &[])?;
        installed.party.items.clear();
        give_item(&mut installed.party, &installed.source.session, item, 2)?;
        let mut f = installed.start()?;
        let item_key = native_item(&f.candidate.session, item)?;
        let ui_item = f.candidate.session.rules.item_ui_handle(&item_key)?;
        f.enter()?;
        let user = f.leader();
        let menu_actor = f.actor_id(1);
        assert_ne!(user, menu_actor);
        assert!(f.battle.can_queue_item(user)?);
        let random = f.battle.random_state();
        let grade = f.battle.ledger().grade();
        let party_before = serde_json::to_value(&f.candidate.party)?;
        let mut owner = command::Owner::default();
        let admission = command::Frame::strip(menu_actor, ControllerPort::Three, 0xff);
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
            View::User(actors, _) if actors[0].actor == user && actors[0].eligible
        ));
        let strip = f.candidate.command_script().unwrap();
        assert_eq!(strip.ui.get("menu::battle_state::actor", 0), 0);
        let entered = visit(&mut owner, &mut f, confirm)?;
        assert!(entered.events.contains(&command::Event::Cue(2)));
        assert!(entered.paused);
        assert_eq!(owner.input_kind(), InputKind::SharedMenu);
        assert!(matches!(owner.frame().unwrap().view, View::Inventory(..)));
        assert_eq!(f.battle.pending_item(), None);

        let mut ready = false;
        for _ in 0..20 {
            let opened = visit(&mut owner, &mut f, Input::default())?;
            assert!(opened.paused);
            let View::Inventory(list, _) = owner.frame().unwrap().view else {
                panic!("item{item} lost inventory during opening");
            };
            assert_eq!(list.len(), 1);
            assert_eq!(list[0].id, ui_item);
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
            assert!(matches!(owner.frame().unwrap().view, View::Inventory(..)));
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
        f.finish_release(300)?;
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
            f.step()?;
        }
        assert_eq!(f.candidate.party.items[&item_key], 1);
        assert_eq!(f.battle.ledger().items[user.index()], 1);
    }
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
        let mut installed = Installed::new(&[2, 1], 2, &[])?;
        let index = native_member(&installed.party, &installed.source.session, 2)?;
        let member = &mut installed.party.members[index];
        member.ex_gems = [1, 1, 0, 0];
        member.ex_skills = equipped.clone();
        if remembered {
            member.compound_ex_skills.insert(recipe.clone());
        }
        if recent {
            member.recent_compound_ex_skills.insert(recipe.clone());
        }
        let mut f = installed.start()?;
        let owner = native_key::<CharacterEntry>(&f.candidate.session, 2)?;
        let actor = f
            .candidate
            .setup
            .actor(&owner)
            .context("missing EX owner")?;
        let member_index = f.member_index(2)?;
        let field_before = serde_json::to_value(&f.field)?;
        let expected = (!remembered)
            .then_some(actor)
            .into_iter()
            .collect::<ActorSet>();
        assert_eq!(f.candidate.new_ex_skills, expected);
        let check_discovery = |party: &Party| {
            let member = &party.members[member_index];
            observe!("compound EX discovery";
                member.compound_ex_skills.contains(&recipe);
                member.recent_compound_ex_skills.contains(&recipe) => !remembered || recent;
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
            .equipment_traits(&f.candidate.session.rules)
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
    let mut native = Native::encounter(&[2], 2)?;
    native.party.items.clear();
    native.party.found_items.clear();
    native.party.recent_items.clear();
    let item = native_item(native_session(), 10)?;
    native.menus.items.get_mut(&item).unwrap().category =
        symphonia_constants::ItemCategory::Unclassified;
    native.menus.presentation.items = Some(resonance_content::menu_data::ItemCaptions {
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
    let item = native_item(native_session(), 10)?;
    let Scenario { mut candidate, .. } = native.stage(|_, setup| {
        for enemy in &mut setup.enemies {
            enemy.steal = Some(item.clone());
            enemy.steal_chance = 21;
        }
    })?;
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
    observe!(candidate.steal(other)?.is_none(), candidate.setup.enemies[0].reward.drops => drops);
    // A guaranteed attempt cannot create an absent steal item.
    candidate.stolen_enemies = Default::default();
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

    candidate.stolen_enemies.remove(second);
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
    observe!(candidate.party.gald => 512, candidate.party.items[&item] => 20);
    Ok(())
}

#[test]
#[ignore = "requires current Items/profile/script publications; CPU only"]
fn hourglass_stage_sample_survives_lifecycle_release_and_expiry() -> Result<()> {
    let mut installed = Installed::new(&[1], 2, &[])?;
    installed.party.items.clear();
    give_item(&mut installed.party, &installed.source.session, 39, 1)?;
    let mut f = installed.start()?;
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
                observe!(released, f.battle.snapshot().hourglass_remaining => 0);
                expired = true;
            }
            _ if expired => {
                observe!(frame.hourglass_remaining => 0, !f.battle.is_diagnostic());
                return Ok(());
            }
            _ => {}
        }
    }
    anyhow::bail!("Hourglass lifecycle fixture did not release and expire")
}
