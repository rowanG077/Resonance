//! Query the journal entries unlocked by the current checkpoint.
use super::*;
use resonance_content::menu_data::SYNOPSIS_MONTHS;

menu_reads! {
    synopsis::count() -> I32 => |h| {
        scalar(h.page(Page::Synopsis)?.synopsis_count() as i32)
    };
    synopsis::entry(row: usize) => |h, t| {
        let menu = h.page(Page::Synopsis)?;
        let (entry, record) = menu.synopsis_entry_at(row).script()?;
        let date = record.recorded_at
            .and_then(|stamp| time::OffsetDateTime::from_unix_timestamp(stamp).ok());
        let (day, month, year) = if let Some(date) = date {
            let key = SYNOPSIS_MONTHS[date.month() as usize - 1];
            let data = menu.synopsis_data().script()?;
            let name = data.months.get(key).ok_or("unknown synopsis month")?;
            (i32::from(date.day()), name.as_str(), date.year())
        } else {
            (0, "", 0)
        };
        let location = entry.location.as_ref();
        let point = location.and_then(|l| l.point);
        let [x, y] = point.unwrap_or_default().map(i32::from);
    } -> Entry {
        title: TEXT = t.insert(&entry.title)?,
        value = record.value,
        heading: TEXT = t.insert(&entry.heading)?,
        level = record.level.map_or(-1, i32::from), day,
        month: TEXT = t.insert(month)?, year,
        world = location.map_or(-1, |l| l.world.index() as i32),
        has_point: Bool = point.is_some(), x, y,
        lines = entry.lines(record.value).len() as i32,
    };
}

// Opening the reader reports a recoverable failure through the controller.
menu_api! {
    synopsis::line_count(row: usize) -> I32 => |h| {
        h.require_page(h.menu.page() == Page::Synopsis)?;
        let count = match h.menu.synopsis_entry_at(row) {
            Ok((entry, record)) => entry.lines(record.value).len() as i32,
            Err(error) => {
                h.require_update()?;
                h.menu.report_failure("Synopsis is unavailable", error);
                -1
            }
        };
        scalar(count)
    };
}
