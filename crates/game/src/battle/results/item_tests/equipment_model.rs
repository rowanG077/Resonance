//! Cooked equipment-bank composition through the production Candidate path.
use super::*;
use crate::menu::{Input, MenuAction};
use anyhow::{Context, Result};
use resonance_battle::{ActionId, Activity, ActorId, ButtonInput, ContactSource, ControlInput};

#[test]
#[ignore = "requires current cooked equipment resources; CPU only"]
fn equipped_arm_item_transfers_between_members_and_commits_without_inventory_stock() -> Result<()> {
    let PreparedFixture {
        mut candidate,
        mut battle,
        field,
        ..
    } = prepared_fixture_with_party(&[1, 7], 0, &[], |party, session, _| {
        party.items.retain(|item, _| {
            session.items[item].equipment_kind != Some(symphonia_constants::EquipmentClass::Arm)
        });
        let lloyd = party
            .member_index(&native_key::<CharacterEntry>(session, 1)?)
            .map_err(anyhow::Error::msg)?;
        let presea = party
            .member_index(&native_key::<CharacterEntry>(session, 7)?)
            .map_err(anyhow::Error::msg)?;
        party.members[lloyd].equipment[5] = Some(native_item(session, 367)?);
        party.members[presea].equipment[5] = None;
        Ok(())
    })?;
    let arm = native_item(&candidate.session, 367)?;
    let members = [1, 7].map(|id| {
        candidate
            .party
            .member_index(&native_key::<CharacterEntry>(&candidate.session, id).unwrap())
            .unwrap()
    });
    assert!(!candidate.party.items.contains_key(&arm));
    enter_battle(&mut candidate, &mut battle)?;
    let before = battle.snapshot();
    let (mut page, mut character) = candidate.begin_equipment(&mut battle, 0)?;
    for _ in 0..12 {
        candidate.step_equipment(&mut battle, &mut page, &mut character, Input::default())?;
    }
    // Arm row, unequip Lloyd, page to Presea, open its list and choose the returned item.
    for action in [
        MenuAction::Down,
        MenuAction::Down,
        MenuAction::Down,
        MenuAction::Alternate,
        MenuAction::PageDown,
        MenuAction::Confirm,
        MenuAction::Confirm,
    ] {
        candidate.step_equipment(&mut battle, &mut page, &mut character, Some(action))?;
    }
    assert_eq!(character, 1);
    let draft = candidate.menu_party.as_ref().unwrap();
    assert_eq!(
        members.map(|member| draft.members[member].equipment[5].clone()),
        [None, Some(arm.clone())]
    );
    assert!(!draft.items.contains_key(&arm));
    assert_eq!(
        members.map(|member| candidate.party.members[member].equipment[5].clone()),
        [Some(arm.clone()), None]
    );
    assert_eq!(battle.snapshot().actors, before.actors);
    let expected_defense =
        members.map(|member| draft.members[member].stats(&candidate.menus).defense);
    close_equipment(&mut candidate, &mut battle, &mut page, &mut character)?;
    assert_eq!(
        members.map(|member| candidate.party.members[member].equipment[5].clone()),
        [None, Some(arm.clone())]
    );
    assert!(!candidate.party.items.contains_key(&arm));
    for (slot, defense) in expected_defense.into_iter().enumerate() {
        let actor = candidate.setup.actors[slot].0;
        assert_eq!(
            battle.actors()[actor.index()].equipment.stats.defense,
            i32::from(defense)
        );
    }
    assert!(!battle.is_diagnostic());
    let outcome = escape(&mut candidate, &mut battle)?;
    let completed = candidate.finish(&battle, &outcome)?;
    assert_eq!(
        members.map(|member| completed.party.members[member].equipment[5].clone()),
        [None, Some(arm.clone())]
    );
    assert!(!completed.party.items.contains_key(&arm));
    assert_eq!(
        members.map(|member| field.members[member].equipment[5].clone()),
        [Some(arm.clone()), None]
    );
    Ok(())
}

fn strike(
    candidate: &mut Candidate,
    battle: &mut Battle,
    actor: ActorId,
    previous: Option<ActionId>,
) -> Result<(ActionId, resonance_battle::ActionKey)> {
    for _ in 0..600 {
        let press = !matches!(
            battle.activity(actor),
            Activity::Action | Activity::Recovering
        );
        let cues = candidate.world_update(
            battle,
            BattleInput::from(ControlInput {
                attack: ButtonInput {
                    pressed: press,
                    held: press,
                    released: false,
                },
                ..ControlInput::neutral(actor)
            }),
        )?;
        for cue in cues {
            if let Cue::Hit {
                source:
                    ContactSource::Melee {
                        actor: owner,
                        action,
                    },
                result,
                ..
            } = cue
                && owner == actor
                && Some(action) != previous
                && result.hp_change < 0
            {
                return Ok((
                    action,
                    battle
                        .action_definition(action)
                        .context("strike action ended before its contact")?,
                ));
            }
        }
    }
    let frame = battle.snapshot();
    let state = &frame.actors[actor.index()];
    anyhow::bail!(
        "Lloyd did not land a new prepared melee attack: activity {:?}, HP {}, position {:?}, result {:?}",
        state.activity,
        state.hp,
        state.position,
        frame.recognized_result
    )
}

