use bevy::{
    prelude::*,
    render::{
        ExtractSchedule, MainWorld, Render, RenderApp, RenderSystems,
        pipelined_rendering::RenderExtractApp, view::window::ExtractedWindow,
    },
    window::PrimaryWindow,
};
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

// The main thread samples input and waits only after dispatch. The render
// thread owns presentation feedback, including batches and clock changes.
#[derive(Resource, Default)]
pub(super) struct Sample {
    start: u64,
    nominal: u64,
    deadline: u64,
    period: u64,
}

impl Sample {
    pub(super) fn begin(&mut self, period: Option<Duration>) -> Option<Duration> {
        self.start = now();
        let nominal = period.map_or(0, |p| p.as_nanos() as u64);
        let same_rate = self.nominal == nominal;
        self.nominal = nominal;
        let late = self.start.saturating_sub(self.deadline);
        (same_rate && late < self.period / 8).then(|| Duration::from_nanos(late))
    }
}

#[derive(Default, Resource)]
struct Planner {
    start: u64,
    nominal: u64,
    first_id: u64,
    since: u64,
    display: u64,
    local_offset: Option<i128>,
    period: u64,
    offset: i32,
    observations: u32,
    late: i32,
    intervals: [u64; 7],
    index: usize,
    backlog: u8,
    drained: u64,
}

impl Planner {
    fn reset(&mut self, first_id: u64) {
        *self = Self {
            start: self.start,
            nominal: self.nominal,
            since: self.start,
            first_id,
            ..default()
        };
    }

    fn lead(&self) -> u64 {
        // Allow one compositor cycle plus rendering time. Steps of 1/32
        // refresh keep phase corrections small even on slower displays.
        self.period * (52 + self.offset) as u64 / 32
    }

    fn present(
        &mut self,
        first_id: u64,
        period: u64,
        reports: &[(u64, u64)],
        stage_local: bool,
        now: u64,
    ) -> u64 {
        // Never carry an absolute timestamp to a different swapchain clock.
        if self.first_id != first_id {
            self.reset(first_id);
        }
        let target = self.target(self.start);
        // Stage-local and host timestamps have independent origins. Anchor
        // the latest report to receipt, keeping the tightest bound so delayed
        // batches cannot push sampling later.
        if stage_local && let Some(&(_, latest)) = reports.last() {
            let offset = i128::from(now) - i128::from(latest);
            self.local_offset = Some(self.local_offset.map_or(offset, |old| old.min(offset)));
        }
        for &(sample, stamp) in reports {
            let display = i128::from(stamp) + self.local_offset.unwrap_or(0);
            if let Ok(display) = display.try_into() {
                self.observe((sample, display), period, now);
            }
        }
        target
    }

    fn observe(&mut self, (sample, display): (u64, u64), mut period: u64, now: u64) {
        if display > now || sample == 0 || sample < self.since {
            return;
        }
        if display <= self.display || sample >= display {
            return;
        }
        let elapsed = display - self.display;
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
            if self.nominal != 0 && (period == 0 || period > self.nominal + self.nominal / 8) {
                period = self.nominal;
            }
        }
        self.display = display;
        if !(1_000_000..=50_000_000).contains(&period) {
            return;
        }
        if self.period.abs_diff(period) > period / 20 || elapsed > period * 8 {
            self.offset = 0;
            self.observations = 0;
            self.late = 0;
            self.backlog = 0;
            self.drained = 0;
        } else if elapsed > period * 3 / 2 {
            // A discarded FIFO image has no timestamp of its own. A gap
            // between completed presents is still evidence of a missed slot.
            self.offset = (self.offset + 2).min(12);
        }
        self.period = period;
        let age = display - sample;
        // Long compositor latency can be permanent. Only try another drain
        // after an on-time frame sampled after the last one.
        if age <= self.lead() + 3 * period / 4 && sample >= self.drained {
            self.backlog = 0;
            self.drained = 0;
        } else if self.drained == 0 {
            self.backlog = self.backlog.saturating_add(1);
        }
        if age > self.lead() + self.period / 4 {
            self.late += 1;
        } else if age + self.period / 4 < self.lead() {
            self.late -= 1;
        }
        self.observations += 1;
        if self.observations >= 32 {
            self.offset = (self.offset + self.late.signum()).clamp(-8, 12);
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
        let host = self.display + intervals * self.period;
        (i128::from(host) - self.local_offset.unwrap_or(0))
            .try_into()
            .unwrap_or(0)
    }

