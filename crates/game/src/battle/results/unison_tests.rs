//! Unison loadout edits preserve normal shortcuts and suspended battle state.
use super::item_tests::{
    PreparedFixture, command_visit as visit, enter_battle, escape, prepared_fixture_with_story,
};
use super::strategy_tests::{finish_item, queue_item, shared};
use super::test_support::{native_battle, native_fixture, native_key};
use super::*;
use crate::battle::command::{Command, Event, Input, InputKind, View};
use crate::menu::{MenuAction::*, Page, unison::UNLOCK_STORY};

fn fixture(story: i32) -> Result<PreparedFixture> {
    prepared_fixture_with_story(&[3, 1], 2, &[(3, 66), (1, 1)], story, |party, data, _| {
        for (index, level, id, uses) in [(0, 1, 1, 17), (2, 2, 66, 49)] {
            let member = &mut party.members[index];
            let arte: ArteKey = native_key(data, id)?;
            member.level = level;
            member.set_active_shortcuts([Some(arte.clone()), None, None, None]);
            member.unison_arte = Some(arte.clone());
            member.technique_uses.insert(arte, uses);
        }
        Ok(())
    })
}
fn listing(f: &PreparedFixture) -> bool {
    assert_eq!(f.view(), View::Editor(Page::Unison));
    f.candidate.editor_value("menu::unison_state::listing") == 1
}
fn assign(f: &mut PreparedFixture) -> Result<()> {
    shared(f, Some(Confirm))?;
    assert!(listing(f));
    shared(f, Some(Confirm))?;
    assert!(!listing(f));
    Ok(())
}
fn close(f: &mut PreparedFixture) -> Result<()> {
    shared(f, Some(Cancel))?;
    assert_eq!(f.view(), View::Strip);
    Ok(())
}

fn unprepared_fixture() -> Result<PreparedFixture> {
    native_fixture(
        &[1],
        |party, session, menus| {
            let member = &mut party.members[0];
            menus.unison_members.insert(member.character.clone());
            for id in [1, 2] {
                let arte = native_key::<ArteEntry>(session, id)?;
                menus.techniques.get_mut(&arte).unwrap().unison_usable = true;
                member.techniques.insert(arte);
            }
            member.unison_arte = Some(native_key(session, 1)?);
            Ok(())
        },
        |actors, setup| {
            setup.story = UNLOCK_STORY as u32;
            native_battle(actors)
        },
    )
}

#[test]
fn unprepared_arte_keeps_the_unison_list_open_and_loadout_unchanged() -> Result<()> {
    let mut f = unprepared_fixture()?;
    f.candidate.open_editor(&f.battle, Page::Unison, 0)?;
    assert!(f.candidate.editor_frame().unwrap().managed);
    let saved = serde_json::to_value(f.candidate.persistent_party())?;
    f.edit(Confirm)?;
    assert_eq!(f.candidate.editor_value("menu::unison_state::listing"), 1);
    let another = if f.candidate.editor_value("menu::unison_state::row") == 0 {
        Down
    } else {
        Up
    };
    assert!(f.edit(another)?.cue.is_some());
    let before = f.candidate.editor().unwrap().ui.clone();
    let rejected = f.edit(Confirm)?;
    assert_eq!(rejected.cue, Some(symphonia_constants::ServiceCue::Error));
    assert!(!rejected.changed && !rejected.closed);
    assert_eq!(f.candidate.editor().unwrap().ui, before);
    assert_eq!(serde_json::to_value(f.candidate.persistent_party())?, saved);
    assert_eq!(serde_json::to_value(f.candidate.menu_party())?, saved);
    Ok(())
}

#[test]
fn failed_battle_unison_projection_rolls_back_the_draft() -> Result<()> {
    let mut f = unprepared_fixture()?;
    // Clearing the assignment succeeds. Trying to edit the draft again
    // during layout must discard the whole update.
    let catalog = crate::menu::script::test_controller(
        "unison",
        "page::paint();",
        "if unison::choices(0, 0).assigned == - 1 { unison::assign(0, Clear); } page::paint();",
    )?;
    f.candidate.set_menu_scripts(Arc::new(catalog));
    f.candidate.open_editor(&f.battle, Page::Unison, 0)?;
    let assigned = f.candidate.party.members[0].unison_arte.clone();
    assert!(assigned.is_some());
    let result = f.edit(Alternate);
    let error = result.err().context("projection mutation was accepted")?;
    assert!(format!("{error:#}").contains("page mutation outside an admitted input update"));
    assert!(f.candidate.editor_frame().is_none());
    for party in [f.candidate.menu_party(), f.candidate.persistent_party()] {
        assert_eq!(party.members[0].unison_arte, assigned);
    }
    Ok(())
}

