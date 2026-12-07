//! The group prompt can include styled spans and inline button icons.
use super::*;

#[cfg(test)]
mod tests {
    use super::test_support::Probe;
    use super::*;
    use resonance_game::menu::{items::ItemRow, script::UiState};

    fn rows(count: usize) -> Vec<ItemRow> {
        vec![
            ItemRow {
                id: 3,
                count: 1,
                recent: false,
                urgent: false,
                battle_supported: true,
            };
            count
        ]
    }

    #[test]
    fn inventory_columns_fade_and_scroll() -> Result<()> {
        let (session, _) = crate::menu_fixture::fixture();
        let paint = |from: (usize, i8), to: (usize, i8), row, fade, count| -> Result<_> {
            let rows = rows(count);
            let mut ui = UiState::default();
            // A field statistics preference must not require a battle item session.
            ui.retain("menu::item_state::statistics", 1);
            ui.retain("menu::items_state::battle_row", row);
            ui.retain("menu::items_state::battle_first", from.0 as i32);
            ui.set_instance("menu::items_state::scroll", from.1.into());
            ui.set_instance("menu::items_state::page_fade", fade);
            let mut next = ui.clone();
            next.retain("menu::items_state::battle_first", to.0 as i32);
            next.set_instance("menu::items_state::scroll", to.1.into());
            let run = |current: &UiState, other: &UiState, reverse| {
                let battle = Owner::Battle(BattlePage::Items(&rows, &session.rules));
                Probe::interpolating(battle, other, reverse).run(current, Page::Items)
            };
            let list = run(&ui, &next, false)?;
            assert_eq!(
                list.lines,
                run(&next, &ui, true)?.lines,
                "{from:?} to {to:?}"
            );
            Ok(list)
        };
        let open = paint((0, 0), (0, 0), 17, 0, 32)?;
        assert_eq!(open.cursors, [[344, 304, 255]]);
        // The remembered battle cursor can outlive the stack it selected.
        let shorter = paint((2, 0), (2, 0), 17, 0, 1)?;
        assert_eq!(shorter.cursors, [[48, 96, 255]]);
        // At either edge the grid keeps the incoming row through the whole scroll.
        for (from, to, offset) in [
            ((0, 0), (2, 1), 2.5),
            ((2, 1), (2, 2), 7.5),
            ((2, 4), (2, 0), 23.),
            ((2, 0), (0, -1), 23.5),
            ((0, -1), (0, -2), 18.5),
            ((0, -4), (0, 0), 3.),
        ] {
            let list = paint(from, to, from.0 as i32 + 16, 0, 32)?;
            assert_eq!(list.cursors, [[48, 304, 255]]);
            // The renderer receives all ten rows of the two-column grid.
            assert_eq!(list.lines.len(), 10);
            assert_eq!(list.lines[0], 88. - offset);
            assert_eq!(list.lines[9], 88. + 9. * 26. - offset);
        }
        let closed = paint((0, 0), (0, 0), 0, 255, 0)?;
        assert!(closed.cursors.is_empty());
        assert_eq!(&closed.offsets[..3], &[[16, -59], [625, 0], [0, 119]]);
        Ok(())
    }

    #[test]
    fn target_panel_keeps_the_inventory_cursor_and_marks_every_group_member() -> Result<()> {
        let (mut session, mut party) = crate::menu_fixture::fixture();
        // This panel is targeting a consumable, with no equipment preview.
        let key = session.rules.item_ui_key(3).unwrap().clone();
        crate::menu_fixture::rules_mut(&mut session).items[&key].category =
            symphonia_constants::ItemCategory::Gel;
        party.formation.truncate(5);
        party.items = [(key.clone(), 1)].into();
        let category = session.rules.items[&key]
            .inventory_category()
            .context("test consumable category")?;

        let menu = crate::menu_fixture::field_menu(Page::Items, session, party);
        let paint = |ui: &UiState| -> Result<_> {
            let other = UiState::default();
            let probe = Probe::interpolating(Owner::Menu(&menu), &other, false);
            Ok(probe.run(ui, Page::Items)?.cursors)
        };
        let mut ui = UiState::default();
        ui.set("menu::items_state::category", category as i32);
        ui.set("menu::items_state::focus", 2);
        ui.set_instance("menu::items_state::target", 4);
        ui.set_instance("menu::items_state::target_opacity", 255);
        assert_eq!(paint(&ui)?, [[48, 96, 127], [440, 110, 255]]);
        ui.set_instance("menu::items_state::target_all", 1);
        assert_eq!(
            paint(&ui)?,
            [
                [48, 96, 127],
                [252, 110, 255],
                [252, 175, 255],
                [252, 240, 255],
                [252, 305, 255],
                [440, 110, 255],
            ]
        );
        Ok(())
    }
}
