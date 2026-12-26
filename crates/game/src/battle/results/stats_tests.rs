//! Current battle values and prospective equipment values have different owners.
use super::test_support::{
    PreparedFixture, enter_battle, native_battle, native_fixture, native_handle, native_key,
    native_session,
};
use super::*;
use crate::menu::{MenuAction::*, Page};
use resonance_battle::{
    ActionDefinition, ActionExecution, ActionKey, ActionRequest, ActorSetup, BattleInput, Collider,
    DamageKind, HitElement, HitRule, MeleeVolume, Power, PreparedAttack, PreparedBattle,
    PreparedTechnique,
};
use symphonia_constants::{
    EquipmentClass::{Accessory, Weapon},
    ServiceCue,
};

fn item(id: u32) -> ItemKey {
    native_key(native_session(), id).unwrap()
}

fn current_page(f: &PreparedFixture) -> crate::menu::equipment::Page<'_> {
    crate::menu::equipment::Page::for_roster(
        f.candidate.editor().unwrap(),
        f.candidate.editor_roster(&[true; 4], &f.battle).unwrap(),
    )
}

#[test]
fn current_stats_stay_live_after_a_kill_and_preview_matches_equipment_commit() -> Result<()> {
    let mut f = native_fixture(
        &[9, 7, 1],
        |party, _, menus| {
            menus.items[&item(1)].properties.kills_damage = true;
            let guilt = crate::battle::party::projection_tests::skill(1);
            menus
                .ex_skills
                .skills
                .get_mut(&guilt)
                .unwrap()
                .effects
                .insert(resonance_content::menu_data::ex_effect::GUILT);
            let member = &mut party.members[8];
            member.ex_gems = [5; 4];
            member.ex_skills = [Some(guilt), None, None, None];
            member.equipment[0] = Some(item(1));
            party.battles.kills.insert(member.character.clone(), 100);
            Ok(())
        },
        |mut actors, setup| {
            setup.devils_arms_unlocked = true;
            // 100 saved kills plus Guilt's 50 attack / 10 defense from Presea.
            actors[0].equipment.stats.slash += 150;
            actors[0].equipment.stats.thrust += 150;
            actors[0].equipment.stats.defense += 10;
            actors[1].availability = ActorAvailability::Absent;
            actors[3].hp = 1;
            actors[3].body.collider = Some(Collider::sphere(2.));
            let volume = MeleeVolume::Fixed {
                offset: [0.; 3],
                radius: 100.,
                half_height: 100.,
            };
            let hit = HitRule {
                kind: DamageKind::Magic,
                effect: None,
                effect_on_guard: false,
                sound: None,
                arte: true,
                overlimit_pause: false,
                power: Power::Fixed(1),
                element: HitElement::Neutral,
                prevents_defeat: false,
                finisher_grade: false,
                hp_drain: false,
                guard: Default::default(),
                reaction: Default::default(),
                condition: None,
            };
            let mut attack = PreparedAttack::new(1);
            attack
                .events
                .push((0, crate::battle::hit::contact(1, volume, hit)));
            let actions = vec![ActionDefinition {
                normal: None,
                tp_cost: 0,
                execution: ActionExecution::Attack(attack),
            }];
            let mut setups = vec![ActorSetup::default(); actors.len()];
            setups[0].techniques.push(PreparedTechnique {
                action: ActionKey(0),
                catalogue: TechniqueId(native_handle::<ArteEntry>(native_session(), 1)?),
                player_range: [0., 1000.],
                ai_range: [0., 1000.],
                capabilities: Default::default(),
                element: None,
            });
            PreparedBattle::new(actors.into_iter().zip(setups).collect(), actions.into(), 1)?
                .finish()
        },
    )?;
    enter_battle(&mut f.candidate, &mut f.battle)?;
    let actor = f.candidate.setup.actors[0].0;
    let before = f.battle.actors()[actor.index()].equipment.stats;
    f.battle.step(BattleInput::from(ActionRequest {
        actor,
        target: f.candidate.setup.enemies[0].actor,
        action: ActionKey(0),
    }))?;
    for _ in 1..30 {
        if f.battle.ledger().kills[actor.index()] != 0 {
            break;
        }
        f.battle.step(BattleInput::default())?;
    }
    assert_eq!(f.battle.ledger().kills[actor.index()], 1);
    assert_eq!(f.battle.actors()[actor.index()].equipment.stats, before);
    f.candidate.begin_menu(&f.battle)?;
    assert_eq!(
        f.candidate.menu_party().formation,
        super::test_support::formation_keys(&f.candidate.session, &[9, 1])?
    );
    // Guilt must still count Presea in the saved formation, despite her absence.
    let saved = serde_json::to_value(f.candidate.persistent_party())?;
    f.candidate.open_editor(&f.battle, Page::Tech, 0)?;
    let page = current_page(&f);
    let current = page.current_stats()?;
    let weapon = f.candidate.menus.item_ui_handle(&item(1))?;
    let preview = page.preview_stats(0, weapon)?;
    assert_eq!(i32::from(current.slash), before.slash);
    assert_eq!(i32::from(current.thrust), before.thrust);
    assert_eq!(preview.slash, current.slash + 1);
    assert_eq!(preview.thrust, current.thrust + 1);
    let connected = [true; 4];
    let target = f
        .candidate
        .editor_roster(&connected, &f.battle)?
        .target_stats(0, Default::default())?;
    assert_eq!(target, current);
    assert_eq!(serde_json::to_value(f.candidate.persistent_party())?, saved);
    let next = f.candidate.persistent_party().clone();
    f.candidate.commit_equipment(&mut f.battle, next)?;
    let page = current_page(&f);
    assert_eq!(page.current_stats()?, preview);
    // A committed refresh must not add the pending kill twice in a later preview.
    assert_eq!(page.preview_stats(0, weapon)?, preview);
    Ok(())
}

