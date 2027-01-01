//! A tiny bitmap panel keeps diagnostics independent of cooked fonts and UI crates.
use super::Monitor;
use crate::{debug_font::Bitmap, native::Panel};
use bevy::{image::ImageSampler, prelude::*, window::PrimaryWindow};
use std::time::{Duration, Instant};

const WIDTH: usize = 368;
const HEIGHT: usize = 244;

/// Keep the bitmap alive for as long as its native panel exists.
#[derive(Component)]
pub(super) struct Artwork {
    image: Handle<Image>,
    last_draw: Option<Instant>,
}

/// The panel's numbers change slowly; redrawing them more often only costs
/// texture uploads.
const REDRAW: Duration = Duration::from_secs(1);

pub(super) fn setup(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    monitor: Res<Monitor>,
) {
    let mut image = pixels(&monitor, Default::default());
    image.sampler = ImageSampler::nearest();
    let image = images.add(image);
    let panel = Panel {
        image: image.id(),
        rect: [0.; 4],
    };
    commands.spawn((
        panel,
        Artwork {
            image,
            last_draw: None,
        },
    ));
}

pub(super) fn update(
    monitor: Res<Monitor>,
    testing: Option<Res<crate::testing::Controls>>,
    window: Option<Single<&Window, With<PrimaryWindow>>>,
    panel: Single<(&mut Panel, &mut Artwork)>,
    mut images: ResMut<Assets<Image>>,
) {
    let (mut native, mut art) = panel.into_inner();
    if !monitor.shown {
        art.last_draw = None;
        if native.rect != [0.; 4] {
            native.rect = [0.; 4];
        }
        return;
    }
    if let Some(window) = window {
        let scale = ((window.width() - 16.) / WIDTH as f32)
            .min((window.height() - 16.) / HEIGHT as f32)
            .clamp(0.1, 1.);
        // The top-left corner, 8 logical pixels in.
        let physical = window.scale_factor();
        let rect = [
            8. * physical,
            8. * physical,
            WIDTH as f32 * scale * physical,
            HEIGHT as f32 * scale * physical,
        ];
        if native.rect != rect {
            native.rect = rect;
        }
    }
    let now = Instant::now();
    if !testing.as_ref().is_some_and(|t| t.is_changed())
        && art
            .last_draw
            .is_some_and(|last| now.duration_since(last) < REDRAW)
    {
        return;
    }
    art.last_draw = Some(now);
    if let Some(mut image) = images.get_mut(&art.image) {
        image.data = pixels(
            &monitor,
            testing.as_ref().map_or(Default::default(), |t| t.speed),
        )
        .data;
    }
}

fn pixels(monitor: &Monitor, speed: resonance_audio::playback::Speed) -> Image {
    let mut bitmap = Bitmap::<WIDTH, HEIGHT>::new([12, 17, 25, 235]);
    // Paint each row directly. Only the formatted text of the current
    // sample needs to live through the draw.
    let mut y = 8;
    let mut row = |text: &str| {
        bitmap.text([10, y], text, [220, 236, 249, 255], 2, 12);
        y += 18;
    };
    row("PERFORMANCE");
    let history = &monitor.history;
    if let Some(s) = history.summary() {
        let current = history.0.back().unwrap();
        let recent = history.recent_fps().unwrap_or(0.);
        let warmup = if s.tail_warmed_up { "" } else { "WARMUP" };
        row(&format!("FPS {recent:5.1}   AVG {:5.1}", s.fps));
        row(&format!(
            "FRAME {:5.2}  APP {:5.2} MS",
            current.frame_ms, current.app_ms
        ));
        row(&format!("P50 {:5.2}   P95 {:5.2} MS", s.p50_ms, s.p95_ms));
        row(&format!("P99 {:5.2} P99.9 {:5.2} MS", s.p99_ms, s.p99_9_ms));
        row(&format!(
            "1% LOW {:5.1}   0.1% {:5.1}",
            s.low_1_percent_fps, s.low_0_1_percent_fps
        ));
        row(&format!(
            "MAX {:5.1} MS  >50MS {}",
            s.max_frame_ms, s.frames_over_50_ms
        ));
        row(&format!(
            "{:.1}S  N {}  {warmup}",
            s.window_seconds, s.samples
        ));
    } else {
        row("SAMPLING...");
    }
    let notice = if monitor
        .notice_until
        .is_some_and(|until| Instant::now() < until)
    {
        monitor.notice
    } else if monitor.file.is_some() {
        "RECORDING - GRAPH TOP 50 MS"
    } else {
        "FRAME MS - GRAPH TOP 50 MS"
    };
    let game = format!("GAME {}  F10 SLOW MOTION", speed.label());
    bitmap.text([10, 154], &game, [255, 199, 101, 255], 2, 12);
    bitmap.text([10, 172], notice, [99, 215, 201, 255], 2, 12);
    let top = 192;
    let bottom = HEIGHT - 9;
    let height = bottom - top;
    for threshold in [1000. / 60., 1000. / 30.] {
        let y = bottom - (threshold / 50. * height as f64) as usize;
        for x in 10..WIDTH - 10 {
            bitmap.put(x, y, [64, 76, 91, 255]);
        }
    }
    for (index, sample) in monitor.history.0.iter().rev().take(WIDTH - 20).enumerate() {
        let x = WIDTH - 11 - index;
        let h = (sample.frame_ms.min(50.) / 50. * height as f64) as usize;
        let color = if sample.frame_ms > 50. {
            [255, 99, 109, 255]
        } else if sample.frame_ms > 1000. / 30. {
            [255, 199, 101, 255]
        } else {
            [82, 201, 184, 255]
        };
        for y in bottom - h..=bottom {
            bitmap.put(x, y, color);
        }
    }
    bitmap.image(default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::performance::{PerformanceOptions, install, stats::Sample};
    use crate::test_support::TestApp;

    #[test]
    fn panel_can_render_before_samples_and_with_long_frame_times() {
        let mut app = App::new();
        install(&mut app, PerformanceOptions::default(), true).unwrap();
        let mut monitor = app.edit_resource::<Monitor>();
        assert_eq!(
            pixels(&monitor, Default::default()).data.unwrap().len(),
            WIDTH * HEIGHT * 4
        );
        for frame in 0..1800 {
            monitor.history.push(Sample {
                frame,
                elapsed_seconds: frame as f64 / 60.,
                frame_ms: if frame % 300 == 0 { 83. } else { 1000. / 60. },
                app_ms: 3.2,
            });
        }
        let image = pixels(&monitor, resonance_audio::playback::Speed::Tenth);
        assert!(
            image
                .data
                .as_ref()
                .unwrap()
                .as_chunks::<4>()
                .0
                .contains(&[255, 99, 109, 255]),
            "graph should identify stalls"
        );
        if let Some(path) = std::env::var_os("RESONANCE_PERFORMANCE_PANEL_CAPTURE") {
            image.try_into_dynamic().unwrap().save(path).unwrap();
        }
    }
}
