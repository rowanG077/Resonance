//! Current battle values and prospective equipment values have different owners.
use super::{test_support::*, *};
use crate::menu::MenuAction::*;
use resonance_battle::{
    ActionDefinition, ActionKey, AttackEvent, Collider, DamageKind, HitElement, HitRule, HitShape,
    MeleeDefinition, MeleeVolume, Power, PreparedAttack, PreparedTechnique,
};
use symphonia_constants::{
    ItemCategory::{DualBlades, Ring},
    ServiceCue,
};

fn item(id: u32) -> ItemKey {
    native_key(native_session(), id).unwrap()
}

fn current_page(f: &Scenario) -> crate::menu::Roster<'_> {
    f.roster(&[true; 4]).unwrap()
}

#[test]
fn current_stats_stay_live_after_a_kill_and_preview_matches_equipment_commit() -> Result<()> {
    let mut native = Native::new(&[9, 7, 1])?;
    native.menus.items[&item(1)].properties.kills_damage = true;
    let guilt = super::test_support::skill(1);
    native
        .menus
        .ex_skills
        .skills
        .get_mut(&guilt)
        .unwrap()
        .effects
        .insert(resonance_content::menu_data::ExEffect::Guilt);
    let member = &mut native.party.members[8];
    member.training.ex_gems = [5; 4];
    member.training.ex_skills = [Some(guilt), None, None, None];
    member.equipment[0] = Some(item(1));
    let character = member.character.clone();
    native.party.battles.kills.insert(character, 100);
    let hit = HitRule {
        kind: DamageKind::Magic,
        arte: true,
        power: Power::Fixed(1),
        element: HitElement::Neutral,
        ..Default::default()
    };
    let mut attack = PreparedAttack::new(1);
    attack.events.push((
        0,
        AttackEvent::Contact(std::sync::Arc::new(MeleeDefinition {
            duration: 1,
            attachments: MeleeVolume::Fixed([0.; 3]),
            radius: 100.,
            height: 100.,
            shape: HitShape::Cylinder,
            trail: None,
            hit,
        })),
    ));
    let action = native.actions.insert(ActionDefinition::attack(attack, 0));
    native.bindings[0].techniques.push(PreparedTechnique {
        player_range: [0., 1000.],
        ai_range: [0., 1000.],
        ..PreparedTechnique::new(
            action,
            TechniqueId(native_handle::<ArteEntry>(native_session(), 1)?),
        )
    });
    let mut f = native.stage(|actors, setup| {
        setup.devils_arms_unlocked = true;
        // 100 saved kills plus Guilt's 50 attack / 10 defense from Presea.
        actors[0].equipment.stats.slash += 150;
        actors[0].equipment.stats.thrust += 150;
        actors[0].equipment.stats.defense += 10;
        actors[1].availability = ActorAvailability::Absent;
        actors[3].hp = 1;
        actors[3].body.collider = Some(Collider::sphere(2.));
    })?;
    f.enter()?;
    let actor = f.leader();
    let before = f.actor(actor).equipment.stats;
    let target = f.live().setup.enemies[0].actor;
    f.battle
        .step(crate::common::battle::request(actor, ActionKey(0), target))?;
    for _ in 1..30 {
        if f.battle.ledger().achievements[actor].kills != 0 {
            break;
        }
        f.battle.step(BattleInput::default())?;
    }
    observe!(f.battle.ledger().achievements[actor].kills => 1, f.actor(actor).equipment.stats => before);
    f.lifecycle
        .live_mut()
        .begin_menu(&f.battle, Page::Strategy)?;
    assert_eq!(
        f.draft().formation,
        super::test_support::formation_keys(&f.live().session, &[9, 1])?
    );
    // Guilt must still count Presea in the saved formation, despite her absence.
    let saved = f.party_value()?;
    f.open(Page::Tech, 0)?;
    let page = current_page(&f);
    let current = page.current_stats()?;
    let weapon = f.live().session.rules.item_ui_handle(&item(1))?;
    let preview = page.preview_stats(0, weapon)?;
    assert_eq!(i32::from(current.slash), before.slash);
    assert_eq!(i32::from(current.thrust), before.thrust);
    assert_eq!(preview.slash, current.slash + 1);
    assert_eq!(preview.thrust, current.thrust + 1);
    let connected = [true; 4];
    let target = f.roster(&connected)?.target_stats(0)?;
    observe!(target => current, f.party_value()? => saved);
    let next = f.party().clone();
    f.lifecycle
        .live_mut()
        .commit_equipment(&mut f.battle, next)?;
    let page = current_page(&f);
    assert_eq!(page.current_stats()?, preview);
    // A committed refresh must not add the pending kill twice in a later preview.
    assert_eq!(page.preview_stats(0, weapon)?, preview);
    Ok(())
}

