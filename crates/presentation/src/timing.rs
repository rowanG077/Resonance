//! Asset preparation does not consume scene or presentation time.
use super::*;

#[cfg(test)]
pub(crate) mod tests;

/// Fixed simulation order, shared by live input and replay. A tick charges the
/// scene that accepted it, before travel can request a transition. A menu
/// opened by a scene starts reading input on the next tick.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Tick {
    Clock,
    Menu,
    Defeat,
    Screen,
    Title,
    Credits,
    Travel,
    Field,
    Movie,
    Battle,
}

pub(super) fn order(app: &mut App) {
    app.configure_sets(
        FixedUpdate,
        (
            Tick::Clock,
            Tick::Menu,
            Tick::Defeat,
            Tick::Screen,
            Tick::Title,
            Tick::Credits,
            Tick::Travel,
            Tick::Field,
            Tick::Movie,
            Tick::Battle,
        )
            .chain(),
    );
}

/// The title has its own scene and media. Interactive players can use it
/// while gameplay warms up. Replays and captures keep a fixed starting point.
#[derive(Resource, Default)]
pub(super) struct Ready(pub bool);

pub(super) fn prepare(
    mut ready: ResMut<Ready>,
    startup: Option<Res<crate::loading::startup::Startup>>,
    field: Res<FieldAssets>,
    renderer: Res<RenderReady>,
    art: Res<Art>,
    server: Res<AssetServer>,
    boot: Res<boot::Playback>,
    (interactive, request): (
        Option<Res<display::InteractiveDisplay>>,
        Option<Res<new_game::Request>>,
    ),
) {
    if ready.0 {
        return;
    }
    ready.0 = (startup.is_none() || interactive.is_some() && request.is_none())
        && field.ready
        && boot.ready(&server)
        && renderer.0.load(Ordering::Acquire)
        && art
            .images
            .iter()
            .all(|image| server.is_loaded_with_dependencies(image.id()));
    if ready.0 {
        info!("Title scene and startup media ready");
    }
}

#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct ClockGate<'w> {
    ready: Res<'w, Ready>,
    movie: Res<'w, movie::Playback>,
    boot: Res<'w, boot::Playback>,
    request: Option<Res<'w, new_game::Request>>,
    resident: Option<Res<'w, super::loading::Resident>>,
    battle: Option<Res<'w, super::battle::Owner>>,
    shatter: Option<Res<'w, super::battle::Shatter>>,
    game_over: Option<Res<'w, super::game_over::Active>>,
}

impl ClockGate<'_> {
    fn shattering(&self) -> bool {
        self.shatter
            .as_ref()
            .is_some_and(|shatter| shatter.advancing_to_reveal())
    }

    pub(crate) fn running(&self, session: Option<&super::new_game::Session>) -> bool {
        let battle = self
            .battle
            .as_ref()
            .is_some_and(|battle| battle.presenting())
            || self.shattering();
        let media_running = if self.movie.active {
            self.boot.active() || self.movie.is_presenting()
        } else {
            battle || session.is_none_or(|s| s.requested_movie().is_none())
        };
        self.request.as_ref().is_none_or(|r| !r.starting())
            && (battle
                || session.is_none()
                || self
                    .resident
                    .as_ref()
                    .is_none_or(|r| r.active.load(Ordering::Acquire)))
            && session
                .is_none_or(|s| !s.events.battle_pending() || self.game_over.is_some() || battle)
            && session.is_none_or(|s| s.events.world.field_transition.is_none())
            && (session.is_some() || self.ready.0)
            && media_running
    }
}

pub(super) fn advance_clock(
    mut clock: ResMut<Clock>,
    gate: ClockGate,
    mut session: Option<ResMut<super::new_game::Session>>,
) {
    // Presentation age continues across movies and title entries;
    // pure loading waits do not advance it.
    if gate.running(session.as_deref()) {
        clock.0.advance();
        if (gate.movie.active || gate.shattering())
            && let Some(session) = &mut session
        {
            session.play_time.advance();
        }
    }
}