#[test]
#[ignore = "requires prepared opening battle and menus; no devices"]
fn unison_locked_row_stays_locked_and_unlocked_entry_refreshes_party() -> Result<()> {
    let mut f = fixture(UNLOCK_STORY - 1)?;
    enter_battle(&mut f.candidate, &mut f.battle)?;
    let before = serde_json::to_value(&f.candidate.party)?;
    assert!(f.candidate.open_editor(&f.battle, Page::Unison, 0).is_err());
    assert_eq!(serde_json::to_value(&f.candidate.party)?, before);
    assert!(f.open_command(Command::Unison)?.contains(&Event::Cue(4)));
    assert!(matches!(f.view(), View::Strip));
    assert_eq!(f.lifecycle.command_input_kind(), InputKind::Command);

    let mut f = fixture(UNLOCK_STORY)?;
    enter_battle(&mut f.candidate, &mut f.battle)?;
    f.candidate.party.members[2].hp = 1;
    let mut ui = crate::menu::script::UiState::default();
    ui.retain("menu::unison_state::slot", 1);
    f.candidate.begin_editor(Page::Unison, &f.battle, ui)?;
    assert_eq!(f.candidate.editor_value("menu::unison_state::slot"), 1);
    assert_ne!(f.candidate.party.members[2].hp, 1);
    Ok(())
}

#[test]
#[ignore = "requires prepared opening battle and menus; no devices"]
fn empty_unison_choices_are_disabled_and_cancel_keeps_battle_running() -> Result<()> {
    let mut f = prepared_fixture_with_story(&[1], 2, &[], UNLOCK_STORY, |party, _, _| {
        party.members[0].techniques.clear();
        party.members[0].set_active_shortcuts(std::array::from_fn(|_| None));
        Ok(())
    })?;
    enter_battle(&mut f.candidate, &mut f.battle)?;
    f.open_command(Command::Unison)?;
    let before = serde_json::to_value(&f.candidate.party)?;
    let held = f.battle.snapshot();
    let (_, events) = shared(&mut f, Some(Confirm))?;
    assert!(events.contains(&Event::Cue(4)));
    assert!(!listing(&f));
    assert_eq!(serde_json::to_value(&f.candidate.party)?, before);
    assert_eq!(f.battle.snapshot().actors, held.actors);
    close(&mut f)?;
    assert_eq!(f.battle.phase(), resonance_battle::BattlePhase::Combat);
    Ok(())
}

#[test]
#[ignore = "requires prepared opening battle and menus; no devices"]
fn unison_loadout_is_saved_independently_without_reloading_held_cast_or_item() -> Result<()> {
    for casting in [false, true] {
        let mut f = fixture(UNLOCK_STORY)?;
        enter_battle(&mut f.candidate, &mut f.battle)?;
        let fire_ball: ArteKey = native_key(&f.candidate.session, 66)?;
        let prepared_fire_ball = f.candidate.technique_handle(&fire_ball)?;
        let actor = queue_item(&mut f, casting)?;
        let shortcuts = [Some(fire_ball.clone()), None, None, None];
        f.open_command(Command::Unison)?;
        assert!(matches!(f.view(), View::Editor(Page::Unison)));
        let held = f.battle.snapshot();
        let pending = f.battle.pending_item();
        shared(&mut f, Some(Alternate))?;
        assert_eq!(f.candidate.party.members[2].unison_arte, None);
        assert_eq!(f.candidate.party.members[2].active_shortcuts(), shortcuts);
        assert_eq!(f.battle.unison_arte(actor), None);
        assign(&mut f)?;
        assert_eq!(
            f.candidate.party.members[2].unison_arte,
            Some(fire_ball.clone())
        );
        assert_eq!(f.candidate.party.members[2].active_shortcuts(), shortcuts);
        assert_eq!(f.battle.unison_arte(actor), Some(prepared_fire_ball));
        assert_eq!(f.field.members[2].active_shortcuts(), shortcuts);
        assert_eq!(f.battle.snapshot().actors, held.actors);
        assert_eq!(f.battle.snapshot().actions, held.actions);
        assert_eq!(f.battle.pending_item(), pending);
        close(&mut f)?;
        visit(&mut f, Input::cancel())?;
        finish_item(&mut f, actor)?;
        let outcome = escape(&mut f.candidate, &mut f.battle)?;
        let completed = f.candidate.finish(&f.battle, &outcome)?;
        let saved = serde_json::to_vec(&completed.party)?;
        let reloaded: Party = serde_json::from_slice(&saved)?;
        assert_eq!(reloaded.members[2].unison_arte, Some(fire_ball.clone()));
        assert_eq!(reloaded.members[2].active_shortcuts(), shortcuts);
    }
    Ok(())
}

#[test]
#[ignore = "requires prepared opening battle and menus; no devices"]
fn a_solo_character_can_save_a_loadout_for_a_later_full_party() -> Result<()> {
    let mut f = prepared_fixture_with_story(&[1], 2, &[(1, 1)], UNLOCK_STORY, |party, _, _| {
        party.members[0].unison_arte = None;
        Ok(())
    })?;
    enter_battle(&mut f.candidate, &mut f.battle)?;
    f.open_command(Command::Unison)?;
    assign(&mut f)?;
    let first = Some(native_key::<ArteEntry>(&f.candidate.session, 1)?);
    let snapshot = f.candidate.snapshot_party(&f.battle)?;
    assert_eq!(f.candidate.party.members[0].unison_arte, first);
    assert_eq!(snapshot.members[0].unison_arte, first);
    close(&mut f)?;
    Ok(())
}
