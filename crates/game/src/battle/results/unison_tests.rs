//! Unison loadout edits preserve normal shortcuts and suspended battle state.
use super::test_support::{
    Scenario, native_battle, native_fixture, native_key, prepared_fixture_with_story, preserves,
    trace,
};
use super::*;
use crate::battle::command::{Command, Event, Input, InputKind, View};
use crate::menu::{MenuAction::*, Page, unison::UNLOCK_STORY};

fn fixture(story: i32) -> Result<Scenario> {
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
fn listing(f: &Scenario) -> bool {
    assert_eq!(f.view(), View::Editor(Page::Unison));
    f.ui_value("menu::unison_state::listing") == 1
}
fn assign(f: &mut Scenario) -> Result<()> {
    f.check_steps([(Confirm, true), (Confirm, false)], |f, action| {
        f.shared(Some(action))?;
        Ok(listing(f))
    })
}
fn close(f: &mut Scenario) -> Result<()> {
    f.shared(Some(Cancel))?;
    assert_eq!(f.view(), View::Strip);
    Ok(())
}

fn unprepared_fixture() -> Result<Scenario> {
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
    f.open(Page::Unison, 0)?;
    assert!(f.candidate.editor_frame().unwrap().managed);
    let saved = f.party_value()?;
    f.edit(Confirm)?;
    assert_eq!(f.ui_value("menu::unison_state::listing"), 1);
    let another = if f.ui_value("menu::unison_state::row") == 0 {
        Down
    } else {
        Up
    };
    assert!(f.edit(another)?.cue.is_some());
    preserves!(f.reject_edit(Confirm)?; f.ui());
    assert_eq!(f.party_value()?, saved);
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
    f.open(Page::Unison, 0)?;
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
    f.enter()?;
    assert!(preserves!(f.open(Page::Unison, 0); f.party_value()?).is_err());
    assert!(f.open_command(Command::Unison)?.contains(&Event::Cue(4)));
    assert!(matches!(f.view(), View::Strip));
    assert_eq!(f.lifecycle.command_input_kind(), InputKind::Command);

    let mut f = fixture(UNLOCK_STORY)?;
    f.enter()?;
    f.candidate.party.members[2].hp = 1;
    let mut ui = crate::menu::script::UiState::default();
    ui.retain("menu::unison_state::slot", 1);
    f.candidate.begin_editor(Page::Unison, &f.battle, ui)?;
    assert_eq!(f.ui_value("menu::unison_state::slot"), 1);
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
    f.enter()?;
    f.open_command(Command::Unison)?;
    let (_, events) = preserves!(f.shared(Some(Confirm))?;
        f.party_value()?, f.battle.snapshot().actors,
    );
    assert!(events.contains(&Event::Cue(4)));
    assert!(!listing(&f));
    close(&mut f)?;
    assert_eq!(f.battle.phase(), resonance_battle::BattlePhase::Combat);
    Ok(())
}

#[test]
#[ignore = "requires prepared opening battle and menus; no devices"]
fn unison_loadout_is_saved_independently_without_reloading_held_cast_or_item() -> Result<()> {
    for casting in [false, true] {
        let mut f = fixture(UNLOCK_STORY)?;
        f.enter()?;
        let fire_ball: ArteKey = native_key(&f.candidate.session, 66)?;
        let prepared_fire_ball = f.candidate.technique_handle(&fire_ball)?;
        let actor = f.reserve_item(casting)?;
        let shortcuts = [Some(fire_ball.clone()), None, None, None];
        f.open_command(Command::Unison)?;
        assert!(matches!(f.view(), View::Editor(Page::Unison)));
        preserves!({
            trace! {
                f.shared(Some(Alternate)) => {
                    f.candidate.party.members[2].unison_arte => None,
                    f.candidate.party.members[2].active_shortcuts() => shortcuts,
                    f.battle.unison_arte(actor) => None,
                }
                assign(&mut f) => {
                    f.candidate.party.members[2].unison_arte => Some(fire_ball.clone()),
                    f.candidate.party.members[2].active_shortcuts() => shortcuts,
                    f.battle.unison_arte(actor) => Some(prepared_fire_ball),
                    f.field.members[2].active_shortcuts() => shortcuts,
                }
            }
        }; f.battle.snapshot().actors, f.battle.snapshot().actions, f.battle.pending_item());
        close(&mut f)?;
        f.command(Input::cancel())?;
        f.check_release(actor)?;
        let reloaded = f.candidate.escape_save(&mut f.battle)?;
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
    f.enter()?;
    f.open_command(Command::Unison)?;
    assign(&mut f)?;
    let first = Some(native_key::<ArteEntry>(&f.candidate.session, 1)?);
    let snapshot = f.candidate.snapshot_party(&f.battle)?;
    assert_eq!(f.candidate.party.members[0].unison_arte, first);
    assert_eq!(snapshot.members[0].unison_arte, first);
    close(&mut f)?;
    Ok(())
}
