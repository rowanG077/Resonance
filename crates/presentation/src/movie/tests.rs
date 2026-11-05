//! Exercise the actual movie systems and native mixer without an output device.
use super::*;
use crate::native::MeshMaterial2d;
use crate::saves::title::selector_tests;
use crate::{Art, Clock, FieldAssets, Menu};
use resonance_events::input::{Button, Buttons};
use std::{fs, path::PathBuf, thread};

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
    use bevy::ecs::system::RunSystemOnce;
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
            let mut session = app.world_mut().resource_mut::<crate::new_game::Session>();
            let settings = &mut session
                .events_mut()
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
        let began = Instant::now();
        let entity = loop {
            app.world_mut().run_system_once(update).unwrap();
            if let Some(entity) = app.world().resource::<Playback>().audio_entity {
                break entity;
            }
            assert!(began.elapsed() < Duration::from_secs(30));
            thread::sleep(Duration::from_millis(1));
        };
        let handle = &app
            .world()
            .get::<AudioPlayer<MovieAudio>>(entity)
            .unwrap()
            .0;
        let mut audio = app
            .world()
            .resource::<Assets<MovieAudio>>()
            .get(handle)
            .unwrap()
            .clone();
        // Known PCM exposes attenuation even when the movie begins with silence.
        audio.buffer = Arc::new(AudioBuffer::default());
        audio.buffer.push(0, vec![0.75, -0.25, -0.5, 0.25]).unwrap();
        audio.buffer.finish();
        let samples: Vec<_> = audio.decoder().collect();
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
    assert_eq!(
        movie.timeline_frame(Some(Duration::from_nanos(333_666_667))),
        Some(10)
    );
    assert_eq!(
        movie.timeline_frame(Some(Duration::from_secs(20))),
        Some(99)
    );
    movie.active = false;
    assert_eq!(movie.timeline_frame(Some(Duration::ZERO)), None);
}

