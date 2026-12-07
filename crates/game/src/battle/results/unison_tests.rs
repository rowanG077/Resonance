//! Unison loadout edits preserve normal shortcuts and suspended battle state.
use super::{test_support::*, *};
use crate::menu::{MenuAction::*, unison::UNLOCK_STORY};

fn fixture(story: i32) -> Result<Scenario> {
    let mut installed = Installed::new(&[3, 1], 2, &[(3, 66), (1, 1)])?;
    installed.source.story = story;
    for (index, level, id, uses) in [(0, 1, 1, 17), (2, 2, 66, 49)] {
        let member = &mut installed.party.members[index];
        let arte: ArteKey = native_key(&installed.source.session, id)?;
        member.level = level;
        member.set_active_shortcuts([Some(arte.clone()), None, None, None]);
        member.unison_arte = Some(arte.clone());
        member.technique_uses.insert(arte, uses);
    }
    installed.start()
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
    let mut native = Native::new(&[1])?;
    let member = &mut native.party.members[0];
    native.menus.unison_members.insert(member.character.clone());
    for id in [1, 2] {
        let arte = native_key::<ArteEntry>(native_session(), id)?;
        native
            .menus
            .techniques
            .get_mut(&arte)
            .unwrap()
            .unison_usable = true;
        member.techniques.insert(arte);
    }
    member.unison_arte = Some(native_key(native_session(), 1)?);
    native.stage(|_, setup| setup.story = UNLOCK_STORY as u32)
}

resonance_content::scenarios! {
    setup { let mut f = unprepared_fixture()?; }

    unprepared_arte_keeps_the_unison_list_open_and_loadout_unchanged {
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
    } => [
        f.party_value()? => saved,
        serde_json::to_value(f.draft())? => saved,
    ];

    failed_battle_unison_projection_rolls_back_the_draft {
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
        for party in [f.draft(), f.party()] {
            assert_eq!(party.members[0].unison_arte, assigned);
        }
    }
}

resonance_content::scenarios! { "requires prepared opening battle and menus; no devices";
    setup {}
    unison_locked_row_stays_locked_and_unlocked_entry_refreshes_party {
        let mut f = fixture(UNLOCK_STORY - 1)?;
        f.enter()?;
        assert!(preserves!(f.open(Page::Unison, 0); f.party_value()?).is_err());
        assert!(f.open_command(Command::Unison)?.contains(&Event::Cue(4)));
        assert!(matches!(f.view(), View::Strip));
        assert_eq!(f.lifecycle.commands().input_kind(), InputKind::Command);

        let mut f = fixture(UNLOCK_STORY)?;
        f.enter()?;
        f.candidate.party.members[2].hp = 1;
        let mut ui = crate::menu::script::UiState::default();
        ui.retain("menu::unison_state::slot", 1);
        f.candidate.begin_editor(Page::Unison, &f.battle, ui)?;
        assert_eq!(f.ui_value("menu::unison_state::slot"), 1);
        assert_ne!(f.candidate.party.members[2].hp, 1);
    }

    empty_unison_choices_are_disabled_and_cancel_keeps_battle_running {
        let mut installed = Installed::new(&[1], 2, &[])?;
        installed.source.story = UNLOCK_STORY;
        installed.party.members[0].techniques.clear();
        installed.party.members[0].set_active_shortcuts(std::array::from_fn(|_| None));
        let mut f = installed.enter()?;
        f.open_command(Command::Unison)?;
        let (_, events) = preserves!(f.shared(Some(Confirm))?;
            f.party_value()?, f.battle.snapshot().actors,
        );
        assert!(events.contains(&Event::Cue(4)));
        assert!(!listing(&f));
        close(&mut f)?;
        assert_eq!(f.battle.phase(), resonance_battle::BattlePhase::Combat);
    }

    unison_loadout_is_saved_independently_without_reloading_held_cast_or_item {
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
    }

    a_solo_character_can_save_a_loadout_for_a_later_full_party {
        let mut installed = Installed::new(&[1], 2, &[(1, 1)])?;
        installed.source.story = UNLOCK_STORY;
        installed.party.members[0].unison_arte = None;
        let mut f = installed.enter()?;
        f.open_command(Command::Unison)?;
        assign(&mut f)?;
        let first = Some(native_key::<ArteEntry>(&f.candidate.session, 1)?);
        let snapshot = f.snapshot()?;
        assert_eq!(f.candidate.party.members[0].unison_arte, first);
        assert_eq!(snapshot.members[0].unison_arte, first);
        close(&mut f)?;
    }
}
