//! Import the initial settings and timed events for Steam world cinematics.
use crate::prelude::*;
use crate::{audio_effects, audio_fields::Recordings, field_scene};
use resonance_content::{
    AppearanceTextures, ScenePart,
    camera_motion::CameraMotion,
    overworld::{self as world, document},
};

mod actors;
mod audio;
mod fade;
mod windows;

// All scenes have setup entries, but only the first twelve have
// per-frame updates.
fn setup(image: &PeImage, id: u16) -> Result<u32> {
    image.word(0x4afdbc + 4 * u32::from(id - 513))
}

fn update(image: &PeImage, id: u16) -> Result<Option<u32>> {
    let index = u32::from(id - 513);
    if index > u32::from(image.byte(0x4afe78)?) {
        return Ok(None);
    }
    Ok(Some(image.word(0x4b0da0 + index * 4)?))
}

fn is_crash(image: &PeImage, id: u16) -> Result<bool> {
    Ok(update(image, id)? == Some(0x4b049a))
}

fn presentation(
    image: &PeImage,
    id: u16,
    bindings: &NativeBindings<document::Presentation>,
    camera: String,
    actors: BTreeMap<u8, document::ModelKey>,
    presentation: world::CinematicPresentation,
    dialogue: Vec<world::CinematicDialogue>,
) -> Result<document::Presentation> {
    use document::cinematics::{Completion, CompletionEffect};
    let scene = u32::from(id);
    let index = scene - 513;
    // Each eNN.pac scene selects its own world. Two scenes skip loading
    // the usual sky.
    let scene_world = |index| -> Result<world::World> {
        Ok(world::World::try_from(image.byte(0x4af3e8 + index)?)?)
    };
    let sky = ![image.word(0x4be088)?, image.word(0x4be09c)?].contains(&scene);

    // Camera shake starts either when the scene begins or when the
    // scene crosses a specific tick.
    let camera_shake = if setup(image, id)? == 0x4afb45 {
        Some(0)
    } else if is_crash(image, id)? {
        native!(pe image; tick: u32 @ 0x4b07b8 =>
            tick == image.word(0x4b07bf)?, "cinematic shake thresholds differ");
        Some(tick)
    } else {
        None
    };

    let mut completion = Completion::default();
    if scene == image.word(0x4bf045)? {
        // This exit advances to the next scene and stores its world byte
        // in a 32-bit script global.
        native!(store = image.slice(0x4bf0ab, 3)? =>
            image.word(0x4b0dfc + index * 4)? == 0x4b0cdc
                && image.matches(0x4bf052, &[0x8d, 0x71, 1])? && store.starts_with(&[0x89, 0x41])
                && store[2].is_multiple_of(4),
            "unknown cinematic continuation");
        completion.next = Some(bindings.target(scene + 1)?.clone());
        completion.effects.push(CompletionEffect::SetGlobal {
            index: u16::from(store[2] / 4),
            value: i32::from(scene_world(index + 1)?.raw()),
        });
    } else if scene == image.word(0x4c4ac1)? {
        // Resume flight on the Rheairds when returning to the overworld.
        ensure!(
            image.matches(0x4c4ace, &[0x83, 0x0d, 8, 0x3f, 0xad, 0, 8])?,
            "unknown cinematic return mount"
        );
        completion.effects.push(CompletionEffect::SetReturnMount {
            mount: world::Mount::Rheairds,
        });
    }
    Ok(document::Presentation {
        world: scene_world(index)?,
        return_state: None,
        presentation,
        camera,
        actors,
        dialogue,
        sky,
        camera_shake,
        completion,
    })
}

fn opacity(image: &PeImage) -> Result<Vec<world::CinematicOpacity>> {
    ensure!(
        image.matches(
            0x4b0480,
            &[0x83, 0xc7, 4, 0x81, 0xc3, 0, 0x2d, 0, 0, 0x83, 0xff, 8]
        )?,
        "cinematic opacity actor stride changed"
    );
    read_rows(
        super::stack_array(image, -0x24, &[(0x4b0344, 7, 7), (0x4b037a, 1, 7)])?.chunks_exact(4),
        |row| {
            native! { le row;
                wide { begin: 0, end: 2 };
                check begin < end && end <= 36000, "invalid cinematic opacity window";
            }
            Ok(world::CinematicOpacity { begin, end })
        },
    )
}