pub(crate) fn fixture() -> App {
    let root = std::env::var_os("RESONANCE_TEST_ASSETS").map_or_else(
        || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../local/steam-assets"),
        PathBuf::from,
    );
    let options = RunOptions {
        skip_intro: false,
        record_title_ticks: 1000,
        ..crate::test_support::run_options(&root)
    };
    let library =
        resonance_content::library::Library::open(&root, &[]).expect("import Steam assets first");
    let mut movie = Playback::load(&library, &options).expect("import Steam assets first");
    let asset = movie.asset.as_ref().unwrap();
    let mut images = Assets::<Image>::default();
    movie.texture = images.add(Image::new(
        Extent3d {
            width: asset.width,
            height: asset.height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        vec![0; asset.width as usize * asset.height as usize * 4],
        TextureFormat::Rgba8Unorm,
        default(),
    ));
    let mut materials = Assets::<TitleText>::default();
    let material = materials.add(TitleText {
        source: movie.texture.clone(),
        opacity_pulse: Vec4::X,
    });
    let (title, _) =
        resonance_content::startup::capture(&mut library.snapshot(), false, &|| false).unwrap();
    let manifest = title.artwork;
    let mut field = FieldAssets::default();
    field.ready = true;
    let audio = crate::audio::PlaybackAssets::load(
        &root,
        resonance_content::diagnostics::Diagnostics::new(true),
    )
    .unwrap();
    let mut app = App::new();
    // Keep graphics prefetch disabled in this headless movie and mixer fixture.
    app.add_plugins(MinimalPlugins)
        .insert_resource(images)
        .insert_resource(materials)
        .insert_resource(crate::diagnostics::Diagnostics(
            resonance_content::diagnostics::Diagnostics::new(true),
        ))
        .add_message::<AppExit>()
        .init_resource::<Assets<MovieAudio>>()
        .init_resource::<Assets<crate::audio::GameAudio>>()
        .init_resource::<Assets<crate::field_audio::FieldSource>>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<PendingInput>()
        .init_resource::<Clock>()
        .init_resource::<crate::boot::Playback>()
        .init_resource::<crate::loading::Resident>()
        .insert_resource(crate::timing::Ready(true))
        .init_resource::<crate::audio::MenuSounds>()
        .insert_resource(options)
        .insert_resource(movie)
        .insert_resource(Menu(Default::default()))
        .insert_resource(selector_tests::selector(None).unwrap())
        .insert_resource(field)
        .insert_resource(crate::PendingAudio(Some(audio)))
        .insert_resource(Art {
            manifest,
            images: Vec::new(),
        })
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
    app.world_mut().spawn((Camera::default(), MovieCamera));
    app.world_mut()
        .spawn((Transform::default(), MeshMaterial2d(material), MovieSurface));
    crate::audio::validate_startup(&app, true, true).unwrap();
    app
}

pub(crate) fn verify_surface(app: &mut App) {
    let movie = app.world().resource::<Playback>();
    let asset = movie.asset.as_ref().unwrap();
    let image = app
        .world()
        .resource::<Assets<Image>>()
        .get(&movie.texture)
        .unwrap();
    let resolution = app
        .world()
        .get_resource::<crate::display::Display>()
        .copied()
        .unwrap_or_default()
        .0;
    let size = movie_scale(asset.width, asset.height, resolution);
    let texture = movie.texture.clone();
    assert_eq!(image.size(), UVec2::new(asset.width, asset.height));
    assert_eq!(
        image.data.as_ref().unwrap().len(),
        asset.width as usize * asset.height as usize * 4
    );
    let (surface, material) = app
        .world_mut()
        .query_filtered::<(&Transform, &MeshMaterial2d<TitleText>), With<MovieSurface>>()
        .single(app.world())
        .unwrap();
    assert_eq!(surface.scale, size);
    assert_eq!(
        app.world()
            .resource::<Assets<TitleText>>()
            .get(&material.0)
            .unwrap()
            .source,
        texture,
        "movie surface must bind the image receiving decoded frames"
    );
}

#[test]
#[ignore = "requires locally cooked fields; no window or audio device"]
fn movie_play_time_excludes_preparation_and_pause() {
    use bevy::ecs::system::RunSystemOnce;
    let root = std::env::var_os("RESONANCE_TEST_ASSETS").map_or_else(
        || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../local/steam-assets"),
        PathBuf::from,
    );
    let mut app = App::new();
    app.init_resource::<Clock>()
        .init_resource::<Playback>()
        .init_resource::<crate::boot::Playback>()
        .init_resource::<crate::loading::Resident>()
        // Field movies use field residency, independently of title readiness.
        .insert_resource(crate::timing::Ready(false))
        .insert_resource(crate::new_game::Session::load(&root).unwrap());
    let started = app
        .world()
        .resource::<crate::new_game::Session>()
        .field()
        .events
        .tick();
    for (resident, active, presenting, paused, expected) in [
        (false, true, true, false, 0),
        (true, true, false, false, 0),
        (true, true, true, false, 60),
        (true, true, true, true, 60),
        (true, false, false, false, 60),
    ] {
        app.world()
            .resource::<crate::loading::Resident>()
            .active
            .store(resident, std::sync::atomic::Ordering::Release);
        let mut movie = app.world_mut().resource_mut::<Playback>();
        movie.active = active;
        movie.started = presenting.then(Instant::now);
        movie.paused = paused;
        for _ in 0..60 {
            app.world_mut()
                .run_system_once(crate::timing::advance_clock)
                .unwrap();
        }
        let field = &app.world().resource::<crate::new_game::Session>().field();
        assert_eq!(field.play_time.total(), expected);
        assert_eq!(field.events.tick(), started);
    }
}

#[test]
#[ignore = "requires the imported opening and title assets"]
fn skip_cancels_the_decoder_and_does_not_reveal_the_next_menu() {
    let mut app = fixture();
    app.world_mut().resource_mut::<Clock>().0 = resonance_game::clock::PresentationClock::new(2364);
    let mut pending = app.world_mut().resource_mut::<PendingInput>();
    pending.held.accept = true;
    pending.pressed.accept = true;
    pending.pressed.reveal = true;
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Enter);
    app.update();
    let movie = app.world().resource::<Playback>();
    assert!(!movie.active && movie.decoder.is_none());
    assert!(
        app.world()
            .resource::<crate::audio::MenuSounds>()
            .control
            .is_some(),
        "title audio was deferred past movie skip"
    );
    assert!(
        !movie.completed_naturally,
        "skip was reported as natural movie completion"
    );
    let menu = &app.world().resource::<Menu>().0;
    assert_eq!(menu.tick, 0);
    assert_eq!(app.world().resource::<Clock>().0.tick(), 2364);
    assert!(
        selector_tests::sample(app.world(), "revealed") == 0,
        "movie skip leaked into the title controller"
    );
    let pending = app.world().resource::<PendingInput>();
    assert!(pending.held.accept && !pending.pressed.accept);
    assert!(app.should_exit().is_none());
    app.update();
    assert_eq!(app.world().resource::<Menu>().0.tick, 1);
    assert_eq!(selector_tests::sample(app.world(), "revealed"), 0);
    verify_title_source(&mut app);
}

