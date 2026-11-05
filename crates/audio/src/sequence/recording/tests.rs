use super::*;
use crate::{data::*, fixtures::*};
use std::io::Cursor;

fn note(tick: u32, length: u16, velocity: u8) -> Event {
    note_event(
        tick,
        SEQUENCE,
        length,
        Note {
            velocity,
            max_voices: 42,
            ..NOTE
        },
    )
}

fn arrangement(bpm: u32, end: u32, events: Vec<Event>) -> Scenario {
    let mut case = Scenario::default();
    let envelope = Envelope::Ordinary(Default::default());
    case.program(
        1,
        [
            DIRECT,
            Command::Envelope { envelope },
            START_SAMPLE,
            wait_ms(35),
            Command::StopSample,
            Command::End,
        ],
    );
    case.signal(vec![12000; BLOCK_FRAMES], true);
    case.score.initial_bpm_1024 = bpm * 1024;
    case.score.end_tick = end;
    case.score.first_events = events;
    case.score.loop_events = case.score.first_events.clone();
    case.tables.mix.volume = std::array::from_fn(|i| (i as f32 / 127.).min(1.));
    case.tables.mix.alternate_volume = case.tables.mix.volume;
    case.reverbs = [[0., 0., 0.05, 0., 0.]; 2];
    case
}

fn score(looping: bool) -> Arc<Loaded> {
    let notes = vec![note(0, 48, 127), note(96, 48, 50), note(288, 48, 90)];
    let mut case = arrangement(120, 384, notes);
    case.score.loop_start_tick = 96;
    case.score.tempos = vec![Tempo {
        tick: 192,
        bpm_1024: 180 * 1024,
    }];
    case.score.loop_events = if looping {
        case.score.first_events[1..].to_vec()
    } else {
        vec![]
    };
    case.load()
}

fn render_bytes(loaded: Arc<Loaded>) -> Result<(Rendered, Vec<i16>)> {
    let mut pcm = Vec::new();
    let result = render(
        loaded,
        &mut |frame| {
            pcm.extend(frame);
            Ok(())
        },
        &mut Cursor::new(Vec::new()),
        || false,
    )?;
    assert_eq!(pcm.len() as u64, result.frames * 2);
    Ok((result, pcm))
}

/// Compare the complete render against a live preview independent of the
/// recorder's repeat-selection code. Keep both sides of the join for inspection.
fn live_reference(loaded: Arc<Loaded>, margin: usize) -> Result<(Rendered, super::super::Preview)> {
    let (rendered, pcm) = render_bytes(loaded.clone())?;
    assert!(pcm.iter().any(|&sample| sample != 0));
    let reverbs = loaded.reverbs();
    let reference =
        super::super::render_preview(loaded, reverbs, rendered.frames as u32 + margin as u32)?;
    assert_eq!(
        pcm,
        reference.pcm[..pcm.len()],
        "rendering must not rewrite the join"
    );
    Ok((rendered, reference))
}

fn window(pcm: &[i16], frame: u64, radius: usize) -> &[i16] {
    let frame = frame as usize;
    &pcm[(frame - radius) * 2..(frame + radius) * 2]
}

fn bounded(loaded: &Arc<Loaded>, limit: u64, ceiling: u64, cancelled: bool) -> Result<Rendered> {
    render_bounded(
        loaded.clone(),
        &mut |_| Ok(()),
        &mut Cursor::new(Vec::new()),
        limit,
        ceiling,
        || cancelled,
    )
}

#[test]
fn rendered_music_matches_live_pcm_and_sequencer_boundaries_with_tempo_changes() -> Result<()> {
    for looping in [false, true] {
        let (rendered, reference) = live_reference(score(looping), BLOCK_FRAMES)?;
        if let Some(repeat) = rendered.repeat {
            assert!(looping);
            assert!(reference.loop_starts.contains(&(repeat.start as u32)));
            assert!(reference.loop_starts.contains(&(repeat.end as u32)));
            assert_eq!(repeat.end, rendered.frames);
            assert!(repeat.start >= u64::from(reference.loop_starts[0]));
            let samples = |frame| window(&reference.pcm, frame, BLOCK_FRAMES);
            assert_eq!(
                samples(repeat.start),
                samples(repeat.end),
                "both sides of the unmodified cut must recur"
            );
        } else {
            assert!(!looping);
        }
    }
    Ok(())
}

