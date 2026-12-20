//! Exercise the actual movie systems and native mixer without an output device.
use super::*;
use crate::input::Controls;
use crate::native::MeshMaterial2d;
use crate::saves::title::selector_tests;
use crate::test_support::prelude::*;
use crate::{Art, Clock, FieldAssets, Menu};
use crate::{
    audio::{
        GameAudio, MenuSounds, PlaybackAssets,
        fixtures::{Overlay, TestPcm},
    },
    loading::Resident,
    new_game::{self, Session},
    test_support::{asset_root, run_options},
};
use resonance_events::input::{Button, Buttons};
use std::thread;

#[test]
fn movie_frame_fits_the_viewport_at_its_encoded_aspect_ratio() {
    let wide = crate::Resolution {
        width: 1280,
        height: 720,
    };
    let standard = crate::Resolution::default();
    for (width, height, display, expected) in [
        (640, 360, wide, Vec2::new(480. * 16. / 9., 480.)),
        (640, 360, standard, Vec2::new(640., 360.)),
        (640, 480, wide, Vec2::new(640., 480.)),
        (1920, 1080, standard, Vec2::new(640., 360.)),
    ] {
        assert!(
            movie_scale(width, height, display)
                .truncate()
                .abs_diff_eq(expected, 0.001)
        );
    }
}

#[test]
#[ignore = "requires cooked opening/classroom movies; no window or audio device"]
fn movie_soundtrack_respects_music_volume_and_stereo() {
    for (in_game, volume, stereo) in [(false, 127, true), (false, 64, false), (true, 0, true)] {
        let mut app = if in_game {
            script_movie_fixture().0
        } else {
            fixture()
        };
        let mut preferences = crate::config::Preferences::default();
        preferences.settings.volumes.music = volume;
        preferences.settings.stereo = stereo;
        if in_game {
            // The active party takes precedence over title preferences.
            let mut session = app.edit_resource::<Session>();
            let settings = &mut session
                .events
                .world
                .party
                .as_mut()
                .unwrap()
                .settings
                .preferences;
            settings.volumes.music = volume;
            settings.stereo = stereo;
            preferences.settings.volumes.music = 127;
        }
        app.insert_resource(preferences);
        app.wait(
            30,
            "movie soundtrack",
            |app| app.read_resource::<Playback>().output.is_some(),
            |app| app.run_once(update),
        );
        let entity = app.read_resource::<Playback>().output.unwrap().0;
        let mut audio = app
            .component::<AudioPlayer<MovieAudio>>(entity)
            .source
            .clone()
            .unwrap();
        // Known PCM exposes attenuation even when the movie begins with silence.
        audio.buffer = Arc::new(AudioBuffer::default());
        audio.buffer.push(0, vec![0.75, -0.25, -0.5, 0.25]).unwrap();
        audio.buffer.finish();
        let samples: Vec<_> = audio.clone().decoder().flatten().collect();
        let gain = f32::from(volume) / 127.;
        let expected = if stereo {
            [0.75, -0.25, -0.5, 0.25]
        } else {
            [0.25, 0.25, -0.125, -0.125]
        };
        assert_eq!(samples, expected.map(|sample| sample * gain));
        assert_eq!(
            audio.buffer.buffered(),
            0,
            "muting must still consume audio"
        );
    }
}

#[test]
fn subtitles_follow_media_time_when_video_is_held() {
    let mut movie = Playback {
        active: true,
        presented_frame: Some(5),
        final_frame: Some(99),
        asset: Some(Format {
            width: 640,
            height: 480,
            frame_rate: resonance_media::FrameRate {
                numerator: 30_000,
                denominator: 1001,
            },
            sample_rate: 32028,
            audio_frames: 106868,
        }),
        ..Default::default()
    };
    assert_eq!(movie.timeline_frame(None), Some(5)); // Static capture.
    observe!(
        movie.timeline_frame(Some(Duration::from_nanos(333_666_667))) => Some(10),
        movie.timeline_frame(Some(Duration::from_secs(20))) => Some(99),
    );
    movie.active = false;
    assert_eq!(movie.timeline_frame(Some(Duration::ZERO)), None);
}