/// Inspect the source spawned by the actual handoff system. Decode directly;
/// neither this helper nor the fixture installs an audio-device plugin.
fn verify_title_source(app: &mut App) {
    let handle = app
        .world_mut()
        .query::<&AudioPlayer<crate::audio::GameAudio>>()
        .single(app.world())
        .unwrap()
        .0
        .clone();
    let source = app
        .world()
        .resource::<Assets<crate::audio::GameAudio>>()
        .get(&handle)
        .unwrap()
        .clone();
    let root = &app.world().resource::<RunOptions>().assets;
    let prepared = crate::audio::PlaybackAssets::load(
        root,
        resonance_content::diagnostics::Diagnostics::new(true),
    )
    .unwrap();
    let (expected, _expected_control) =
        prepared.session(!app.world().resource::<RunOptions>().skip_intro);
    let mut expected = expected.decoder();
    let mut output = source.decoder();
    let mut audible = false;
    for index in 0..16000 * 2 {
        let actual = output.next().expect("handoff audio stopped");
        let reference = expected.next().expect("prepared title audio stopped");
        assert!(actual.is_finite());
        assert_eq!(actual, reference, "handoff sample {index}");
        audible |= actual != 0.;
    }
    assert!(audible, "handoff title source remained silent");
    let control = app
        .world()
        .resource::<crate::audio::MenuSounds>()
        .control
        .as_ref()
        .unwrap();
    assert_eq!(control.rendered_frames(), 16000);
    output.stop();
    assert!(
        control.play("navigate").is_err(),
        "handoff source did not close requests"
    );
}

