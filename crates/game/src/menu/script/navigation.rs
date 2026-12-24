//! Controllers choose assets and return timing. Only approved routes may
//! give a child access to scene operations or reserve a system command.
use super::*;

const SCREEN: Type = Type::Asset(SCREEN_KIND);
menu_enum!(
    RETURN,
    "game::navigation::Return",
    Return {
        Resume,
        Reopen,
        ForwardInput
    }
);

fn destination(key: &Key, allowed: &[Page]) -> Result<Page, String> {
    allowed
        .iter()
        .copied()
        .find(|page| page.screen() == key.as_str())
        .ok_or_else(|| format!("page operation unavailable on {key}"))
}

fn show(h: &mut Host<'_>, screen: &NativeValue) -> Reply {
    h.require_update()?;
    let key: Key = h.game_key(screen)?;
    let access = h.catalog.screens.get(&key).ok_or("unknown submenu")?.access;
    let admission = match (access, h.access) {
        (Service::Script, _) => None,
        (Service::Scene, Some(Page::Main)) => {
            let page = destination(&key, &[Page::Character, Page::Party])?;
            if h.menu.checkpoint.is_none() || h.menu.party().formation.is_empty() {
                return scalar(false);
            }
            Some(page)
        }
        (Service::Scene, Some(Page::Status)) => {
            let page = destination(&key, &[Page::Titles, Page::Rename])?;
            let member = status::selected(h)?;
            if page == Page::Rename
                && (h.menu.drafts().rename.character != member
                    || !h.menu.can_rename()
                    || h.menu.rename_data.is_none())
            {
                return Err("invalid name editor request".into());
            }
            Some(page)
        }
        _ => return Err(format!("invalid submenu {key}")),
    };
    if admission.is_some_and(|page| !h.menu.admit_page(page)) {
        return scalar(false);
    }
    h.navigate(Transition::Show(key, admission))?;
    scalar(true)
}

menu_api! {
    navigation::close() => |h, _| {
        h.require_update()?;
        h.require_page(h.menu.page() == Page::Main && h.menu.scripts.pending.is_none())?;
        h.menu.closed = true;
        Ok(DONE)
    };
    navigation::show(screen: SCREEN) -> Bool => values |h, a| show(h, &a[0]);
    navigation::back(mode: RETURN) => |h, a| {
        h.require_update()?;
        h.require_plain_screen()?;
        if h.menu.scripts.pending.is_some() || h.menu.scripts.has_waiter() {
            return Err("cannot leave a pending operation with navigation::back".into());
        }
        let arrival = a[0] == Return::Reopen as i32;
        // A directly mounted scene has no suspended caller to restore.
        let fallback = match h.access {
            Some(Page::Party | Page::Character) => Page::Main,
            Some(Page::Titles) => {
                status::selected(h)?;
                Page::Status
            }
            Some(Page::Rename) => if arrival { Page::Items } else { Page::Status },
            Some(Page::Collection | Page::WorldMap | Page::Manual | Page::Monsters | Page::Figurines) => {
                h.require_service(Service::Items)?;
                Page::Items
            }
            None if !h.root => Page::Main,
            _ => return Err(format!("no submenu caller for {}", h.key)),
        };
        h.navigate(Transition::Back {
            fallback,
            arrival,
            handoff: a[0] == Return::ForwardInput as i32,
        })?;
        Ok(DONE)
    };
    navigation::enter() => |h, _| {
        h.require_update()?;
        h.require_page(
            matches!(h.menu.page(), Page::Main | Page::Character)
                && h.menu.scripts.pending.is_some(),
        )?;
        h.navigate(Transition::Enter)?;
        Ok(DONE)
    };
    navigation::request(entry_index) -> Bool => |h, a| {
        h.require_update()?;
        h.require_page(
            matches!(h.menu.page(), Page::Main | Page::Character)
                && h.menu.scripts.pending.is_none(),
        )?;
        let key = h
            .menu
            .main_entry_key(a[0] as usize)
            .ok_or("invalid main command index")?
            .clone();
        if !h.menu.link_enabled(&key, true) {
            return scalar(false);
        }
        // Validate the wearer before confirming any editor. Only the stock
        // destination waits for the header slide before opening.
        match h.catalog.destination(&key).map_err(|e| e.to_string())? {
            Some(page) if !h.menu.prepare_destination(page) => return scalar(false),
            Some(page) if page.screen() == key.as_str() => h.menu.scripts.pending = Some(page),
            _ => h.navigate(Transition::Open {
                key,
                finish_picker: h.menu.page() == Page::Character,
            })?,
        }
        scalar(true)
    };
    navigation::open_system(screen: SCREEN) -> Bool => values |h, a| {
        h.require_update()?;
        h.require_page(h.menu.page() == Page::System && h.menu.scripts.pending.is_none())?;
        let page = destination(&h.game_key(&a[0])?, &[
            Page::Slots(Mode::Save), Page::Slots(Mode::Load), Page::Customize,
        ])?;
        if page == Page::Slots(Mode::Save) && !h.menu.at_save_point {
            return scalar(false);
        }
        if page == Page::Customize {
            if h.menu.resources.is_none() || h.menu.checkpoint.is_none() || !h.menu.admit_page(page) {
                return scalar(false);
            }
            h.menu.open_customize();
        }
        h.menu.scripts.pending = Some(page);
        scalar(true)
    };
}
