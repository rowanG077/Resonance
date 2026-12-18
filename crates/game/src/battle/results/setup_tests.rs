use super::item_tests::prepared_fixture_with_party;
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
            party.members[0].equipment[0] = Some(super::test_support::native_key(session, 136)?);
            let genis = &mut party.members[2];
            let owner = super::test_support::native_key::<CharacterEntry>(session, 3)?;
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
    let genis = fixture
        .candidate
        .setup
        .actors
        .iter()
        .find(|(_, character)| {
            character
                == &super::test_support::native_key::<CharacterEntry>(&fixture.candidate.session, 3)
                    .unwrap()
        })
        .unwrap()
        .0;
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
        let owner = super::test_support::native_key::<CharacterEntry>(&fixture.session, 1)?;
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
    const HEALER: u16 = 192;
    let mut fixture = prepared_fixture_with_party(&[8], 2, &[(8, 176)], |party, session, _| {
        party
            .raise_level(session, REGAL, 38, None, || 7)
            .map_err(anyhow::Error::msg)?;
        let member = &mut party.members[REGAL];
        let arte = super::test_support::native_key::<ArteEntry>(session, 176)?;
        member.techniques = [arte.clone()].into();
        member.shortcuts = [Some(arte), None, None, None];
        member.experience = session.experience[39] - 1;
        member.hp /= 2;
        party.settings.battle_controls = [0; 4];
        Ok(())
    })?;
    let healer = super::test_support::native_key::<ArteEntry>(
        &fixture.candidate.session,
        u32::from(HEALER),
    )?;
    let healer_id = TechniqueId(super::test_support::native_handle::<ArteEntry>(
        &fixture.candidate.session,
        u32::from(HEALER),
    )?);
    let item = super::test_support::native_key::<resonance_content::items::Entry>(
        &fixture.candidate.session,
        1,
    )?;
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
            assert!(regal.shortcuts.contains(&Some(healer.clone())));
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
    let shortcuts = completed.party.members[REGAL].shortcuts.clone();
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
    assert_eq!(saved.members[REGAL].shortcuts, shortcuts);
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
    let expected = shortcuts
        .into_iter()
        .map(|key| key.as_ref().map(id).transpose())
        .collect::<Result<Vec<_>>>()?;
    assert_eq!(
        next.battle.shortcuts(actor),
        Some(&<[Option<TechniqueId>; 4]>::try_from(expected).unwrap())
    );
    assert_eq!(next.battle.technique_uses(actor, healer_id), Some(0));
    Ok(())
}
