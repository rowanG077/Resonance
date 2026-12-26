//! Popup notices and saved portraits for the file browser.
use super::*;
use resonance_game::menu::Slot;
#[cfg(test)]
use resonance_game::menu::{Mode, SLOTS_PER_BANK};

impl<'b> Canvas<'_, 'b> {
    pub(super) fn save_slot(&self, bank: i32, slot: i32) -> Result<&'b Slot> {
        self.menu()?
            .save_slot(bank, slot)
            .map_err(anyhow::Error::msg)
    }
}

#[test]
#[ignore = "requires cooked menu captions and window artwork"]
fn closing_confirmation_keeps_its_bank_and_hides_the_cursor_during_writes() -> Result<()> {
    use super::test_support::Fixture;
    let mut fixture = Fixture::load()?;
    let mut menu = Menu::new(Page::Slots(Mode::Save), None, true);
    menu.install_scripts(fixture.scripts.clone())?;
    menu.prime_page()?;
    menu.take_command();
    menu.finish(None);
    // Bank A is active again while the old Bank B prompt is fading.
    menu.ui.set("menu::popup_state::kind", 2);
    menu.ui.set("menu::popup_state::bank", 1);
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
        .insert("confirm_overwrite_b".into(), "B".into());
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
    let paint = |menu: &Menu| -> Result<_> { Ok(fixture.paint(menu)?.batches) };

    // Both the pending read and a failed listing have no directory to inspect.
    menu.slots.clear();
    let has_cursor =
        |batches: &DrawBatches| batches.keys().any(|(_, role, _)| *role == DrawRole::Cursor);
    assert!(!has_cursor(&paint(&menu)?));
    menu.finish(None);
    assert!(has_cursor(&paint(&menu)?));

    menu.slots.resize(SLOTS_PER_BANK * 2, Slot::Empty);
    menu.ui.retain("menu::slots_state::bank", 1);
    menu.ui.set_instance("menu::slots_state::listed", 1);
    menu.ui
        .retain("menu::slots_state::row", SLOTS_PER_BANK as i32 - 1);
    menu.ui
        .retain("menu::slots_state::first", SLOTS_PER_BANK as i32 - 1);
    let index = SLOTS_PER_BANK * 2 - 1;
    menu.slots[index] = fixture.saved_slot((10_000 * 60 + 1) * TICKS_PER_MINUTE);
    let restored = paint(&menu)?;
    menu.ui.retain("menu::slots_state::first", 121);
    assert!(restored == paint(&menu)?);
    let Slot::Saved { played_ticks, .. } = &mut menu.slots[index] else {
        unreachable!()
    };
    *played_ticks += TICKS_PER_MINUTE;
    let later = paint(&menu)?;
    assert!(restored != later);
    let Slot::Saved { vitals, .. } = &mut menu.slots[index] else {
        unreachable!()
    };
    vitals.get_mut(&fixture.party.formation[0]).unwrap()[0] += 1;
    assert!(later != paint(&menu)?);

    Ok(())
}