    fn next(&mut self, start: u64, done: u64) -> u64 {
        if !self.active(done) {
            return 0;
        }
        let origin = self.display.saturating_sub(self.lead());
        let index = (start.saturating_sub(origin) + self.period / 2) / self.period;
        let mut next = origin + (index + 1) * self.period;
        // A FIFO can remain a whole frame behind indefinitely after startup
        // or a hitch. Give one queued image a turn, then wait for new reports.
        if self.backlog >= 4 && next > done {
            next += self.period;
            self.drained = next;
            self.backlog = 0;
        }
        if next > done { next } else { 0 }
    }
}

fn extract(mut main: ResMut<MainWorld>, mut plan: ResMut<Planner>) {
    let mut sample = main.resource_mut::<Sample>();
    plan.start = sample.start;
    if plan.start == 0 {
        if plan.since != 0 {
            *plan = default();
        }
        return;
    }
    if sample.nominal != plan.nominal || plan.since == 0 {
        plan.nominal = sample.nominal;
        plan.reset(0);
    }
    sample.deadline = plan.next(sample.start, now());
    sample.period = plan.period;
}

fn request(windows: Query<&ExtractedWindow, With<PrimaryWindow>>, mut plan: ResMut<Planner>) {
    let start = plan.start;
    if start == 0 {
        return;
    }
    let Some(surface) = windows
        .single()
        .ok()
        .and_then(|w| w.swap_chain_texture.as_ref())
    else {
        return;
    };
    // SAFETY: keep the HAL guard alive while using this acquired image.
    let texture = unsafe { surface.texture.as_hal::<wgpu::hal::api::Vulkan>() };
    let Some(data) = texture.as_ref().and_then(|t| t.presentation_timing()) else {
        plan.reset(0);
        return;
    };
    let first = plan.display == 0;
    let target = plan.present(
        data.first_id,
        data.refresh_ns,
        data.presented(),
        data.stage_local,
        now(),
    );
    if first && plan.display != 0 {
        info!(
            "Vulkan presentation feedback received, FIFO targets={}",
            data.can_target
        );
    }
    data.request(start, target);
}

pub(super) fn install(app: &mut App) {
    app.init_resource::<Sample>();
    // With no render thread, FIFO and the portable clock provide pacing.
    let Some(sub) = app.get_sub_app_mut(RenderExtractApp) else {
        return;
    };
    let Some(mut dispatch) = sub.take_extract() else {
        return;
    };
    sub.set_extract(move |main, sub| {
        // Submit the current frame before sleeping for the next input sample.
        dispatch(main, sub);
        let wake = main.resource::<Sample>().deadline;
        if wake != 0 {
            let done = now();
            if wake > done {
                std::thread::sleep(Duration::from_nanos(wake - done));
            }
        }
    });
    app.sub_app_mut(RenderApp)
        .init_resource::<Planner>()
        .add_systems(ExtractSchedule, extract)
        .add_systems(
            Render,
            request
                .after(RenderSystems::PrepareViews)
                .before(RenderSystems::Render),
        );
}

#[cfg(test)]
mod tests {
    use super::*;
    const PERIOD: u64 = 10_000_000;
    const BASE: u64 = 1_000_000_000;

    fn receipt(display: u64) -> (u64, u64) {
        (display - PERIOD * 3 / 2, display)
    }

    #[test]
    fn batched_presentations_stay_on_time_and_targets_never_cross_swapchains() {
        let mut plan = Planner {
            start: BASE - 2 * PERIOD,
            ..default()
        };
        let first = plan.start;
        plan.present(first, PERIOD, &[receipt(BASE)], false, BASE);
        let next = plan.next(BASE, BASE);
        let now = BASE + 2 * PERIOD;
        plan.start = now;
        plan.present(
            first,
            PERIOD,
            &[receipt(BASE + PERIOD), receipt(now)],
            false,
            now,
        );
        let start = plan.next(next + PERIOD, next + PERIOD);
        assert_eq!(start, next + 2 * PERIOD);
        plan.start = start;
        assert!(plan.present(first, PERIOD, &[], false, start) > start);
        assert_eq!(plan.present(0, PERIOD, &[], false, start), 0);
        assert_eq!(plan.next(start, start), 0);
    }

