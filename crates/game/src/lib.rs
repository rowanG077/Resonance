//! High-level title behavior. No rendering, original RAM, or disc dependencies.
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
pub mod game_over;
pub mod menu;
#[cfg(test)]
#[path = "../tests/common/menu_party.rs"]
mod menu_fixture;
pub mod overworld;
pub mod replay;
pub mod screen_resources;
pub mod simulation_memory;
pub mod skit;
pub mod title_events;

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
    use menu::script::{Catalog, TitleController};

    #[test]
    fn confirm_requires_a_visible_menu_and_dispatches_supported_entries() -> anyhow::Result<()> {
        let accept = MenuInput {
            reveal: true,
            accept: true,
            ..Default::default()
        };
        let mut title = TitleSession::default();
        let mut controller = TitleController::open(Catalog::stock()?, title, Default::default())?;
        let mut step = |session: &mut TitleSession, input| {
            controller.advance(session, input, Default::default(), None)
        };
        assert_eq!(step(&mut title, accept)?.0, None);
        for _ in 0..32 {
            step(&mut title, MenuInput::default())?;
        }
        assert_eq!(step(&mut title, accept)?.0, Some(TitleAction::NewGame));
        let down = MenuInput {
            down: true,
            ..accept
        };
        assert_eq!(step(&mut title, down)?.0, Some(TitleAction::Load));
        title.sound_test = true;
        assert_eq!(step(&mut title, down)?.0, Some(TitleAction::Customize));
        assert_eq!(step(&mut title, down)?.0, None);
        Ok(())
    }

    #[test]
    fn reveal_and_wrap_visible_entries() -> anyhow::Result<()> {
        let mut title = TitleSession::default();
        let mut controller = TitleController::open(Catalog::stock()?, title, Default::default())?;
        let up = MenuInput {
            reveal: true,
            up: true,
            ..Default::default()
        };
        controller.advance(&mut title, up, Default::default(), None)?;
        assert_eq!(controller.ui().get("menu::title_state::selected", -1), 0);
        for _ in 0..32 {
            controller.advance(&mut title, MenuInput::default(), Default::default(), None)?;
        }
        assert_eq!(controller.ui().get("menu::title_state::opacity", -1), 255);
        controller.advance(&mut title, up, Default::default(), None)?;
        assert_eq!(controller.ui().get("menu::title_state::selected", -1), 2);
        controller.advance(
            &mut title,
            MenuInput {
                down: true,
                ..Default::default()
            },
            Default::default(),
            None,
        )?;
        assert_eq!(controller.ui().get("menu::title_state::selected", -1), 0);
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