fn script_movie_fixture() -> (App, resonance_events::Operation) {
    use crate::new_game;
    use bevy::ecs::system::RunSystemOnce;
    let mut app = fixture();
    // An already completed startup movie leaves its reusable surface behind.
    app.world_mut().resource_mut::<Playback>().active = false;
    app.insert_resource(selector_tests::revealed(0));
    app.world_mut()
        .resource_mut::<PendingInput>()
        .pressed
        .accept = true;
    app.world_mut().run_system_once(crate::advance).unwrap();
    assert!(app.world().contains_resource::<new_game::Request>());
    let prepared = Instant::now();
    while !app.world().contains_resource::<new_game::Session>() {
        new_game::enter(app.world_mut());
        assert!(
            prepared.elapsed() < Duration::from_secs(30),
            "field preparation timed out"
        );
        thread::sleep(Duration::from_millis(1));
    }
    {
        let session = app.world().resource::<new_game::Session>();
        let expected = session
            .files()
            .library()
            .unwrap()
            .native_key::<resonance_content::field::document::Definition>(5)
            .unwrap();
        assert_eq!(session.field_key(), Some(&expected));
    }
    for _ in 0..1000 {
        {
            let mut session = app.world_mut().resource_mut::<new_game::Session>();
            let choose = session
                .field()
                .events
                .world
                .choices
                .get(&1)
                .is_some_and(|choice| {
                    choice.operation.is_pending()
                        && session
                            .field()
                            .dialogue
                            .get(&1)
                            .is_some_and(|d| d.fully_revealed())
                });
            let selected = session
                .field()
                .events
                .world
                .choices
                .get(&1)
                .map(|c| c.selection.lines().unwrap().selected_line);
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
        app.world_mut()
            .run_system_once(new_game::transition)
            .unwrap();
        let began = Instant::now();
        while app
            .world()
            .contains_resource::<crate::loading::FieldPending>()
        {
            assert!(began.elapsed().as_secs() < 30, "field preparation stalled");
            app.world_mut()
                .run_system_once(new_game::transition)
                .unwrap();
            thread::sleep(Duration::from_millis(1));
        }
        if app
            .world()
            .resource::<new_game::Session>()
            .field()
            .events
            .world
            .blocked_by_movie()
        {
            let start = Instant::now();
            while !app.world().resource::<Playback>().active {
                app.world_mut().run_system_once(new_game::advance).unwrap();
                assert!(app.should_exit().is_none(), "movie preparation failed");
                assert!(
                    start.elapsed() < Duration::from_secs(30),
                    "movie preparation stalled"
                );
                thread::sleep(Duration::from_millis(1));
            }
            break;
        }
    }
    let session = app.world().resource::<new_game::Session>();
    assert_eq!(
        session.field_key(),
        Some(
            &session
                .files()
                .library()
                .unwrap()
                .native_key::<resonance_content::field::document::Definition>(340)
                .unwrap()
        )
    );
    assert!(!session.ready_for_field);
    assert!(session.field().events.world.blocked_by_movie());
    let completion = session
        .field()
        .events
        .world
        .movie
        .as_ref()
        .unwrap()
        .operation
        .clone();
    let movie = app.world().resource::<Playback>();
    assert!(movie.active);
    assert_eq!(movie.resource, Some(1));
    assert!(app.world().resource::<crate::PendingAudio>().0.is_none());
    (app, completion)
}

#[test]
#[ignore = "requires locally cooked classroom/story movie; never opens an audio device"]
fn new_game_confirm_opens_script_movie_and_preserves_the_field_session() {
    use bevy::ecs::system::RunSystemOnce;
    let (mut app, completion) = script_movie_fixture();
    // The same Enter that confirmed New Game must not immediately skip it.
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Enter);
    app.world_mut().run_system_once(controls).unwrap();
    app.world_mut().run_system_once(update).unwrap();
    assert!(app.world().resource::<Playback>().active);
    assert!(completion.is_pending());

    {
        let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        input.release(KeyCode::Enter);
        input.clear();
        input.press(KeyCode::Enter);
    }
    app.world_mut().run_system_once(controls).unwrap();
    app.world_mut().run_system_once(update).unwrap();
    assert!(!app.world().resource::<Playback>().active);
    assert_eq!(
        completion.progress().outcome,
        Some(resonance_events::Outcome::Completed(None))
    );
    app.world_mut()
        .run_system_once(crate::new_game::movie_handoff)
        .unwrap();
    assert!(
        app.world()
            .resource::<crate::new_game::Session>()
            .ready_for_field
    );
    app.world_mut().run_system_once(crate::start_audio).unwrap();
    assert_eq!(
        app.world_mut()
            .query::<&AudioPlayer<crate::audio::GameAudio>>()
            .iter(app.world())
            .count(),
        0
    );
}