#[test]
fn battle_equip_uses_the_script_for_optimization_and_remembers_item_details() -> Result<()> {
    let mut f = native_fixture(
        &[9, 1],
        |party, _, menus| {
            party.members[8].equipment[0] = Some(item(1));
            party.items = [(item(1), 1), (item(2), 1)].into();
            menus.items[&item(1)].equipment_stats[0] = 10;
            menus.items[&item(2)].equipment_stats[0] = 20;
            Ok(())
        },
        |actors, _| native_battle(actors),
    )?;
    let session = Arc::make_mut(&mut f.candidate.session);
    for id in [1, 2] {
        session.items.get_mut(&item(id)).unwrap().equipment_kind = Some(Weapon);
    }
    session.items.get_mut(&item(1)).unwrap().stack_limit = 1;
    session.items.get_mut(&item(3)).unwrap().equipment_kind =
        Some(resonance_content::session::NARIKIRI_KIND);

    let mut ui = crate::menu::script::UiState::default();
    ui.retain("menu::item_state::statistics", 1);
    f.candidate.begin_editor(Page::Equip, &f.battle, ui)?;
    let frame = f.candidate.editor().unwrap().script_frame().unwrap();
    assert!(frame.themed());
    assert_eq!(f.candidate.editor_value("menu::equip_state::focus"), 1);
    // The full stack prevents the first wearer returning their weapon. The
    // second wearer can still equip the upgrade, then repeat with no change.
    for (action, cue, changed) in [
        (Cancel, Some(ServiceCue::Cancel), false),
        (Menu, Some(ServiceCue::Error), false),
        (NextTab, Some(ServiceCue::Navigate), false),
        (Menu, Some(ServiceCue::Navigate), false),
        (Confirm, Some(ServiceCue::Navigate), true),
        (Confirm, None, false),
        (Cancel, Some(ServiceCue::Cancel), false),
        (Up, Some(ServiceCue::Navigate), false),
    ] {
        let visit = f.edit(action)?;
        assert_eq!((visit.cue, visit.changed), (cue, changed), "{action:?}");
        assert_eq!(f.candidate.editor_value("menu::item_state::statistics"), 1);
        assert!(!visit.closed);
    }
    assert_eq!(f.candidate.editor_character(), Some(1));
    assert_eq!(f.candidate.editor_value("menu::equip_state::focus"), 1);
    assert_eq!(f.candidate.editor_value("menu::equip_state::slot"), 5);
    assert_eq!(
        f.candidate.menu_party().members[0].equipment[0],
        Some(item(2))
    );
    assert_eq!(f.candidate.persistent_party().members[0].equipment[0], None);
    Ok(())
}

