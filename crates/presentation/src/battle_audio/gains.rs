//! Voice level, panning, reverb send and battle output headroom.
use super::*;

const VOICE_REVERB_SEND: f32 = 0.08;

/// Link both channels so a loud, panned impact cannot pull the stereo image
/// to one side. No lookahead, so the transport and voice clocks stay aligned.
#[derive(Default)]
pub(super) struct PeakLimiter {
    reduction: f32,
}

impl PeakLimiter {
    pub(super) fn process(&mut self, frame: &mut [f32; 2]) {
        // Leave about 1 dB for peaks reconstructed by device resampling.
        const KNEE: f32 = 0.80;
        const CEILING: f32 = 0.89;
        let peak = frame[0].abs().max(frame[1].abs());
        // Recover smoothly after the transient, with a 15 ms time constant.
        self.reduction *= 1. - 1. / (0.015 * RATE as f32);
        if peak > KNEE {
            let excess = peak - KNEE;
            let target = KNEE + excess / (1. + excess / (CEILING - KNEE));
            self.reduction = self.reduction.max(1. - target / peak);
        }
        if self.reduction < f32::EPSILON {
            self.reduction = 0.;
        } else {
            *frame = frame.map(|value| value * (1. - self.reduction));
        }
    }
}

pub(super) fn for_voice(level: f32, pan: u8, channels: usize) -> [[f32; 2]; 3] {
    let pan = ((f32::from(pan) - 64.) / 63.).clamp(-1., 1.);
    let stereo = if channels == 1 {
        let angle = (pan + 1.) * std::f32::consts::FRAC_PI_4;
        [angle.cos(), angle.sin()]
    } else {
        [(1. - pan).min(1.), (1. + pan).min(1.)]
    };
    let direct = stereo.map(|gain| (level * gain).clamp(0., 1.));
    [direct, [0.; 2], direct.map(|gain| gain * VOICE_REVERB_SEND)]
}

pub(super) fn add(buses: &mut BusFrame, pcm: [f32; 2], gains: [[f32; 2]; 3]) -> [[i16; 2]; 3] {
    let products = gains.map(|gains| {
        std::array::from_fn(|channel| {
            (pcm[channel] * gains[channel] * 32768.)
                .round()
                .clamp(-32768., 32767.) as i16
        })
    });
    for (bus, products) in buses.iter_mut().zip(products) {
        for (out, product) in bus.iter_mut().zip(products) {
            *out += i32::from(product);
        }
    }
    products
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peak_reduction_preserves_stereo_balance_and_recovers_after_a_burst() {
        let mut limiter = PeakLimiter::default();
        let mut frame = [0.7, -0.5];
        limiter.process(&mut frame);
        assert_eq!(frame, [0.7, -0.5]);
        let mut burst = [0.9, -1.8];
        limiter.process(&mut burst);
        resonance_content::observe!((0.80..0.89).contains(&-burst[1]), burst[0] * 2. => -burst[1]);
        limiter.process(&mut frame);
        assert!(frame[0] < 0.7);
        for _ in 0..RATE {
            limiter.process(&mut [0.; 2]);
        }
        assert_eq!(limiter.reduction, 0.);
    }

    #[test]
    fn level_pan_and_reverb_are_bounded_and_stereo_keeps_its_center_level() {
        assert_eq!(for_voice(0., 64, 1), [[0.; 2]; 3]);
        let center = for_voice(1., 64, 1);
        assert!((center[0][0] - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6);
        assert!((center[0][0] - center[0][1]).abs() < 1e-6);
        assert_eq!(for_voice(1., 64, 2)[0], [1.; 2]);
        for pan in [0, 64, 127] {
            let full = for_voice(1., pan, 1);
            let quiet = for_voice(0.05, pan, 1);
            assert!(
                full.into_iter()
                    .flatten()
                    .all(|gain| (0.0..=1.0).contains(&gain))
            );
            for channel in 0..2 {
                assert!((quiet[0][channel] - full[0][channel] * 0.05).abs() < 1e-6);
                assert_eq!(full[2][channel], full[0][channel] * VOICE_REVERB_SEND);
            }
        }
        assert_eq!(for_voice(1., 0, 1)[0], [1., 0.]);
        assert!(for_voice(1., 127, 1)[0][0].abs() < 1e-6);
    }

    #[test]
    fn mixing_retains_wide_bus_sums_and_returns_the_exact_release_tail() {
        let mut buses = [[30000; 2], [0; 2], [0; 2]];
        let tail = add(&mut buses, [0.5, -0.5], for_voice(1., 64, 2));
        assert_eq!(tail[0], [16384, -16384]);
        assert_eq!(buses[0], [46384, 13616]);
        assert_eq!(buses[2], tail[2].map(i32::from));
    }
}
