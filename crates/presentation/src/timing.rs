//! Asset preparation does not consume scene or presentation time.
use super::*;

#[cfg(test)]
mod tests;

/// The title has its own scene and media. Interactive players can use it
/// while gameplay warms up. Replays and captures keep a fixed starting point.
#[derive(Resource, Default)]
pub(super) struct Ready(pub bool);

pub(super) fn prepare(
    mut ready: ResMut<Ready>,
    startup: crate::loading::startup::Status,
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
    ready.0 = (startup.ready() || interactive.is_some() && request.is_none())
        && field.ready
        && boot.ready(&server)
        && renderer.0.load(Ordering::Acquire)
        && art
            .images
            .iter()
            .all(|image| server.is_loaded_with_dependencies(image.handle.id()));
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
    loading: Option<Res<'w, super::loading::Pending>>,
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
        self.request.is_none()
            && self.loading.is_none()
            && (battle
                || session.is_none()
                || self
                    .resident
                    .as_ref()
                    .is_none_or(|r| r.active.load(Ordering::Acquire)))
            && session
                .is_none_or(|s| !s.events().battle_pending() || self.game_over.is_some() || battle)
            && session.is_none_or(|s| s.events().world.field_transition.is_none())
            && (session.is_some() || self.ready.0)
            && (self.boot.active() || !self.movie.active || self.movie.is_presenting())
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
            session.advance_play_time();
        }
    }
}
