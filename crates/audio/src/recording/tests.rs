use super::*;
use std::fs;

const PAGE_FRAMES: u32 = 4096;
fn wave(
    path: &std::path::Path,
    rate: u32,
    frames: &[[i16; 2]],
    repeat: Option<Range<u32>>,
) -> Result<()> {
    fs::write(
        path,
        resonance_asset_writer::flac::encode(2, rate, frames.as_flattened(), repeat)?,
    )?;
    Ok(())
}

#[test]
fn recordings_preserve_intro_fractional_loops_pause_and_independent_cursors() -> Result<()> {
    let (root, _) = crate::package::tests::fixture();
    let path = root.0.join("music.flac");
    wave(
        &path,
        32000,
        &[[0, 0], [100, 200], [200, 400], [300, 600], [999, 999]],
        Some(1..4),
    )?;
    let track = Prepared::new(File::open(&path)?)?;
    let memory = Prepared::from_source(StreamReader::from_bytes(fs::read(&path)?.into()))?;
    assert_eq!(memory.repeat(), track.repeat());
    let mut player = track.start(48000)?;
    let mut memory = memory.start(48000)?;
    let mut other = track.start(32000)?;
    let expected = [
        0.,
        200. / 3.,
        400. / 3.,
        200.,
        800. / 3.,
        700. / 3.,
        100.,
        500. / 3.,
    ];
    for expected in expected {
        let frame = player.next_frame()?.unwrap();
        assert_eq!(memory.next_frame()?, Some(frame));
        assert!(
            (frame[0] - expected).abs() < 0.001,
            "{frame:?} != {expected}"
        );
        assert_eq!(frame[1], frame[0] * 2.);
    }
    assert_eq!(other.next_frame()?, Some([0., 0.]));
    assert_eq!(other.next_frame()?, Some([100., 200.]));
    let before = player.position();
    player.pause(true);
    assert_eq!(player.next_frame()?, Some([0.; 2]));
    assert_eq!(player.position(), before);
    player.pause(false);
    assert!(player.next_frame()?.unwrap()[0] > 0.);
    let once_path = root.0.join("once.flac");
    wave(
        &once_path,
        32000,
        &[[0, 0], [100, 200], [200, 400], [300, 600], [999, 999]],
        None,
    )?;
    let mut once = Prepared::new(File::open(&once_path)?)?.start(32000)?;
    for frame in [
        [0., 0.],
        [100., 200.],
        [200., 400.],
        [300., 600.],
        [999., 999.],
    ] {
        assert_eq!(once.next_frame()?, Some(frame));
    }
    assert_eq!(once.next_frame()?, None);
    assert_eq!(once.next_frame()?, None);
    Ok(())
}

#[test]
fn music_seeks_handle_large_final_packets_and_exact_block_boundaries() -> Result<()> {
    let (root, _) = crate::package::tests::fixture();
    let path = root.0.join("music.flac");
    // Independent full-range channels make the final FLAC packet larger
    // than the whole quiet intro. A binary seek can land inside that packet.
    let mut state = 1u32;
    let noise: Vec<[i16; 2]> = (0..PAGE_FRAMES)
        .map(|_| {
            std::array::from_fn(|_| {
                state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                (state >> 16) as i16
            })
        })
        .collect();
    let check = |frames: &[[i16; 2]], start: Option<u32>, step: u32| -> Result<()> {
        let end = frames.len() as u32;
        wave(&path, 48000, frames, start.map(|at| at..end))?;
        let mut player = Prepared::new(File::open(&path)?)?.start(48000 / step)?;
        let repeat = start.map(|at| &frames[at as usize..]).unwrap_or_default();
        for &frame in frames.iter().chain(repeat).step_by(step as usize) {
            assert_eq!(player.next_frame()?, Some(frame.map(f32::from)));
        }
        if start.is_none() {
            assert_eq!(player.next_frame()?, None);
        }
        Ok(())
    };
    for (pages, looping, step) in [(1, false, 1), (1, true, 1), (21, true, 3)] {
        let intro = pages * PAGE_FRAMES;
        let mut frames = vec![[0; 2]; intro as usize];
        frames.extend_from_slice(&noise);
        check(&frames, looping.then_some(intro + 4), step)?;
    }
    // Block 19 is cached. After wrapping, block 20 is beyond the forward
    // read window and lands exactly at the midpoint of 40 equal-sized packets.
    check(&noise.repeat(40), Some(19 * PAGE_FRAMES), 1)
}

#[test]
fn recordings_pin_replaced_files_validate_current_bounds_and_use_bounded_pages() -> Result<()> {
    let (root, _) = crate::package::tests::fixture();
    let path = root.0.join("music.flac");
    let frames: Vec<_> = (0..PAGE_FRAMES * 5)
        .map(|index| [index as i16, -(index as i16)])
        .collect();
    wave(
        &path,
        32028,
        &frames,
        Some(PAGE_FRAMES + 7..PAGE_FRAMES * 4 + 3),
    )?;
    let old = Prepared::new(File::open(&path)?)?;
    assert!(old.pages.len() <= 2);
    let replacement = root.0.join("replacement.flac");
    wave(&replacement, 48000, &[[77; 2]; 100], None)?;
    fs::rename(&replacement, &path)?;
    let fresh = Prepared::new(File::open(&path)?)?;
    assert_eq!((fresh.frames(), fresh.sample_rate()), (100, 48000));
    let invalid = root.0.join("invalid.flac");
    let mut bad = resonance_asset_writer::flac::encode(2, 32000, &[1; 20], Some(0..10))?;
    let tag = bad.windows(10).position(|w| w == b"LOOPEND=10").unwrap();
    bad[tag + 9] = b'1';
    fs::write(&invalid, bad)?;
    assert!(Prepared::new(File::open(&invalid)?).is_err());
    let mut player = old.start(32028)?;
    for position in 0..PAGE_FRAMES * 9 {
        let expected = if position < PAGE_FRAMES * 4 + 3 {
            position
        } else {
            PAGE_FRAMES + 7 + (position - (PAGE_FRAMES + 7)) % (PAGE_FRAMES * 3 - 4)
        } as i16;
        assert_eq!(
            player.next_frame()?,
            Some([f32::from(expected), -f32::from(expected)])
        );
        assert!(player.pages.len() <= 2);
        assert!(
            player
                .pages
                .iter()
                .all(|page| page.pcm.len() <= PAGE_FRAMES as usize * 2)
        );
    }
    assert_eq!(fresh.start(48000)?.next_frame()?, Some([77.; 2]));
    let file = fs::OpenOptions::new().write(true).open(&path)?;
    file.set_len(45)?;
    assert!(Prepared::new(File::open(&path)?).is_err());
    Ok(())
}
