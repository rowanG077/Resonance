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
        let state = self
            .task
            .0
            .scripts
            .title
            .take()
            .context("missing title sample")?;
        if step.closed {
            self.restart(next)?;
        }
        *session = next;
        Ok((state.destination, step.cue))
    }
}

const DESTINATION: Type = variants! {
    "game::title::Destination",
    NewGame = 1, Load = 2, Customize = 3,
};

impl Host<'_> {
    fn title_sample(&mut self) -> Reply<&mut State> {
        reject!(
            self.key.as_str() != SCREEN || !self.root,
            "only the title selector can read the title sample"
        );
        self.menu
            .scripts
            .title
            .as_mut()
            .ok_or_else(|| "no title update in progress".into())
    }
}

menu_api! {
    title::sample() => |h| {
        let s = h.title_sample()?;
        let input = s.input.unwrap_or_default();
    } -> Sample {
        tick = s.session.tick.min(i32::MAX as u32) as i32,
        has_saves: Bool = s.session.has_saves,
        sound_test: Bool = s.session.sound_test,
        replay: Bool = s.session.replay,
        reveal_requested: Bool = s.session.reveal_requested,
        reveal: Bool = input.reveal,
        up: Bool = input.up, down: Bool = input.down,
        accept: Bool = input.accept,
    };
    title::launch(destination: DESTINATION) => |h| {
        h.require_writable()?;
        let s = h.title_sample()?;
        reject!(s.input.is_none(), "cannot launch from the opening title layout");
        reject!(s.destination.is_some(), "only one title launch is allowed per tick");
        s.destination = Some(match destination {
            1 => TitleAction::NewGame,
            2 => TitleAction::Load,
            3 => TitleAction::Customize,
            _ => return Err("unknown title destination".into()),
        });
    };
}
