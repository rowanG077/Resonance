//! The script supplies character and keyboard indices. Only saving the
//! validated draft changes the party.
use super::*;

const EDIT: Type = variants!("game::rename::Edit", Key(I32) = 0, Erase = 1);

impl Host<'_> {
    fn require_editor(&mut self) -> Reply<()> {
        self.updating()?;
        self.require_page(self.menu.page() == Page::Rename)
    }
}

menu_reads! {
    rename::draft(position: usize) => |h, t| {
        let menu = h.page(Page::Rename)?;
        let data = menu.rename_data().script()?;
        let draft = &menu.drafts().rename;
        // Match the draft character even when the font substitutes a glyph.
        let letter = draft.matching_key(position, &data.keyboard);
        let value = draft.value.as_str();
        let name = h.font().map_or_else(|| value.into(), |font| font.player_text(value));
        let [save, restore, cancel] = &data.commands;
    } -> Draft {
        value: TEXT = t.insert(name)?,
        keyboard: TEXT = t.insert(&data.keyboard)?,
        letter = letter.map_or(-1, |i| i as i32),
        heading: TEXT = t.insert(&data.heading)?,
        delete: TEXT = t.insert(&data.delete)?,
        default: TEXT = t.insert(&data.default)?,
        commands: [TEXT; 3] = [t.insert(save)?, t.insert(restore)?, t.insert(cancel)?],
    };
}

menu_api! {
    rename::replace(position: usize, edit: [EDIT]) => |h| {
        h.require_editor()?;
        let glyph = if edit[0] == 0 {
            let data = h.menu.rename_data().script()?;
            Some(data.keyboard.chars().nth(edit[1] as usize).ok_or("missing keyboard cell")?)
        } else {
            None
        };
        h.menu.drafts_mut().rename.replace_cell(position, glyph)?;
    };
    rename::reset(preset: Bool) -> I32 => |h| {
        // The button shortcut uses a localized preset, the restore command uses
        // the character's current saved name.
        h.require_editor()?;
        let menu = &mut h.menu;
        let data = &menu.resources.as_ref().ok_or("missing name resources")?.session.rules;
        let party = &menu.progress().ok_or("missing name checkpoint")?.party;
        let index = menu.drafts().rename.character;
        let member = party.members.get(index).ok_or("missing name editor character")?;
        let value = if preset {
            let defaults = &menu.rename_data().script()?.defaults;
            defaults.get(&member.character).or_else(|| data.initial_names.get(&member.character))
                .map(String::as_str)
        } else {
            member.display_name(data)
        }.ok_or("missing name editor default")?.to_owned();
        let length = value.chars().count();
        menu.drafts_mut().rename.value = value;
        length as i32
    };
    rename::save() -> Bool => |h| {
        // Validate the stored override independently of how the editor was driven.
        h.require_editor()?;
        let menu = h.stage_party()?;
        let draft = &menu.scripts.drafts().rename;
        let name = &draft.value;
        reject!(name.is_empty() || name.chars().any(char::is_control) || !menu.can_rename());
        let data = &menu.resources.as_ref().ok_or("missing name resources")?.session.rules;
        let party = &mut menu.checkpoint.as_mut().ok_or("missing name checkpoint")?.progress_mut().party;
        let actor = party.members.get_mut(draft.character).ok_or("missing name editor character")?;
        let initial = data.initial_names.get(&actor.character).ok_or("missing initial character name")?;
        menu.party_changed |= name != actor.name.as_deref().unwrap_or(initial);
        // Only the saved override has a twelve-character limit.
        actor.name = (name != initial).then(|| name.chars().take(12).collect());
        true
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu_fixture::{character, fixture, item};
    use resonance_events::input::Button;

    fn editor_menu(page: Page) -> anyhow::Result<Menu> {
        let (mut session, mut party) = fixture();
        let data = crate::menu_fixture::rules_mut(&mut session);
        data.items.get_mut(&item(3)).unwrap().view =
            Some(resonance_content::menu_data::ItemView::NameEditor);
        party.items.insert(item(3), 1);
        party.recent_items = vec![item(3)];
        party.members[0].name = Some("Génis".into());
        let mut menu = crate::menu_fixture::field_menu(page, session, party);
        menu.optional.rename_data = Some(Arc::new(resonance_content::menu_data::RenameData {
            defaults: [(character(1), "Gény".into())].into(),
            keyboard: format!("Gé{}Z", "a".repeat(101)),
            heading: "Name".into(),
            delete: "Delete".into(),
            default: "Default".into(),
            commands: ["Save".into(), "Revert".into(), "Cancel".into()],
        }));
        Ok(menu)
    }

    #[test]
    fn callers_resume_after_an_independent_rename_replacement() -> anyhow::Result<()> {
        let catalog = Arc::new(Catalog::stock_overlay(&menu_pack! {
            script "menu/rename" => "script menu; pub task run() { await game::ui::next_tick(); }";
            script "menu/paint/status" => "script menu; pub task run() {}";
        })?);
        for page in [Page::Status, Page::Items] {
            let mut menu = editor_menu(page)?;
            menu.install_scripts(catalog.clone())?;
            menu.ui.set("menu::items_state::category", 0);
            menu.prime_page()?;
            if page == Page::Items {
                menu.step(press(Button::Accept));
                for _ in 0..16 {
                    menu.step(Default::default());
                }
            }
            assert_eq!(tap(&mut menu, Button::Accept), Some(2));
            let mut visits = 0;
            for _ in 0..32 {
                menu.step(Default::default());
                visits += usize::from(menu.page() == Page::Rename);
            }
            assert_eq!(visits, 1, "{page:?}");
            assert!(
                menu.settled() && !menu.closed && menu.page() == page,
                "{page:?}"
            );
        }
        Ok(())
    }

    #[test]
    fn save_rechecks_the_name_editor_item() -> anyhow::Result<()> {
        use Button::{Accept, Up};
        let mut menu = editor_menu(Page::Rename)?;
        menu.drafts_mut().rename.value = "Changed".into();
        menu.prime_page()?;
        assert_eq!(tap(&mut menu, Up), Some(1));
        menu.party_mut().items.remove(&item(3));
        run_steps!(|key| tap(&mut menu, key);
            [Accept => Some(4)] menu.character_name(0) => "Génis";
            [] menu.ui.get("menu::rename_state::view.closing", 0) => 0;
            [] !menu.party_changed;
        );
        Ok(())
    }
}
