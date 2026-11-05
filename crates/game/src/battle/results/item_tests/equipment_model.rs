//! Cooked equipment-bank composition through the production Candidate path.
use super::*;
use crate::menu::{MenuAction::*, Page};
use anyhow::{Context, Result};
use resonance_battle::{ActionId, Activity, ActorId, ButtonInput, ContactSource, ControlInput};

impl Scenario {
    fn open_equipment(&mut self) -> Result<()> {
        self.open(Page::Equip, 0)?;
        for _ in 0..12 {
            self.candidate.update_editor(&mut self.battle, None)?;
        }
        Ok(())
    }
}

#[test]
#[ignore = "requires current cooked equipment resources; CPU only"]
fn equipped_arm_item_transfers_between_members_and_commits_without_inventory_stock() -> Result<()> {
    let mut f = prepared_fixture_with_party(&[1, 7], 0, &[], |party, session, _| {
        party.items.retain(|item, _| {
            session.items[item].equipment_kind != Some(symphonia_constants::EquipmentClass::Arm)
        });
        let lloyd = native_member(party, session, 1)?;
        let presea = native_member(party, session, 7)?;
        party.members[lloyd].equipment[5] = Some(native_item(session, 367)?);
        party.members[presea].equipment[5] = None;
        Ok(())
    })?;
    let arm = native_item(&f.candidate.session, 367)?;
    let members =
        [1, 7].map(|id| native_member(&f.candidate.party, &f.candidate.session, id).unwrap());
    let arms = |party: &Party| members.map(|member| party.members[member].equipment[5].clone());
    assert!(!f.candidate.party.items.contains_key(&arm));
    f.enter()?;
    let before = f.battle.snapshot();
    f.open_equipment()?;
    // Arm row, unequip Lloyd, page to Presea, open its list and choose the returned item.
    f.edit_all(&[Down, Down, Down, Alternate, PageDown, Confirm, Confirm])?;
    assert_eq!(f.candidate.editor_character(), Some(1));
    let draft = f.candidate.menu_party.as_ref().unwrap();
    assert_eq!(arms(draft), [None, Some(arm.clone())]);
    assert!(!draft.items.contains_key(&arm));
    assert_eq!(arms(&f.candidate.party), [Some(arm.clone()), None]);
    assert_eq!(f.battle.snapshot().actors, before.actors);
    let expected_defense =
        members.map(|member| draft.members[member].stats(&f.candidate.menus).defense);
    close_equipment(&mut f.candidate, &mut f.battle)?;
    assert_eq!(arms(&f.candidate.party), [None, Some(arm.clone())]);
    assert!(!f.candidate.party.items.contains_key(&arm));
    for (slot, defense) in expected_defense.into_iter().enumerate() {
        let actor = f.candidate.setup.actors[slot].0;
        assert_eq!(f.actor(actor).equipment.stats.defense, i32::from(defense));
    }
    assert!(!f.battle.is_diagnostic());
    let completed = f.candidate.escape_save(&mut f.battle)?;
    assert_eq!(arms(&completed), [None, Some(arm.clone())]);
    assert!(!completed.items.contains_key(&arm));
    assert_eq!(arms(&f.field), [Some(arm.clone()), None]);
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
    let mut f = prepared_fixture_with_party(&[1, 2], 0, &[], |party, session, _| {
        party.settings.battle_controls[0] = 1;
        party.settings.preferences.battle_rank = 2;
        let lloyd = native_member(party, session, 1)?;
        party.members[lloyd].equipment[0] = Some(native_item(session, 135)?);
        party.members[lloyd].equipment[5] = Some(native_item(session, 367)?);
        for item in [136, 44] {
            give_item(party, session, item, 1)?;
        }
        Ok(())
    })?;
    let member = f.member_index(1)?;
    let enchant = native_item_id(&f.candidate.session, 44)?;
    let replacement = native_item(&f.candidate.session, 136)?;
    f.enter()?;

    let actor = f.candidate.actor_for(1)?;
    f.use_item(actor, enchant)?;
    let enchantment = f.actor(actor).elements.enchantment;
    assert_eq!(enchantment, Some(resonance_battle::Element::Water));
    let conditions = f.actor(actor).conditions.clone();
    refresh_equipment(&mut f.candidate, &mut f.battle)?;
    assert_eq!(f.actor(actor).elements.enchantment, enchantment);
    assert_eq!(f.actor(actor).conditions, conditions);
    // Reach a real contact through SemiAuto approach and the prepared normal action.
    // Swap while that admitted action still owns its contact window.
    let (admitted, definition) = strike(&mut f.candidate, &mut f.battle, actor, None)?;
    f.open_equipment()?;
    let age_before = f
        .battle
        .action_age(admitted)
        .context("normal ended before equipment page")?;
    let elements_before = f.actor(actor).elements;
    let conditions_before = f.actor(actor).conditions.clone();
    assert!(f.candidate.menu_party.as_mut().unwrap().equip_slot(
        &f.candidate.session,
        member,
        0,
        Some(&replacement)
    )?);
    close_equipment(&mut f.candidate, &mut f.battle)?;
    assert_eq!(f.battle.action_definition(admitted), Some(definition));
    assert_eq!(f.battle.action_age(admitted), Some(age_before));
    assert_eq!(f.actor(actor).elements.action, elements_before.action);
    assert_eq!(f.actor(actor).elements.enchantment, enchantment);
    assert_eq!(f.actor(actor).conditions, conditions_before);
    assert_eq!(
        f.candidate.party.members[member].equipment[0],
        Some(replacement)
    );

    let (next, _) = strike(&mut f.candidate, &mut f.battle, actor, Some(admitted))?;
    assert_ne!(next, admitted);
    assert!(!f.battle.is_diagnostic());

    Ok(())
}