#[test]
fn accepted_draft_changes_do_not_change_current_equipment_or_stats_until_commit() -> Result<()> {
    use resonance_content::menu_data::{ExStat, ExStatBonus};

    let mut f = native_fixture(
        &[9, 1],
        |party, _, menus| {
            let member = &mut party.members[8];
            member.equipment[0] = Some(item(1));
            party.battles.kills.insert(member.character.clone(), 123);
            party.items = [(item(2), 1), (item(3), 1)].into();
            menus.items[&item(1)].equipment_stats = [10, 20, 0, 0, 0, 0, 0];
            menus.items[&item(2)].equipment_stats[6] = 30;
            menus.items[&item(2)].properties.stat_bonuses = vec![
                ExStatBonus {
                    stat: ExStat::Strength,
                    percent: 50,
                },
                ExStatBonus {
                    stat: ExStat::MaxHp,
                    percent: 20,
                },
            ];
            menus.items[&item(3)].properties.kills_damage = true;
            menus.items[&item(3)].equipment_stats[6] = -5;
            Ok(())
        },
        |actors, setup| {
            setup.devils_arms_unlocked = true;
            native_battle(actors)
        },
    )?;
    // Give the in-memory items the same slot rules as a weapon and an accessory.
    let session = Arc::make_mut(&mut f.candidate.session);
    session.items.get_mut(&item(1)).unwrap().equipment_kind = Some(Weapon);
    let accessory = session.items.get_mut(&item(2)).unwrap();
    accessory.equipment_kind = Some(Accessory);
    accessory.stack_limit = 1;
    session.items.get_mut(&item(3)).unwrap().equipment_kind = Some(Weapon);
    f.candidate.party.members[0].equipment[3] = Some(item(2));

    f.candidate.open_editor(&f.battle, Page::Equip, 0)?;
    for _ in 0..12 {
        f.candidate.update_editor(&mut f.battle, None)?;
    }
    let committed = serde_json::to_value(f.candidate.persistent_party())?;
    let baseline = current_page(&f).current_stats()?;
    assert_eq!(baseline.luck, 10);
    let live = f.battle.actors()[0].equipment.clone();

    // The second member cannot return an accessory to a full stack.
    for action in [Down; 4].into_iter().chain([NextTab]) {
        f.edit(action)?;
    }
    let refused = f.edit(Alternate)?;
    assert_eq!(refused.cue, Some(ServiceCue::Error));
    assert!(!refused.closed && !refused.changed);
    assert_eq!(
        f.candidate.menu_party().members[0].equipment[3],
        Some(item(2))
    );
    assert_eq!(f.candidate.menu_party().items[&item(2)], 1);

    // The same draft can still equip the spare accessory on the first member.
    for action in [PreviousTab, Confirm, Confirm] {
        f.edit(action)?;
    }
    assert_eq!(f.candidate.editor_value("menu::equip_state::focus"), 1);
    assert_eq!(
        f.candidate.menu_party().members[8].equipment[3],
        Some(item(2))
    );
    let page = current_page(&f);
    assert_eq!(page.current_member()?.equipment[3], None);
    assert_eq!(page.current_stats()?, baseline);

    // Reopen the weapon list after the accepted accessory edit. The preview
    // includes the entire draft; the current label and all values stay committed.
    for action in [Up; 4].into_iter().chain([Confirm]) {
        f.edit(action)?;
    }
    assert_eq!(f.candidate.editor_value("menu::equip_state::focus"), 2);
    let page = current_page(&f);
    let weapon = f.candidate.menus.item_ui_handle(&item(3))?;
    assert_eq!(page.items(0, false)?, [weapon]);
    let planned = page.preview_stats(0, weapon)?;
    assert_eq!(planned.luck, 35);
    assert!(planned.strength > baseline.strength);
    assert!(planned.hp > baseline.hp);
    assert_eq!(planned.slash, planned.strength + 123);
    assert_eq!(page.current_member()?.equipment[0], Some(item(1)));
    assert_eq!(page.current_stats()?, baseline);

    f.edit(Confirm)?;
    let page = current_page(&f);
    assert_eq!(page.party.members[8].equipment[0], Some(item(3)));
    assert_eq!(page.current_member()?.equipment[0], Some(item(1)));
    assert_eq!(page.current_stats()?, baseline);
    let roster = f.candidate.editor_roster(&[true; 4], &f.battle)?;
    assert_eq!(roster.target_stats(0, Default::default())?, baseline);
    assert_eq!(
        serde_json::to_value(f.candidate.persistent_party())?,
        committed
    );
    assert_eq!(f.battle.actors()[0].equipment, live);

    super::item_tests::close_equipment(&mut f.candidate, &mut f.battle)?;
    let page = current_page(&f);
    assert_eq!(page.current_member()?.equipment[0], Some(item(3)));
    assert_eq!(page.current_member()?.equipment[3], Some(item(2)));
    assert_eq!(page.current_stats()?, planned);
    assert_eq!(f.battle.actors()[0].equipment.luck, 35);
    Ok(())
}

