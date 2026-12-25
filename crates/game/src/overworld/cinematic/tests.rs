use super::*;
use resonance_content::overworld::*;

fn fixture() -> Cinematic {
    Cinematic {
        world: World::Sylvarant,
        return_state: None,
        sky: true,
        camera_shake: None,
        completion: Default::default(),
        camera: resonance_content::camera_motion::CameraMotion::from_keys(&[
            CameraKey::looking_at(0., [0.; 3], [0.; 3]),
            CameraKey::looking_at(2., [4.; 3], [2.; 3]),
        ])
        .unwrap(),
        actors: Default::default(),
        dialogue: vec![CinematicDialogue {
            tick: 2,
            duration: 8,
            speaker: resonance_content::characters::Key::new("characters/lloyd").unwrap(),
            voice: resonance_content::sound::Key::new("audio/sounds/fixture-line").unwrap(),
            text: "fixture".into(),
        }],
        presentation: CinematicPresentation {
            fog_color: None,
            fade: CinematicFade {
                white: true,
                end_rate: 128,
                intro_rate: None,
                flashes: vec![],
            },
            initial_audio: vec![CinematicAudio::Sound {
                sound: resonance_content::sound::Key::new("audio/sounds/fixture-loop").unwrap(),
                pan: 20,
                volume: 30,
                slot: Some(7),
                repeat: true,
            }],
            audio: vec![],
            end_audio: vec![CinematicAudio::Stop { slot: 7 }],
            actors: Default::default(),
        },
    }
}

fn playback(definition: Cinematic) -> Result<Playback> {
    // No scene-specific code should override the recipe for scene 525.
    Playback::new(
        resonance_content::overworld::document::cinematics::Key::new("world/cinematics/fixture")?,
        Some(525),
        Arc::new(definition),
        SceneDestination::Field {
            field: resonance_content::field::document::Key::new("fields/fixture")?,
            position: [0.; 3],
            heading: 0.,
        },
    )
}

#[test]
fn prepared_audio_preserves_phase_order_duplicates_and_owned_end_stop() -> Result<()> {
    let mut definition = fixture();
    let sound = CinematicAudio::Sound {
        sound: resonance_content::sound::Key::new("audio/sounds/fixture-beat")?,
        pan: 64,
        volume: 127,
        slot: None,
        repeat: false,
    };
    definition.presentation.audio = vec![
        CinematicAudioEvent {
            tick: 2,
            before_dialogue: true,
            action: sound.clone(),
        },
        CinematicAudioEvent {
            tick: 2,
            before_dialogue: true,
            action: CinematicAudio::Volume {
                slot: 7,
                volume: 32,
            },
        },
        CinematicAudioEvent {
            tick: 2,
            before_dialogue: false,
            action: sound.clone(),
        },
        CinematicAudioEvent {
            tick: 2,
            before_dialogue: false,
            action: sound.clone(),
        },
        // Native tables can declare events after the camera has stopped.
        CinematicAudioEvent {
            tick: 5,
            before_dialogue: false,
            action: sound,
        },
    ];
    let mut playback = playback(definition)?;
    assert!(matches!(
        playback.initial_audio().as_slice(),
        [AudioCommand::Named(resonance_events::NamedAudioCommand::Sound {
            sound, pan:20, volume:30, slot:Some(7), repeat:true,
        })] if sound.as_str() == "audio/sounds/fixture-loop"
    ));
    let mut audio = vec![];
    assert!(!playback.step(&mut audio)?);
    assert!(audio.is_empty());
    assert!(!playback.step(&mut audio)?);
    assert!(matches!(
        audio.as_slice(),
        [
            AudioCommand::Named(resonance_events::NamedAudioCommand::Sound {sound:a, ..}),
            AudioCommand::SoundVolume {
                slot: 7,
                volume: 32
            },
            AudioCommand::Named(resonance_events::NamedAudioCommand::Voice {sound:v,..}),
            AudioCommand::Named(resonance_events::NamedAudioCommand::Sound {sound:b,..}),
            AudioCommand::Named(resonance_events::NamedAudioCommand::Sound {sound:c,..}),
        ] if [a,b,c].iter().all(|key| key.as_str() == "audio/sounds/fixture-beat")
            && v.as_str() == "audio/sounds/fixture-line"
    ));
    assert_eq!(playback.camera().position, [2.; 3]);
    audio.clear();
    assert!(!playback.step(&mut audio)?);
    assert!(!playback.step(&mut audio)?);
    assert!(matches!(audio.as_slice(), [AudioCommand::StopSound(7)]));
    assert_eq!(playback.fade(), (0., true));
    audio.clear();
    assert!(!playback.step(&mut audio)?);
    assert_eq!(playback.fade(), (128. / 255., true));
    assert!(playback.step(&mut audio)?);
    assert_eq!(playback.fade(), (1., true));
    assert_eq!(playback.ticks(), 4);
    assert!(audio.is_empty());
    Ok(())
}

#[test]
fn changed_fade_rate_controls_completion_without_a_scene_id_override() -> Result<()> {
    let mut definition = fixture();
    definition.presentation.fade.end_rate = 17;
    let mut playback = playback(definition)?;
    let mut audio = vec![];
    for _ in 0..18 {
        assert!(!playback.step(&mut audio)?);
    }
    assert_eq!(playback.fade(), (238. / 255., true));
    assert!(playback.step(&mut audio)?);
    assert_eq!(playback.fade(), (1., true));
    Ok(())
}
