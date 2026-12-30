use super::test_support::{native_handle, native_key, prepared_fixture_with_party};
use super::*;
use resonance_battle::TechniqueId;
use resonance_content::menu_data::ex_effect as ex;
use resonance_events::party::StatBuff;

#[test]
#[ignore = "requires prepared battle assets; CPU only"]
fn startup_normalizes_formation_identities_and_preserves_reserve_and_absent_members() -> Result<()>
{
    let fixture =
        prepared_fixture_with_party(&[9, 2, 1, 3, 4, 5], 2, &[], |party, session, menus| {
            for member in &mut party.members {
                member.queued_buffs.insert(StatBuff::DefenseUp);
            }
            party.members[0].equipment[0] = Some(native_key(session, 136)?);
            let genis = &mut party.members[2];
            let owner = native_key::<CharacterEntry>(session, 3)?;
            let skill = menus.ex_skills.characters[&owner].levels[2]
                .iter()
                .find(|key| {
                    menus.ex_skills.skills[*key]
                        .effects
                        .contains(&ex::ADDITIONAL_COMBO)
                })
                .context("Genis level3 additional-combo skill is missing")?;
            genis.ex_skills[0] = Some(skill.clone());
            genis.ex_gems[0] = 3;
            genis.technique_balance = -99;
            Ok(())
        })?;
    assert!(fixture.candidate.party.battles.lloyd_non_wooden_blade_used);
    assert!(!fixture.field.battles.lloyd_non_wooden_blade_used);
    let genis = fixture.candidate.actor_for(3)?;
    assert_eq!(fixture.field.members[2].technique_balance, -99);
    assert_eq!(fixture.candidate.party.members[2].technique_balance, -100);
    assert_eq!(
        fixture.battle.actors()[genis.index()]
            .equipment
            .contact
            .technique_balance,
        -100
    );
    for (index, member) in fixture.candidate.party.members.iter().enumerate() {
        assert_eq!(
            member.queued_buffs,
            if [0, 1, 2, 8].contains(&index) {
                Default::default()
            } else {
                [StatBuff::DefenseUp].into()
            }
        );
    }
    assert!(
        fixture
            .field
            .members
            .iter()
            .all(|member| member.queued_buffs == [StatBuff::DefenseUp].into())
    );
    Ok(())
}

#[test]
#[ignore = "requires current victory publications; CPU only"]
fn declared_unsupported_victory_poses_keep_postures_but_missing_selected_media_is_fatal()
-> Result<()> {
    use resonance_content::diagnostics::Diagnostics;
    const UNSUPPORTED: &str = "test unsupported native victory capability";
    let load = |paranoid| -> Result<super::test_support::LoadedFixture> {
        let mut fixture = super::item_tests::load_fixture(
            &[1],
            2,
            &[],
            Diagnostics::new(paranoid),
            |_, _, _, _, _| Ok(()),
        )?;
        fixture.inputs.victory.groups.clear();
        Ok(fixture)
    };
    for paranoid in [false, true] {
        let healthy = load(paranoid)?.prepare(2500, |sound| Ok(Some(sound)))?;
        assert!(!healthy.candidate.setup.performances.is_empty());
        let mut fixture = load(paranoid)?;
        let owner = native_key::<CharacterEntry>(&fixture.session, 1)?;
        for row in &mut fixture.inputs.victory.ordinary {
            if row.character == owner {
                row.unsupported_reason = Some(UNSUPPORTED.into());
            }
        }
        let unsupported = fixture.prepare(2500, |sound| Ok(Some(sound)));
        if paranoid {
            let error = unsupported
                .err()
                .context("declared unsupported victory unexpectedly prepared in paranoid mode")?;
            assert!(format!("{error:#}").contains(UNSUPPORTED), "{error:#}");
        } else {
            let mut fixture = unsupported?;
            assert!(fixture.battle.diagnostics().has_errors());
            assert!(fixture.battle.diagnostics().entries().iter().any(|entry| {
                entry.scope == "native victory capability" && entry.message.contains(UNSUPPORTED)
            }));
            assert!(fixture.candidate.setup.performances.is_empty());
            assert_eq!(fixture.candidate.setup.postures.len(), 1);
            fixture
                .candidate
                .select_victory(&fixture.battle, victory_selection::Selection::Solo(0))?;
            assert_eq!(fixture.candidate.selection().unwrap().pose, None);
        }
        let mut fixture = load(paranoid)?;
        let missing: Vec<_> = fixture
            .inputs
            .victory
            .ordinary
            .iter()
            .filter(|row| row.character == owner)
            .map(|row| row.motion.clone())
            .collect();
        assert!(!missing.is_empty());
        for path in &missing {
            fixture.inputs.files.remove(path);
        }
        let error = fixture
            .prepare(2500, |sound| Ok(Some(sound)))
            .err()
            .context("missing selected victory unexpectedly prepared")?;
        let error = format!("{error:#}");
        assert!(error.contains("selected victory"), "{error}");
        assert!(
            missing
                .iter()
                .any(|path| { error.contains(&format!("unprepared cooked resource {path}")) }),
            "{error}"
        );
    }
    Ok(())
}

