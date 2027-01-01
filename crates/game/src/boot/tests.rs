use super::*;
const LOGO_TICKS: u32 = 976;

// Original texture slots and timing. Only Namco can be skipped, starting 120
// ticks after Nintendo's 244. The held-input run takes the first opportunity.
// Sample the original linear four-unit ramps directly, including the frame
// that still displays the old texture but starts the next ramp at alpha 4.
fn expected(press: u32, tick: u32) -> (u32, usize, u8, bool) {
    let namco = match press {
        held if held == LOGO_TICKS + 1 => 120,
        364..=484 => press - 244,
        _ => 240,
    };
    let mut start = 0;
    for (texture, fade_out) in [(3, 180), (0, namco), (1, 180), (2, 120)] {
        let age = tick - start;
        start += fade_out + 64;
        if tick < start {
            let alpha = if age < fade_out {
                (4 * (age + u32::from(texture != 3))).min(255)
            } else {
                255_u32.saturating_sub(4 * (age - fade_out + 1))
            };
            return (tick, texture, alpha as u8, true);
        }
        if tick == start && texture != 2 {
            return (tick, texture, 4, true);
        }
    }
    (start, 2, 0, false)
}

fn sequence() -> BootAssets {
    serde_json::from_value(serde_json::json!([
        {"image":"nintendo.ktx2","size":[379,70],"fade_out_at":180},
        {"image":"namco.ktx2","size":[256,64],"fade_out_at":240,"skip_after":120},
        {"image":"tales-studio.ktx2","size":[256,128],"fade_out_at":180},
        {"image":"adx.ktx2","size":[256,128],"fade_out_at":120}
    ]))
    .unwrap()
}

#[test]
fn every_presented_frame_matches_before_migration_including_skip_boundaries() -> anyhow::Result<()>
{
    // No input, continuously held input, and a single press on every possible
    // update cover both transitions and the complete skippable interval.
    for press in 0..=LOGO_TICKS + 1 {
        let mut current = Logos::new(sequence())?;
        for tick in 1..=LOGO_TICKS {
            let accept = press == LOGO_TICKS + 1 || press == tick;
            current.step(accept);
            let texture = [3, 0, 1, 2][current.texture];
            let frame = (current.tick, texture, current.alpha, current.active());
            assert_eq!(frame, expected(press, tick), "press {press}, tick {tick}");
        }
    }
    let mut current = Logos::new(sequence())?;
    for _ in 0..972 {
        current.step(false);
    }
    // Independent Dolphin startup-1020-silent checkpoint: ADX, local tick 180.
    observe!("Dolphin startup-1020-silent";
        (current.texture,current.phase_tick,current.alpha) => (3,180,11);
        current.duration() => LOGO_TICKS;
    );
    Ok(())
}

#[test]
fn edited_sequence_controls_order_fades_skips_and_duration() -> anyhow::Result<()> {
    let sequence: BootAssets = serde_json::from_value(serde_json::json!([
        {"image":"custom-first.ktx2","size":[32,16],"fade_out_at":10,"fade_ticks":2,"skip_after":5},
        {"image":"custom-second.ktx2","size":[16,32],"fade_out_at":15,"fade_ticks":3}
    ]))?;
    let mut natural = Logos::new(sequence.clone())?;
    let skipped = Logos::new(sequence)?;
    assert_eq!(natural.duration(), 30);
    natural.step(false);
    assert_eq!((natural.texture, natural.alpha), (0, 128));
    for (mut logos, held, ticks) in [(natural, false, 30), (skipped, true, 25)] {
        while logos.active() {
            logos.step(held);
        }
        assert_eq!((logos.tick, logos.texture, logos.alpha), (ticks, 1, 0));
    }
    let mut empty = Logos::new(BootAssets::default())?;
    empty.step(true);
    observe!("empty sequence";
        !empty.active();
        (empty.duration(),empty.tick) => (0,0);
    );
    Ok(())
}
