//! Smart VSync samples the live clock on the render cadence. The regular
//! VSync and Off modes use Bevy's normal clock.
use bevy::{
    ecs::system::NonSendMarker,
    prelude::*,
    time::{TimeSystems, TimeUpdateStrategy},
    window::{Monitor, OnMonitor, PrimaryWindow, VideoModeSelection, WindowMode},
};
use resonance_content::menu_data::FramePacing;
use std::time::{Duration, Instant};

#[cfg(target_os = "linux")]
mod linux;

// Only for the developer's two comparison runs.
#[derive(Resource, Clone, Copy, PartialEq, Eq, Debug)]
pub enum PacingProbe {
    Adaptive,
    Timed,
}

impl std::str::FromStr for PacingProbe {
    type Err = &'static str;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "adaptive" => Ok(Self::Adaptive),
            "timed" => Ok(Self::Timed),
            _ => Err("expected adaptive or timed"),
        }
    }
}

pub(super) fn install(app: &mut App) {
    #[cfg(target_os = "linux")]
    linux::install(app);
    app.add_systems(First, sample.before(TimeSystems));
}

fn sample(
    _: NonSendMarker,
    display: Res<crate::display::InteractiveDisplay>,
    windows: Query<(&Window, Option<&OnMonitor>), With<PrimaryWindow>>,
    monitors: Query<&Monitor>,
    time: Res<Time<Real>>,
    mut clock: ResMut<TimeUpdateStrategy>,
    mut active: Local<bool>,
    #[cfg(target_os = "linux")] probe: Option<Res<PacingProbe>>,
    #[cfg(target_os = "linux")] mut planner: ResMut<linux::Planner>,
) {
    let smart = display.frame_pacing == FramePacing::SmartVsync;
    #[cfg(target_os = "linux")]
    let mode = if smart {
        Some(PacingProbe::Timed)
    } else {
        probe.as_deref().copied().filter(|probe| {
            *probe == PacingProbe::Adaptive && display.frame_pacing == FramePacing::Off
        })
    };
    #[cfg(target_os = "linux")]
    let enabled = mode.is_some();
    #[cfg(not(target_os = "linux"))]
    let enabled = smart;
    if !enabled {
        if *active {
            #[cfg(target_os = "linux")]
            {
                *planner = default();
            }
            *clock = TimeUpdateStrategy::Automatic;
            *active = false;
        }
        return;
    }
    let period = windows.single().ok().and_then(|(window, output)| {
        let rate = match window.mode {
            WindowMode::Fullscreen(_, VideoModeSelection::Specific(video)) => {
                video.refresh_rate_millihertz
            }
            _ => {
                output
                    .and_then(|m| monitors.get(m.0).ok())
                    .or_else(|| monitors.single().ok())?
                    .refresh_rate_millihertz?
            }
        };
        1_000_000_000_000u64
            .checked_div(rate.into())
            .map(Duration::from_nanos)
    });
    #[cfg(target_os = "linux")]
    let adjustment = planner.begin(mode.unwrap(), period);
    #[cfg(not(target_os = "linux"))]
    let adjustment: Option<Duration> = None;
    let now = Instant::now();
    let sample = match adjustment {
        Some(late) => now - late,
        None => refresh_sample(time.last_update(), now, period),
    };
    *clock = TimeUpdateStrategy::ManualInstant(sample);
    *active = true;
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
            refresh_sample(Some(last), last + period, None),
            last + period
        );
    }
}
