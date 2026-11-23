use super::*;

// Native tags, input priority and the public Rust action share one order.
// The repeat clock supplies the directional edges. Only actions backed by
// physical buttons participate in the ordinary button map.
macro_rules! actions {
    (|$input:ident|
      pressed { $($edge:ident $(: $button:ident)? $(=> $control:ident, $pressed:expr, $held:expr)?;)+ }
      repeat { $($repeat:ident[$index:literal] $(: $direction:ident)? $(=> $camera:ident, $tap:expr)?,
          $axis:expr;)+ }
    ) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum MenuAction { $($edge,)+ $($repeat,)+ }

        const ACTIONS: &[MenuAction] = &[$(MenuAction::$edge,)+ $(MenuAction::$repeat,)+];
        pub(super) const ACTION: Type = variants! {
            "game::ui::Action", Idle = 0,
            $($edge = MenuAction::$edge as i32 + 1,)+
            $($repeat = MenuAction::$repeat as i32 + 1,)+
        };
        impl MenuAction {
            pub(in crate::menu) const EDGES: &'static [Self] = &[$(Self::$edge),+];

            pub(in crate::menu) fn repeated(directions: [bool; 6]) -> Input {
                $(if directions[$index] { return Some(Self::$repeat); })+
                None
            }

            pub(in crate::menu) fn button(self) -> Option<Button> {
                match self {
                    $($(Self::$edge => Some(Button::$button),)?)+
                    $($(Self::$repeat => Some(Button::$direction),)?)+
                    _ => None,
                }
            }
            pub(in crate::menu) fn controls(self) -> &'static [StandardAction] {
                match self {
                    $($(Self::$edge => &[StandardAction::$control],)?)+
                    $($(Self::$repeat => &[StandardAction::$camera],)?)+
                    _ => Button::ACTIONS.into_iter().find(|(b, _)| Some(*b) == self.button())
                        .map_or(&[], |(_, actions)| actions),
                }
            }
            pub(in crate::menu) fn pressed(self, $input: FieldInput) -> bool {
                match self {
                    $($(Self::$edge => $pressed,)?)+
                    $($(Self::$repeat => $tap,)?)+
                    _ => self.button().is_some_and(|b| $input.pressed(b)),
                }
            }
            pub(in crate::menu) fn held(self, $input: FieldInput) -> bool {
                self.button().is_some_and(|b| $input.held_buttons.contains(b)) || match self {
                    $($(Self::$edge => $held,)?)+
                    $(Self::$repeat => $axis,)+
                    _ => false,
                }
            }
        }
    };
}

use resonance_content::input::StandardAction;
use resonance_events::input::Button;
actions! { |input|
    pressed {
        Cancel: Cancel;
        Confirm: Accept;
        Alternate: Ring;
        Menu: Menu;
        Details: Start;
        PreviousTab: PreviousPage;
        NextTab: NextPage;
        PreviousPosition => CameraLeft, input.position_pressed[0], input.preview_direction[0] < -0.5;
        NextPosition => CameraRight, input.position_pressed[1], input.preview_direction[0] > 0.5;
    }
    repeat {
        PageUp[4] => CameraUp, input.scroll_pressed[0], input.scroll_direction > 0;
        PageDown[5] => CameraDown, input.scroll_pressed[1], input.scroll_direction < 0;
        Up[2]: Up, input.direction[1] > 0.5;
        Down[3]: Down, input.direction[1] < -0.5;
        Left[0]: Left, input.direction[0] < -0.5;
        Right[1]: Right, input.direction[0] > 0.5;
    }
}

const SCREEN: Type = Type::Asset("game::ui::Screen");
pub(super) const LINK: Type = record!("game::ui::Link", screen: SCREEN, enabled: Bool, pick_character: Bool, overlay: Bool, label: TEXT, translated: Bool);

pub(super) fn action(tag: i32) -> Input {
    ACTIONS.get(tag.checked_sub(1)? as usize).copied()
}

menu_api! {
    #[suspends]
    ui::next_tick() => |_| { Ok(NativeResult::Suspend) };
    ui::action() -> ACTION => |h| { h.action.map_or(0, |a| a as i32 + 1) };
    ui::route() => |h| {
        let returning = h.menu.returning_from();
    } -> Route {
        entering: Bool = h.entering,
        pending: Bool = h.menu.scripts.pending.is_some(),
        returning: Bool = returning.is_some(),
        return_index = returning.and_then(|key| h.menu.main_entry_index(key.as_str())).map_or(-1, |i| i as i32),
    };
    #[suspends]
    ui::push(screen: SCREEN) -> I32 => values |h| {
        let key = Key::new(&screen.asset_ref().ok_or("missing screen key")?.key).script()?;
        reject!(!h.catalog.programs.contains_key(&key), format!("unknown menu screen {key}"));
        h.navigate(Transition::Visit(key, Entry::Push, None))?;
        Ok(NativeResult::Suspend)
    };
    ui::set_result(result) => |h| {
        h.require_plain_screen()?;
        h.result = result;
    };
    ui::activate(index) => |h| {
        h.require_writable()?;
        let key = h.catalog.link_key(h.key.as_str(), index)?;
        if h.menu.link_enabled(key, false) {
            h.navigate(Transition::Visit(key.clone(), Entry::Activate, None))?;
        } else {
            h.cue = Some(ServiceCue::Error);
        }
    };
    ui::cue(cue) => |h| {
        let value = i16::try_from(cue).map_err(|_| "invalid cue")?;
        h.cue = Some(ServiceCue::try_from(value).map_err(|_| "unknown menu cue")?);
    };
    ui::button(action: ACTION) => |h| {
        let key = self::action(action);
    } -> Button {
        held: Bool = key.is_some_and(|v| v.held(h.input)),
        pressed: Bool = key.is_some_and(|v| v.pressed(h.input)),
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
