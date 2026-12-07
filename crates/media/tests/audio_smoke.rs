//! Exercise the production audio worker and device callback without a sound card.
use anyhow::{Result, ensure};
use resonance_audio::playback::{Callback, Clock, Mixer, Output, SOURCE_RATE, Worker, generated};
use resonance_media::output::Resampler;
use std::{
    f32::consts::TAU,
    sync::Arc,
    time::{Duration, Instant},
};

#[test]
fn stereo_tones_reach_the_output_callback_at_device_rates() -> Result<()> {
    for rate in [44_100, 48_000] {
        let clock = Arc::new(Clock::new(rate));
        let output = Output::new(clock.clone(), 256);
        let (control, mixer) = Mixer::new(clock);
        let _handle = control.play(false, || {
            Ok(generated((0_u64..).map(|frame| {
                let time = frame as f32 / SOURCE_RATE as f32;
                [(440., 0.25), (880., 0.125)]
                    .map(|(frequency, amplitude)| (TAU * frequency * time).sin() * amplitude)
            })))
        })?;
        let worker = Worker::start(mixer, Box::new(Resampler::new(rate)?), output.clone())?;
        let mut callback = Callback::new(output.clone(), false);
        let mut samples = vec![f32::NAN; rate as usize];
        // Half a second through the real producer/ring/callback, without timing assumptions
        // about shared CI CPUs. This checks correctness, not realtime device deadlines.
        for block in samples.chunks_mut(512) {
            wait_ready(&output)?;
            callback.render(block, 2, Duration::ZERO, |sample| sample);
        }
        write_capture(rate, &samples)?;
        output.check()?;
        ensure!(
            output.diagnostics().submitted_frames == u64::from(rate / 2),
            "wrong duration"
        );
        ensure!(
            samples.iter().all(|v| v.is_finite() && v.abs() < 0.3),
            "nonfinite or clipped audio"
        );
        for (channel, frequency, amplitude) in [(0, 440., 0.25), (1, 880., 0.125)] {
            // Ignore filter startup and compare tone energy, including phase-independent
            // frequency correlation so rate errors and swapped channels cannot pass.
            let signal = &samples.as_chunks::<2>().0[rate as usize / 20..];
            let (mut energy, mut sine, mut cosine) = (0., 0., 0.);
            for (index, frame) in signal.iter().enumerate() {
                let value = f64::from(frame[channel]);
                let phase = std::f64::consts::TAU * frequency * index as f64 / f64::from(rate);
                energy += value * value;
                sine += value * phase.sin();
                cosine += value * phase.cos();
            }
            let rms = (energy / signal.len() as f64).sqrt();
            ensure!(
                (rms - amplitude / 2_f64.sqrt()).abs() < 0.005,
                "{rate} Hz channel {channel}: RMS {rms}"
            );
            let measured = 2. * sine.hypot(cosine) / signal.len() as f64;
            ensure!(
                (measured - amplitude).abs() < 0.005,
                "{rate} Hz channel {channel}: tone amplitude {measured}"
            );
        }
        // Silent mode must consume frames while writing silence to the same callback.
        wait_ready(&output)?;
        let mut muted = Callback::new(output.clone(), true);
        let mut buffer = [f32::NAN; 512];
        muted.render(&mut buffer, 2, Duration::ZERO, |sample| sample);
        ensure!(buffer == [0.; 512], "muted callback emitted audio");
        output.check()?;
        drop(worker);
    }
    Ok(())
}

fn write_capture(rate: u32, samples: &[f32]) -> Result<()> {
    if let Some(directory) = std::env::var_os("RESONANCE_SMOKE_OUTPUT") {
        std::fs::create_dir_all(&directory)?;
        let path = std::path::Path::new(&directory).join(format!("audio-{rate}.wav"));
        let mut wav = hound::WavWriter::create(
            path,
            hound::WavSpec {
                channels: 2,
                sample_rate: rate,
                bits_per_sample: 32,
                sample_format: hound::SampleFormat::Float,
            },
        )?;
        for &sample in samples {
            wav.write_sample(sample)?;
        }
        wav.finalize()?;
    }
    Ok(())
}

fn wait_ready(output: &Output) -> Result<()> {
    let started = Instant::now();
    while !output.ready() {
        output.check()?;
        ensure!(
            started.elapsed() < Duration::from_secs(5),
            "audio worker timed out"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    Ok(())
}