#[test]
fn battle_menu_stats_merge_uncommitted_kills_by_character() -> Result<()> {
    let mut f = native_fixture(
        &[9, 1],
        |party, _, menus| {
            menus.items[&item(1)].properties.kills_damage = true;
            for (slot, kills) in [(0, 100), (8, 4999)] {
                let member = &mut party.members[slot];
                member.equipment[0] = Some(item(1));
                party.battles.kills.insert(member.character.clone(), kills);
            }
            Ok(())
        },
        |actors, setup| {
            setup.devils_arms_unlocked = true;
            native_battle(actors)
        },
    )?;
    let saved = serde_json::to_value(f.candidate.persistent_party())?;
    // The ledger is indexed by actor, while saved totals are indexed by character.
    let mut ledger = f.battle.ledger().clone();
    ledger.kills[0] = 20;
    ledger.kills[1] = 7;
    for unlocked in [false, true] {
        Arc::make_mut(&mut f.candidate.setup).devils_arms_unlocked = unlocked;
        let stats = f.candidate.setup.menu_stats(&f.candidate.party, &ledger);
        for (character, total) in [(0, 107), (8, 5000)] {
            let member = &f.candidate.party.members[character];
            let base = member.stats(&f.candidate.menus);
            let display = stats.member(&f.candidate.menus, member);
            assert_eq!(display.slash, base.slash + if unlocked { total } else { 0 });
        }
    }
    assert_eq!(serde_json::to_value(f.candidate.persistent_party())?, saved);
    Ok(())
}

#[test]
fn command_reentry_keeps_the_wearer_but_returns_only_retained_values_to_the_field() -> Result<()> {
    use super::test_support::command_visit;
    use crate::battle::command::{Command, Input, View};

    let mut f = native_fixture(&[1, 2], |_, _, _| Ok(()), |actors, _| native_battle(actors))?;
    f.enable_commands(Command::Equipment.mask())?;
    f.open_command(Command::Equipment)?;
    assert_eq!(f.view(), View::Editor(Page::Equip));
    assert_eq!(f.candidate.editor_character(), Some(0));
    f.press(NextTab)?;
    f.press(Menu)?;
    for _ in 0..11 {
        command_visit(&mut f, Input::default())?;
    }
    f.press(Details)?;
    assert_eq!(f.candidate.editor_character(), Some(1));
    assert_eq!(f.candidate.editor_value("menu::equip_state::parameter"), 1);
    assert_eq!(f.candidate.editor_value("menu::item_state::statistics"), 1);

    // A failed draw discards the draft and keeps the editor's session values.
    f.lifecycle
        .recover_command_page(&mut f.battle, &mut f.candidate)?;
    assert_eq!(f.view(), View::Strip);
    assert!(f.candidate.editor_frame().is_none() && f.candidate.menu_party.is_none());
    command_visit(&mut f, Input::confirm())?;
    assert_eq!(f.candidate.editor_character(), Some(1));
    assert_eq!(f.candidate.editor_value("menu::equip_state::parameter"), 0);
    for _ in 0..20 {
        f.press(Cancel)?;
        if f.view() == View::Strip {
            break;
        }
    }
    assert_eq!(f.view(), View::Strip);
    let saved = f.lifecycle.take_menu_memory(Some(&mut f.candidate));
    assert_eq!(saved.ui.get("menu::item_state::statistics", 0), 1);
    let retained = saved.ui.snapshot();
    assert!(!retained.contains_key("menu::equip_state::battle_character"));
    Ok(())
}
