//! Measure device-rate conversion against analytic passband tones.
use anyhow::{Result, ensure};
use resonance_audio::playback::{Converter, SOURCE_BLOCK, SOURCE_RATE};
use std::path::Path;

fn write(path: &Path, rate: u32, samples: &[[f32; 2]]) -> Result<()> {
    let mut wave = hound::WavWriter::create(
        path,
        hound::WavSpec {
            channels: 2,
            sample_rate: rate,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        },
    )?;
    for &sample in samples.as_flattened() {
        wave.write_sample(sample)?;
    }
    wave.finalize()?;
    Ok(())
}
fn tones(t: f64) -> [f64; 2] {
    [(997., 0.2), (4001., 0.1)]
        .map(|(frequency, gain)| gain * (std::f64::consts::TAU * frequency * t).sin())
}

fn main() -> Result<()> {
    let path = std::env::args().nth(1).expect("new output directory");
    let path = Path::new(&path);
    ensure!(!path.exists(), "resampler evidence directory exists");
    std::fs::create_dir_all(path)?;
    let input: Vec<_> = (0..SOURCE_RATE * 4)
        .map(|frame| {
            let t = f64::from(frame) / f64::from(SOURCE_RATE);
            if t < 0.25 {
                match frame {
                    1000 => [0.5, 0.],
                    3000 => [0., -0.5],
                    _ => [0.; 2],
                }
            } else if t < 1.25 {
                tones(t).map(|v| v as f32)
            } else if t < 3.25 {
                let x = t - 1.25;
                let phase = std::f64::consts::TAU * (50. * x + 3200. * x * x);
                [(0.2 * phase.sin()) as f32, (0.1 * phase.cos()) as f32]
            } else {
                [0.; 2]
            }
        })
        .collect();
    write(&path.join("native.wav"), SOURCE_RATE, &input)?;
    let mut reports = Vec::new();
    for rate in [44100, 48000] {
        let mut converter = resonance_media::output::Resampler::new(rate)?;
        let mut actual = Vec::new();
        for block in input.chunks(SOURCE_BLOCK) {
            converter.convert(block, &mut actual)?;
        }
        let delay = converter.delay_frames();
        converter.finish(&mut actual)?;
        write(&path.join(format!("output-{rate}.wav")), rate, &actual)?;
        ensure!(
            actual.len() == rate as usize * 4,
            "resampler changed the source duration"
        );
        let (mut energy, mut error, mut maximum) = (0f64, 0f64, 0f64);
        // The 256-tap sinc filter has 128 native frames of group delay.
        // Rubato reports whole output frames, which the converter trims; the
        // fractional remainder determines its sub-sample origin. Exclude boundaries.
        let filter_delay = 128.0 * f64::from(rate) / f64::from(SOURCE_RATE);
        for (frame, sample) in actual
            .iter()
            .enumerate()
            .take(rate as usize * 12 / 10)
            .skip(rate as usize * 3 / 10)
        {
            let t = (frame as f64 + 1.0 + filter_delay.floor() - filter_delay) / f64::from(rate);
            for (&actual, expected) in sample.iter().zip(tones(t)) {
                let delta = f64::from(actual) - expected;
                energy += expected * expected;
                error += delta * delta;
                maximum = maximum.max(delta.abs());
            }
        }
        let snr = 10. * (energy / error).log10();
        ensure!(
            snr > 55.,
            "device resampling differs from analytic tones: {snr:.2} dB"
        );
        let report = serde_json::json!({"rate":rate,"frames":actual.len(),
            "filter_delay_before_flush":delay, "passband_snr_db":snr, "maximum_error":maximum});
        println!("{report}");
        reports.push(report);
    }
    std::fs::write(
        path.join("comparison.json"),
        serde_json::to_vec_pretty(&reports)?,
    )?;
    Ok(())
}