    #[test]
    fn stage_local_epoch_changes_targets_but_never_host_wakes() {
        let run = |epoch| {
            let first = BASE - 2 * PERIOD;
            let mut plan = Planner {
                start: first,
                ..default()
            };
            for n in 0..8 {
                let display = BASE + n * PERIOD;
                let report = (receipt(display).0, epoch + n * PERIOD);
                let delay = (n % 3 + 1) * 1_000_000;
                plan.present(first, PERIOD, &[report], true, display + delay);
            }
            let start = BASE + 8 * PERIOD;
            plan.start = start;
            let target = plan.present(first, PERIOD, &[], true, start);
            assert!(target > epoch + 8 * PERIOD);
            (plan.next(start, start), target - epoch)
        };
        let expected = run(BASE);
        assert!(expected.0 > BASE + 8 * PERIOD);
        assert_eq!(run(BASE + PERIOD / 2), expected);
        assert_eq!(run(PERIOD), expected);
    }

    #[test]
    fn late_wakes_stay_on_grid_but_missed_frames_do_not_catch_up() {
        let mut plan = Planner::default();
        plan.observe(receipt(BASE), PERIOD, BASE);
        let start = plan.next(BASE, BASE);
        let late = start + 300_000;
        assert_eq!(plan.next(late, late + 1_000_000), start + PERIOD);
        assert_eq!(plan.next(late, late + 2 * PERIOD), 0);
        assert_eq!(plan.target(BASE + PERIOD * 10), 0);
    }

    #[test]
    fn feedback_from_an_earlier_session_or_another_clock_is_ignored() {
        let mut plan = Planner {
            since: BASE,
            ..default()
        };
        let display = BASE + PERIOD;
        plan.observe(receipt(display), PERIOD, display);
        plan.observe((BASE + 1, display), PERIOD, display - 1);
        assert_eq!(plan.target(BASE + PERIOD), 0);
    }

    #[test]
    fn missing_refresh_metadata_filters_jitter_and_a_gap_does_not_halve_the_rate() {
        let mut plan = Planner::default();
        for n in [0, 1, 2, 3, 5, 6] {
            let display = BASE + n * PERIOD;
            plan.observe(receipt(display), 0, display);
            assert_eq!(plan.period, if n < 4 { 0 } else { PERIOD });
        }
        let changed = BASE + 8 * PERIOD;
        plan.observe(receipt(changed), PERIOD * 2, changed);
        assert_eq!(plan.period, PERIOD * 2);
    }

    #[test]
    fn measured_cadence_can_correct_a_stale_rate_without_locking_to_slow_frames() {
        for (nominal, interval) in [(2 * PERIOD, PERIOD), (PERIOD, 2 * PERIOD)] {
            let mut plan = Planner {
                nominal,
                ..default()
            };
            for n in 0..12 {
                let time = BASE + n * interval;
                plan.observe(receipt(time), 0, time);
            }
            let start = plan.display + 3 * PERIOD / 8;
            let next = plan.next(start, start);
            assert!(next > start && next <= start + PERIOD);
            assert_eq!(plan.next(next, next), next + PERIOD);
        }
    }

    #[test]
    fn sustained_latency_only_drains_once_until_the_queue_recovers() {
        let mut plan = Planner::default();
        let mut drains = Vec::new();
        for n in 0..52 {
            let display = BASE + n * PERIOD;
            let age = match n {
                40..=43 => 3 * PERIOD / 2,
                44 => 9 * PERIOD / 4,
                _ => 3 * PERIOD,
            };
            plan.observe((display - age, display), PERIOD, display);
            let start = display + 3 * PERIOD / 8;
            if plan.next(start, start) > start + 3 * PERIOD / 2 {
                drains.push(n);
            }
        }
        assert_eq!(drains, [3, 48]);
    }

    #[test]
    fn discarded_fifo_frames_move_sampling_earlier_even_when_shown_frames_are_on_time() {
        let mut plan = Planner::default();
        plan.observe(receipt(BASE), PERIOD, BASE);
        let before = plan.next(BASE, BASE);
        let lead = plan.target(before) - before;
        for n in 1..16 {
            let time = BASE + n * 2 * PERIOD;
            plan.observe(receipt(time), PERIOD, time);
            assert!(plan.target(time) <= time + 2 * PERIOD);
        }
        let start = plan.display;
        let wake = plan.next(start, start);
        assert!(wake > start && wake <= start + PERIOD);
        assert!(plan.target(wake) - wake > lead);
    }

    #[test]
    fn losing_the_intended_sample_advances_the_next_sampling_window() {
        let mut plan = Planner::default();
        for n in 0..32 {
            let display = BASE + n * PERIOD;
            plan.observe((display - PERIOD * 2, display), PERIOD, display);
        }
        let start = plan.display;
        let wake = plan.next(start, start);
        let mut baseline = Planner::default();
        baseline.observe(receipt(start), PERIOD, start);
        assert!(wake > start && wake < baseline.next(start, start));
        assert_eq!(plan.target(wake) % PERIOD, 0);
    }
}
