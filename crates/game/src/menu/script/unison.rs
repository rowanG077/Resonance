//! The formation and eligible artes are shared by both editors. Combat
//! additionally checks the actor's prepared artes before committing an edit.
use super::*;
use crate::menu::techniques::{Context as TechContext, Edit};
use crate::menu::unison::Page as UnisonPage;

const CHOICES: Type =
    record!("game::unison::Choices", count, assigned, arte, equipped, editable: Bool);

fn assign(h: &mut Host<'_>, slot: usize, arte: i32) -> Result<bool, String> {
    let page = h.unison_page()?;
    let Some(member) = page.editable_member_at(slot) else {
        return Ok(false);
    };
    let technique = if arte == -1 {
        None
    } else {
        let Some(row) = page.rows(member).find(|row| i32::from(row.id) == arte) else {
            return Ok(false);
        };
        // A reserve can clear its loadout but has no live actor to equip.
        if let Some(context @ TechContext::Battle { battle, .. }) = h.combat
            && !context
                .prepared(page.session, &page.party.members[member].character, row.key)
                .is_some_and(|(actor, arte)| battle.can_assign_unison_arte(actor, arte.catalogue))
        {
            return Ok(false);
        }
        Some(row.key.clone())
    };
    let edit = Edit::Unison { member, technique };
    Ok(tech::stage_edit(h, edit)?.is_some())
}

impl Host<'_> {
    pub(super) fn unison_page(&self) -> Result<UnisonPage<'_>, String> {
        self.require_service(Service::Unison)?;
        if self.menu.in_battle() && !matches!(self.combat, Some(TechContext::Battle { .. })) {
            return Err("missing battle Unison context".into());
        }
        Ok(self.menu.unison_page())
    }
}

menu_reads! {
    unison::choices(position, row) -> CHOICES => |h, a| {
        let page = h.unison()?;
        let slot = a[0] as usize;
        let member = page.member_at(slot).ok_or("missing Unison member")?;
        let assigned = page.party.members[member].active_unison_arte();
        let equipped = assigned.map(|key| page.data.arte_ui_handle(key))
            .transpose().map_err(|e| e.to_string())?.unwrap_or_default();
        let mut assigned_row = -1;
        // Arte handles are one-based. An absent row must fail
        // assignment instead of looking like an explicit clear.
        let mut arte = 0;
        let mut count = 0;
        for row in page.rows(member) {
            if assigned_row < 0 && Some(row.key) == assigned {
                assigned_row = count;
            }
            if count == a[1] {
                arte = i32::from(row.id);
            }
            count += 1;
        }
        Ok(NativeResult::Values(vec![
            count, assigned_row, arte, equipped.into(), page.editable_member_at(slot).is_some().into(),
        ]))
    };
}

menu_api! {
    unison::assign(position, arte) -> Bool => |h, a| {
        h.require_edit()?;
        scalar(assign(h, a[0] as usize, a[1])?)
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Checkpoint,
        field::FieldCheckpoint,
        menu::{Resources, unison::UNLOCK_STORY},
    };
    use resonance_events::input::Button;
    use symphonia_constants::GlobalId;
    use symphonia_script::scenario::known_global_address;

    fn editor() -> Menu {
        let (session, data, party) = crate::menu_fixture::fixture();
        let mut checkpoint = FieldCheckpoint::fixture();
        checkpoint.progress.party = party;
        checkpoint.progress.script_globals
            [usize::from(known_global_address(GlobalId::Story) / 4)] = UNLOCK_STORY;
        let mut menu = Menu::new(Page::Unison, Some(Checkpoint::Field(checkpoint)), false);
        menu.resources = Some(Arc::new(Resources {
            session,
            data: Arc::new(data),
            files: Default::default(),
            scripts: None,
        }));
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
        tap(&mut menu, Button::Accept, Some(ServiceCue::Navigate.raw()));
        tap(&mut menu, Button::Accept, Some(ServiceCue::Confirm.raw()));
        let assigned = menu.party().members[0]
            .active_unison_arte()
            .unwrap()
            .clone();
        tap(&mut menu, Button::Ring, Some(ServiceCue::Error.raw()));
        assert_eq!(
            menu.party().members[0].active_unison_arte(),
            Some(&assigned)
        );
        Ok(())
    }
}
