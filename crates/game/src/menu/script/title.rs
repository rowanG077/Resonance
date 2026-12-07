//! The title program receives scene facts and the admitted buttons. Only a
//! successful tick can hand its requested destination to the scene owner.
use super::*;
use crate::{MenuInput, TitleAction, TitleSession};

pub(crate) struct State {
    session: TitleSession,
    input: Option<MenuInput>,
    destination: Option<TitleAction>,
}

impl Tick<'_> {
    fn title(session: TitleSession, input: Option<MenuInput>) -> Self {
        let mut tick = Self::default();
        tick.effects.title = Some(State {
            session,
            input,
            destination: None,
        });
        tick
    }
}

const SCREEN: &str = "menus/title";

impl External {
    pub fn open_title(
        catalog: Arc<Catalog>,
        session: TitleSession,
        ui: UiState,
    ) -> anyhow::Result<Self> {
        Self::prepare(catalog, SCREEN, ui, Tick::title(session, None), |_| {})
    }

    /// A returned selector has no parent. Re-enter with neutral input, keeping
    /// the scene clock and any authored state shared across program instances.
    pub fn restart(&mut self, session: TitleSession) -> anyhow::Result<()> {
        *self = Self::open_title(
            self.0.scripts.catalog()?.clone(),
            session,
            self.ui().clone(),
        )?;
        Ok(())
    }

    pub fn advance_title(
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
        let tick = Tick::title(next, Some(input));
        let result = self.0.external(sample, Some(action), tick)?;
        let cue = result.raw_cue();
        let state = result.title.context("missing title sample")?;
        if result.closed {
            self.restart(next)?;
        }
        *session = next;
        Ok((state.destination, cue))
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
        self.effects
            .title
            .as_mut()
            .ok_or_else(|| "no title update in progress".into())
    }
}

menu_api! {
    title::sample() => |s = title_sample()| {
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
    title::launch(destination: DESTINATION) => |h = writable()| {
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
