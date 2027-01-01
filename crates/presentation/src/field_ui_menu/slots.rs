//! Popup notices and saved portraits for the file browser.
#[cfg(test)]
use super::test_support::Fixture;
use super::*;
use resonance_content::Required;
use resonance_game::menu::{MAX_SLOT_PAGE, Slot};
#[cfg(test)]
use resonance_game::menu::{Mode, SlotDirectory};
#[cfg(test)]
use std::sync::Arc;

impl<'b> Canvas<'_, 'b> {
    pub(super) fn save_slot(&self, row: i32) -> Result<&'b Slot> {
        self.text
            .owner
            .menu()?
            .save_slot(row)
            .map_err(anyhow::Error::msg)
    }
}

pub(super) fn screenshot_rows(batches: &DrawBatches) -> Result<BTreeSet<usize>> {
    let mut rows = BTreeSet::new();
    for (&(_, _, key), batch) in batches {
        if let MaterialKey::Screenshot(row) = key
            && !batch.is_empty()
        {
            rows.insert(row);
            (rows.len() <= MAX_SLOT_PAGE)
                .require_with(|| format!("menu exceeds {MAX_SLOT_PAGE} distinct save previews"))?;
        }
    }
    Ok(rows)
}

#[test]
fn screenshot_budget_counts_only_distinct_drawn_rows() -> Result<()> {
    let mut batches = DrawBatches::new();
    let preview = |plane, row| (plane, DrawRole::Content, MaterialKey::Screenshot(row));
    let mut drawn = Batch::default();
    drawn.quad([0., 0., 8., 8.], [0., 0., 1., 1.], [1.; 4]);
    for row in 0..MAX_SLOT_PAGE {
        batches.insert(preview(0, row), drawn.clone());
    }
    batches.insert(preview(0, MAX_SLOT_PAGE), Batch::default());
    batches.insert(preview(1, 0), drawn.clone());
    assert_eq!(screenshot_rows(&batches)?.len(), MAX_SLOT_PAGE);
    batches.insert(preview(0, MAX_SLOT_PAGE), drawn);
    assert!(screenshot_rows(&batches).is_err());
    Ok(())
}

#[cfg(test)]
impl Fixture {
    fn browser(&self, mode: Mode) -> Result<Menu> {
        let mut menu = Menu::new(Page::Slots(mode), None, mode == Mode::Save);
        menu.install_scripts(self.scripts())?;
        menu.prime_page()?;
        menu.take_command();
        Ok(menu)
    }
}

#[test]
#[ignore = "requires cooked menu captions and window artwork"]
fn closing_confirmation_keeps_its_file_number_and_hides_the_cursor_during_writes() -> Result<()> {
    let mut fixture = Fixture::load()?;
    let mut menu = fixture.browser(Mode::Save)?;
    menu.slots = Some(Default::default());
    menu.finish(None);
    // The cursor is back on 001 while the old prompt for 009 is fading.
    menu.ui.set("menu::popup_state::kind", 2);
    menu.ui.set("menu::popup_state::row", 8);
    menu.ui.set("menu::popup_state::yes", 0);
    menu.ui.set("menu::popup_state::opacity", 223);
    let mut popup = |caption: &str, menu: &Menu| -> Result<_> {
        fixture
            .art
            .labels
            .insert("confirm_overwrite".into(), caption.into());
        let mut batches = fixture.paint(menu)?.batches;
        batches.retain(|(plane, _, _), _| *plane >= 2);
        Ok(batches)
    };
    let mut visible = popup("Overwrite %d?", &menu)?;
    assert!(test_support::cursor(&visible, None).is_some());
    visible.retain(|(_, role, _), _| *role != DrawRole::Cursor);
    menu.busy = true;
    for (caption, matches) in [
        ("Overwrite %d?", true),
        ("Overwrite 009?", true),
        ("Overwrite 001?", false),
    ] {
        assert_eq!(visible == popup(caption, &menu)?, matches, "{caption}");
    }
    Ok(())
}

#[test]
#[ignore = "requires cooked menus to draw the title's Load screen"]
fn title_load_repaints_restored_directory_and_saved_vitals_without_a_live_party() -> Result<()> {
    const TICKS_PER_MINUTE: u64 = 60 * 60;
    let fixture = Fixture::load()?;
    let mut menu = fixture.browser(Mode::Load)?;
    let paint = |menu: &Menu| -> Result<_> {
        let mut draw = fixture.drawing(0);
        draw.preferences = menu.preferences();
        draw.paint_menu_test(menu)?;
        Ok(draw.batches)
    };

    // Both the pending read and a failed listing have no directory to inspect.
    assert!(menu.slots.is_none());
    assert!(test_support::cursor(&paint(&menu)?, None).is_none());
    menu.finish(None);
    assert!(test_support::cursor(&paint(&menu)?, None).is_some());

    let index = 1_000;
    menu.ui.retain("menu::slots_state::row", index as i32);
    let mut slots = SlotDirectory::default();
    let initial_time = (10_000 * 60 + 1) * TICKS_PER_MINUTE;
    slots.insert(
        index,
        crate::menu_fixture::saved_slot(&fixture.party, initial_time, ["Iselia", "The Chosen"]),
    );
    // Both the unselected row and the selected preview must tolerate mod glyphs.
    slots.insert(
        index - 1,
        crate::menu_fixture::saved_slot(&fixture.party, 0, ["Moon 🌙", "Nightfall 🌙"]),
    );
    menu.slots = Some(slots.into());
    let restored = paint(&menu)?;
    menu.ui.retain("menu::slots_state::first", index as i32 - 5);
    assert!(restored == paint(&menu)?);
    // Change one field at a time to see whether it contributes to the preview.
    let mut repaint = |damaged: bool, synopsis, image: bool| {
        let mut saved = crate::menu_fixture::saved_slot(
            &fixture.party,
            initial_time + TICKS_PER_MINUTE,
            ["Iselia", synopsis],
        );
        let Slot::Saved {
            party, screenshot, ..
        } = &mut saved
        else {
            unreachable!()
        };
        if damaged {
            let first = party.member_index(&party.formation[0]).unwrap();
            party.members[first].hp ^= 1;
        }
        *screenshot = image.then(|| Arc::from([1]));
        Arc::make_mut(menu.slots.as_mut().unwrap()).insert(index, saved);
        paint(&menu)
    };
    let later = repaint(false, "The Chosen", false)?;
    assert!(restored != later);
    let updated = repaint(true, "The Chosen", false)?;
    assert!(later != updated);
    let title = "The Journey Begins";
    assert!(updated != repaint(true, title, false)?);

    let has_screenshot = |batches: &DrawBatches| test_support::uses(batches, Screenshot(index));
    let with_image = repaint(true, title, true)?;
    assert!(has_screenshot(&with_image));
    assert!(
        with_image != repaint(false, title, true)?,
        "a screenshot must leave HP visible"
    );
    menu.ui.retain("menu::slots_state::row", index as i32 - 1);
    assert!(!has_screenshot(&paint(&menu)?));

    let before = paint(&menu)?;
    menu.customize.draft.keymap.bindings_mut().swap(0, 1); // Confirm and Cancel
    assert!(
        before != paint(&menu)?,
        "title prompts must follow remapping"
    );
    Ok(())
}