pub(crate) fn fixture() -> App {
    let root = asset_root();
    let options = RunOptions {
        skip_intro: false,
        record_title_ticks: 1000,
        ..run_options(&root)
    };
    let library = crate::test_support::installed_library().expect("import Steam assets first");
    let mut movie = Playback::load(&library, &options).expect("import Steam assets first");
    let asset = movie.asset.as_ref().unwrap();
    let mut app = App::new();
    app.init_resource::<Assets<Image>>()
        .init_resource::<Assets<TitleText>>();
    movie.texture = app.add_asset(surface_image(asset.width, asset.height));
    let material = app.add_asset(TitleText {
        source: movie.texture.clone(),
        opacity_pulse: Vec4::X,
    });
    let (title, _) = resonance_content::startup::capture(&mut library.snapshot(), false).unwrap();
    let manifest = title.artwork;
    let mut field = FieldAssets::default();
    field.ready = true;
    let audio = PlaybackAssets::load_in(&library, Diagnostics::new(true)).unwrap();
    // Keep graphics prefetch disabled in this headless movie and mixer fixture.
    app.add_plugins(MinimalPlugins)
        .insert_resource(crate::diagnostics::Diagnostics(Diagnostics::new(true)))
        .add_message::<AppExit>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<Controls>()
        .init_resource::<Clock>()
        .init_resource::<crate::boot::Playback>()
        .init_resource::<Resident>()
        .insert_resource(crate::timing::Ready(true))
        .init_resource::<MenuSounds>()
        .insert_resource(options)
        .insert_resource(movie)
        .insert_resource(Menu(Default::default()))
        .insert_resource(selector_tests::selector(None).unwrap())
        .insert_resource(field)
        .insert_resource(crate::PendingAudio(Some(audio)))
        .insert_resource(Art::new(&manifest, vec![]))
        .add_systems(
            Update,
            // One manual update represents a fixed title step followed by the
            // real Update ordering: movie completion, then title audio startup.
            (
                crate::timing::advance_clock,
                crate::advance,
                controls,
                update,
                crate::start_audio,
            )
                .chain(),
        );
    app.spawn_node((Camera::default(), MovieCamera));
    app.spawn_node((Transform::default(), MeshMaterial2d(material), MovieSurface));
    crate::audio::validate_startup(&app, true, true).unwrap();
    app
}

pub(crate) fn verify_surface(app: &mut App) {
    let movie = app.read_resource::<Playback>();
    let asset = movie.asset.as_ref().unwrap();
    let image = app.asset(&movie.texture);
    let resolution = app
        .world()
        .get_resource::<crate::display::Display>()
        .copied()
        .unwrap_or_default()
        .0;
    let size = movie_scale(asset.width, asset.height, resolution);
    let texture = movie.texture.clone();
    observe!(
        image.size() => UVec2::new(asset.width, asset.height),
        image.data.as_ref().unwrap().len() => asset.width as usize * asset.height as usize * 4,
    );
    let (surface, material) = app
        .world_mut()
        .query_filtered::<(&Transform, &MeshMaterial2d<TitleText>), With<MovieSurface>>()
        .single(app.world())
        .unwrap();
    assert_eq!(surface.scale, size);
    assert_eq!(
        app.asset(&material.0).source,
        texture,
        "movie surface must bind the image receiving decoded frames"
    );
}

#[test]
#[ignore = "requires locally cooked fields; no window or audio device"]
fn movie_play_time_excludes_preparation_and_pause() {
    let mut app = App::new();
    app.init_resource::<Clock>()
        .init_resource::<Playback>()
        .init_resource::<crate::boot::Playback>()
        .init_resource::<Resident>()
        // Field movies use field residency, independently of title readiness.
        .insert_resource(crate::timing::Ready(false))
        .insert_resource(Session::installed().unwrap());
    let started = app.read_resource::<Session>().field().events.tick();
    let player = app.world_mut().spawn_empty().id();
    for (resident, active, presenting, paused, expected) in [
        (false, true, true, false, 0),
        (true, true, false, false, 0),
        (true, true, true, false, 60),
        (true, true, true, true, 60),
        (true, false, false, false, 60),
    ] {
        app.read_resource::<Resident>()
            .active
            .store(resident, std::sync::atomic::Ordering::Release);
        let mut movie = app.edit_resource::<Playback>();
        movie.active = active;
        movie.output = presenting.then(|| (player, Instant::now()));
        movie.paused = paused;
        for _ in 0..60 {
            app.run_once(crate::timing::advance_clock);
        }
        let field = &app.read_resource::<Session>().field();
        observe!(field.play_time.total() => expected, field.events.tick() => started);
    }
}