#[test]
fn small_audio_packets_prepare_by_sample_lookahead() -> Result<()> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../media/tests/data/motion.m1v");
    let prepared = Prepared::prepare(
        resonance_content::movie::Key::new("movies/motion")?,
        Vec::new(),
        MovieDecoder::open(&path, &path.with_extension("flac"))?,
        || false,
    )?;
    let target = prepared.decoder.format().sample_rate as usize;
    let mut samples = 0;
    let mut chunks = 0;
    let mut video = 0;
    for event in &prepared.events {
        match event {
            MovieEvent::Audio(chunk) => {
                assert_eq!(chunk.start_frame, samples as u64 / 2);
                assert!(samples < target, "PCM must stop at the sample target");
                assert!(!chunk.samples.is_empty() && chunk.samples.len().is_multiple_of(2));
                samples += chunk.samples.len();
                chunks += 1;
            }
            MovieEvent::Video(_) => video += 1,
            MovieEvent::End => panic!("preparation must retain the live decoder"),
        }
    }
    assert_eq!(video, prepared.decoder.format().video_lookahead());
    assert!(samples >= target);
    assert!(
        samples < target + 65536 * 2,
        "at most one validated stereo block may overshoot"
    );
    assert!(chunks > 64, "fixture must exercise small FLAC packets");
    Ok(())
}

