//! Smart VSync samples the live clock on the render cadence. The regular
//! VSync and Off modes use Bevy's normal clock.
use bevy::{
    ecs::system::NonSendMarker,
    prelude::*,
    time::{TimeSystems, TimeUpdateStrategy},
    window::PrimaryWindow,
    winit::WINIT_WINDOWS,
};
use resonance_content::menu_data::FramePacing;
use std::time::{Duration, Instant};

#[cfg(any(target_os = "linux", windows))]
mod feedback;

pub(super) fn install(app: &mut App) {
    #[cfg(any(target_os = "linux", windows))]
    feedback::install(app);
    app.add_systems(First, sample.before(TimeSystems));
}

#[derive(Default)]
struct Refresh {
    checked: Option<Instant>,
    period: Option<Duration>,
}

fn sample(
    _: NonSendMarker,
    display: Res<crate::display::InteractiveDisplay>,
    window: Query<Entity, With<PrimaryWindow>>,
    time: Res<Time<Real>>,
    mut clock: ResMut<TimeUpdateStrategy>,
    mut refresh: Local<Refresh>,
    #[cfg(any(target_os = "linux", windows))] adapter: Res<bevy::render::renderer::RenderAdapter>,
    #[cfg(any(target_os = "linux", windows))] mut sample: ResMut<feedback::Sample>,
) {
    if display.frame_pacing != FramePacing::SmartVsync {
        if refresh.checked.take().is_some() {
            #[cfg(any(target_os = "linux", windows))]
            {
                *sample = default();
            }
            *clock = TimeUpdateStrategy::Automatic;
        }
        return;
    }
    // Bevy caches monitor metadata when the output connects. A mode
    // change can update the native refresh rate without a new monitor.
    if refresh
        .checked
        .is_none_or(|t| t.elapsed() >= Duration::from_secs(1))
    {
        refresh.period = WINIT_WINDOWS.with_borrow(|windows| {
            let monitor = windows
                .get_window(window.single().ok()?)?
                .current_monitor()?;
            let rate = monitor.refresh_rate_millihertz()?;
            1_000_000_000_000u64
                .checked_div(rate.into())
                .map(Duration::from_nanos)
        });
        refresh.checked = Some(Instant::now());
    }
    let period = refresh.period;
    #[cfg(any(target_os = "linux", windows))]
    let adjustment = sample.begin(&adapter, period);
    #[cfg(not(any(target_os = "linux", windows)))]
    let adjustment: Option<Duration> = None;
    let now = Instant::now();
    let sample = match adjustment {
        Some(late) => now - late,
        None => refresh_sample(time.last_update(), now, period),
    };
    *clock = TimeUpdateStrategy::ManualInstant(sample);
}

// FIFO already supplies backpressure. Without presentation timestamps, remove
// small late-wake errors from the clock. Never predict a future instant or
// turn a missed refresh into a series of catch-up frames.
fn refresh_sample(previous: Option<Instant>, now: Instant, period: Option<Duration>) -> Instant {
    let (Some(last), Some(period)) = (previous, period) else {
        return now;
    };
    let expected = last + period;
    if expected <= now && now - expected < period / 8 {
        expected
    } else {
        now
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fifo_clock_filters_small_jitter_and_reanchors_after_a_miss() {
        let period = Duration::from_micros(8333);
        let last = Instant::now();
        let wake = |delta| refresh_sample(Some(last), last + delta, Some(period)) - last;
        assert_eq!(wake(period + Duration::from_micros(150)), period);
        assert_eq!(
            wake(period - Duration::from_micros(150)),
            period - Duration::from_micros(150)
        );
        assert_eq!(wake(period * 2), period * 2);
        assert_eq!(
            refresh_sample(Some(last), last + period + Duration::from_micros(150), None),
            last + period + Duration::from_micros(150)
        );
    }
}
