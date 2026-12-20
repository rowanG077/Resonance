//! Real device stress test, unconditionally muted. Never writes to speakers.
use anyhow::{Result, ensure};
use resonance_audio::playback::{Mixer, SOURCE_RATE, Worker};
use resonance_media::MovieStream;
use std::{
    collections::VecDeque,
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let root = PathBuf::from(args.next().unwrap_or_else(|| "local/steam-assets".into()));
    let library = resonance_content::library::Library::open(&root, &[])?;
    let bindings = library.document::<resonance_content::resources::NativeBindings<
        resonance_content::movie::Definition,
    >>(resonance_content::movie::BINDINGS)?;
    let movies = [bindings.target(0)?.clone(), bindings.target(1)?.clone()];
    let seconds: f64 = args.next().unwrap_or_else(|| "640".into()).parse()?;
    let budget = Duration::try_from_secs_f64(seconds)?;
    let stall: u64 = args.next().unwrap_or_else(|| "200".into()).parse()?;
    let device = match args.next() {
        Some(period) => resonance_audio::playback::device::Device::with_period(period.parse()?)?,
        None => resonance_audio::playback::device::Device::default_output()?,
    };
    println!("Device: {:?}; forced_silent=true", device.description);
    let output = device.output();
    let (control, mixer) = Mixer::new(output.clock.clone());
    let worker = Worker::start(
        mixer,
        Box::new(resonance_media::output::Resampler::new(
            device.description.rate,
        )?),
        output.clone(),
    )?;
    let ready = Instant::now();
    while !output.ready() {
        output.check()?;
        ensure!(
            ready.elapsed() < Duration::from_secs(10),
            "device priming timeout"
        );
        thread::sleep(Duration::from_millis(1));
    }
    let _device_stream = device.start(output.clone(), true)?;
    let began = Instant::now();
    let remaining = || budget.saturating_sub(began.elapsed());
    let mut rounds = 0;
    while !remaining().is_zero() {
        let id = rounds % 2;
        let source =
            resonance_content::movie::capture(&mut library.snapshot(), &movies[id as usize])?;
        let stream = MovieStream::from_source(source.stream, source.audio, Some(SOURCE_RATE))?;
        let lookahead = stream.format.video_lookahead();
        let pcm = stream.audio();
        let mut frames = VecDeque::new();
        let started = Instant::now();
        while !remaining().is_zero() {
            stream.check()?;
            stream.video.advance_video(&mut frames, lookahead, None)?;
            if (pcm.finished() || pcm.buffered() >= u64::from(SOURCE_RATE) / 2)
                && (stream.video.video_complete() || frames.len() >= lookahead)
            {
                break;
            }
            ensure!(
                started.elapsed() < Duration::from_secs(30),
                "movie priming timeout"
            );
            thread::sleep(Duration::from_millis(1).min(remaining()));
        }
        if remaining().is_zero() {
            break;
        }
        let source = pcm.clone();
        let handle = control.play(false, move || Ok(Box::new(source.source(false, 1.))))?;
        let mut selected = 0;
        let mut skipped = 0;
        let mut next = 0;
        let mut previous = None;
        let mut updates = 0u64;
        while !remaining().is_zero() {
            output.check()?;
            stream.check()?;
            let position = handle.position();
            if let Some(previous) = previous {
                ensure!(position >= previous, "audible clock regressed");
            }
            previous = Some(position);
            let ended = handle.empty();
            let due = if ended { Duration::MAX } else { position };
            if let Some(frame) = stream
                .video
                .advance_video(&mut frames, lookahead, Some(due))?
            {
                skipped += frame.index - next;
                next = frame.index + 1;
                selected += 1;
            }
            if ended && stream.complete() {
                break;
            }
            updates += 1;
            // Simulate render-thread hitches while decoder, mixer and device run.
            let wait = if ended {
                Duration::from_millis(1)
            } else if stall > 0 && updates.is_multiple_of(30) {
                Duration::from_millis(stall)
            } else {
                Duration::from_micros(33_366)
            };
            thread::sleep(wait.min(remaining()));
        }
        println!(
            "Movie {id}: complete={} selected={selected} skipped_due_frames={skipped} decoded_underruns={} position={:?}",
            handle.empty() && stream.complete() && frames.is_empty(),
            pcm.underruns(),
            handle.position()
        );
        handle.stop();
        drop(stream);
        rounds += 1;
        println!("Output: {:?}", output.diagnostics());
    }
    output.check()?;
    println!(
        "PASS: seconds={:.3}, rounds={rounds}, {:?}",
        began.elapsed().as_secs_f64(),
        output.diagnostics()
    );
    drop(worker);
    Ok(())
}
