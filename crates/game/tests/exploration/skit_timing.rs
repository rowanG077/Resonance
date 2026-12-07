//! Source media request boundaries, independent of rendering and audio devices.
use super::{Arc, common};
use anyhow::{Context, Result};
use resonance_content::skit;
use resonance_events::{EventRuntime, ResourceLibrary};
use resonance_game::skit::{Input, Playback, Prepared};

#[test]
#[ignore = "requires imported Steam skits; source observations from the GQSEAF oracle fixtures"]
fn original_skit_media_requests_match_resident_playback_timing() -> Result<()> {
    let library = common::library();
    let mut snapshot = library.snapshot();
    let catalog = Arc::new(skit::document::capture(&mut snapshot, &|| false)?);
    let resources = Arc::new(ResourceLibrary {
        library: Some(library.clone()),
        ..Default::default()
    });
    let program = common::empty_program();
    // Observed (request, ready) scene ticks from PlaySkit(id, 1, 1) captures.
    // Resident preparation takes ten updates. Exclude measured extra loading
    // time and the difference in output buffer duration between recordings.
    // The same 4096 mono samples drain faster at Steam's 48 kHz than on the
    // GameCube's 32,028 Hz DAC. Round only after accumulating full lines.
    const DRAIN_DIFFERENCE: f64 = 4096. * 60. * (1. / 32_028. - 1. / 48_000.);
    // Align the first request to exclude the preceding field->skit transition.
    // Only the first ready tick includes additional loading. Every later
    // recorded request was ready exactly ten ticks after its start.
    for (id, ready, source) in [
        (1, 41, &[31u32, 233, 475, 901, 1111, 1346, 1573][..]),
        (8, 43, &[30, 238, 337, 588, 773, 1136, 1233, 1438, 1591][..]),
        (618, 48, &[34, 85, 171, 424, 492, 891, 1008][..]),
    ] {
        let key = catalog.native_skit(id)?.clone();
        let (selected, selected_program, files) = common::capture_skit(&key)?;
        let prepared = Prepared::load_one(selected, &files, &resources, &key, selected_program)?;
        let mut parent = EventRuntime::new(program.clone(), resources.clone())?;
        let mut playback = Playback::start(&prepared, &mut parent, false, true, None)?;
        let mut requests = Vec::new();
        let mut previous = None;
        let mut complete = false;
        for update in 0..=3600 {
            complete = update != 0 && playback.step(&mut parent, Input::default())?;
            if let Some(media) = &playback.events.world.skit.as_ref().unwrap().media {
                let current = (
                    media
                        .original
                        .context("native timing fixture lost original voice")?,
                    media.started,
                );
                if previous != Some(current) {
                    assert_eq!(media.sample_rate, 48_000, "skit {id} voice clock");
                    requests.push(media.started);
                    previous = Some(current);
                }
            }
            parent.world.audio_commands.clear();
            if complete {
                break;
            }
        }
        assert!(complete, "skit {id} did not finish");
        assert_eq!(requests.len(), source.len(), "skit {id} request count");
        let loading_delay = (ready - source[0]) as i32 - 10;
        let mut errors = Vec::new();
        for (index, (&native, &original)) in requests.iter().zip(source).enumerate() {
            let drain = (index as f64 * DRAIN_DIFFERENCE).round() as i32;
            let delay = if index == 0 { 0 } else { loading_delay };
            let source_elapsed = (original - source[0]) as i32 - delay - drain;
            errors.push((native - requests[0]) as i32 - source_elapsed);
        }
        assert!(
            errors.iter().all(|error| error.abs() <= 6),
            "skit {id}: {errors:?}"
        );
        eprintln!(
            "skit {id} resident timing errors: {errors:?}; excluded {loading_delay} loading updates"
        );
    }
    Ok(())
}
