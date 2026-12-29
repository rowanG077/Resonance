//! A script may prepare one persistence request at a time. Only a subsequent
//! Confirm for that exact file may enqueue it. No browser cursor is trusted.
use super::*;
use crate::menu::{Command, SLOTS_PER_BANK, Slot};
use symphonia_script::stdlib::TextStore;

const PLAY_TIME: Type = record!("game::party::PlayTime", hours: TEXT, minutes, phase, seconds);
const ENTRY: Type = record! {
    "game::slots::Entry", status: STATUS, time: PLAY_TIME, members, gald, battles, combo,
};
const DIRECTORY: Type = record!("game::slots::Directory", count, saving: Bool);
menu_enum!(
    STATUS,
    "game::slots::Status",
    Status {
        Empty,
        Saved,
        Damaged,
    }
);

fn play_time(texts: &mut TextStore, ticks: u64) -> Result<[i32; 4], String> {
    let seconds = ticks / 60;
    // Keep the full hour count even when the script's seconds counter saturates.
    Ok([
        texts.insert((seconds / 3600).to_string())?,
        (seconds / 60 % 60) as i32,
        (ticks % 60) as i32,
        i32::try_from(seconds).unwrap_or(i32::MAX),
    ])
}

fn browser(h: &impl read::Read) -> Result<(&Menu, Mode), String> {
    let Page::Slots(mode) = h.menu()?.page() else {
        return Err("not a file browser".into());
    };
    Ok((h.page(Page::Slots(mode))?, mode))
}

impl Menu {
    fn file_index(&self, bank: i32, row: i32) -> Result<usize, String> {
        if self.slots.len() != SLOTS_PER_BANK * 2
            || !(0..2).contains(&bank)
            || !(0..SLOTS_PER_BANK as i32).contains(&row)
        {
            return Err("invalid or unavailable file selection".into());
        }
        Ok(bank as usize * SLOTS_PER_BANK + row as usize)
    }

    /// Resolve a browser address only after the complete directory is available.
    pub fn save_slot(&self, bank: i32, row: i32) -> Result<&Slot, String> {
        Ok(&self.slots[self.file_index(bank, row)?])
    }
}

impl Host<'_> {
    fn slot_update(&self) -> Result<Mode, String> {
        self.require_update()?;
        let (menu, mode) = browser(self)?;
        if menu.busy || menu.closed || menu.notice.is_some() {
            return Err("file browser is unavailable".into());
        }
        Ok(mode)
    }

    fn file_command(&self, mode: Mode, index: usize) -> Option<Command> {
        match mode {
            Mode::Save if self.menu.at_save_point => Some(Command::Save(index)),
            Mode::Load if matches!(self.menu.slots[index], Slot::Saved { .. }) => {
                Some(Command::Load(index))
            }
            _ => None,
        }
    }
}

menu_reads! {
    party::play_time(session: Bool) -> PLAY_TIME => |h, a, t| {
        let time = h.menu()?.play_time;
        let ticks = if a[0] != 0 { time.session() } else { time.total() };
        Ok(NativeResult::Values(play_time(t, ticks)?.into()))
    };
    slots::directory() -> DIRECTORY => |h, _| {
        let (menu, mode) = browser(h)?;
        let count = if menu.slots.is_empty() { 0 } else { SLOTS_PER_BANK };
        Ok(NativeResult::Values(vec![count as i32, (mode == Mode::Save).into()]))
    };
    slots::entry(bank, row) -> ENTRY => |h, a, t| {
        let (menu, _) = browser(h)?;
        let slot = menu.save_slot(a[0], a[1])?;
        let Slot::Saved { party, played_ticks, .. } = slot else {
            let status = if matches!(slot, Slot::Empty) { Status::Empty } else { Status::Damaged };
            let mut fields = [0; ENTRY.slots()];
            fields[0] = status as i32;
            fields[1] = -1; // No hours text for an empty or damaged file.
            return Ok(NativeResult::Values(fields.into()));
        };
        let [hours, minutes, phase, seconds] = play_time(t, *played_ticks)?;
        Ok(NativeResult::Values(vec![
            Status::Saved as i32, hours, minutes, phase, seconds,
            i32::try_from(party.formation.len()).map_err(|_| "formation too large")?,
            i32::try_from(party.gald).map_err(|_| "invalid gald value")?,
            party.battles.total.into(),
            party.battles.maximum_combo.into(),
        ]))
    };
    slots::saved_member(bank, row, position) -> gameplay::MEMBER => |h, a, t| {
        let (menu, _) = browser(h)?;
        let Slot::Saved { party, vitals, .. } = menu.save_slot(a[0], a[1])? else {
            return Err("no save in this slot".into());
        };
        let position = a[2] as usize;
        let key = party.formation.get(position).ok_or("unknown formation slot")?;
        let member = party.member(key).ok_or("missing formation member")?;
        let maximum = vitals.get(key).ok_or("missing saved member vitals")?;
        gameplay::member(h, t, party, member, *maximum)
    };
}

