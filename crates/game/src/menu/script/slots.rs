//! A script may prepare one persistence request at a time. Only a subsequent
//! Confirm for that exact file may enqueue it. No browser cursor is trusted.
use super::*;
use crate::menu::{Command, MAX_SLOT_PAGE, Slot};
use symphonia_script::stdlib::TextStore;

menu_enum!(
    STATUS,
    "game::slots::Status",
    Status {
        Empty,
        Saved,
        Damaged,
        Loading,
    }
);

menu_record! {
    PLAY_TIME = party::PlayTime;
    fn play_time(texts: &mut TextStore, ticks: u64) {
        let seconds = ticks / 60;
    } -> {
        // Keep the full hour count even when the script's seconds counter saturates.
        hours: TEXT = texts.insert((seconds / 3600).to_string())?,
        minutes = (seconds / 60 % 60) as i32, phase = (ticks % 60) as i32,
        seconds = i32::try_from(seconds).unwrap_or(i32::MAX),
    }
}

menu_record! {
    DATE_TIME = slots::DateTime;
    fn date_time(date: time::OffsetDateTime) {} -> {
        year = date.year(), month = date.month() as i32, day = date.day(),
        hour = date.hour(), minute = date.minute(),
    }
}

pub(super) fn browser(h: &impl read::Read) -> Result<(&Menu, Mode), String> {
    let Page::Slots(mode) = h.menu()?.page() else {
        return Err("not a file browser".into());
    };
    Ok((h.page(Page::Slots(mode))?, mode))
}

impl Menu {
    /// Script row numbers are zero-based, but displayed file numbers must
    /// also fit a positive script integer.
    pub fn save_slot(&self, row: i32) -> Result<&Slot, String> {
        self.slots
            .as_ref()
            .filter(|_| (0..i32::MAX).contains(&row))
            .map(|slots| slots.get(row as usize))
            .ok_or_else(|| "invalid or unavailable file selection".into())
    }

