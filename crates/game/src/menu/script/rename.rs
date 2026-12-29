//! The script supplies character and keyboard indices. Only saving the
//! validated draft changes the party.
use super::*;

const EDIT: Type = variants!("game::rename::Edit", Key(I32) = 0, Erase = 1);
const DRAFT: Type = record! {
    "game::rename::Draft",
    value: TEXT, keyboard: TEXT, letter,
    heading: TEXT, delete: TEXT, default: TEXT,
    commands: Type::Array { element: &TEXT, len: 3 },
};

impl Host<'_> {
    fn require_editor(&self) -> Result<(), String> {
        self.require_update()?;
        self.require_page(self.menu.page() == Page::Rename)
    }
}

menu_reads! {
    rename::draft(position) -> DRAFT => |h, a, t| {
        let menu = h.page(Page::Rename)?;
        let data = menu.rename_data().map_err(|e| e.to_string())?;
        let draft = &menu.drafts().rename;
        // Match the draft character even when the font substitutes a glyph.
        let letter = draft.matching_key(a[0] as usize, &data.keyboard);
        let value = draft.value.as_str();
        let name = h.font().map_or_else(|| value.into(), |font| font.player_text(value));
        let [save, restore, cancel] = &data.commands;
        Ok(NativeResult::Values(vec![
            t.insert(name)?, t.insert(&data.keyboard)?, letter.map_or(-1, |i| i as i32),
            t.insert(&data.heading)?, t.insert(&data.delete)?, t.insert(&data.default)?,
            t.insert(save)?, t.insert(restore)?, t.insert(cancel)?,
        ]))
    };
}

menu_api! {
    rename::replace(position, edit: EDIT) => |h, a| {
        h.require_editor()?;
        let glyph = if a[1] == 0 {
            let data = h.menu.rename_data().map_err(|e| e.to_string())?;
            Some(data.keyboard.chars().nth(a[2] as usize).ok_or("missing keyboard cell")?)
        } else {
            None
        };
        h.menu.drafts_mut().rename.replace_cell(a[0] as usize, glyph)?;
        Ok(DONE)
    };
    rename::reset(preset: Bool) -> I32 => |h, a| {
        h.require_editor()?;
        h.menu
            .restore_rename(a[0] != 0)
            .map_err(|e| e.to_string())?;
        scalar(h.menu.drafts().rename.value.chars().count() as i32)
    };
    rename::save() -> Bool => |h, _| {
        h.require_editor()?;
        h.stage_party()?;
        let saved = h.menu.save_rename().map_err(|e| e.to_string())?;
        scalar(saved)
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu_fixture::{character, fixture, item};
    use resonance_events::input::Button;

    fn editor_menu(page: Page) -> anyhow::Result<Menu> {
        let (session, mut data, mut party) = fixture();
        data.items.get_mut(&item(3)).unwrap().view =
            Some(resonance_content::menu_data::ItemView::NameEditor);
        party.items.insert(item(3), 1);
        party.recent_items = vec![item(3)];
        party.members[0].name = Some("Génis".into());
        let mut menu = field_menu(page, (session, data, party), Some(Catalog::stock()?));
        menu.rename_data = Some(Arc::new(resonance_content::menu_data::RenameData {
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
        let catalog = Arc::new(Catalog::stock_overlay(&[
            (
                "scripts/menu/rename.sym",
                "script menu; pub task run() { await game::ui::next_tick(); }",
            ),
            (
                "scripts/menu/paint/status.sym",
                "script menu; pub task run() {}",
            ),
        ])?);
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
            tap(&mut menu, Button::Accept, Some(2));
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
        tap(&mut menu, Up, Some(1));
        menu.party_mut().items.remove(&item(3));
        tap(&mut menu, Accept, Some(4));
        assert_eq!(menu.character_name(0), "Génis");
        assert_eq!(menu.ui.get("menu::rename_state::view.closing", 0), 0);
        assert!(!menu.party_changed);
        Ok(())
    }
}
