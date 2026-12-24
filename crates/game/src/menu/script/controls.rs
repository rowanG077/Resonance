use super::*;

macro_rules! actions {
    ($($name:ident),+) => {
        const ACTIONS: &[MenuAction] = &[$(MenuAction::$name),+];
        pub(super) const ACTION: Type = variants! {
            "game::ui::Action",
            Idle = 0, $($name = MenuAction::$name as i32 + 1),+
        };
    };
}
actions!(
    Cancel,
    Confirm,
    Alternate,
    Menu,
    Details,
    PreviousTab,
    NextTab,
    PreviousPosition,
    NextPosition,
    PageUp,
    PageDown,
    Up,
    Down,
    Left,
    Right
);

const SCREEN: Type = Type::Asset("game::ui::Screen");
const ROUTE: Type =
    record!("game::ui::Route", entering: Bool, pending: Bool, returning: Bool, return_index);
pub(super) const LINK: Type = record!("game::ui::Link", screen: SCREEN, enabled: Bool, pick_character: Bool, overlay: Bool, label: TEXT, translated: Bool);
const BUTTON: Type = record!("game::ui::Button", held: Bool, pressed: Bool);

pub(super) fn action(tag: i32) -> Input {
    ACTIONS
        .iter()
        .copied()
        .find(|action| *action as i32 + 1 == tag)
}

menu_api! {
    #[suspends]
    ui::next_tick() => |_, _| Ok(NativeResult::Suspend);
    ui::action() -> ACTION => |h, _| {
        scalar(h.action.map_or(0, |a| a as i32 + 1))
    };
    ui::route() -> ROUTE => |h, _| {
        let returning = h.menu.returning_from();
        Ok(NativeResult::Values(vec![
            h.entering.into(), h.menu.scripts.pending.is_some().into(),
            returning.is_some().into(),
            returning.and_then(|key| h.menu.main_entry_index(key.as_str())).map_or(-1, |i| i as i32),
        ]))
    };
    #[suspends]
    ui::push(screen: SCREEN) -> I32 => values |h, a| {
        let key = Key::new(&a[0].asset_ref().ok_or("missing screen key")?.key)
            .map_err(|e| e.to_string())?;
        if !h.catalog.programs.contains_key(&key) {
            return Err(format!("unknown menu screen {key}"));
        }
        h.navigate(Transition::Push(key, None))?;
        Ok(NativeResult::Suspend)
    };
    ui::set_result(result) => |h, a| {
        h.require_plain_screen()?;
        h.result = a[0];
        Ok(DONE)
    };
    ui::activate(index) => |h, a| {
        h.require_writable()?;
        let key = h.catalog.link_key(h.key.as_str(), a[0])?;
        if h.menu.link_enabled(key, false) {
            h.navigate(Transition::Open {
                key: key.clone(),
                finish_picker: false,
            })?;
        } else {
            h.cue = Some(ServiceCue::Error);
        }
        Ok(DONE)
    };
    ui::cue(cue) => |h, a| {
        h.cue = Some(
            ServiceCue::try_from(i16::try_from(a[0]).map_err(|_| "invalid cue")?)
                .map_err(|_| "unknown menu cue")?,
        );
        Ok(DONE)
    };
    ui::button(action: ACTION) -> BUTTON => |h, a| {
        let key = action(a[0]);
        Ok(NativeResult::Values(vec![
            key.is_some_and(|v| v.held(h.input)).into(),
            key.is_some_and(|v| v.pressed(h.input)).into(),
        ]))
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu_fixture::fixture;
    use resonance_events::input::Button::{Accept, Down, NextPage, PreviousPage};

    #[test]
    fn partial_reserve_pages_preserve_the_visible_row() -> anyhow::Result<()> {
        let mut menu = field_menu(Page::Party, fixture(), Some(Catalog::stock()?));
        menu.character = 2;
        menu.prime_page()?;
        for shift in [2, 1] {
            menu.party_mut().formation.truncate(4 + shift);
            tap(&mut menu, NextPage, Some(ServiceCue::Page.raw()));
            assert_eq!(menu.character, 2 + shift);
            assert_eq!(menu.ui.get("menu::main_state::first", 0), shift as i32);
            tap(&mut menu, NextPage, None);
            tap(&mut menu, PreviousPage, Some(ServiceCue::Page.raw()));
            assert_eq!(menu.character, 2);
            assert_eq!(menu.ui.get("menu::main_state::first", 0), 0);
        }
        Ok(())
    }

    #[test]
    fn a_script_entry_can_request_a_character_without_replacing_main() -> anyhow::Result<()> {
        // A distinct rejection cue distinguishes an immediate false from
        // a transition that fails after the picker has already accepted.
        let picker = include_str!("../../../../../scripts/menu/character.sym")
            .replace("ui::cue(4);", "ui::cue(1);");
        let catalog = Catalog::stock_overlay(&[
            ("scripts/menu/character.sym", &picker),
            (
                "menus/gear/screen.jsonc",
                r#"{"module":"menu::equip","access":"equip",
                "entries":{"menus/main":{"label":"Gear","order":75,"pick_character":true}}}"#,
            ),
            (
                "menus/notes/screen.jsonc",
                r#"{"module":"notes",
                "entries":{"menus/main":{"label":"Notes","order":0,"pick_character":true}}}"#,
            ),
            (
                "scripts/notes.sym",
                r#"script menu;
                use game::ui;
                use game::ui::Action;
                instance member: i32 = - 1;
                pub task run() {
                    if ui::action() != Action::Idle || ui::button(Action::Confirm).held { return; }
                    member = ui::context().character;
                    await ui::next_tick();
                    ui::set_result(7);
                }"#,
            ),
        ])?;
        let (session, data, mut party) = fixture();
        party.members[1].hp = 0;
        let mut menu = field_menu(Page::Main, (session, data, party), Some(Arc::new(catalog)));
        menu.prime_page()?;
        let root = menu.script_instance();
        tap(&mut menu, Accept, Some(ServiceCue::Confirm.raw()));
        assert_eq!(menu.page(), Page::Character);
        tap(&mut menu, Down, Some(ServiceCue::Navigate.raw()));
        for key in ["menus/equip", "menus/gear"] {
            let mut picker = menu.clone();
            let index = picker.main_entry_index(key).unwrap();
            picker.ui.set("menu::main_state::selected", index as i32);
            tap(&mut picker, Accept, Some(ServiceCue::Navigate.raw()));
            assert_eq!(picker.page(), Page::Character);
        }
        let input = FieldInput {
            held_buttons: [Accept].into(),
            ..press(Accept)
        };
        assert_eq!(menu.step(input), Some(ServiceCue::Confirm.raw()));
        assert_eq!(menu.script_key().unwrap().as_str(), "menus/notes");
        assert_eq!(menu.ui.value("notes::member"), Some(1));
        menu.step(Default::default());
        assert_eq!(menu.script_instance(), root);
        assert_eq!(menu.character, 1);
        // Activation consumes the input edge. Main is not awaiting a reply.
        menu.step(Default::default());
        assert_eq!(menu.script_result(), 0);
        assert!(menu.take_failure().is_none());
        Ok(())
    }
}