fn dialogue(source: &Source, id: u16) -> Result<Vec<world::CinematicDialogue<u32, u8>>> {
    let image = &source.executable;
    if !is_crash(image, id)? {
        return Ok(Vec::new());
    }
    let bank = source.text()?;
    // Each line stores its starting opacity and duration together,
    // followed by the speaker ID.
    let styles = [
        0x4b051a, 0x4b0585, 0x4b05f0, 0x4b065b, 0x4b06c6, 0x4b0731, 0x4b079c, 0x4b0856, 0x4b08d0,
    ];
    native!(pe image; u32 { captions: 0x8df978 + source.language.slot() * 4, voice: 0x4b04de });
    read_rows(
        image.rows::<12>(0x8df990, styles.len())?.iter().zip(styles),
        |(row, at)| {
            instruction!(image, at, "unknown cinematic dialogue style at {at:#x}";
                [0x66, 0xc7, 0x86, 0x98, 0xf8, 9, 0, 0] => duration: u8,
                [0xc6, 0x86, 0x9a, 0xf8, 9, 0] => speaker: u8);
            let text = image.word(captions + word(row, 8)? * 4)?;
            Ok(world::CinematicDialogue {
                tick: word(row, 0)?,
                duration: u16::from(duration),
                speaker,
                voice: voice
                    .checked_add(word(row, 4)?)
                    .context("world dialogue voice overflow")?,
                text: bank.menu(text, encoding_rs::WINDOWS_1252)?,
            })
        },
    )
}

type Scenes = BTreeMap<u16, world::CinematicPresentation<i16>>;

pub(super) fn rules(image: &PeImage, effects: &mut BTreeSet<u32>) -> Result<Scenes> {
    ensure!(
        image.text(0x86ff58)? == "e%02d.pac",
        "cinematic source filename template changed"
    );
    let windows = windows::read(image)?;
    let fog_scene = image.word(0x4b7786)?;
    let fog_color = super::fog_color(image, 0x4b77d8, 0x4b77da)?;
    read_table(513..=526, |id| {
        let mut presentation = world::CinematicPresentation {
            fog_color: (u32::from(id) == fog_scene).then_some(fog_color),
            fade: fade::read(image, id)?,
            actors: actors::read(image, id, &windows)?,
            audio: Vec::new(),
            initial_audio: Vec::new(),
            end_audio: Vec::new(),
        };
        audio::read(image, id, &mut presentation)?;
        for sound in presentation
            .actions()
            .filter_map(world::CinematicAudio::sound)
        {
            effects.insert(u32::try_from(*sound)?);
        }
        Ok((id, presentation))
    })
}

pub(crate) fn localized(source: &Source, english: &Path, stage: &Path) -> Result<()> {
    let snapshots: NativeBindings<document::Presentation> =
        english.load(document::cinematics::BINDINGS)?;
    for id in 513..=526 {
        let lines = dialogue(source, id)?;
        if lines.is_empty() {
            continue;
        }
        let key = snapshots.target(id.into())?;
        let mut scene = english.entry(key)?;
        requirements!("world dialogue count changed" => scene.dialogue.len() == lines.len());
        for (line, translated) in scene.dialogue.iter_mut().zip(lines) {
            line.text = translated.text;
        }
        stage.publish(key, &scene)?;
    }
    Ok(())
}

// Both Thoda crossings use a single combined character and washtub model.
// Steam keeps the cape joints but omits their spring settings.
fn thoda_washtub(scene: &mut ScenePart) {
    scene.appearance = Some(AppearanceTextures {
        eyes: Some(7),
        mouth: Some(6),
        variant: None,
        costume: None,
    });
    for strip in &mut scene.secondary_motion.chains {
        strip.enabled = true;
        for joint in &mut strip.joints {
            joint.gravity = 0.333;
            joint.damping = 0.766;
        }
        strip.attraction = 0.03;
    }
    for clip in &mut scene.clips {
        clip.pose_chains = vec!["cape-left".into(), "cape-right".into()];
    }
}

#[derive(serde::Deserialize)]
struct Names {
    name: String,
    actors: BTreeMap<u8, String>,
}

