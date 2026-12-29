//! Query the journal entries unlocked by the current checkpoint.
use super::*;
use resonance_content::menu_data::SYNOPSIS_MONTHS;

const ENTRY: Type = record! {
    "game::synopsis::Entry",
    title: TEXT, value, heading: TEXT, level, day, month: TEXT, year,
    world, has_point: Bool, x, y, lines,
};

menu_reads! {
    synopsis::count() -> I32 => |h, _| {
        scalar(h.page(Page::Synopsis)?.synopsis_count() as i32)
    };
    synopsis::entry(row) -> ENTRY => |h, a, t| {
        let menu = h.page(Page::Synopsis)?;
        let (entry, record) = menu.synopsis_entry_at(a[0] as usize).map_err(|e| e.to_string())?;
        let date = record.recorded_at
            .and_then(|stamp| time::OffsetDateTime::from_unix_timestamp(stamp).ok());
        let (day, month, year) = if let Some(date) = date {
            let key = SYNOPSIS_MONTHS[date.month() as usize - 1];
            let data = menu.synopsis_data().map_err(|e| e.to_string())?;
            let name = data.months.get(key).ok_or("unknown synopsis month")?;
            (date.day().into(), name.as_str(), date.year())
        } else {
            (0, "", 0)
        };
        let location = entry.location.as_ref();
        let point = location.and_then(|l| l.point);
        let [x, y] = point.unwrap_or_default().map(i32::from);
        Ok(NativeResult::Values(vec![
            t.insert(&entry.title)?, record.value.into(), t.insert(&entry.heading)?,
            record.level.map_or(-1, i32::from), day, t.insert(month)?, year,
            location.map_or(-1, |l| l.world.index() as i32), point.is_some().into(), x, y,
            entry.lines(record.value).len() as i32,
        ]))
    };
}

// Opening the reader reports a recoverable failure through the controller.
menu_api! {
    synopsis::line_count(row) -> I32 => |h, args| {
        h.require_page(h.menu.page() == Page::Synopsis)?;
        let count = match h.menu.synopsis_entry_at(args[0] as usize) {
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