#[test]
#[ignore = "requires current cooked equipment resources; CPU only"]
fn missing_required_actor_resources_abort_preparation() -> Result<()> {
    for (broken, expected) in [
        (Some(135), "135"),
        (Some(136), "empty battle model"),
        (Some(356), "356"),
        (None, "missing-actor.glb"),
    ] {
        for paranoid in [false, true] {
            let diagnostics = Diagnostics::new(paranoid);
            let loaded = load_fixture(
                &[1, 9],
                0,
                &[],
                diagnostics.clone(),
                |party, session, _, snapshot, modification| {
                    use crate::menu_fixture::write;
                    use resonance_content::{battle_model::document as models, costumes, items};
                    let library = snapshot.library();
                    party.settings.battle_controls[0] = 1;
                    let lloyd = native_member(party, session, 1)?;
                    let kratos = native_member(party, session, 9)?;
                    party.members[lloyd].equipment[0] = Some(native_item(session, 135)?);
                    party.members[kratos].equipment[5] = Some(native_item(session, 356)?);
                    party.items.insert(native_item(session, 136)?, 1);
                    let Some(broken) = broken else {
                        let costumes = library.catalogue::<costumes::Entry>()?;
                        let models = library.catalogue::<models::PartyDefinition>()?;
                        for owner in [lloyd, kratos] {
                            let costume = costumes.get(&party.members[owner].costume)?;
                            let key = costume.battle.as_ref().context("missing battle body")?;
                            let mut definition = models.get(key)?.clone();
                            definition.parts[0].mesh = "battle/party/missing-actor.glb".into();
                            write(modification, &key.entry_path(), &definition)?;
                        }
                        return Ok(());
                    };
                    // An unused reserve weapon has valid metadata but missing media.
                    let genis = native_member(party, session, 3)?;
                    let irrelevant = party.members[genis].equipment[0].as_ref().unwrap();
                    for owner in [lloyd, kratos] {
                        assert!(
                            !session.items[irrelevant]
                                .allowed_characters
                                .contains(&party.members[owner].character)
                        );
                    }
                    let entries = library.catalogue::<items::Entry>()?;
                    let weapons = library.catalogue::<models::WeaponDefinition>()?;
                    let key = entries
                        .get(irrelevant)?
                        .model
                        .as_ref()
                        .context("missing reserve model")?;
                    let mut definition = weapons.get(key)?.clone();
                    for part in definition
                        .parts
                        .values_mut()
                        .flat_map(|model| &mut model.layers)
                    {
                        part.scene.mesh =
                            "meshes/equipment/missing-irrelevant-equipment.glb".into();
                    }
                    write(modification, &key.entry_path(), &definition)?;
                    let item = native_item(session, broken)?;
                    let mut entry = entries.get(&item)?.clone();
                    if broken == 136 {
                        assert_eq!(
                            session.items[&item].equipment_kind,
                            Some(symphonia_constants::EquipmentClass::Weapon)
                        );
                        let key = entry.model.as_ref().context("missing equipment")?;
                        let mut equipment = weapons.get(key)?.clone();
                        for model in equipment.parts.values_mut() {
                            model.layers.clear();
                        }
                        write(modification, &key.entry_path(), &equipment)?;
                    } else {
                        entry.model = Some(models::EquipmentKey::new(format!(
                            "meshes/equipment/missing-required-equipment-{broken}"
                        ))?);
                        write(modification, &item.entry_path(), &entry)?;
                    }
                    Ok(())
                },
            )
            .and_then(|loaded| loaded.prepare(2500));
            let error = loaded
                .err()
                .context("preparation accepted missing required actor resources")?;
            assert!(
                format!("{error:#}").contains(expected),
                "resource {broken:?}, paranoid {paranoid}: {error:#}"
            );
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires cooked encounter and equipment assets; CPU only"]
fn magic_mist_equipment_page_refresh_preserves_all_divide_and_rng() -> Result<()> {
    const MAGIC_MIST: u16 = 456;
    const ALL_DIVIDE: u16 = 38;

    let mut f = prepared_fixture_with_party(&[1, 2, 4], 0, &[], |party, session, _| {
        let lloyd = native_member(party, session, 1)?;
        let kratos = native_member(party, session, 9)?;
        party.members[lloyd].equipment[3] = None;
        party.members[kratos].equipment[3] = Some(native_item(session, MAGIC_MIST)?);
        for item in [ALL_DIVIDE, MAGIC_MIST] {
            give_item(party, session, item, 1)?;
        }
        Ok(())
    })?;
    let magic_mist = native_item(&f.candidate.session, MAGIC_MIST)?;
    let all_divide = native_item_id(&f.candidate.session, ALL_DIVIDE)?;
    let lloyd = f.member_index(1)?;
    f.enter()?;
    let user = f.leader();
    release(
        &mut f.candidate,
        &mut f.battle,
        use_on_self(user, all_divide),
    )?;
    assert!(f.battle.all_divide_active());
    f.battle.toggle_escape(user)?;
    let mut growth = Vec::new();

    for equipped in [true, false, true] {
        let random = f.battle.random_state();
        let committed_equipment = f.candidate.party.members[lloyd].equipment.clone();
        let committed_inventory = f.candidate.party.items.clone();
        f.open_equipment()?;
        // Accessory1 is overview row4, backed by saved equipment slot3.
        f.edit_all(&[Down; 4])?;
        assert_eq!(f.ui_value("menu::equip_state::slot"), 4);
        f.edit_all(if equipped {
            &[Confirm; 2]
        } else {
            &[Alternate]
        })?;
        let draft = f.candidate.menu_party.as_ref().unwrap();
        assert_eq!(
            draft.members[lloyd].equipment[3].as_ref(),
            equipped.then_some(&magic_mist)
        );
        assert_eq!(
            draft.items.get(&magic_mist).copied().unwrap_or(0),
            u8::from(!equipped)
        );
        assert_eq!(
            f.candidate.party.members[lloyd].equipment,
            committed_equipment
        );
        assert_eq!(f.candidate.party.items, committed_inventory);
        assert!(f.candidate.menu_party.is_some());
        close_equipment(&mut f.candidate, &mut f.battle)?;
        assert!(f.battle.all_divide_active());
        assert_eq!(f.battle.random_state(), random);
        assert!(f.candidate.menu_party.is_none());
        let before = step(&mut f.candidate, &mut f.battle)?.escape.unwrap().gauge;
        let after = step(&mut f.candidate, &mut f.battle)?.escape.unwrap().gauge;
        growth.push(after - before);
    }
    // Reserve gear cannot supply the bonus after the combatant unequips it.
    assert!(growth[1] > 0 && growth[0] > growth[1]);
    assert_eq!(growth[0], growth[2], "re-equipping must restore the bonus");
    assert_eq!(f.field.members[lloyd].equipment[3], None);
    assert_eq!(f.field.items[&magic_mist], 1);
    assert!(f.battle.all_divide_active());
    assert!(!f.battle.is_diagnostic());
    Ok(())
}
