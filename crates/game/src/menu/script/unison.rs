//! The formation and eligible artes are shared by both editors. Combat
//! additionally checks the actor's prepared artes before committing an edit.
use super::{read::Read, *};
use crate::menu::techniques::Edit;

fn assign(h: &mut Host<'_>, slot: usize, arte: i32) -> Reply<bool> {
    let page = h.roster(Service::Unison)?;
    let Some(member) = page.editable_unison_member(slot) else {
        return Ok(false);
    };
    let technique = if arte == -1 {
        None
    } else {
        let Some(row) = page
            .unison_rows(member)
            .find(|row| i32::from(row.id) == arte)
        else {
            return Ok(false);
        };
        // A reserve can clear its loadout but has no live actor to equip.
        if let Some(context) = h.combat
            && !context
                .prepared(page.session, &page.party.members[member].character, row.key)
                .is_some_and(|(actor, arte)| {
                    context.battle.can_assign_unison_arte(actor, arte.catalogue)
                })
        {
            return Ok(false);
        }
        Some(row.key.clone())
    };
    let effect = Edit::Unison {
        member,
        technique: technique.clone(),
    };
    Ok(tech::stage_edit(h, effect, |party, data| {
        party.assign_unison_arte(data, member, technique)
    })?
    .is_some())
}

menu_reads! {
    unison::choices(position: usize, row) => |page = roster(Service::Unison)| {
        let member = page.unison_member(position).ok_or("missing Unison member")?;
        let assigned = page.party.members[member].active_unison_arte();
        let equipped = assigned.map(|key| page.data().arte_ui_handle(key))
            .transpose().script()?.unwrap_or_default();
        let mut assigned_row = -1;
        // Arte handles are one-based. An absent row must fail
        // assignment instead of looking like an explicit clear.
        let mut arte = 0;
        let mut count = 0;
        for choice in page.unison_rows(member) {
            if assigned_row < 0 && Some(choice.key) == assigned {
                assigned_row = count;
            }
            if count == row {
                arte = i32::from(choice.id);
            }
            count += 1;
        }
    } -> Choices {
        count, assigned = assigned_row, arte, equipped,
        editable: Bool = page.editable_unison_member(position).is_some(),
    };
}

menu_api! {
    unison::assign(position: usize, arte) -> Bool => |h = editing()| {
        assign(h, position, arte)?
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu::unison::UNLOCK_STORY;
    use resonance_events::input::Button;

    fn editor() -> Menu {
        let mut menu = field_menu(Page::Unison, crate::menu_fixture::fixture(), None);
        let progress = menu.checkpoint.as_mut().unwrap().progress_mut();
        crate::menu_fixture::set_story(progress, UNLOCK_STORY);
        menu
    }

    #[test]
    fn missing_choice_cannot_clear_an_assignment() -> anyhow::Result<()> {
        let mut menu = editor();
        menu.install_scripts(Arc::new(test_controller(
            "unison",
            "unison::assign(slot, Clear)",
            "unison::assign(slot, unison::choices(slot, 999).arte)",
        )?))?;
        menu.prime_page()?;
        run_steps!(|key| tap(&mut menu, key);
            [Button::Accept => Some(ServiceCue::Navigate.raw()),
             Button::Accept => Some(ServiceCue::Confirm.raw())];
        );
        let assigned = menu.party().members[0]
            .active_unison_arte()
            .unwrap()
            .clone();
        run_steps!(|key| tap(&mut menu, key);
            [Button::Ring => Some(ServiceCue::Error.raw())]
                menu.party().members[0].active_unison_arte() => Some(&assigned);
        );
        Ok(())
    }
}
