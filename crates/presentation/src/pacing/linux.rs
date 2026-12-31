use super::PacingProbe;
use bevy::{
    prelude::*,
    render::{
        Extract, ExtractSchedule, Render, RenderApp, RenderSystems,
        pipelined_rendering::RenderExtractApp, view::window::ExtractedWindow,
    },
    window::PrimaryWindow,
};
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn now() -> u64 {
    let mut time = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: time is a writable timespec.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut time) };
    time.tv_sec as u64 * 1_000_000_000 + time.tv_nsec as u64
}

#[derive(Resource, Default, Clone, Copy)]
struct Frame {
    start: u64,
    target: u64,
}

#[derive(Resource, Default, Clone)]
struct Feedback(Arc<Mutex<Option<Receipt>>>);

#[derive(Clone, Copy)]
struct Receipt {
    sample: u64,
    display: u64,
    period: u64,
}

#[derive(Default, Resource)]
pub(super) struct Planner {
    mode: Option<PacingProbe>,
    frame: Frame,
    since: u64,
    display: u64,
    period: u64,
    // Move the sampling phase earlier when the intended update regularly loses
    // to its predecessor. Two samples per refresh leave a half-cycle window.
    offset: i32,
    observations: u32,
    late: i32,
    deadline: u64,
    nominal: u64,
    intervals: [u64; 7],
    index: usize,
    backlog: u8,
    drained: u64,
}

impl Planner {
    pub(super) fn begin(
        &mut self,
        mode: PacingProbe,
        period: Option<Duration>,
    ) -> Option<Duration> {
        let start = now();
        let nominal = period.map_or(0, |p| p.as_nanos() as u64);
        if self.mode != Some(mode) || self.nominal != nominal {
            *self = Self {
                mode: Some(mode),
                since: start,
                nominal,
                ..default()
            };
        }
        let target = if mode == PacingProbe::Timed {
            self.target(start)
        } else {
            0
        };
        self.frame = Frame { start, target };
        if !self.active(start) {
            return None;
        }
        let overshoot = start.saturating_sub(self.deadline);
        Some(if overshoot < self.period / 8 {
            Duration::from_nanos(overshoot)
        } else {
            Duration::ZERO
        })
    }

    fn lead(&self) -> u64 {
        // Allow one compositor cycle plus rendering time. Steps of 1/32
        // refresh keep phase corrections small even on slower displays.
        self.period * (52 + self.offset) as u64 / 32
    }

    fn observe(&mut self, mode: PacingProbe, r: Receipt, now: u64) {
        // Stage-local timestamps on Mesa/Wayland may use the host monotonic
        // epoch. Never schedule a target if the event falls outside its lifetime.
        if r.display > now || r.sample == 0 || r.sample < self.since {
            return;
        }
        if r.display <= self.display || r.sample >= r.display {
            return;
        }
        let elapsed = r.display - self.display;
        let mut period = r.period;
        if period == 0 && (1_000_000..=50_000_000).contains(&elapsed) {
            // Some window systems only supply timestamps. A median rejects
            // both skipped refreshes and bunched feedback during a stall.
            let expected = if self.nominal != 0 {
                self.nominal
            } else {
                self.period
            };
            if expected == 0 || elapsed <= expected + expected / 4 {
                self.intervals[self.index] = elapsed;
                self.index = (self.index + 1) % self.intervals.len();
            }
            let mut sorted = self.intervals;
            sorted.sort_unstable();
            period = sorted[sorted.len() / 2];
            if self.nominal != 0 && period.abs_diff(self.nominal) > self.nominal / 8 {
                period = self.nominal;
            }
        }
        self.display = r.display;
        if !(1_000_000..=50_000_000).contains(&period) {
            return;
        }
        let timed = mode == PacingProbe::Timed;
        let limit = if timed { 12 } else { 3 };
        if self.period.abs_diff(period) > period / 20 || elapsed > period * 8 {
            self.offset = 0;
            self.observations = 0;
            self.late = 0;
            self.backlog = 0;
        } else if timed && elapsed > period * 3 / 2 {
            // A discarded FIFO image has no timestamp of its own. A gap
            // between completed presents is still evidence of a missed slot.
            self.offset = (self.offset + 2).min(limit);
        }
        self.period = period;
        let age = r.display - r.sample;
        if r.sample >= self.drained {
            self.backlog = if age > self.lead() + 3 * period / 4 {
                self.backlog.saturating_add(1)
            } else {
                0
            };
        }
        if age > self.lead() + self.period / 4 {
            self.late += 1;
        } else if age + self.period / 4 < self.lead() {
            self.late -= 1;
        }
        self.observations += 1;
        if self.observations >= 32 {
            self.offset = (self.offset + self.late.signum()).clamp(-8, limit);
            self.late = 0;
            self.observations = 0;
        }
    }

    fn active(&self, time: u64) -> bool {
        self.period != 0 && time >= self.display && time - self.display < self.period * 8
    }