#[test]
#[ignore = "requires the imported opening and title assets"]
fn skip_cancels_the_decoder_and_does_not_reveal_the_next_menu() {
    let mut app = fixture();
    app.edit_resource::<Clock>().0 = resonance_game::clock::PresentationClock::new(2364);
    let pending = &mut app.edit_resource::<Controls>().title;
    pending.held.accept = true;
    pending.pressed.accept = true;
    pending.pressed.reveal = true;
    app.edit_resource::<ButtonInput<KeyCode>>()
        .press(KeyCode::Enter);
    app.update();
    let movie = app.read_resource::<Playback>();
    let pending = &app.read_resource::<Controls>().title;
    observe!("opening skip";
        !movie.active && movie.stream.is_none();
        app.read_resource::<MenuSounds>().control.is_some(), "title audio was deferred past movie skip";
        !movie.completed_naturally, "skip was reported as natural movie completion";
        app.read_resource::<Menu>().0.tick => 0;
        app.read_resource::<Clock>().0.tick() => 2364;
        selector_tests::sample(app.world(), "revealed") => 0, "movie skip leaked into the title controller";
        pending.held.accept && !pending.pressed.accept;
        app.should_exit().is_none();
    );
    app.update();
    assert_eq!(app.read_resource::<Menu>().0.tick, 1);
    assert_eq!(selector_tests::sample(app.world(), "revealed"), 0);
    verify_title_source(&mut app);
}

/// Inspect the source spawned by the actual handoff system. Decode directly;
/// neither this helper nor the fixture installs an audio-device plugin.
fn verify_title_source(app: &mut App) {
    let source = app
        .world_mut()
        .query::<&mut AudioPlayer<GameAudio>>()
        .single_mut(app.world_mut())
        .unwrap()
        .source
        .take()
        .unwrap();
    let root = &app.read_resource::<RunOptions>().assets;
    let prepared = PlaybackAssets::load(root, Diagnostics::new(true)).unwrap();
    let (expected, _expected_control) =
        prepared.session(!app.read_resource::<RunOptions>().skip_intro);
    let mut expected = expected.decoder();
    let mut output = source.decoder();
    let actual = output.samples(16000 * 2);
    for (index, (sample, reference)) in actual
        .iter()
        .zip(expected.samples(actual.len()))
        .enumerate()
    {
        observe!(format_args!("handoff sample {index}"); sample.is_finite(); *sample => reference;);
    }
    assert!(
        actual.iter().any(|&sample| sample != 0.),
        "handoff title source remained silent"
    );
    let control = app.read_resource::<MenuSounds>().control.as_ref().unwrap();
    assert_eq!(control.rendered_frames(), 16000);
    drop(output);
    assert!(
        control.play("navigate").is_err(),
        "handoff source did not close requests"
    );
}