    pub fn visible_slots_pending(&self) -> bool {
        self.slots.as_ref().is_some_and(|slots| {
            self.script_frame().is_some_and(|frame| {
                frame
                    .slot_page
                    .clone()
                    .any(|row| matches!(slots.get(row), Slot::Loading(_)))
            })
        })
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

    fn file_command(&self, mode: Mode, row: i32) -> Result<Option<Command>, String> {
        let slot = self.menu.save_slot(row)?;
        Ok(match mode {
            Mode::Save if self.menu.at_save_point && !matches!(slot, Slot::Loading(_)) => {
                Some(Command::Save(row as usize))
            }
            Mode::Load if matches!(slot, Slot::Saved { .. }) => Some(Command::Load(row as usize)),
            _ => None,
        })
    }
}

menu_reads! {
    party::play_time(session: Bool) -> PLAY_TIME => |h, t| {
        let time = h.menu()?.play_time;
        let ticks = if session { time.session() } else { time.total() };
        values(play_time(t, ticks)?)
    };
    slots::directory() => |h| {
        let (menu, mode) = browser(h)?;
        let directory = menu.slots.as_deref();
        let occupied = directory.map_or(0, |slots| slots.by_time.len());
        let latest = match directory.and_then(|slots| slots.by_time.last()) {
            Some((Some(_), std::cmp::Reverse(row))) => *row as i32,
            _ => -1,
        };
    } -> Directory {
        ready: Bool = directory.is_some(),
        saving: Bool = mode == Mode::Save,
        occupied = occupied as i32, latest,
    };
    slots::entry(row) => |h, t| {
        let (menu, _) = browser(h)?;
        let slot = menu.save_slot(row)?;
        let Slot::Saved { party, played_ticks, location, synopsis, screenshot, saved_at, .. } = slot else {
            let status = match slot {
                Slot::Empty => Status::Empty,
                Slot::Loading(_) => Status::Loading,
                _ => Status::Damaged,
            };
            let empty = t.insert("")?;
            // Hours are optional. Location and synopsis are always plain text.
            let missing: Entry = [
                status as i32, -1, 0, 0, 0, 0, 0, 0, 0, empty, empty, 0, 0, 0, 0, 0, 0,
            ];
            return values(missing);
        };
        let time = play_time(t, *played_ticks)?;
        let date = saved_at.map(date_time).transpose()?.unwrap_or_default();
        // A mod's field key or title can outlive the font that rendered it.
        let mut caption = |s: &str| t.insert(h.font().map_or_else(|| s.into(), |f| f.player_text(s)));
    } -> Entry {
        status: STATUS = Status::Saved as i32, time: PLAY_TIME,
        members = i32::try_from(party.formation.len()).map_err(|_| "formation too large")?,
        gald = i32::try_from(party.gald).map_err(|_| "invalid gald value")?,
        battles = party.battles.total, combo = party.battles.maximum_combo,
        location: TEXT = caption(location)?, synopsis: TEXT = caption(synopsis)?,
        screenshot: Bool = screenshot.is_some(), saved_at: DATE_TIME = date,
    };
    slots::saved_member(row, position: usize) -> gameplay::MEMBER => |h, t| {
        let (menu, _) = browser(h)?;
        let Slot::Saved { party, .. } = menu.save_slot(row)? else {
            return Err("no save in this slot".into());
        };
        let key = party.formation.get(position).ok_or("unknown formation slot")?;
        let member = party.member(key).ok_or("missing formation member")?;
        values(gameplay::member(h, t, party, member)?)
    };
}

menu_api! {
    slots::preview(first, rows: usize) => |h| {
        let (menu, _) = browser(h)?;
        menu.save_slot(first)?;
        let first = first as usize;
        if h.pass == Pass::Update || !(1..=MAX_SLOT_PAGE).contains(&rows) || first + rows > i32::MAX as usize {
            return Err(format!("preview requires a visible page of 1 to {MAX_SLOT_PAGE} slots during layout"));
        }
        h.frame.slot_page = first..first + rows;
        Ok(DONE)
    };
    slots::retry() => |h| {
        h.slot_update()?;
        if h.menu.slots.is_some() {
            return Err("slot listing already available".into());
        }
        h.menu.slot_consent = None;
        h.menu.command = Some(Command::ReadSlots);
        h.menu.busy = true;
        Ok(DONE)
    };
    slots::prepare(row) -> Bool => |h| {
        let mode = h.slot_update()?;
        let eligible = h.file_command(mode, row)?.is_some();
        if mode == Mode::Load
            && let Slot::Invalid(message) = h.menu.save_slot(row)?
        {
            h.menu.notice = Some(message.clone());
        }
        h.menu.slot_consent = eligible.then_some(row as usize);
        h.slot_confirmation = None;
        scalar(eligible)
    };
    slots::withdraw() => |h| {
        h.slot_update()?;
        h.menu.slot_consent = None;
        h.slot_confirmation = None;
        Ok(DONE)
    };
    slots::submit(row) => |h| {
        let mode = h.slot_update()?;
        let index = row as usize;
        // Check both the request that predated this VM pass and its
        // current validity. Choosing Yes cannot also submit it.
        if h.action != Some(MenuAction::Confirm)
            || h.slot_confirmation != Some(index)
            || h.menu.slot_consent != Some(index)
        {
            return Err("file request requires an explicit confirmation".into());
        }
        let command = h
            .file_command(mode, row)?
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
        assert!(menu.slots.is_none());
        menu.slots = Some(Default::default());
        menu.finish(None);
        Ok(menu)
    }

    #[test]
    fn title_can_read_preview_metadata_and_party_in_a_sparse_directory() -> anyhow::Result<()> {
        let scripts = test_controller(
            "file_browser",
            "let info = slots::directory();",
            "let info = slots::directory();
             let person = slots::saved_member(1000000, 0);
             let file = slots::entry(1000000);
             let vacant = slots::entry(0);
             let damaged = slots::entry(1);
             let time = file.time;
             if !info.ready || info.saving || person.max_hp != 4321
                 || info.occupied != 2 || info.latest != 1000000 || vacant.saved_at.year != 0
                 || file.saved_at.year != 2023 || file.saved_at.month != 11 || file.saved_at.day != 14
                 || file.saved_at.hour != 22 || file.saved_at.minute != 13
                 || file.status != Status::Saved || !file.screenshot
                 || std::text::length(file.location) != 4 || std::text::length(file.synopsis) != 7
                 || vacant.status != Status::Empty || vacant.screenshot || std::text::length(vacant.synopsis) != 0
                 || damaged.status != Status::Damaged || damaged.screenshot || std::text::length(damaged.location) != 0
                 || std::text::length(time.hours) != 14 || time.minutes != 31
                 || time.phase != 15 || time.seconds != 2147483647 { return; }",
        )?;
        let mut menu = browser(Mode::Load, Arc::new(scripts))?;
        let mut party = crate::menu_fixture::fixture().2;
        party.formation.swap(0, 1);
        let first = party.member_index(&party.formation[0]).unwrap();
        party.members[first].base_stats[0] = 4321;
        let slots = Arc::make_mut(menu.slots.as_mut().unwrap());
        slots.insert(1, Slot::Invalid("Invalid save".into()));
        let saved = |time| Slot::Saved {
            party: Arc::new(party.clone()),
            location: "Test".into(),
            saved_at: Some(time::OffsetDateTime::from_unix_timestamp(time).unwrap()),
            synopsis: "Chapter".into(),
            screenshot: Some(Arc::from([1])),
            played_ticks: u64::MAX,
        };
        slots.insert(1_000_000, saved(1_700_000_000));
        slots.insert(2, saved(1_699_999_999));
        tap(&mut menu, Button::Ring, Some(ServiceCue::Page.raw()));
        assert_eq!(menu.ui.value("menu::slots_state::row"), Some(1_000_000));
        tap(&mut menu, Button::Accept, Some(ServiceCue::Confirm.raw()));
        tap(&mut menu, Button::Accept, Some(ServiceCue::Confirm.raw()));
        assert_eq!(menu.take_command(), Some(Command::Load(1_000_000)));
        Ok(())
    }

    #[test]
    fn pages_cross_file_999_and_stop_before_integer_overflow() -> anyhow::Result<()> {
        for mode in [Mode::Save, Mode::Load] {
            let mut menu = browser(mode, Catalog::stock()?)?;
            Arc::make_mut(menu.slots.as_mut().unwrap()).insert(1000, Slot::Loading(None));
            menu.ui.retain("menu::slots_state::first", 990);
            menu.ui.retain("menu::slots_state::row", 994);
            tap(&mut menu, Button::Right, Some(ServiceCue::Page.raw()));
            assert_eq!(menu.script_frame().unwrap().slot_page, 996..1002);
            assert_eq!(menu.ui.value("menu::slots_state::row"), Some(1000));
            assert!(menu.visible_slots_pending());
            tap(&mut menu, Button::Accept, None);
            assert_eq!(menu.slot_consent, None);
            assert_eq!(menu.command(), None);
            tap(&mut menu, Button::Left, Some(ServiceCue::Page.raw()));
            assert_eq!(menu.script_frame().unwrap().slot_page, 990..996);
            assert!(!menu.visible_slots_pending());

            let end = i32::MAX;
            menu.ui.retain("menu::slots_state::first", end - 7);
            menu.ui.retain("menu::slots_state::row", end - 2);
            tap(&mut menu, Button::NextPage, Some(ServiceCue::Page.raw()));
            tap(&mut menu, Button::NextPage, None);
            tap(&mut menu, Button::Down, None);
            assert_eq!(menu.ui.value("menu::slots_state::first"), Some(end - 6));
            assert_eq!(menu.ui.value("menu::slots_state::row"), Some(end - 1));
        }
        Ok(())
    }

    #[test]
    fn save_and_load_share_the_cursor_but_not_the_prompt() -> anyhow::Result<()> {
        let mut save = browser(Mode::Save, Catalog::stock()?)?;
        save.ui.retain("menu::slots_state::first", 121);
        save.ui.retain("menu::slots_state::row", 126);
        tap(&mut save, Button::Down, Some(ServiceCue::Navigate.raw()));
        tap(&mut save, Button::Accept, Some(ServiceCue::Confirm.raw()));
        assert_eq!(save.slot_consent, Some(127));
        let selection = save.ui.retained();
        tap(&mut save, Button::Cancel, Some(ServiceCue::Cancel.raw()));
        assert_eq!(save.slot_consent, None);
        let mut load = browser(Mode::Load, Catalog::stock()?)?;
        load.ui = selection;
        tap(&mut load, Button::Accept, Some(ServiceCue::Error.raw()));
        assert_eq!(load.ui.value("menu::slots_state::first"), Some(122));
        assert_eq!(load.ui.value("menu::slots_state::row"), Some(127));
        assert_eq!(load.ui.get("menu::slots_state::answer", -1), -1);
        assert_eq!(load.command(), None);
        Ok(())
    }

    #[test]
    fn a_script_cannot_open_and_submit_a_prompt_from_one_press() -> anyhow::Result<()> {
        let scripts = test_controller(
            "file_browser",
            "let info = slots::directory();",
            "if slots::prepare(0) { slots::submit(0); } let info = slots::directory();",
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
        assert_eq!(menu.slot_consent, Some(0));
        menu.ui.retain("menu::slots_state::row", 1);
        menu.step(press(Button::Accept));
        let failure = menu.take_failure().expect("redirected consent");
        assert!(format!("{failure:#}").contains("explicit confirmation"));
        assert_eq!(menu.command(), None);
        Ok(())
    }

    #[test]
    fn invalid_rows_cannot_select_files() -> anyhow::Result<()> {
        let mut menu = browser(Mode::Save, Catalog::stock()?)?;
        assert!(menu.save_slot(-1).is_err());
        menu.ui.retain("menu::slots_state::row", i32::MAX);
        menu.step(press(Button::Accept));
        let failure = menu.take_failure().expect("invalid file address");
        assert!(format!("{failure:#}").contains("invalid or unavailable file selection"));
        assert_eq!(menu.slot_consent, None);
        assert_eq!(menu.command(), None);
        Ok(())
    }

    #[test]
    fn incomplete_directories_offer_retry_instead_of_save() -> anyhow::Result<()> {
        let mut menu = browser(Mode::Save, Catalog::stock()?)?;
        menu.slots = None;
        assert!(menu.save_slot(0).is_err());
        tap(&mut menu, Button::Accept, Some(ServiceCue::Confirm.raw()));
        assert_eq!(menu.take_command(), Some(Command::ReadSlots));
        assert_eq!(menu.slot_consent, None);
        Ok(())
    }

    #[test]
    fn submit_rechecks_save_permission_and_the_load_directory() -> anyhow::Result<()> {
        for mode in [Mode::Save, Mode::Load] {
            let mut menu = browser(mode, Catalog::stock()?)?;
            if mode == Mode::Load {
                Arc::make_mut(menu.slots.as_mut().unwrap()).insert(
                    0,
                    Slot::Saved {
                        party: crate::menu_fixture::fixture().2.into(),
                        location: "Test".into(),
                        saved_at: None,
                        synopsis: String::new(),
                        screenshot: None,
                        played_ticks: 0,
                    },
                );
            }
            menu.step(press(Button::Accept));
            assert_eq!(menu.slot_consent, Some(0));
            menu.at_save_point = false;
            menu.slots = Some(Default::default());
            menu.step(press(Button::Accept));
            let failure = menu.take_failure().expect("unavailable operation");
            assert!(format!("{failure:#}").contains("slot operation unavailable"));
            assert_eq!(menu.command(), None);
        }
        Ok(())
    }
}
