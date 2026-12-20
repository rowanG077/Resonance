//! High-level title behavior. No rendering, original RAM, or disc dependencies.

/// Shared session inputs. Each feature imports the rules and commands it owns.
mod prelude {
    pub(crate) use anyhow::{Context as _, Result};
    pub(crate) use resonance_content::{
        Required,
        diagnostics::Diagnostics,
        library::{Library, Snapshot},
        menu_data::MenuData,
        prepared::Files,
        session::SessionData,
    };
    pub(crate) use resonance_events::{
        EventRuntime, GameWorld,
        party::{Member, Party},
    };
    pub(crate) use std::{
        collections::{BTreeMap, BTreeSet},
        sync::Arc,
    };
}

#[cfg(test)]
#[path = "../tests/common/battle_frame.rs"]
mod battle_frame;
#[cfg(test)]
extern crate self as resonance_game;

#[cfg(test)]
#[macro_use]
#[path = "../tests/common/mod.rs"]
mod common;
#[cfg(test)]
pub use common::bytecode;
#[cfg(test)]
#[path = "../../resonance-events/tests/common/commands.rs"]
pub mod commands;
#[cfg(test)]
#[path = "../../resonance-events/tests/common/launch.rs"]
mod scene;
#[cfg(test)]
#[path = "../../resonance-events/tests/common/model.rs"]
pub mod test_model;

pub mod authored;
pub mod battle;
pub mod boot;
pub mod casino;
mod checkpoint;
pub use checkpoint::Checkpoint;
pub mod choice;
pub mod clock;
pub mod dialogue;
pub mod field;
pub use field::service::Live;
pub mod game_over;
pub mod menu;
#[cfg(test)]
use common::field_menu as menu_fixture;
pub mod overworld;
pub mod replay;
pub mod screen_resources;
pub mod simulation_memory;
pub mod skit;
pub mod title_events;
mod validation;
pub use validation::check_library;

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct MenuInput {
    pub reveal: bool,
    pub up: bool,
    pub down: bool,
    pub accept: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TitleAction {
    NewGame,
    Load,
    Customize,
}

/// Title clock and launch context, independent of the selected menu script.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TitleSession {
    pub tick: u32,
    pub has_saves: bool,
    pub sound_test: bool,
    pub replay: bool,
    pub reveal_requested: bool,
}

/// Repeat immediately on press, then every fourth update after a 30-update hold.
#[derive(Clone, Default)]
pub struct DirectionRepeat {
    held_ticks: u8,
}

impl DirectionRepeat {
    pub fn step(&mut self, held: bool, pressed: bool, phase: u32) -> bool {
        if !held && !pressed {
            self.held_ticks = 0;
            return false;
        }
        if pressed {
            self.held_ticks = 0;
        }
        let fire = self.held_ticks == 0 || (self.held_ticks == 30 && phase.is_multiple_of(4));
        self.held_ticks = (self.held_ticks + 1).min(30);
        fire
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use menu::{Menu, script::Catalog};

    #[test]
    fn confirm_requires_a_visible_menu_and_dispatches_supported_entries() -> anyhow::Result<()> {
        let accept = MenuInput {
            reveal: true,
            accept: true,
            ..Default::default()
        };
        let mut title = TitleSession::default();
        let mut controller = Menu::open_title(Catalog::stock()?, title, Default::default())?;
        let mut step = |session: &mut TitleSession, input| {
            controller.advance_title(session, input, Default::default(), None)
        };
        let down = MenuInput {
            down: true,
            ..accept
        };
        run_steps!(|input| step(&mut title, input).unwrap().0;
            [accept => None];
        );
        for _ in 0..32 {
            step(&mut title, MenuInput::default())?;
        }
        run_steps!(|input| step(&mut title, input).unwrap().0;
            [accept => Some(TitleAction::NewGame), down => Some(TitleAction::Load)];
        );
        title.sound_test = true;
        run_steps!(|input| step(&mut title, input).unwrap().0;
            [down => Some(TitleAction::Customize), down => None];
        );
        Ok(())
    }

    #[test]
    fn reveal_and_wrap_visible_entries() -> anyhow::Result<()> {
        let mut title = TitleSession::default();
        let mut controller = Menu::open_title(Catalog::stock()?, title, Default::default())?;
        let up = MenuInput {
            reveal: true,
            up: true,
            ..Default::default()
        };
        let down = MenuInput {
            down: true,
            ..Default::default()
        };
        let row = "menu::title_state::selected";
        run_steps!(|input| controller.advance_title(&mut title, input, Default::default(), None).unwrap();
            [up] controller.ui.get(row, -1) => 0;
        );
        for _ in 0..32 {
            controller.advance_title(&mut title, MenuInput::default(), Default::default(), None)?;
        }
        run_steps!(|input| controller.advance_title(&mut title, input, Default::default(), None).unwrap();
            [] controller.ui.get("menu::title_state::opacity", -1) => 255;
            [up] controller.ui.get(row, -1) => 2;
            [down] controller.ui.get(row, -1) => 0;
        );
        Ok(())
    }

    #[test]
    fn held_direction_waits_before_repeating_and_rearms_after_release() {
        let mut repeat = DirectionRepeat::default();
        let events: Vec<_> = (0..42)
            .filter(|tick| repeat.step(true, *tick == 0, *tick))
            .collect();
        assert_eq!(events, [0, 32, 36, 40]);
        assert!(!repeat.step(false, false, 42));
        assert!(repeat.step(true, true, 43));
    }
}