fn script_movie_fixture() -> (App, resonance_events::Operation) {
    let mut app = fixture();
    // An already completed startup movie leaves its reusable surface behind.
    app.edit_resource::<Playback>().active = false;
    app.insert_resource(selector_tests::revealed(0));
    app.edit_resource::<Controls>().title.pressed.accept = true;
    app.run_once(crate::advance);
    assert!(app.world().contains_resource::<new_game::Request>());
    app.wait_for::<Session>(true, |app| new_game::transition(app.world_mut()));
    let assert_field = |session: &Session, map| {
        let field = session
            .data()
            .namespace
            .native_key::<resonance_content::field::document::Definition>(map)
            .unwrap();
        assert_eq!(session.field_key(), Some(&field));
    };
    assert_field(app.read_resource(), 5);
    for _ in 0..1000 {
        {
            let mut session = app.edit_resource::<Session>();
            let field = session.field();
            let choice = field.events.world.choices.get(&1);
            let choose = choice.is_some_and(|c| c.operation.is_pending())
                && field
                    .dialogue
                    .get(&1)
                    .is_some_and(|dialogue| dialogue.fully_revealed());
            let selected = choice.map(|c| c.selection.lines().unwrap().selected_line);
            session
                .field_mut()
                .step(resonance_game::field::FieldInput {
                    direction: if choose && selected == Some(0) {
                        [0., -1.]
                    } else {
                        [0.; 2]
                    },
                    pressed_buttons: Buttons::default()
                        .with(Button::Accept, choose && selected == Some(1)),
                    ..Default::default()
                })
                .unwrap();
        }
        app.run_once(new_game::transition);
        app.wait_for::<new_game::Request>(false, |app| app.run_once(new_game::transition));
        if app
            .read_resource::<Session>()
            .events
            .world
            .blocked_by_movie()
        {
            // Model a resident field so the pending movie alone holds both clocks.
            app.read_resource::<Resident>()
                .active
                .store(true, std::sync::atomic::Ordering::Release);
            let clock = app.read_resource::<Clock>().0.tick();
            let played = app.read_resource::<Session>().play_time;
            app.wait(
                30,
                "movie preparation stalled",
                |app| app.read_resource::<Playback>().active,
                |app| {
                    app.run_once(crate::timing::advance_clock);
                    app.run_once(new_game::advance);
                    assert!(app.should_exit().is_none(), "movie preparation failed");
                },
            );
            observe!(
                app.read_resource::<Clock>().0.tick() => clock,
                app.read_resource::<Session>().play_time => played,
            );
            break;
        }
    }
    let session = app.read_resource::<Session>();
    assert_field(session, 340);
    assert!(!session.ready_for_field);
    assert!(session.field().events.world.blocked_by_movie());
    let completion = session
        .events
        .world
        .movie
        .as_ref()
        .unwrap()
        .operation
        .clone();
    let movie = app.read_resource::<Playback>();
    assert!(movie.active);
    assert_eq!(movie.resource, Some(1));
    assert!(app.read_resource::<crate::PendingAudio>().0.is_none());
    (app, completion)
}

#[test]
#[ignore = "requires locally cooked classroom/story movie; never opens an audio device"]
fn new_game_confirm_opens_script_movie_and_preserves_the_field_session() {
    let (mut app, completion) = script_movie_fixture();
    // The same Enter that confirmed New Game must not immediately skip it.
    for fresh in [false, true] {
        let mut input = app.edit_resource::<ButtonInput<KeyCode>>();
        if fresh {
            input.release(KeyCode::Enter);
            input.clear();
        }
        input.press(KeyCode::Enter);
        app.run_once(controls);
        app.run_once(update);
        observe!(app.read_resource::<Playback>().active => !fresh, completion.is_pending() => !fresh);
    }
    assert_eq!(
        completion.progress().outcome,
        Some(resonance_events::Outcome::Completed(None))
    );
    app.run_once(crate::new_game::movie_handoff);
    assert!(app.read_resource::<Session>().ready_for_field);
    app.run_once(crate::start_audio);
    observe!(app.world_mut().query::<&AudioPlayer<GameAudio>>().iter(app.world()).count() => 0);
}

fn movie_decoder(name: &str) -> Result<MovieStream> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../media/tests/data")
        .join(name);
    MovieStream::open(
        &path.with_extension("m1v"),
        &path.with_extension("flac"),
        Some(SOURCE_RATE),
    )
}

#[test]
fn small_audio_packets_prepare_by_sample_lookahead() -> Result<()> {
    let prepared = Prepared::prepare(
        resonance_content::movie::Key::new("movies/motion")?,
        Vec::new(),
        movie_decoder("motion")?,
        || false,
    )?;
    let stream = prepared.stream;
    let buffered = stream.audio().buffered();
    observe!(
        prepared.frames.len() => stream.format.video_lookahead(),
        !stream.complete(), buffered >= u64::from(SOURCE_RATE) / 2,
        buffered < u64::from(SOURCE_RATE) / 2 + 65536,
    );
    // Verify that the half-second prefix genuinely spans many small packets.
    let mut reader = resonance_audio::flac::Reader::from_bytes(include_bytes!(
        "../../../media/tests/data/motion.flac"
    ))?;
    let mut samples = Vec::new();
    let mut packets = 0;
    while samples.len() < stream.format.sample_rate as usize {
        let start = (samples.len() / 2) as u32;
        assert_eq!(reader.append_block(start, &mut samples)?, start);
        observe!(
            samples.len().is_multiple_of(2),
            samples.len() > 2 * start as usize
        );
        packets += 1;
    }
    assert!(packets > 64, "fixture must exercise small FLAC packets");
    Ok(())
}