    fn target(&self, start: u64) -> u64 {
        if !self.active(start) {
            return 0;
        }
        let intervals = (start - self.display + self.lead() + self.period / 2) / self.period;
        self.display + intervals * self.period
    }

    fn next(&mut self, mode: PacingProbe, start: u64, done: u64) -> u64 {
        if !self.active(done) {
            self.deadline = 0;
            return 0;
        }
        let step = match mode {
            PacingProbe::Adaptive => self.period / 2,
            PacingProbe::Timed => self.period,
        };
        let origin = self.display.saturating_sub(self.lead());
        let index = (start.saturating_sub(origin) + step / 2) / step;
        let mut next = origin + (index + 1) * step;
        // A FIFO can remain a whole frame behind indefinitely after startup
        // or a hitch. Give one queued image a turn, then wait for new reports.
        if mode == PacingProbe::Timed && self.backlog >= 4 && next > done {
            next += step;
            self.drained = next;
            self.backlog = 0;
        }
        self.deadline = if next > done { next } else { 0 };
        self.deadline
    }
}

fn extract(mut frame: ResMut<Frame>, plan: Extract<Res<Planner>>) {
    *frame = plan.frame;
}

fn request(
    windows: Query<&ExtractedWindow, With<PrimaryWindow>>,
    frame: Res<Frame>,
    feedback: Res<Feedback>,
    mut enabled: Local<Option<bool>>,
    mut active: Local<bool>,
) {
    if frame.start == 0 {
        *active = false;
        return;
    }
    let Some(surface) = windows
        .single()
        .ok()
        .and_then(|w| w.swap_chain_texture.as_ref())
    else {
        return;
    };
    // SAFETY: hold the guard for the entire read. The HAL owns both the
    // swapchain and queue. Only the request on this acquired image is changed.
    let texture = unsafe { surface.texture.as_hal::<wgpu::hal::api::Vulkan>() };
    let timing = texture.as_ref().and_then(|t| t.presentation_timing());
    if *enabled != Some(timing.is_some()) {
        *enabled = Some(timing.is_some());
        *active = false;
        match timing {
            Some(data) => info!(
                "Vulkan presentation feedback enabled, FIFO targets={}",
                data.can_target
            ),
            None => {
                warn!("Vulkan presentation timing unavailable, using ordinary window presentation")
            }
        }
    }
    let Some(data) = timing else { return };
    data.request(frame.start, frame.target);
    if let Some((sample, display)) = data.presented {
        if !*active {
            info!(
                "Vulkan presentation feedback received, reported refresh={} ns",
                data.refresh_ns
            );
            *active = true;
        }
        *feedback.0.lock().unwrap() = Some(Receipt {
            sample,
            display,
            period: data.refresh_ns,
        });
    }
}

