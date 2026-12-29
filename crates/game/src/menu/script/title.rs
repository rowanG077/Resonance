//! The title program receives scene facts and the admitted buttons. Only a
//! successful tick can hand its requested destination to the scene owner.
use super::*;
use crate::{MenuInput, TitleAction, TitleSession};

#[derive(Clone)]
pub(super) struct State {
    session: TitleSession,
    input: Option<MenuInput>,
    destination: Option<TitleAction>,
}

const SCREEN: &str = "menus/title";

#[derive(Clone)]
pub struct TitleController {
    catalog: Arc<Catalog>,
    task: External,
}

impl TitleController {
    pub fn open(catalog: Arc<Catalog>, session: TitleSession, ui: UiState) -> anyhow::Result<Self> {
        let task = External::prepare(catalog.clone(), SCREEN, ui, None, |menu| {
            menu.scripts.title = Some(State {
                session,
                input: None,
                destination: None,
            });
        })?;
        Ok(Self { catalog, task })
    }

    pub fn frame(&self) -> Option<&Frame> {
        self.task.frame()
    }

    pub fn ui(&self) -> &UiState {
        self.task.ui()
    }

    pub fn merge_retained(&mut self, ui: &UiState) {
        self.task.ui_mut().merge_retained(ui);
    }

    /// A returned selector has no parent. Re-enter with neutral input, keeping
    /// the scene clock and any authored state shared across program instances.
    pub fn restart(&mut self, session: TitleSession) -> anyhow::Result<()> {
        *self = Self::open(self.catalog.clone(), session, self.ui().clone())?;
        Ok(())
    }

    pub fn advance(
        &mut self,
        session: &mut TitleSession,
        input: MenuInput,
        sample: FieldInput,
        action: Input,
    ) -> anyhow::Result<(Option<TitleAction>, Option<i16>)> {
        let next = TitleSession {
            tick: session.tick.wrapping_add(1),
            ..*session
        };
        self.task.0.scripts.title = Some(State {
            session: next,
            input: Some(input),
            destination: None,
        });
        let step = self.task.advance_action(sample, action)?;
        let request = self
            .task
            .0
            .scripts
            .title
            .take()
            .context("missing title sample")?
            .destination;
        if step.closed {
            self.restart(next)?;
        }
        *session = next;
        Ok((request, step.cue))
    }
}

const SAMPLE: Type = record! {
    "game::title::Sample",
    tick, has_saves: Bool, sound_test: Bool, replay: Bool, reveal_requested: Bool,
    reveal: Bool, up: Bool, down: Bool, accept: Bool,
};

const DESTINATION: Type = variants! {
    "game::title::Destination",
    NewGame = 1, Load = 2, Customize = 3,
};

impl Host<'_> {
    fn title_sample(&mut self) -> Result<&mut State, String> {
        if self.key.as_str() != SCREEN || !self.root {
            return Err("only the title selector can read the title sample".into());
        }
        self.menu
            .scripts
            .title
            .as_mut()
            .ok_or_else(|| "no title update in progress".into())
    }
}

menu_api! {
    title::sample() -> SAMPLE => |h, _| {
        let s = h.title_sample()?;
        let input = s.input.unwrap_or_default();
        Ok(NativeResult::Values(vec![
            s.session.tick.min(i32::MAX as u32) as i32,
            s.session.has_saves.into(),
            s.session.sound_test.into(),
            s.session.replay.into(),
            s.session.reveal_requested.into(),
            input.reveal.into(),
            input.up.into(),
            input.down.into(),
            input.accept.into(),
        ]))
    };
    title::launch(destination: DESTINATION) => |h, a| {
        h.require_writable()?;
        let s = h.title_sample()?;
        if s.input.is_none() {
            return Err("cannot launch from the opening title layout".into());
        }
        if s.destination.is_some() {
            return Err("only one title launch is allowed per tick".into());
        }
        s.destination = Some(match a[0] {
            1 => TitleAction::NewGame,
            2 => TitleAction::Load,
            3 => TitleAction::Customize,
            _ => return Err("unknown title destination".into()),
        });
        Ok(DONE)
    };
}