/// Swapping weapons during a strike preserves its active contacts and enchantment.
#[test]
#[ignore = "requires current cooked party/profile publications; CPU only"]
fn weapon_swap_preserves_active_contacts_and_native_state() -> Result<()> {
    let PreparedFixture {
        mut candidate,
        mut battle,
        ..
    } = prepared_fixture_with_party(&[1, 2], 0, &[], |party, session, _| {
        party.settings.battle_controls[0] = 1;
        party.settings.preferences.battle_rank = 2;
        let lloyd = party
            .member_index(&native_key::<CharacterEntry>(session, 1)?)
            .map_err(anyhow::Error::msg)?;
        party.members[lloyd].equipment[0] = Some(native_item(session, 135)?);
        party.members[lloyd].equipment[5] = Some(native_item(session, 367)?);
        party
            .change_item(session, &native_item(session, 136)?, 1)
            .map_err(anyhow::Error::msg)?;
        party
            .change_item(session, &native_item(session, 44)?, 1)
            .map_err(anyhow::Error::msg)?;
        Ok(())
    })?;
    let lloyd = native_key::<CharacterEntry>(&candidate.session, 1)?;
    let member = candidate
        .party
        .member_index(&lloyd)
        .map_err(anyhow::Error::msg)?;
    let enchant = native_item_id(&candidate.session, 44)?;
    let replacement = native_item(&candidate.session, 136)?;
    enter_battle(&mut candidate, &mut battle)?;

    let actor = candidate
        .setup
        .actors
        .iter()
        .find(|(_, character)| character == &lloyd)
        .map(|&(actor, _)| actor)
        .context("missing Lloyd actor")?;
    release(
        &mut candidate,
        &mut battle,
        Release {
            user: actor,
            target: actor,
            item: enchant,
        },
    )?;
    let enchantment = battle.actors()[actor.index()].elements.enchantment;
    assert_eq!(enchantment, Some(resonance_battle::Element::Water));
    let conditions = battle.actors()[actor.index()].conditions.clone();
    refresh_equipment(&mut candidate, &mut battle)?;
    assert_eq!(
        battle.actors()[actor.index()].elements.enchantment,
        enchantment
    );
    assert_eq!(battle.actors()[actor.index()].conditions, conditions);
    // Reach a real contact through SemiAuto approach and the prepared normal action.
    // Swap while that admitted action still owns its contact window.
    let (admitted, definition) = strike(&mut candidate, &mut battle, actor, None)?;
    let (mut page, mut character) = candidate.begin_equipment(&mut battle, 0)?;
    for _ in 0..12 {
        candidate.step_equipment(&mut battle, &mut page, &mut character, Input::default())?;
    }
    let age_before = battle
        .action_age(admitted)
        .context("normal ended before equipment page")?;
    let elements_before = battle.actors()[actor.index()].elements;
    let conditions_before = battle.actors()[actor.index()].conditions.clone();
    assert!(
        candidate
            .menu_party
            .as_mut()
            .unwrap()
            .equip_slot(&candidate.session, member, 0, Some(&replacement))
            .map_err(anyhow::Error::msg)?
    );
    close_equipment(&mut candidate, &mut battle, &mut page, &mut character)?;
    assert_eq!(battle.action_definition(admitted), Some(definition));
    assert_eq!(battle.action_age(admitted), Some(age_before));
    assert_eq!(
        battle.actors()[actor.index()].elements.action,
        elements_before.action
    );
    assert_eq!(
        battle.actors()[actor.index()].elements.enchantment,
        enchantment
    );
    assert_eq!(battle.actors()[actor.index()].conditions, conditions_before);
    assert_eq!(
        candidate.party.members[member].equipment[0],
        Some(replacement)
    );

    let (next, _) = strike(&mut candidate, &mut battle, actor, Some(admitted))?;
    assert_ne!(next, admitted);
    assert!(!battle.is_diagnostic());

    Ok(())
}