#[test]
#[ignore = "requires current battle, item and progression publications; CPU only"]
fn victory_commits_item_rewards_and_learned_techniques_once() -> Result<()> {
    use resonance_battle::{Control, Side, item::Release};
    const REGAL: usize = 7;
    const HEALER: u32 = 192;
    let mut fixture = prepared_fixture_with_party(&[8], 2, &[(8, 176)], |party, session, _| {
        party
            .raise_level(session, REGAL, 38, None, || 7)
            .map_err(anyhow::Error::msg)?;
        let member = &mut party.members[REGAL];
        let arte = native_key::<ArteEntry>(session, 176)?;
        member.techniques = [arte.clone()].into();
        member.set_active_shortcuts([Some(arte), None, None, None]);
        member.experience = session.experience[39] - 1;
        member.hp /= 2;
        party.settings.battle_controls = [0; 4];
        Ok(())
    })?;
    let session = &fixture.candidate.session;
    let healer = native_key::<ArteEntry>(session, HEALER)?;
    let healer_id = TechniqueId(native_handle::<ArteEntry>(session, HEALER)?);
    let item = super::item_tests::native_item(session, 1)?;
    let item_id = fixture.candidate.menus.item_ui_handle(&item)?;
    let actor = fixture.candidate.setup.actors[0].0;
    assert_eq!(
        fixture.battle.technique_is_current(actor, healer_id),
        Some(false)
    );
    let before_items = fixture.candidate.party.items[&item];
    let before_battles = fixture.field.battles.total;
    let mut item_started = false;
    let mut item_used = false;
    let mut result_updates = 0;
    let mut awards = None;
    let mut outcome = None;
    for _ in 0..4000 {
        if !item_started && fixture.battle.phase() != BattlePhase::Entry {
            fixture.battle.queue_item(Release {
                user: actor,
                target: actor,
                item: item_id,
            })?;
            item_started = true;
        }
        let frame = fixture.lifecycle.step(
            &mut fixture.battle,
            crate::battle::lifecycle::Input {
                confirm: result_updates >= 30,
                ..Default::default()
            },
            &mut fixture.candidate,
            &mut super::item_tests::Display,
        )?;
        if !item_used && fixture.battle.ledger().items[actor.index()] == 1 {
            item_used = true;
            assert_eq!(fixture.candidate.party.items[&item], before_items - 1);
            fixture.battle.set_control_mode(actor, Control::Auto)?;
            for (index, enemy) in fixture.battle.actors().to_vec().iter().enumerate() {
                if enemy.side == Side::Enemy {
                    fixture.battle.set_actor_vitals(
                        ActorId::from_index(index)?,
                        1,
                        enemy.equipment.max_hp,
                        enemy.tp,
                        enemy.equipment.max_tp,
                    )?;
                }
            }
        }
        if let Some(pending) = fixture.candidate.pending_results() {
            result_updates += 1;
            let regal = &pending.party.members[REGAL];
            let current = (pending.party.gald, regal.experience);
            assert_eq!(*awards.get_or_insert(current), current);
            assert_eq!(pending.party.battles.total, before_battles + 1);
            assert_eq!(regal.level, 39);
            assert!(regal.techniques.contains(&healer));
            assert!(regal.active_shortcuts().contains(&Some(healer.clone())));
            assert_eq!(
                fixture.battle.technique_is_current(actor, healer_id),
                Some(false)
            );
        }
        if frame.outcome.is_some() {
            outcome = frame.outcome;
            break;
        }
    }
    let outcome = outcome.context("victory did not finish")?;
    assert!(item_used && result_updates >= 30);
    assert_eq!(fixture.battle.phase(), BattlePhase::Finished);
    assert!(fixture.candidate.pending_results().unwrap().accepted);
    let library = fixture
        .candidate
        .session
        .namespace
        .clone()
        .context("fixture namespace is missing")?;
    let completed = fixture.candidate.finish(&fixture.battle, &outcome)?;
    assert_eq!(completed.result, BattleResult::Victory);
    assert_eq!(
        (
            completed.party.gald,
            completed.party.members[REGAL].experience
        ),
        awards.unwrap()
    );
    assert_eq!(completed.party.battles.total, before_battles + 1);
    assert_eq!(completed.party.items[&item], before_items - 1);
    let techniques = completed.party.members[REGAL].techniques.clone();
    let shortcuts = completed.party.members[REGAL].active_shortcuts();
    let mut field = super::strategy_tests::field_call(fixture.field, library)?;
    let request = field
        .world
        .battle_request
        .take()
        .context("missing field caller")?;
    completed.commit(&mut field.world, &request)?;
    let saved: Party =
        serde_json::from_slice(&serde_json::to_vec(field.world.party.as_ref().unwrap())?)?;
    assert_eq!(saved.items[&item], before_items - 1);
    assert_eq!(saved.members[REGAL].techniques, techniques);
    assert_eq!(saved.members[REGAL].active_shortcuts(), shortcuts);
    let next = prepared_fixture_with_party(&[8], 2, &[], |party, _, _| {
        *party = saved;
        Ok(())
    })?;
    let actor = next.candidate.setup.actors[0].0;
    let catalogue = next.candidate.session.catalogue::<ArteEntry>()?;
    let id = |key: &ArteKey| -> Result<TechniqueId> {
        Ok(TechniqueId(u16::try_from(catalogue.resolve(key)?)?))
    };
    let expected = techniques
        .iter()
        .map(id)
        .collect::<Result<std::collections::BTreeSet<_>>>()?;
    assert_eq!(next.battle.current_techniques(actor), Some(&expected));
    assert_eq!(
        next.candidate.party.members[REGAL].active_shortcuts(),
        shortcuts
    );
    for key in shortcuts.iter().flatten() {
        assert_eq!(
            next.battle.technique_is_current(actor, id(key)?),
            Some(true)
        );
    }
    assert_eq!(next.battle.technique_uses(actor, healer_id), Some(0));
    Ok(())
}