#[test]
fn named_opening_prepares_short_movies_and_preserves_cancellation() -> Result<()> {
    let root = Overlay::base()?;
    root.write(
        "movies/short/movie.jsonc",
        br#"{"file":"movies/short/movie.m1v","audio":"movies/short/audio.flac"}"#,
    )?;
    // A mod's additional selector does not opt into alternating openings.
    root.write(
        "bindings/movies.jsonc",
        br#"{"0":"movies/short","13":"movies/short"}"#,
    )?;
    let key = resonance_content::movie::Key::new("movies/short")?;
    root.write(
        "movies/short/movie.m1v",
        include_bytes!("../../../media/tests/data/short.m1v"),
    )?;
    root.write(
        "movies/short/audio.flac",
        include_bytes!("../../../media/tests/data/short.flac"),
    )?;
    let library = root.library()?;
    assert!(Prepared::capture(&mut library.prepare(Default::default(), &|| true), &key).is_err());
    let prepared = Prepared::capture(&mut library.snapshot(), &key)?;
    observe!(
        prepared.stream.format.audio_frames => 320,
        prepared.frames.len() => 1,
        // The entire 8 kHz track is queued. Its 40 ms must survive conversion
        // and filter drain, even with no new audio packets.
        prepared.stream.audio().finished(),
        prepared.stream.audio().buffered() => 1281,
    );
    // Test the decoder loop independently of the number of snapshot reads.
    crate::audio::fixtures::rejected(
        Prepared::prepare(key.clone(), prepared.subtitles, prepared.stream, || true),
        "movie preparation cancelled",
    );
    let options = RunOptions {
        skip_intro: false,
        ..run_options(root.path())
    };
    let movie = Playback::load(&library, &options)?;
    assert!(movie.active);
    assert_eq!(movie.resource, Some(0));
    assert_eq!(movie.asset.unwrap().sample_rate, 8000);
    assert_eq!(movie.video_timestamps()?, [Duration::ZERO]);
    assert!(movie.subtitles.is_empty());

    // Captions belong to the selected movie and use the effective dialogue font.
    use resonance_content::font::{BitmapFont, DialogueArt, SelectionArt, UiTexture};
    const FONT: &str = "fonts/subtitles/font.jsonc";
    let image = UiTexture {
        path: "fonts/subtitles/atlas.ktx2".into(),
        width: 1,
        height: 1,
    };
    let mut font =
        crate::field_ui::fixture::font(1, [0, 0, 1, 1], "Ready".chars().map(|ch| (ch, 1)));
    font.texture = image.path.clone();
    root.save(FONT, &font)?;
    let atlas = resonance_formats::ktx2::encode_rgba8(1, 1, &[255; 4])?;
    root.write(&image.path, &atlas)?;
    root.save(
        "ui/dialogue.jsonc",
        &DialogueArt {
            glyph_widths: Default::default(),
            layout: Default::default(),
            font: FONT.into(),
            textures: vec![image.clone(); 9],
            cursor: image.clone(),
            selection: SelectionArt {
                mode: 0,
                color: [255; 4],
                row_offsets: [0; 9],
                bob_amplitude: 0.,
                bob_step: 0.,
            },
        },
    )?;
    let definition = serde_json::json!({
        "file":"movies/short/movie.m1v","audio":"movies/short/audio.flac",
        "subtitles":[{"frame":1,"lines":[{"position":[0,0],"text":"Ready"}]}]
    });
    root.save(&key.entry_path(), &definition)?;
    let selected_library = root.library()?;
    let mut snapshot = selected_library.snapshot();
    let prepared = Prepared::capture(&mut snapshot, &key)?;
    assert_eq!(prepared.subtitles.len(), 1);
    assert_eq!(prepared.subtitles[0].lines[0].text, "Ready");
    assert!(snapshot.contains_key(FONT));
    assert!(snapshot.contains_key(&image.path));
    let frozen = resonance_content::prepared::Files::from_snapshot(snapshot)?;
    assert_eq!(&*frozen.read(&image.path)?, atlas);

    let layer = Overlay::empty()?;
    font.glyphs.remove(&'y');
    layer.save(FONT, &font)?;
    let changed = root.modded("subtitle font", &layer)?;
    crate::audio::fixtures::rejected(
        Prepared::capture(&mut changed.prepare(Default::default(), &|| false), &key),
        "glyph 'y'",
    );
    assert!(frozen.json::<BitmapFont>(FONT)?.glyphs.contains_key(&'y'));
    for subtitles in [
        serde_json::json!([]),
        serde_json::json!({"version":0,"movie":1,"cues":[]}),
    ] {
        let mut invalid = definition.clone();
        invalid["subtitles"] = subtitles;
        root.save(&key.entry_path(), &invalid)?;
        assert!(root.library().is_err());
    }
    // The public title loader uses only named entry points and current stream
    // facts. No movies/0.json, recorded hash or frame count exists in this fixture.
    Ok(())
}

