use super::*;
use crate::{new_game::Session, test_support::TestApp};
use resonance_events::Outcome;
use resonance_events::{EventRuntime, GameWorld};
use resonance_game::clock::{UPDATE_RATE_DENOMINATOR, UPDATE_RATE_NUMERATOR};

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS; runs credits audio without a device"]
fn credits_finish_the_music_and_hold_before_resuming_and_cancel_cleanly() -> Result<()> {
    let mut session = Session::installed()?;
    let resources = session.events.resources().clone();
    let library = resources.namespace().map_err(anyhow::Error::msg)?;
    let (files, _) = crate::test_support::capture(library, |snapshot| {
        resonance_content::credits::document::capture(snapshot)
    })?;
    let dialogue: DialogueArt = files.json("ui/dialogue.jsonc")?;
    let font: BitmapFont = files.json(&dialogue.font)?;
    let Prepared {
        manifest,
        batches,
        audio,
        background,
        ..
    } = Prepared::load(
        &files,
        &font,
        &dialogue.glyph_widths,
        CompressedImageFormats::NONE,
    )?
    .context("credits were not captured")?;
    let text = &batches[1];
    let positions = batches
        .iter()
        .flat_map(|b| b.iter())
        .flat_map(|q| q.positions)
        .flatten();
    resonance_content::observe!("credits layout";
        text.len() > 1;
        text.iter().flat_map(|q|q.positions).all(|p| p[0].abs() <= WIDTH as f32 * 0.5 + 0.001);
        positions.into_iter().all(|v| v.is_finite());
    );
    let call = crate::field_ui::fixture::call(
        symphonia_script::NativeCall::ConfigureSession,
        &[symphonia_constants::SessionCommand::Credits as i32, 0],
    );
    let program = Arc::new(symphonia_script::Program::decode(&call)?);
    let mut world = World::new();
    world.init_resource::<crate::loading::Resident>();
    world.init_resource::<Assets<Image>>();
    // Exercise cancellation first, then reuse the session and decoded music.
    for cancel in [true, false] {
        let mut state = GameWorld::default();
        state.party = session.field_mut().events.world.party.take();
        session.field_mut().events =
            EventRuntime::with_state(program.clone(), resources.clone(), state, default())?;
        let request = session.events.world.screen_request.as_ref().unwrap();
        let operation = request.operation.clone();
        world.insert_resource(session);
        begin(
            &mut world,
            audio.clone(),
            manifest.roll.final_hold_ticks,
            background.clone(),
        )?;
        let playback = world.resource::<Playback>();
        let entity = playback.audio;
        let movie = playback.background.as_ref().map(|video| video.movie.entity);
        assert_eq!(movie.is_some(), manifest.roll.background.is_some());
        let outcome = if cancel {
            world.resource_mut::<Session>().events.cancel();
            retire_cancelled(&mut world);
            Outcome::Cancelled
        } else {
            // No sink yet: preparation must not consume any of the credits clock.
            advance(&mut world);
            assert_eq!(operation.progress().position, 0);
            let (mixer, mut output) = resonance_audio::playback::Offline::new();
            crate::audio_output::attach_players(&mut world, &mixer)?;
            let mut frame = 0;
            let mut audible = false;
            let music_ticks = (f64::from(manifest.music.frames) / f64::from(audio.rate) * UPDATE_HZ)
                .ceil() as u64;
            for tick in 1..=music_ticks + 2 {
                let until =
                    tick * u64::from(SOURCE_RATE) * UPDATE_RATE_DENOMINATOR / UPDATE_RATE_NUMERATOR;
                for _ in frame..until {
                    for _ in 0..2 {
                        let sample = output.next().unwrap();
                        assert!(sample.is_finite());
                        audible |= sample.abs() > 0.01;
                    }
                }
                frame = until;
                advance(&mut world);
                assert!(operation.is_pending());
                let mut session = world.resource_mut::<Session>();
                session.field_mut().step(default())?;
                assert_eq!(session.events.tick(), 0);
                if world.resource::<Playback>().tail.is_some() {
                    break;
                }
            }
            assert!(audible);
            assert_eq!(world.resource::<Playback>().tail, Some(0));
            if let Some(video) = &world.resource::<Playback>().background {
                let image = world.asset(&video.material.source);
                assert!(image.data.as_ref().unwrap().iter().any(|&v| v != 0));
            }
            let end_time = world.resource::<Session>().play_time.total()
                + u64::from(manifest.roll.final_hold_ticks);
            for _ in 1..manifest.roll.final_hold_ticks {
                advance(&mut world);
                assert!(operation.is_pending());
            }
            assert!(world.resource::<Playback>().brightness(0.) < 0.01);
            advance(&mut world);
            let mut current = world.resource_mut::<Session>();
            assert!(current.events.world.screen_request.is_none());
            current.field_mut().step(default())?;
            assert_eq!(current.play_time.total(), end_time);
            assert_eq!(current.events.world.played_ticks, end_time);
            assert_eq!(current.events.active_instances(), 0);
            Outcome::Completed(Some(0))
        };
        assert_eq!(operation.progress().outcome, Some(outcome));
        assert!(!world.contains_resource::<Playback>());
        assert!(world.get_entity(entity).is_err());
        assert!(movie.is_none_or(|entity| world.get_entity(entity).is_err()));
        session = world.remove_resource::<Session>().unwrap();
    }
    Ok(())
}
