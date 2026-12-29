//! Popup notices and saved portraits for the file browser.
use super::*;
use resonance_game::menu::{MAX_SLOT_PAGE, Slot};
#[cfg(test)]
use resonance_game::menu::{Mode, SlotDirectory};
#[cfg(test)]
use std::sync::Arc;

impl<'b> Canvas<'_, 'b> {
    pub(super) fn save_slot(&self, row: i32) -> Result<&'b Slot> {
        self.menu()?.save_slot(row).map_err(anyhow::Error::msg)
    }
}

pub(super) fn screenshot_rows(batches: &DrawBatches) -> Result<BTreeSet<usize>> {
    let mut rows = BTreeSet::new();
    for (&(_, _, key), batch) in batches {
        if let MaterialKey::Screenshot(row) = key
            && !batch.indices.is_empty()
        {
            rows.insert(row);
            anyhow::ensure!(
                rows.len() <= MAX_SLOT_PAGE,
                "menu exceeds {MAX_SLOT_PAGE} distinct save previews"
            );
        }
    }
    Ok(rows)
}

#[test]
fn screenshot_budget_counts_only_distinct_drawn_rows() -> Result<()> {
    let mut batches = DrawBatches::new();
    for row in 0..=MAX_SLOT_PAGE {
        let batch = batches
            .entry((0, DrawRole::Content, MaterialKey::Screenshot(row)))
            .or_default();
        if row < MAX_SLOT_PAGE {
            batch.indices.push(0);
        }
    }
    batches
        .entry((1, DrawRole::Content, MaterialKey::Screenshot(0)))
        .or_default()
        .indices
        .push(0);
    assert_eq!(screenshot_rows(&batches)?.len(), MAX_SLOT_PAGE);
    batches
        .entry((0, DrawRole::Content, MaterialKey::Screenshot(MAX_SLOT_PAGE)))
        .or_default()
        .indices
        .push(0);
    assert!(screenshot_rows(&batches).is_err());
    Ok(())
}

#[test]
#[ignore = "requires cooked menu captions and window artwork"]
fn closing_confirmation_keeps_its_file_number_and_hides_the_cursor_during_writes() -> Result<()> {
    use super::test_support::Fixture;
    let mut fixture = Fixture::load()?;
    fixture
        .art
        .labels
        .insert("confirm_overwrite".into(), "Overwrite %d?".into());
    let mut menu = Menu::new(Page::Slots(Mode::Save), None, true);
    menu.install_scripts(fixture.scripts.clone())?;
    menu.prime_page()?;
    menu.take_command();
    menu.slots = Some(Default::default());
    menu.finish(None);
    // The cursor is back on 001 while the old prompt for 009 is fading.
    menu.ui.set("menu::popup_state::kind", 2);
    menu.ui.set("menu::popup_state::row", 8);
    menu.ui.set("menu::popup_state::yes", 0);
    menu.ui.set("menu::popup_state::opacity", 223);
    let popup = |fixture: &Fixture, menu: &Menu| -> Result<_> {
        let mut batches = fixture.paint(menu)?.batches;
        batches.retain(|(plane, _, _), _| *plane >= 2);
        Ok(batches)
    };
    let mut visible = popup(&fixture, &menu)?;
    assert!(visible.keys().any(|(_, role, _)| *role == DrawRole::Cursor));
    visible.retain(|(_, role, _), _| *role != DrawRole::Cursor);
    menu.busy = true;
    assert!(visible == popup(&fixture, &menu)?);
    fixture
        .art
        .labels
        .insert("confirm_overwrite".into(), "Overwrite 009?".into());
    assert!(visible == popup(&fixture, &menu)?);
    fixture
        .art
        .labels
        .insert("confirm_overwrite".into(), "Overwrite 001?".into());
    assert!(visible != popup(&fixture, &menu)?);
    Ok(())
}

#[test]
#[ignore = "requires cooked menus to draw the title's Load screen"]
fn title_load_repaints_restored_directory_and_saved_vitals_without_a_live_party() -> Result<()> {
    const TICKS_PER_MINUTE: u64 = 60 * 60;
    let fixture = super::test_support::Fixture::load()?;
    let mut menu = Menu::new(Page::Slots(Mode::Load), None, false);
    menu.install_scripts(fixture.scripts.clone())?;
    menu.prime_page()?;
    menu.take_command();
    let paint = |menu: &Menu| -> Result<_> {
        let mut draw = fixture.drawing(0);
        draw.preferences = menu.preferences();
        draw.paint_menu_test(menu)?;
        Ok(draw.batches)
    };

    // Both the pending read and a failed listing have no directory to inspect.
    assert!(menu.slots.is_none());
    let has_cursor =
        |batches: &DrawBatches| batches.keys().any(|(_, role, _)| *role == DrawRole::Cursor);
    assert!(!has_cursor(&paint(&menu)?));
    menu.finish(None);
    assert!(has_cursor(&paint(&menu)?));

    let index = 1_000;
    menu.ui.retain("menu::slots_state::row", index as i32);
    let mut slots = SlotDirectory::default();
    let mut selected = fixture.saved_slot((10_000 * 60 + 1) * TICKS_PER_MINUTE);
    slots.insert(index, selected.clone());
    // Both the unselected row and the selected preview must tolerate mod glyphs.
    let mut previous = fixture.saved_slot(0);
    if let Slot::Saved {
        location, synopsis, ..
    } = &mut previous
    {
        *location = "Moon 🌙".into();
        *synopsis = "Nightfall 🌙".into();
    }
    slots.insert(index - 1, previous);
    menu.slots = Some(slots.into());
    let change_hp = |slot: &mut Slot| {
        let Slot::Saved { party, .. } = slot else {
            unreachable!()
        };
        let first = party.member_index(&party.formation[0]).unwrap();
        Arc::make_mut(party).members[first].hp ^= 1;
    };
    let restored = paint(&menu)?;
    menu.ui.retain("menu::slots_state::first", index as i32 - 5);
    assert!(restored == paint(&menu)?);
    let mut repaint = |slot: &Slot| {
        Arc::make_mut(menu.slots.as_mut().unwrap()).insert(index, slot.clone());
        paint(&menu)
    };
    let Slot::Saved { played_ticks, .. } = &mut selected else {
        unreachable!()
    };
    *played_ticks += TICKS_PER_MINUTE;
    let later = repaint(&selected)?;
    assert!(restored != later);
    change_hp(&mut selected);
    let updated = repaint(&selected)?;
    assert!(later != updated);
    let Slot::Saved { synopsis, .. } = &mut selected else {
        unreachable!()
    };
    *synopsis = "The Journey Begins".into();
    assert!(updated != repaint(&selected)?);

    let Slot::Saved { screenshot, .. } = &mut selected else {
        unreachable!()
    };
    *screenshot = Some(Arc::from([1]));
    let has_screenshot = |batches: &DrawBatches| {
        batches
            .keys()
            .any(|(_, _, key)| *key == MaterialKey::Screenshot(index))
    };
    let with_image = repaint(&selected)?;
    assert!(has_screenshot(&with_image));
    change_hp(&mut selected);
    assert!(
        with_image != repaint(&selected)?,
        "a screenshot must leave HP visible"
    );
    menu.ui.retain("menu::slots_state::row", index as i32 - 1);
    assert!(!has_screenshot(&paint(&menu)?));

    let before = paint(&menu)?;
    menu.customize.draft.keymap.bindings.swap(0, 1); // Confirm and Cancel
    assert!(
        before != paint(&menu)?,
        "title prompts must follow remapping"
    );
    Ok(())
}
