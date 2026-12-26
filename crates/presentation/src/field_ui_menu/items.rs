//! The group prompt can include styled spans and inline button icons.
use super::*;

#[cfg(test)]
mod tests {
    use super::*;
    use resonance_content::{menu_data::MenuData, menu_screen::Key, session::SessionData};
    use resonance_events::party::Party;
    use resonance_game::menu::items::ItemRow;
    use resonance_game::menu::script::{Catalog, UiState, paint};

    #[derive(Default)]
    struct Inventory<'a> {
        strings: symphonia_script::stdlib::TextStore,
        battle: bool,
        rows: Vec<ItemRow>,
        data: Option<&'a MenuData>,
        session: Option<&'a SessionData>,
        party: Option<Party>,
        next: UiState,
        reverse: bool,
        shift: f32,
        lines: Vec<f32>,
        offsets: Vec<[i32; 2]>,
        cursors: Vec<[i32; 3]>,
    }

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

    impl paint::query::View for Inventory<'_> {
        fn item_text(&mut self, _: i32) -> Result<paint::query::ItemText> {
            Ok(Default::default())
        }
        fn group_prompt(&mut self) -> Result<i32> {
            Ok(0)
        }
        fn frame(&mut self) -> Result<paint::query::Frame> {
            Ok(paint::query::Frame {
                battle: self.battle,
                ..Default::default()
            })
        }
    }
    impl paint::Canvas for Inventory<'_> {
        fn text_store(&mut self) -> Option<&mut symphonia_script::stdlib::TextStore> {
            Some(&mut self.strings)
        }
        fn caption_override(&self, key: &str) -> Option<String> {
            Some(key.to_owned())
        }
        fn draw(&mut self, command: resonance_game::menu::script::Draw) -> Result<()> {
            use paint_art::Cursor;
            use resonance_game::menu::script::Draw;
            match command {
                Draw::Cursor([x, y], style) => {
                    let alpha = match style {
                        Cursor::Animated => 255,
                        Cursor::Trail(a) | Cursor::Fixed(a) => a,
                    };
                    self.cursors.push([x as i32, y as i32, alpha.into()]);
                }
                Draw::Text {
                    at: [72., y],
                    size: [16., 24.],
                    ..
                } => self.lines.push(y + self.shift),
                Draw::EndClip => self.shift = 0.,
                _ => {}
            }
            Ok(())
        }

        fn prediction(&self) -> Option<Interpolation<'_>> {
            Some(Interpolation {
                other: &self.next,
                alpha: 0.5,
                reverse: self.reverse,
            })
        }

        fn battle_items(&self) -> Option<&[ItemRow]> {
            Some(&self.rows)
        }

        fn party(&self) -> Result<&Party> {
            self.party.as_ref().context("missing inventory targets")
        }

        fn data(&self) -> Result<&MenuData> {
            self.data.context("missing item catalogue")
        }

        fn session(&self) -> Result<&SessionData> {
            self.session.context("missing field session")
        }

        fn call(&mut self, op: paint::Operation) -> Result<i32> {
            use paint::Operation::*;
            let float = |bits| f32::from_bits(bits as u32);
            match op {
                Scroll([_, _, dy]) => self.shift = float(dy),
                HeadingMark([x, y, _]) | Offset([x, y]) => {
                    self.offsets.push([float(x) as i32, float(y) as i32])
                }
                _ => {}
            }
            Ok(0)
        }
    }

    #[test]
    fn inventory_columns_fade_and_scroll() -> Result<()> {
        let catalog = Catalog::stock()?;
        let program = &catalog.paints[&Key::new("menus/items")?];
        let (_, data, _) = crate::menu_fixture::fixture();
        let paint = |from: (usize, i8), to: (usize, i8), row, fade, count| -> Result<_> {
            let mut list = Inventory {
                battle: true,
                rows: rows(count),
                data: Some(&data),
                ..Default::default()
            };
            let mut ui = UiState::default();
            // A field statistics preference must not require a battle item session.
            ui.retain("menu::item_state::statistics", 1);
            ui.retain("menu::items_state::battle_row", row);
            ui.retain("menu::items_state::battle_first", from.0 as i32);
            ui.set_instance("menu::items_state::scroll", from.1.into());
            ui.set_instance("menu::items_state::page_fade", fade);
            list.next = ui.clone();
            list.next
                .retain("menu::items_state::battle_first", to.0 as i32);
            list.next
                .set_instance("menu::items_state::scroll", to.1.into());
            program.run(&ui, &mut list)?;
            let mut end = Inventory {
                battle: true,
                rows: rows(count),
                data: Some(&data),
                reverse: true,
                next: ui,
                ..Default::default()
            };
            program.run(&list.next, &mut end)?;
            assert_eq!(list.lines, end.lines);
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
        let catalog = Catalog::stock()?;
        let program = &catalog.paints[&Key::new("menus/items")?];
        let (mut session, data, mut party) = crate::menu_fixture::fixture();
        // This panel is targeting a consumable, with no equipment preview.
        let key = data.item_ui_key(3).unwrap();
        std::sync::Arc::make_mut(&mut session)
            .items
            .get_mut(key)
            .unwrap()
            .equipment_kind = None;
        party.formation.truncate(5);
        let mut list = Inventory {
            rows: rows(1),
            data: Some(&data),
            session: Some(&session),
            party: Some(party),
            ..Default::default()
        };
        let mut ui = UiState::default();
        ui.set("menu::items_state::focus", 2);
        ui.set_instance("menu::items_state::target", 4);
        ui.set_instance("menu::items_state::target_opacity", 255);
        program.run(&ui, &mut list)?;
        assert_eq!(list.cursors, [[48, 96, 127], [440, 110, 255]]);
        ui.set_instance("menu::items_state::target_all", 1);
        list.cursors.clear();
        program.run(&ui, &mut list)?;
        assert_eq!(
            list.cursors,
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