#[test]
fn replacement_reaches_the_mixer_and_drains_a_full_video_queue_after_audio() -> Result<()> {
    check_replacement_after_audio(false)?;
    check_replacement_after_audio(true)
}

pub(crate) fn start_replacement(app: &mut App) -> Result<Entity> {
    let mut stream = movie_decoder("alternate")?;
    let format = stream.format;
    // Exercise the two-frame lookahead at 4K with small decoded pictures.
    stream.format = Format {
        width: 3840,
        height: 2160,
        ..format
    };
    let prepared = Prepared::prepare(Key::new("movies/alternate")?, Vec::new(), stream, || false)?;
    assert_eq!(format.sample_rate, 48_000);
    app.init_resource::<Assets<Image>>()
        .insert_resource(crate::timing::Ready(true))
        .init_resource::<crate::boot::Playback>()
        .init_resource::<Controls>()
        .init_resource::<Assets<TitleText>>()
        .add_message::<AppExit>();
    let texture = app.add_asset(surface_image(format.width, format.height));
    app.insert_resource(Playback {
        active: true,
        asset: Some(prepared.stream.format),
        texture,
        stream: Some(prepared.stream),
        frames: prepared.frames,
        ..Default::default()
    });
    let surface = app.spawn_node((
        Transform::default(),
        MeshMaterial2d::<TitleText>(Handle::default()),
        MovieSurface,
    ));
    let started = Instant::now();
    while !app.read_resource::<Playback>().is_presenting() {
        app.run_once(update);
        assert!(app.should_exit().is_none());
        assert!(started.elapsed() < Duration::from_secs(5));
        thread::sleep(Duration::from_millis(1));
    }
    Ok(surface)
}

fn check_replacement_after_audio(capture: bool) -> Result<()> {
    let mut app = App::new();
    let surface = start_replacement(&mut app)?;
    let started = Instant::now();
    // Simulate the last two pictures falling after the 80 ms audio clock.
    // The decoder's EOF event is still behind the full presentation queue.
    observe!(app.component::<Transform>(surface).scale => Vec3::new(640., 360., 1.));
    {
        let mut movie = app.edit_resource::<Playback>();
        observe!(movie.frames.len() => 2, !movie.ended);
        for frame in &mut movie.frames {
            frame.timestamp += Duration::from_millis(90);
        }
        if capture {
            movie.schedule_capture(Duration::from_millis(90));
            movie.schedule_capture(Duration::from_millis(130));
        }
    }
    let (mixer, mut output) = resonance_audio::playback::Offline::new();
    crate::audio_output::attach::<MovieAudio>(app.world_mut(), &mixer)?;
    // 80 ms at 32028 Hz rounds to 2562 stereo frames, then the sink reads EOF.
    let samples: Vec<_> = output.by_ref().take(2563 * 2).collect();
    observe!(samples.len() => 2563 * 2, samples[200] < -0.5 && samples[201] > 0.5);
    let movie = app.read_resource::<Playback>();
    let sink = app.component::<AudioSink>(movie.output.unwrap().0);
    observe!(sink.0.rendered_frames() => 2562, sink.empty());
    if capture {
        // The offline clock passed both targets. Each picture must survive
        // the additional zero-time updates needed for GPU readback.
        for frame in [0, 1] {
            for _ in 0..3 {
                app.run_once(update);
                let movie = app.read_resource::<Playback>();
                observe!(movie.active, movie.presented_frame => Some(frame));
            }
            app.edit_resource::<Playback>().release_capture();
        }
    }
    while app.read_resource::<Playback>().active {
        app.run_once(update);
        assert!(started.elapsed() < Duration::from_secs(5));
        thread::sleep(Duration::from_millis(1));
    }
    let movie = app.read_resource::<Playback>();
    assert!(movie.completed_naturally);
    assert_eq!(movie.presented_frame, Some(1));
    assert_eq!(movie.dropped_frames, u64::from(!capture));
    Ok(())
}