pub(super) fn cook(
    source: &Source,
    library: &Path,
    scenes: Scenes,
    banks: &Recordings,
    selected: &mut resonance_content::field_audio::document::Definition,
) -> Result<()> {
    let image = source.executable.as_ref();
    let names: BTreeMap<u16, Names> =
        serde_json::from_str(include_str!("../world-cinematic-names.json"))?;
    ensure!(
        names.keys().copied().eq(513..=526),
        "incomplete cinematic names"
    );
    let bindings = NativeBindings::new(read_rows(&names, |(&id, scene)| {
        let key = document::cinematics::Key::new(format!("world/cinematics/{}", scene.name))?;
        Ok((u32::from(id), key))
    })?)?;
    let indices = super::motion_indices(image)?;
    let (mut models, mut uv_tracks, mut opacity_tracks, mut lines) = (0, 0, 0, 0);
    for (id, rule) in scenes {
        let names = &names[&id];
        let key = bindings.target(u32::from(id))?;
        let owner = key.as_str();
        let directory = source.package(&format!("e{:02}.pac", id - 513))?;
        let camera =
            field_scene::camera(&source.require(directory.name(0, "missing cinematic camera")?)?)?;
        let camera_path = format!("{owner}/camera.glb");
        library.save_bytes(&camera_path, &camera)?;
        let camera = CameraMotion::decode(&camera)?;
        let mut actors = BTreeMap::new();
        let mut scene_actors = BTreeMap::new();
        for (&slot, name) in &names.actors {
            let actor = source
                .package(directory.name(usize::from(slot), "missing cinematic actor package")?)?;
            let motions = super::motions(&actor, &indices)?;
            let actor_key =
                document::ModelKey::new(format!("world/models/cinematics/{}/{name}", names.name))?;
            let (mut scene, mut native, _) = source
                .model(library, actor_key.as_str())
                .part(actor.name(0, "missing cinematic body")?, "body", &motions)
                .with_context(|| format!("world cinematic {id} actor {slot}"))?;
            if native.uses_half_range_color() {
                crate::battle_effects::normalize_model_color(library, &scene, &mut native)?;
            }
            if name == "lloyd-and-washtub" {
                thoda_washtub(&mut scene);
            }
            for ((mesh, record), material) in native.draws().zip(&mut scene.materials) {
                // Apply the native test to cutout images only. On opaque
                // textures a cutoff would clip the controller's actor fade.
                if native.uses_alpha(mesh, record) {
                    material.alpha_cutoff = record.alpha_cutoff()?;
                }
            }
            library.publish(
                &actor_key,
                &document::Model {
                    parts: vec![scene.clone()],
                    rider: None,
                    marker_presentation: Default::default(),
                },
            )?;
            actors.insert(slot, actor_key);
            scene_actors.insert(slot, vec![scene]);
            models += 1;
        }
        let tracks = rule.try_map(|id| {
            Ok::<_, anyhow::Error>(banks.effects.target(u32::try_from(id)?)?.clone())
        })?;
        let dialogue = read_rows(dialogue(source, id)?, |line| {
            let voice = banks.speech.target(line.voice)?.clone();
            selected.speech.insert(voice.clone());
            Ok(world::CinematicDialogue {
                tick: line.tick,
                duration: line.duration,
                speaker: crate::characters::source_key(u32::from(line.speaker))?,
                text: line.text,
                voice,
            })
        })?;
        let document = presentation(image, id, &bindings, camera_path, actors, tracks, dialogue)?;
        lines += document.dialogue.len();
        for track in document.presentation.actors.values() {
            opacity_tracks += usize::from(track.opacity.is_some());
            uv_tracks += track.uv.len();
        }
        world::Cinematic {
            world: document.world,
            return_state: document.return_state.clone(),
            sky: document.sky,
            camera_shake: document.camera_shake,
            completion: document.completion.clone(),
            presentation: document.presentation.clone(),
            camera,
            actors: scene_actors,
            dialogue: document.dialogue.clone(),
        }
        .validate(|_| true)?;
        library.publish(key, &document)?;
    }
    library.save(document::cinematics::BINDINGS, &bindings)?;
    eprintln!(
        "  World cinematics: 14 scenes, {models} actors, {uv_tracks} UV tracks, {opacity_tracks} opacity tracks and {lines} dialogue lines"
    );
    Ok(())
}
