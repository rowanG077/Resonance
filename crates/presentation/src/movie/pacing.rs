//! Fullscreen movies request the next frame deadline. Input/window events wake
//! Winit immediately; gameplay restores the existing uncapped update policy.
use super::*;
use crate::audio_output::Deadline;
use bevy_winit::{EventLoopProxyWrapper, UpdateMode, WinitSettings, WinitUserEvent};

pub(crate) fn update(
    movie: Res<Playback>,
    boot: Res<crate::boot::Playback>,
    sinks: Query<&AudioSink>,
    proxy: Option<Res<EventLoopProxyWrapper>>,
    mut wake: Local<Option<Deadline>>,
    mut settings: ResMut<WinitSettings>,
) {
    if !movie.active || boot.active() {
        if let Some(wake) = wake.as_ref() {
            wake.schedule(None);
        }
        *settings = WinitSettings::continuous();
        return;
    }
    let Some(proxy) = proxy else {
        // A live offscreen runner has its own continuous schedule, not Winit.
        wake.take();
        *settings = WinitSettings::continuous();
        return;
    };
    let wait = if movie.paused {
        // Gilrs polls on app updates; retain responsive controller input too.
        Duration::from_millis(33)
    } else if let (Some(sink), Some(frame)) = (movie.audio_sink(&sinks), movie.frames.front()) {
        frame
            .timestamp
            .saturating_sub(sink.position())
            .clamp(Duration::from_millis(1), Duration::from_millis(34))
    } else {
        Duration::from_millis(4)
    };
    // Changing Reactive.wait every update forces an immediate redraw in
    // Bevy 0.19. Keep the mode stable and wake its proxy at the actual deadline.
    let wake = wake.get_or_insert_with(|| {
        let proxy = (**proxy).clone();
        Deadline::start("resonance-video-deadline", None, move || {
            let _ = proxy.send_event(WinitUserEvent::WakeUp);
            None
        })
        .expect("could not start video deadline worker")
    });
    wake.schedule(Some(Instant::now() + wait));
    let mode = UpdateMode::reactive(Duration::MAX);
    settings.focused_mode = mode;
    settings.unfocused_mode = mode;
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    #[test]
    fn windowless_playback_does_not_require_an_event_loop_proxy() {
        let mut world = World::new();
        world.init_resource::<Playback>();
        world.init_resource::<crate::boot::Playback>();
        world.init_resource::<WinitSettings>();
        for active in [false, true] {
            world.resource_mut::<Playback>().active = active;
            world.run_system_once(update).unwrap();
            let settings = world.resource::<WinitSettings>();
            assert!(matches!(settings.focused_mode, UpdateMode::Continuous));
            assert!(matches!(settings.unfocused_mode, UpdateMode::Continuous));
        }
    }
}