menu_api! {
    slots::retry() => |h, _| {
        h.slot_update()?;
        if !h.menu.slots.is_empty() {
            return Err("slot listing already available".into());
        }
        h.menu.slot_consent = None;
        h.menu.command = Some(Command::ReadSlots);
        h.menu.busy = true;
        Ok(DONE)
    };
    slots::prepare(bank, row) -> Bool => |h, a| {
        let mode = h.slot_update()?;
        let index = h.menu.file_index(a[0], a[1])?;
        let eligible = h.file_command(mode, index).is_some();
        if mode == Mode::Load
            && let Slot::Invalid(message) = &h.menu.slots[index]
        {
            h.menu.notice = Some(message.clone());
        }
        h.menu.slot_consent = eligible.then_some(index);
        h.slot_confirmation = None;
        scalar(eligible)
    };
    slots::withdraw() => |h, _| {
        h.slot_update()?;
        h.menu.slot_consent = None;
        h.slot_confirmation = None;
        Ok(DONE)
    };
    slots::submit(bank, row) => |h, a| {
        let mode = h.slot_update()?;
        let index = h.menu.file_index(a[0], a[1])?;
        // Check both the request that predated this VM pass and its
        // current validity. Choosing Yes cannot also submit it.
        if h.action != Some(MenuAction::Confirm)
            || h.slot_confirmation != Some(index)
            || h.menu.slot_consent != Some(index)
        {
            return Err("file request requires an explicit confirmation".into());
        }
        let command = h
            .file_command(mode, index)
            .ok_or("slot operation unavailable")?;
        h.menu.command = Some(command);
        h.menu.busy = true;
        h.menu.slot_consent = None;
        Ok(DONE)
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use resonance_events::input::Button;

    fn browser(mode: Mode, scripts: Arc<Catalog>) -> anyhow::Result<Menu> {
        let mut menu = Menu::new(Page::Slots(mode), None, true);
        menu.install_scripts(scripts)?;
        menu.prime_page()?;
        assert_eq!(menu.take_command(), Some(Command::ReadSlots));
        menu.finish(None);
        Ok(menu)
    }

    #[test]
    fn title_can_read_a_saved_member_before_previewing_the_file() -> anyhow::Result<()> {
        let scripts = test_controller(
            "file_browser",
            "let info = slots::directory();",
            "let person = slots::saved_member(1, 0, 0);
             let file = slots::entry(1, 0);
             let time = file.time;
             if file.status != Status::Saved || person.max_hp != 4321 || std::text::length(time.hours) != 14
                 || time.minutes != 31 || time.phase != 15 || time.seconds != 2147483647 { return; }
             let info = slots::directory();",
        )?;
        let mut menu = browser(Mode::Load, Arc::new(scripts))?;
        let mut party = crate::menu_fixture::fixture().2;
        party.formation.swap(0, 1);
        menu.slots[SLOTS_PER_BANK] = Slot::Saved {
            vitals: [(party.formation[0].clone(), [4321, 123])].into(),
            party: Box::new(party),
            location: "Test".into(),
            played_ticks: u64::MAX,
        };
        tap(&mut menu, Button::Accept, Some(ServiceCue::Confirm.raw()));
        Ok(())
    }

    #[test]
    fn last_page_stops_at_the_end_of_each_bank() -> anyhow::Result<()> {
        for mode in [Mode::Save, Mode::Load] {
            for bank in [0, 1] {
                let mut menu = browser(mode, Catalog::stock()?)?;
                menu.ui.retain("menu::slots_state::bank", bank);
                menu.ui.retain("menu::slots_state::first", 120);
                menu.ui.retain("menu::slots_state::row", 124);
                tap(&mut menu, Button::Accept, Some(ServiceCue::Confirm.raw()));
                tap(&mut menu, Button::NextPage, Some(ServiceCue::Page.raw()));
                tap(&mut menu, Button::NextPage, None);
                assert_eq!(menu.ui.value("menu::slots_state::bank"), Some(bank));
                assert_eq!(menu.ui.value("menu::slots_state::first"), Some(121));
                assert_eq!(menu.ui.value("menu::slots_state::row"), Some(126));
            }
        }
        Ok(())
    }

    #[test]
    fn a_script_cannot_open_and_submit_a_prompt_from_one_press() -> anyhow::Result<()> {
        let scripts = test_controller(
            "file_browser",
            "let info = slots::directory();",
            "if slots::prepare(0, 0) { slots::submit(0, 0); } let info = slots::directory();",
        )?;
        let mut menu = browser(Mode::Save, Arc::new(scripts))?;
        menu.step(press(Button::Accept));
        let failure = menu.take_failure().expect("synthetic confirmation");
        assert!(format!("{failure:#}").contains("explicit confirmation"));
        assert_eq!(menu.command(), None);
        Ok(())
    }

    #[test]
    fn confirmation_cannot_be_redirected_to_a_different_file() -> anyhow::Result<()> {
        let mut menu = browser(Mode::Save, Catalog::stock()?)?;
        menu.step(press(Button::Accept));
        menu.step(press(Button::Accept));
        assert_eq!(menu.slot_consent, Some(0));
        // Even a replacement controller changing the displayed choice cannot
        // move the pending request to a different bank.
        menu.ui.retain("menu::slots_state::bank", 1);
        menu.step(press(Button::Accept));
        let failure = menu.take_failure().expect("redirected consent");
        assert!(format!("{failure:#}").contains("explicit confirmation"));
        assert_eq!(menu.command(), None);
        Ok(())
    }

    #[test]
    fn a_row_outside_the_bank_cannot_select_a_file_in_the_next_bank() -> anyhow::Result<()> {
        let mut menu = browser(Mode::Save, Catalog::stock()?)?;
        menu.step(press(Button::Accept));
        menu.ui
            .retain("menu::slots_state::row", SLOTS_PER_BANK as i32);
        menu.step(press(Button::Accept));
        let failure = menu.take_failure().expect("invalid file address");
        assert!(format!("{failure:#}").contains("invalid or unavailable file selection"));
        assert_eq!(menu.slot_consent, None);
        assert_eq!(menu.command(), None);
        Ok(())
    }

    #[test]
    fn submit_rechecks_save_permission_and_the_load_directory() -> anyhow::Result<()> {
        for mode in [Mode::Save, Mode::Load] {
            let mut menu = browser(mode, Catalog::stock()?)?;
            if mode == Mode::Load {
                menu.slots[0] = Slot::Saved {
                    party: Box::new(crate::menu_fixture::fixture().2),
                    location: "Test".into(),
                    played_ticks: 0,
                    vitals: Default::default(),
                };
            }
            menu.step(press(Button::Accept));
            menu.step(press(Button::Accept));
            assert_eq!(menu.slot_consent, Some(0));
            menu.at_save_point = false;
            menu.slots[0] = Slot::Empty;
            menu.step(press(Button::Accept));
            let failure = menu.take_failure().expect("unavailable operation");
            assert!(format!("{failure:#}").contains("slot operation unavailable"));
            assert_eq!(menu.command(), None);
        }
        Ok(())
    }
}