#[test]
fn music_rendering_cancels_and_bounds_unending_programs() -> Result<()> {
    let loaded = score(true);
    for (cancelled, error) in [(false, "bounded rendering"), (true, "cancelled")] {
        expect_error(bounded(&loaded, 320, 320, cancelled), error);
    }
    Ok(())
}

#[test]
fn a_recorded_repeat_retains_all_passes_needed_for_fractional_clock_phase() -> Result<()> {
    let mut case = arrangement(135, 768, vec![note(8, 760, 127)]);
    let pcm = (0..160)
        .map(|frame| ((frame % 31) * 700 - 10500) as i16)
        .collect();
    case.signal(pcm, true);
    case.resources.programs.get_mut(&1).unwrap()[3] = WAIT_KEY_OFF;
    let (rendered, reference) = live_reference(case.load(), 2 * BLOCK_FRAMES)?;
    let repeat = rendered.repeat.unwrap();
    let boundary = |frame| {
        reference
            .loop_starts
            .iter()
            .position(|&f| u64::from(f) == frame)
            .unwrap()
    };
    let start = boundary(repeat.start);
    assert_eq!(boundary(repeat.end) - start, 3);
    let samples = |frame| window(&reference.pcm, frame, 2 * BLOCK_FRAMES);
    assert_ne!(
        samples(repeat.start),
        samples(u64::from(reference.loop_starts[start + 1]))
    );
    assert_eq!(samples(repeat.start), samples(repeat.end));
    Ok(())
}

#[test]
fn repeating_dry_music_bakes_its_own_reverb_tail_without_editing_the_join() -> Result<()> {
    let mut case = arrangement(137, 384, vec![note(100, 48, 127)]);
    let send = Command::Auxiliary { bus: 0, value: 100 };
    case.resources.programs.get_mut(&1).unwrap().insert(2, send);
    let reverbs = [[0.7, 0.8, 1.3, 0.4, 0.02]; 2];
    case.reverbs = reverbs;
    let loaded = case.load();
    let (rendered, pcm) = render_bytes(loaded.clone())?;
    let source = rendered
        .source_repeat
        .expect("fractional note timing requires baking the selected dry performance");
    let repeat = rendered.repeat.unwrap();
    assert!(repeat.start >= source.end);

    // Build an independent reference: retain the native buses through the
    // selected dry passage, then feed that passage repeatedly into one studio.
    // Compare every output sample, including both sides of the eventual cut.
    let mut stream = Stream::new(loaded.clone(), true)?;
    let mut dry = Vec::new();
    while dry.len() < source.end as usize {
        let mut block = [[[0; 2]; 3]; BLOCK_FRAMES];
        stream.render_block([LiveControls::default(); CONTROLS_PER_BLOCK], &mut block)?;
        dry.extend(block);
    }
    let mut studio = Studio::new(reverbs)?;
    let mut reference = Vec::new();
    for frame in 0..rendered.frames + WINDOW_FRAMES as u64 {
        let position = if frame < source.end {
            frame
        } else {
            source.start + (frame - source.end) % (source.end - source.start)
        };
        reference.extend(
            studio
                .process(dry[position as usize])
                .map(|sample| sample.clamp(i16::MIN as i32, i16::MAX as i32) as i16),
        );
    }
    assert_eq!(pcm, reference[..pcm.len()], "no PCM correction at the join");
    let samples = |frame| window(&reference, frame, WINDOW_FRAMES);
    assert_ne!(samples(source.start), samples(source.end));
    assert_eq!(samples(repeat.start), samples(repeat.end));

    // Finding the dry passage consumes the search budget. Effects still need
    // enough time to repeat that passage, subject to a separate hard ceiling.
    let search_limit = source.end + WINDOW_FRAMES as u64 + 1;
    expect_error(
        bounded(&loaded, search_limit, search_limit, false),
        "bounded rendering",
    );
    let ceiling = rendered.frames + WINDOW_FRAMES as u64;
    assert_eq!(
        bounded(&loaded, search_limit, ceiling, false)?.repeat,
        Some(repeat)
    );
    Ok(())
}