resonance_content::scenarios! {
    setup { let mut native = Native::new(&[9, 1])?; }

    battle_equip_uses_the_script_for_optimization_and_remembers_item_details {
        native.party.members[8].equipment[0] = Some(item(1));
        native.party.items = [(item(1), 1), (item(2), 1)].into();
        native.menus.items[&item(1)].stats.slash = 10;
        native.menus.items[&item(2)].stats.slash = 20;
        let mut f = native.start()?;
        let menus = Arc::make_mut(&mut Arc::make_mut(&mut f.lifecycle.live_mut().session).rules);
        for id in [1, 2] {
            menus.items[&item(id)].category = DualBlades;
        }
        menus.items[&item(1)].stack_limit = Some(1);
        let board = menus.ex_skills.characters[&crate::menu_fixture::character(1)].clone();
        super::test_support::doll(&mut menus.items[&item(3)], board)?;

        let mut ui = crate::menu::script::UiState::default();
        ui.retain("menu::item_state::statistics", 1);
        f.lifecycle.live_mut().begin_editor(Page::Equip, &f.battle, ui)?;
        let frame = f.live().editor().unwrap().script_frame().unwrap();
        assert!(frame.themed());
        assert_eq!(f.ui_value("menu::equip_state::focus"), 1);
        // The full stack prevents the first wearer returning their weapon. The
        // second wearer can still equip the upgrade, then repeat with no change.
        use ServiceCue::{Cancel as Back, Error, Navigate};
        f.check_steps(
            [
                (Cancel, (Some(Back), false)),
                (Menu, (Some(Error), false)),
                (NextTab, (Some(Navigate), false)),
                (Menu, (Some(Navigate), false)),
                (Confirm, (Some(Navigate), true)),
                (Confirm, (None, false)),
                (Cancel, (Some(Back), false)),
                (Up, (Some(Navigate), false)),
            ],
            |f, action| {
                let visit = f.edit(action)?;
                assert_eq!(f.ui_value("menu::item_state::statistics"), 1);
                assert!(!visit.closed);
                Ok((visit.cue, visit.changed))
            },
        )?;
        observe!("equipment editor reentry";
            f.live().editor_character() => Some(1);
            f.ui_value("menu::equip_state::focus") => 1;
            f.ui_value("menu::equip_state::slot") => 5;
            f.draft().members[0].equipment[0] => Some(item(2));
            f.party().members[0].equipment[0] => None;
        );
    }

    accepted_draft_changes_do_not_change_current_equipment_or_stats_until_commit {
        use resonance_content::menu_data::{ExStat, ExStatBonus};

        let member = &mut native.party.members[8];
        member.equipment[0] = Some(item(1));
        let character = member.character.clone();
        native.party.battles.kills.insert(character, 123);
        native.party.items = [(item(2), 1), (item(3), 1)].into();
        native.menus.items[&item(1)].stats = resonance_content::items::EquipmentStats {
            slash: 10,
            thrust: 20,
            ..Default::default()
        };
        native.menus.items[&item(2)].stats.luck = 30;
        native.menus.items[&item(2)].properties.stat_bonuses = vec![
            ExStatBonus {
                stat: ExStat::Strength,
                percent: 50,
            },
            ExStatBonus {
                stat: ExStat::MaxHp,
                percent: 20,
            },
        ];
        native.menus.items[&item(3)].properties.kills_damage = true;
        native.menus.items[&item(3)].stats.luck = -5;
        let mut f = native.stage(|_, setup| setup.devils_arms_unlocked = true)?;
        // Give the in-memory items the same slot rules as a weapon and an accessory.
        let items = &mut Arc::make_mut(&mut Arc::make_mut(&mut f.lifecycle.live_mut().session).rules).items;
        items[&item(1)].category = DualBlades;
        items[&item(2)].category = Ring;
        items[&item(2)].stack_limit = Some(1);
        items[&item(3)].category = DualBlades;
        f.lifecycle.live_mut().party.members[0].equipment[3] = Some(item(2));

        f.open(Page::Equip, 0)?;
        for _ in 0..12 {
            f.lifecycle.live_mut().update_editor(&mut f.battle, None)?;
        }
        let committed = f.party_value()?;
        let baseline = current_page(&f).current_stats()?;
        assert_eq!(baseline.luck, 10);
        let live = f.battle.actors()[0].equipment.clone();

        // The second member cannot return an accessory to a full stack.
        f.edit_all(&[Down, Down, Down, Down, NextTab])?;
        f.reject_edit(Alternate)?;
        observe!("pending equipment draft";
            f.draft().members[0].equipment[3] => Some(item(2));
            f.draft().items[&item(2)] => 1;
        );

        // The same draft can still equip the spare accessory on the first member.
        f.edit_all(&[PreviousTab, Confirm, Confirm])?;
        observe!("equipment details";
            f.ui_value("menu::equip_state::focus") => 1;
            f.draft().members[8].equipment[3] => Some(item(2));
        );
        let page = current_page(&f);
        assert_eq!(page.current_member()?.equipment[3], None);
        assert_eq!(page.current_stats()?, baseline);

        // Reopen the weapon list after the accepted accessory edit. The preview
        // includes the entire draft; the current label and all values stay committed.
        f.edit_all(&[Up, Up, Up, Up, Confirm])?;
        assert_eq!(f.ui_value("menu::equip_state::focus"), 2);
        let page = current_page(&f);
        let weapon = f.live().session.rules.item_ui_handle(&item(3))?;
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
        let roster = f.roster(&[true; 4])?;
        assert_eq!(roster.target_stats(0)?, baseline);
        assert_eq!(f.party_value()?, committed);
        assert_eq!(f.battle.actors()[0].equipment, live);

        super::test_support::cancel_editor(f.lifecycle.live_mut(), &mut f.battle)?;
        let page = current_page(&f);
    } => [
        page.current_member()?.equipment[0] => Some(item(3)),
        page.current_member()?.equipment[3] => Some(item(2)),
        page.current_stats()? => planned,
        f.battle.actors()[0].equipment.luck => 35,
    ];

    battle_menu_stats_merge_uncommitted_kills_by_character {
        native.menus.items[&item(1)].properties.kills_damage = true;
        for (slot, kills) in [(0, 100), (8, 4999)] {
            let member = &mut native.party.members[slot];
            member.equipment[0] = Some(item(1));
            let character = member.character.clone();
            native.party.battles.kills.insert(character, kills);
        }
        let mut f = native.stage(|_, setup| setup.devils_arms_unlocked = true)?;
        let saved = f.party_value()?;
        // The ledger is indexed by actor, while saved totals are indexed by character.
        let mut ledger = f.battle.ledger().clone();
        ledger.achievements[0].kills = 20;
        ledger.achievements[1].kills = 7;
        for unlocked in [false, true] {
            Arc::make_mut(&mut f.lifecycle.live_mut().setup).devils_arms_unlocked = unlocked;
            let stats = f.live().setup.menu_stats(&f.live().party, &ledger);
            for (character, total) in [(0, 107), (8, 5000)] {
                let member = &f.live().party.members[character];
                let base = member.stats(&f.live().session.rules);
                let display = stats.member(&f.live().session.rules, member);
                assert_eq!(display.slash, base.slash + if unlocked { total } else { 0 });
            }
        }
        assert_eq!(f.party_value()?, saved);
    }
}