#[test]
#[ignore = "requires current cooked equipment resources; CPU only"]
fn missing_required_actor_resources_abort_preparation() -> Result<()> {
    for broken in [Some(135), Some(136), Some(356), None] {
        for paranoid in [false, true] {
            let diagnostics = Diagnostics::new(paranoid);
            let loaded = load_fixture(
                &[1, 9],
                0,
                &[],
                diagnostics.clone(),
                |party, session, _, snapshot, modification| {
                    use resonance_content::battle_model::document as models;
                    let write = |path: &str, value: &serde_json::Value| -> Result<()> {
                        let path = modification.join(path);
                        std::fs::create_dir_all(path.parent().unwrap())?;
                        std::fs::write(path, serde_json::to_vec(value)?)?;
                        Ok(())
                    };
                    party.settings.battle_controls[0] = 1;
                    let lloyd = party
                        .member_index(&native_key::<CharacterEntry>(session, 1)?)
                        .map_err(anyhow::Error::msg)?;
                    let kratos = party
                        .member_index(&native_key::<CharacterEntry>(session, 9)?)
                        .map_err(anyhow::Error::msg)?;
                    party.members[lloyd].equipment[0] = Some(native_item(session, 135)?);
                    party.members[kratos].equipment[5] = Some(native_item(session, 356)?);
                    party.items.insert(native_item(session, 136)?, 1);
                    let Some(broken) = broken else {
                        for owner in [1, 9] {
                            let owner = native_key::<CharacterEntry>(session, owner)?;
                            let costume = &party.member(&owner).context("missing member")?.costume;
                            let key = snapshot
                                .library()
                                .catalogue::<resonance_content::costumes::Entry>()?
                                .get(costume)?
                                .battle
                                .as_ref()
                                .context("missing battle body")?;
                            let mut definition = snapshot
                                .library()
                                .catalogue::<models::PartyDefinition>()?
                                .get(key)?
                                .clone();
                            definition.parts[0].mesh = "battle/party/missing-actor.glb".into();
                            write(&key.entry_path(), &serde_json::to_value(definition)?)?;
                        }
                        return Ok(());
                    };
                    // An unused reserve weapon has valid metadata but missing media.
                    let genis = native_key::<CharacterEntry>(session, 3)?;
                    let irrelevant = party.member(&genis).unwrap().equipment[0].as_ref().unwrap();
                    assert!([1, 9].into_iter().all(|owner| {
                        !session.items[irrelevant]
                            .allowed_characters
                            .contains(&native_key::<CharacterEntry>(session, owner).unwrap())
                    }));
                    let entry = snapshot
                        .library()
                        .catalogue::<resonance_content::items::Entry>()?
                        .get(irrelevant)?;
                    let key = entry.model.as_ref().context("missing reserve model")?;
                    let mut definition = snapshot
                        .library()
                        .catalogue::<models::WeaponDefinition>()?
                        .get(key)?
                        .clone();
                    for part in definition
                        .parts
                        .values_mut()
                        .flat_map(|model| &mut model.layers)
                    {
                        part.scene.mesh =
                            "meshes/equipment/missing-irrelevant-equipment.glb".into();
                    }
                    write(&key.entry_path(), &serde_json::to_value(definition)?)?;
                    let item = native_item(session, broken)?;
                    let mut entry = snapshot
                        .library()
                        .catalogue::<resonance_content::items::Entry>()?
                        .get(&item)?
                        .clone();
                    if broken == 136 {
                        assert_eq!(
                            session.items[&item].equipment_kind,
                            Some(symphonia_constants::EquipmentClass::Weapon)
                        );
                        let key = entry.model.as_ref().context("missing equipment")?;
                        let mut equipment = snapshot
                            .library()
                            .catalogue::<models::WeaponDefinition>()?
                            .get(key)?
                            .clone();
                        for model in equipment.parts.values_mut() {
                            model.layers.clear();
                        }
                        write(&key.entry_path(), &serde_json::to_value(equipment)?)?;
                    } else {
                        entry.model = Some(models::EquipmentKey::new(format!(
                            "meshes/equipment/missing-required-equipment-{broken}"
                        ))?);
                        write(&item.entry_path(), &serde_json::to_value(entry)?)?;
                    }
                    Ok(())
                },
            )
            .and_then(|loaded| loaded.prepare(2500, |sound| Ok(Some(sound))));
            let error = loaded
                .err()
                .context("preparation accepted missing required actor resources")?;
            let expected = broken.map_or_else(
                || "missing-actor.glb".into(),
                |item| {
                    if item == 136 {
                        "empty battle model".into()
                    } else {
                        item.to_string()
                    }
                },
            );
            assert!(format!("{error:#}").contains(&expected), "{error:#}");
        }
    }
    Ok(())
}