#[test]
fn scripted_reserve_battle_restores_field_settings_and_resumes_with_the_outcome() -> Result<()> {
    use crate::menu_fixture::character;
    use resonance_events::{EventRuntime, GameWorld, ResourceLibrary};
    use symphonia_script::{Program, Width};

    let mut modules = resonance_script_content::modules();
    modules.insert(
        "bridge".into(),
        r#"
        script field;
        use game::battle;
        use game::party;
        use game::story;
        asset Foes: battle::Formation = "battle/formations/test-1";
        asset Arena: battle::Arena = "battle/arenas/test";
        pub task run() {
            let leader = party::leader();
            let reserve = party::formation_at(4);
            let fighter = battle::Fighter::Member(reserve, battle::Control::SemiAuto);
            let empty = battle::Fighter::Empty;
            let options = battle::Options {
                coliseum: true,
                music: battle::Theme::Default,
                lineup: battle::Lineup::Selected([fighter, empty, empty, empty]),
            };
            let result = await battle::start_with(Foes, Arena, battle::DefeatPolicy::ResumeEvent, options);
            if result != battle::Outcome::Defeat { return; }
            party::recover(reserve);
            story::set_named_flag("test/tried", party::leader() == leader);
        }
    "#
        .into(),
    );

    let program = crate::authored::compile_field("bridge", &modules)?;
    let mut initial = Party::new(test_support::native_session(), Default::default())?;
    initial.formation = (1..=5).map(character).collect();
    initial.field_leader = Some(character(2));
    initial.settings.battle_controls[0] = 2;
    let reserve = character(5);
    let mut world = GameWorld::default();
    world.input_enabled = true;
    world.party = Some(initial.clone());
    let resources = ResourceLibrary {
        library: Some(test_support::native_library().clone()),
        ..Default::default()
    };
    let idle = Program::decode(&[0, 4, 0, 0, 0, 0, 0, 0, 0x20, 0xff])?;
    let mut runtime = EventRuntime::with_state(
        Arc::new(idle),
        Arc::new(resources),
        world,
        Default::default(),
    )?;
    let unchanged = |world: &GameWorld| {
        let party = world.party.as_ref().unwrap();
        assert_eq!(party.formation, initial.formation);
        assert_eq!(party.field_leader, initial.field_leader);
        assert_eq!(party.battle_rules, initial.battle_rules);
        assert_eq!(
            party.settings.battle_controls,
            initial.settings.battle_controls
        );
    };
    runtime.start_authored(program.clone(), "bridge::run", &[])?;
    runtime.step()?;
    unchanged(&runtime.world);
    let request = runtime.world.battle_request.take().unwrap();
    let field = runtime.world.party.as_ref().unwrap();
    assert_eq!(
        request.selected_members().unwrap(),
        std::slice::from_ref(&reserve)
    );
    let mut candidate = request.battle_party(field);
    assert_eq!(candidate.formation, [reserve.clone()]);
    assert_eq!(candidate.field_leader.as_ref(), Some(&reserve));
    assert!(candidate.battle_rules.coliseum);
    assert_eq!(candidate.settings.battle_controls[0], 1);
    let index = candidate.member_index(&reserve).unwrap();
    candidate.members[index].hp = 0;
    candidate.gald += 10;
    Completed {
        party: candidate,
        gameplay_random: runtime.world.gameplay_random,
        result: BattleResult::Defeat,
    }
    .commit(&mut runtime.world, &request)?;
    runtime.step()?;
    runtime.step()?;
    unchanged(&runtime.world);
    let party = runtime.world.party.as_ref().unwrap();
    assert_eq!(party.gald, initial.gald + 10);
    assert_eq!(
        party.members[index].hp,
        party.members[index].maximum_vitals()[0]
    );
    assert!(party.travel.named_flags.contains("test/tried"));
    assert_eq!(runtime.memory().read(0x24, Width::S32).unwrap(), 0);

    let task = runtime.start_authored(program.clone(), "bridge::run", &[])?;
    runtime.step()?;
    assert!(runtime.battle_pending());
    runtime.cancel_authored(task)?;
    assert!(runtime.world.battle_request.is_none());
    unchanged(&runtime.world);

    runtime.start_authored(program, "bridge::run", &[])?;
    runtime.step()?;
    assert!(runtime.skip_battle_as_victory().unwrap());
    unchanged(&runtime.world);
    let stats = &runtime.world.party.as_ref().unwrap().battles;
    assert_eq!(stats.count(Some(&reserve)), 1);
    assert_eq!(stats.count(Some(&character(1))), 0);
    Ok(())
}