#[test]
fn named_opening_prepares_short_movies_and_preserves_cancellation() -> Result<()> {
    use resonance_content::library::Library;
    let root = tempfile::tempdir()?;
    fs::create_dir_all(root.path().join("movies/short"))?;
    fs::write(
        root.path().join(resonance_content::library::DESCRIPTOR),
        &serde_json::to_vec(&resonance_content::library::Descriptor {
            version: resonance_content::library::VERSION,
            game: resonance_content::library::GAME.into(),
        })?,
    )?;
    fs::write(
        root.path().join("movies/short/movie.jsonc"),
        br#"{"file":"movies/short/movie.m1v","audio":"movies/short/audio.flac"}"#,
    )?;
    fs::create_dir(root.path().join("bindings"))?;
    // A mod's additional selector does not opt into alternating openings.
    fs::write(
        root.path().join("bindings/movies.jsonc"),
        br#"{"0":"movies/short","13":"movies/short"}"#,
    )?;
    let key = resonance_content::movie::Key::new("movies/short")?;
    fs::write(
        root.path().join("movies/short/movie.m1v"),
        include_bytes!("../../../media/tests/data/short.m1v"),
    )?;
    fs::write(
        root.path().join("movies/short/audio.flac"),
        include_bytes!("../../../media/tests/data/short.flac"),
    )?;
    let library = Library::open(root.path(), &[])?;
    assert!(Prepared::capture(&mut library.snapshot(), &key, || true).is_err());
    let calls = std::cell::Cell::new(0);
    let error = Prepared::capture(&mut library.snapshot(), &key, || {
        calls.set(calls.get() + 1);
        calls.get() > 1
    })
    .err()
    .context("cancellation after stream admission was ignored")?;
    assert!(error.to_string().contains("cancelled"));
    let prepared = Prepared::capture(&mut library.snapshot(), &key, || false)?;
    assert_eq!(prepared.decoder.format().audio_frames, 320);
    assert_eq!(
        prepared
            .events
            .iter()
            .filter(|event| matches!(event, MovieEvent::Video(_)))
            .count(),
        1
    );
    let samples: usize = prepared
        .events
        .iter()
        .filter_map(|event| match event {
            MovieEvent::Audio(chunk) => Some(chunk.samples.len()),
            _ => None,
        })
        .sum();
    assert_eq!(samples, 640);
    // The entire 8 kHz track is already in the preparation queue. Its 40 ms
    // must survive conversion and filter drain, even with no new audio packets.
    let stream = MovieStream::start(prepared.decoder, prepared.events, SOURCE_RATE)?;
    stream.wait_for_audio(u64::from(SOURCE_RATE) / 2, Duration::from_secs(5))?;
    assert_eq!(stream.audio().buffered(), 1281);
    let options = RunOptions {
        skip_intro: false,
        ..crate::test_support::run_options(root.path())
    };
    let movie = Playback::load(&library, &options)?;
    assert!(movie.active);
    assert_eq!(movie.resource, Some(0));
    assert_eq!(movie.asset.unwrap().sample_rate, 8000);
    assert_eq!(movie.video_timestamps()?, [Duration::ZERO]);
    assert!(movie.subtitles.is_empty());

    // Captions belong to the selected movie and use the effective dialogue font.
    use resonance_content::font::{BitmapFont, DialogueArt, Glyph, SelectionArt, UiTexture};
    let write = |path: &str, value: serde_json::Value| -> Result<()> {
        let path = root.path().join(path);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(path, serde_json::to_vec(&value)?)?;
        Ok(())
    };
    let image = UiTexture {
        path: "fonts/subtitles/atlas.ktx2".into(),
        width: 1,
        height: 1,
    };
    let mut font = BitmapFont {
        texture: image.path.clone(),
        width: 1,
        height: 1,
        line_height: 1,
        glyphs: "Ready"
            .chars()
            .map(|c| {
                (
                    c,
                    Glyph {
                        rect: [0, 0, 1, 1],
                        advance: 1,
                    },
                )
            })
            .collect(),
    };
    write("fonts/subtitles/font.jsonc", serde_json::to_value(&font)?)?;
    let atlas = resonance_formats::ktx2::encode_rgba8(1, 1, &[255; 4])?;
    fs::write(root.path().join(&image.path), &atlas)?;
    write(
        "ui/dialogue.jsonc",
        serde_json::to_value(DialogueArt {
            glyph_widths: Default::default(),
            layout: Default::default(),
            font: "fonts/subtitles/font.jsonc".into(),
            textures: vec![image.clone(); 9],
            cursor: image.clone(),
            selection: SelectionArt {
                mode: 0,
                color: [255; 4],
                row_offsets: [0; 9],
                bob_amplitude: 0.,
                bob_step: 0.,
            },
        })?,
    )?;
    let definition = serde_json::json!({
        "file":"movies/short/movie.m1v","audio":"movies/short/audio.flac",
        "subtitles":[{"frame":1,"lines":[{"position":[0,0],"text":"Ready"}]}]
    });
    write(&key.entry_path(), definition.clone())?;
    let selected_library = Library::open(root.path(), &[])?;
    let mut snapshot = selected_library.snapshot();
    let prepared = Prepared::capture(&mut snapshot, &key, || false)?;
    assert_eq!(prepared.subtitles.len(), 1);
    assert_eq!(prepared.subtitles[0].lines[0].text, "Ready");
    assert!(snapshot.contains_key("fonts/subtitles/font.jsonc"));
    assert!(snapshot.contains_key(&image.path));
    let frozen =
        resonance_content::prepared::Files::from_snapshot(snapshot, || false, Default::default())?;
    assert_eq!(&*frozen.read(&image.path)?, atlas);

    let layer = tempfile::tempdir()?;
    font.glyphs.remove(&'y');
    fs::create_dir_all(layer.path().join("fonts/subtitles"))?;
    fs::write(
        layer.path().join("fonts/subtitles/font.jsonc"),
        serde_json::to_vec(&font)?,
    )?;
    let changed = Library::open(
        root.path(),
        &[resonance_content::library::Mod {
            name: "subtitle font".into(),
            root: layer.path().into(),
        }],
    )?;
    let error = Prepared::capture(&mut changed.snapshot(), &key, || false)
        .err()
        .context("movie accepted a missing selected caption glyph")?;
    assert!(format!("{error:#}").contains("glyph 'y'"), "{error:#}");
    assert!(
        frozen
            .json::<BitmapFont>("fonts/subtitles/font.jsonc")?
            .glyphs
            .contains_key(&'y')
    );
    for subtitles in [
        serde_json::json!([]),
        serde_json::json!({"version":0,"movie":1,"cues":[]}),
    ] {
        let mut invalid = definition.clone();
        invalid["subtitles"] = subtitles;
        write(&key.entry_path(), invalid)?;
        assert!(Library::open(root.path(), &[]).is_err());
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

fn check_replacement_after_audio(capture: bool) -> Result<()> {
    use bevy::ecs::system::RunSystemOnce;
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../media/tests/data/alternate.m1v");
    let decoder = MovieDecoder::open(&path, &path.with_extension("flac"))?;
    let format = decoder.format();
    assert_eq!(format.sample_rate, 48_000);
    let mut images = Assets::<Image>::default();
    let movie = Playback {
        active: true,
        // Exercise the two-frame lookahead at 4K with small decoded pictures.
        asset: Some(Format {
            width: 3840,
            height: 2160,
            ..format
        }),
        texture: images.add(surface_image(format.width, format.height)),
        decoder: Some(decoder),
        ..Default::default()
    };
    let mut app = App::new();
    app.insert_resource(movie)
        .insert_resource(images)
        .insert_resource(crate::timing::Ready(true))
        .init_resource::<crate::boot::Playback>()
        .init_resource::<PendingInput>()
        .init_resource::<Assets<MovieAudio>>()
        .init_resource::<Assets<TitleText>>()
        .add_message::<AppExit>();
    let surface = app
        .world_mut()
        .spawn((
            Transform::default(),
            MeshMaterial2d::<TitleText>(Handle::default()),
            MovieSurface,
        ))
        .id();
    let started = Instant::now();
    while !app.world().resource::<Playback>().is_presenting() {
        app.world_mut().run_system_once(update).unwrap();
        assert!(app.should_exit().is_none());
        assert!(started.elapsed() < Duration::from_secs(5));
        thread::sleep(Duration::from_millis(1));
    }

    // Simulate the last two pictures falling after the 80 ms audio clock.
    // The decoder's EOF event is still behind the full presentation queue.
    assert_eq!(
        app.world().get::<Transform>(surface).unwrap().scale,
        Vec3::new(640., 360., 1.)
    );
    {
        let mut movie = app.world_mut().resource_mut::<Playback>();
        assert_eq!(movie.frames.len(), 2);
        assert!(!movie.ended);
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
    assert!(samples[200] < -0.5 && samples[201] > 0.5);
    let movie = app.world().resource::<Playback>();
    let sink = app
        .world()
        .get::<AudioSink>(movie.audio_entity.unwrap())
        .unwrap();
    assert_eq!(sink.0.rendered_frames(), 2562);
    assert!(sink.empty());
    if capture {
        // The offline clock passed both targets. Each picture must survive
        // the additional zero-time updates needed for GPU readback.
        for frame in [0, 1] {
            for _ in 0..3 {
                app.world_mut().run_system_once(update).unwrap();
                let movie = app.world().resource::<Playback>();
                assert!(movie.active);
                assert_eq!(movie.presented_frame, Some(frame));
            }
            app.world_mut().resource_mut::<Playback>().release_capture();
        }
    }
    while app.world().resource::<Playback>().active {
        app.world_mut().run_system_once(update).unwrap();
        assert!(started.elapsed() < Duration::from_secs(5));
        thread::sleep(Duration::from_millis(1));
    }
    let movie = app.world().resource::<Playback>();
    assert!(movie.completed_naturally);
    assert_eq!(movie.presented_frame, Some(1));
    assert_eq!(movie.dropped_frames, u64::from(!capture));
    Ok(())
}