#[test]
fn command_reentry_keeps_the_wearer_but_returns_only_retained_values_to_the_field() -> Result<()> {
    use crate::battle::command::{Command, Input, View};

    let mut f = Native::new(&[1, 2])?.start()?;
    f.enable_commands(Command::Equipment.mask());
    f.open_command(Command::Equipment)?;
    observe!(f.view() => View::Editor(Page::Equip), f.live().editor_character() => Some(0));
    f.press_all(&[NextTab, Menu])?;
    f.idle(11)?;
    f.press(Details)?;
    assert_eq!(f.live().editor_character(), Some(1));
    assert_eq!(f.ui_value("menu::equip_state::parameter"), 1);
    assert_eq!(f.ui_value("menu::item_state::statistics"), 1);

    // A failed draw discards the draft and keeps the editor's session values.
    f.recover_page()?;
    assert_eq!(f.view(), View::Strip);
    assert!(f.live().editor_frame().is_none() && f.live().menu_party.is_none());
    f.command(Input::confirm())?;
    assert_eq!(f.live().editor_character(), Some(1));
    assert_eq!(f.ui_value("menu::equip_state::parameter"), 0);
    for _ in 0..20 {
        f.press(Cancel)?;
        if f.view() == View::Strip {
            break;
        }
    }
    assert_eq!(f.view(), View::Strip);
    let saved = f.lifecycle.take_menu_memory();
    assert_eq!(saved.get("menu::item_state::statistics", 0), 1);
    let retained = saved.snapshot();
    assert!(!retained.contains_key("menu::equip_state::battle_character"));
    Ok(())
}