pub(super) fn install(app: &mut App) {
    let feedback = Feedback::default();
    app.init_resource::<Planner>();
    app.sub_app_mut(RenderApp)
        .insert_resource(feedback.clone())
        .init_resource::<Frame>()
        .add_systems(ExtractSchedule, extract)
        .add_systems(
            Render,
            request
                .after(RenderSystems::PrepareViews)
                .before(RenderSystems::Render),
        );
    // Dispatch to the render thread before waiting. Sleeping in Update would
    // delay submission of the frame we just sampled.
    // A non-pipelined renderer still gets FIFO and the portable clock.
    let Some(sub) = app.get_sub_app_mut(RenderExtractApp) else {
        return;
    };
    let mut dispatch = sub.take_extract().unwrap();
    sub.set_extract(move |main, sub| {
        dispatch(main, sub);
        let mut plan = main.resource_mut::<Planner>();
        let Some(mode) = plan.mode else {
            return;
        };
        let start = plan.frame.start;
        let done = now();
        if let Some(r) = feedback.0.lock().unwrap().take() {
            plan.observe(mode, r, done);
        }
        let wake = plan.next(mode, start, done);
        if wake > done {
            std::thread::sleep(Duration::from_nanos(wake - done));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    const PERIOD: u64 = 10_000_000;
    const BASE: u64 = 1_000_000_000;

    fn receipt(display: u64, period: u64) -> Receipt {
        Receipt {
            sample: display - PERIOD * 3 / 2,
            display,
            period,
        }
    }

    #[test]
    fn both_cadences_stay_on_grid_through_late_wakes_and_do_not_catch_up_after_a_stall() {
        for (mode, step) in [
            (PacingProbe::Adaptive, PERIOD / 2),
            (PacingProbe::Timed, PERIOD),
        ] {
            let mut plan = Planner::default();
            assert_eq!(plan.next(mode, BASE, BASE), 0);
            plan.observe(mode, receipt(BASE, PERIOD), BASE);
            let start = plan.next(mode, BASE, BASE);
            let late = start + 300_000;
            assert_eq!(plan.next(mode, late, late + 1_000_000), start + step);
            assert_eq!(plan.next(mode, late, late + 2 * PERIOD), 0);
            assert_eq!(plan.target(BASE + PERIOD * 10), 0);
        }
    }

    #[test]
    fn changing_modes_drops_in_flight_feedback_from_the_previous_mode() {
        let mut plan = Planner::default();
        plan.begin(PacingProbe::Adaptive, None);
        let sample = plan.frame.start;
        plan.observe(
            PacingProbe::Adaptive,
            Receipt {
                sample,
                display: sample + PERIOD,
                period: PERIOD,
            },
            sample + PERIOD,
        );
        assert!(plan.active(sample + PERIOD));
        plan.begin(PacingProbe::Timed, None);
        assert_eq!(plan.frame.target, 0);
        plan.observe(
            PacingProbe::Timed,
            Receipt {
                sample: plan.since - 1,
                display: plan.since + PERIOD,
                period: PERIOD,
            },
            plan.since + PERIOD,
        );
        assert_eq!(plan.period, 0);
    }

    #[test]
    fn missing_refresh_metadata_filters_jitter_and_a_gap_does_not_halve_the_rate() {
        let mut plan = Planner::default();
        for n in [0, 1, 2, 3, 5, 6] {
            let display = BASE + n * PERIOD;
            plan.observe(PacingProbe::Adaptive, receipt(display, 0), display);
            assert_eq!(plan.period, if n < 4 { 0 } else { PERIOD });
        }
        let changed = BASE + 8 * PERIOD;
        plan.observe(PacingProbe::Adaptive, receipt(changed, PERIOD * 2), changed);
        assert_eq!(plan.period, PERIOD * 2);
    }

    #[test]
    fn slow_frames_cannot_lock_the_scheduler_to_half_the_monitor_rate() {
        let mut plan = Planner {
            nominal: PERIOD,
            ..default()
        };
        for n in 0..12 {
            let time = BASE + n * 2 * PERIOD;
            plan.observe(PacingProbe::Adaptive, receipt(time, 0), time);
        }
        let start = plan.display;
        let next = plan.next(PacingProbe::Adaptive, start, start);
        assert!(next > start && next < start + PERIOD);
        assert_eq!(
            plan.next(PacingProbe::Adaptive, next, next),
            next + PERIOD / 2
        );
    }

    #[test]
    fn fifo_drains_a_sustained_backlog_once_and_ignores_pre_drain_reports() {
        let mut plan = Planner::default();
        for n in 0..9 {
            let display = BASE + n * PERIOD;
            let sample = display - 3 * PERIOD;
            plan.observe(
                PacingProbe::Timed,
                Receipt {
                    sample,
                    display,
                    period: PERIOD,
                },
                display,
            );
            let start = display + 3 * PERIOD / 8;
            let next = plan.next(PacingProbe::Timed, start, start);
            assert_eq!(next - start, if n == 3 { 2 * PERIOD } else { PERIOD });
        }
    }

    #[test]
    fn discarded_fifo_frames_move_sampling_earlier_even_when_shown_frames_are_on_time() {
        let mut plan = Planner::default();
        plan.observe(PacingProbe::Timed, receipt(BASE, PERIOD), BASE);
        let before = plan.next(PacingProbe::Timed, BASE, BASE);
        let lead = plan.target(before) - before;
        for n in 1..16 {
            let time = BASE + n * 2 * PERIOD;
            plan.observe(PacingProbe::Timed, receipt(time, PERIOD), time);
            assert!(plan.target(time) <= time + 2 * PERIOD);
        }
        let start = plan.display;
        let wake = plan.next(PacingProbe::Timed, start, start);
        assert!(wake > start && wake <= start + PERIOD);
        assert!(plan.target(wake) - wake > lead);
    }

    #[test]
    fn unrelated_clock_domains_cannot_create_a_future_wait() {
        let mut plan = Planner::default();
        let r = receipt(BASE, PERIOD);
        plan.observe(PacingProbe::Adaptive, r, BASE - 1);
        plan.observe(
            PacingProbe::Adaptive,
            Receipt {
                sample: BASE + 1,
                ..r
            },
            BASE,
        );
        assert_eq!(plan.target(BASE), 0);
    }

    #[test]
    fn losing_the_intended_sample_advances_the_next_sampling_window() {
        let mut plan = Planner::default();
        for n in 0..32 {
            let display = BASE + n * PERIOD;
            plan.observe(
                PacingProbe::Adaptive,
                Receipt {
                    sample: display - PERIOD * 2,
                    display,
                    period: PERIOD,
                },
                display,
            );
        }
        let start = plan.display;
        let wake = plan.next(PacingProbe::Adaptive, start, start);
        let mut baseline = Planner::default();
        baseline.observe(PacingProbe::Adaptive, receipt(start, PERIOD), start);
        assert!(wake > start && wake < baseline.next(PacingProbe::Adaptive, start, start));
        assert_eq!(plan.target(wake) % PERIOD, 0);
    }
}
