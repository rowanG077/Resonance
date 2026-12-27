//! Import the initial settings and timed events for Steam world cinematics.
use crate::{
    audio_effects, field_scene, output, package::Package, pe, preview_model, source::Source,
};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    AppearanceTextures, ScenePart,
    camera_motion::CameraMotion,
    overworld::{self as world, document},
    secondary_motion::Parameter,
};
use resonance_importer::output::resource;
use resonance_importer::world_cinematics::{Catalogue, SceneControls, SceneRule};
use std::{collections::BTreeMap, path::Path};

mod actors;
mod audio;
mod fade;
mod windows;

// All scenes have setup entries, but only the first twelve have
// per-frame updates.
fn setup(image: &pe::Image, id: u16) -> Result<u32> {
    pe::word(image.slice(0x4afdbc + 4 * u32::from(id - 513), 4)?, 0)
}

fn update(image: &pe::Image, id: u16) -> Result<Option<u32>> {
    let index = u32::from(id - 513);
    if index > u32::from(image.byte(0x4afe78)?) {
        return Ok(None);
    }
    Ok(Some(pe::word(image.slice(0x4b0da0 + index * 4, 4)?, 0)?))
}

fn is_crash(image: &pe::Image, id: u16) -> Result<bool> {
    Ok(update(image, id)? == Some(0x4b049a))
}

fn controls(image: &pe::Image, catalogue: &Catalogue, id: u16) -> Result<SceneControls> {
    use document::cinematics::{Completion, CompletionEffect};
    let word = |at| pe::word(image.slice(at, 4)?, 0);
    let scene = u32::from(id);
    let index = scene - 513;
    // Each eNN.pac scene selects its own world. Two scenes skip loading
    // the usual sky.
    let scene_world = |index| -> Result<world::World> {
        Ok(world::World::try_from(image.byte(0x4af3e8 + index)?)?)
    };
    let sky = ![word(0x4be088)?, word(0x4be09c)?].contains(&scene);

    // Camera shake starts either when the scene begins or when the
    // scene crosses a specific tick.
    let camera_shake = if setup(image, id)? == 0x4afb45 {
        Some(0)
    } else if is_crash(image, id)? {
        let tick = word(0x4b07b8)?;
        ensure!(tick == word(0x4b07bf)?, "cinematic shake thresholds differ");
        Some(tick)
    } else {
        None
    };

    let mut completion = Completion::default();
    if scene == word(0x4bf045)? {
        // This exit advances to the next scene and stores its world byte
        // in a 32-bit script global.
        let store = image.slice(0x4bf0ab, 3)?;
        ensure!(
            word(0x4b0dfc + index * 4)? == 0x4b0cdc
                && image.slice(0x4bf052, 3)? == [0x8d, 0x71, 1]
                && store.starts_with(&[0x89, 0x41])
                && store[2].is_multiple_of(4),
            "unknown cinematic continuation"
        );
        completion.next = Some(catalogue.bindings.target(scene + 1)?.clone());
        completion.effects.push(CompletionEffect::SetGlobal {
            index: u16::from(store[2] / 4),
            value: i32::from(scene_world(index + 1)?.raw()),
        });
    } else if scene == word(0x4c4ac1)? {
        // Resume flight on the Rheairds when returning to the overworld.
        ensure!(
            image.slice(0x4c4ace, 7)? == [0x83, 0x0d, 8, 0x3f, 0xad, 0, 8],
            "unknown cinematic return mount"
        );
        completion.effects.push(CompletionEffect::SetReturnMount {
            mount: world::Mount::Rheairds,
        });
    }
    Ok(SceneControls {
        world: scene_world(index)?,
        sky,
        camera_shake,
        completion,
    })
}

fn opacity(image: &pe::Image) -> Result<Vec<world::CinematicOpacity>> {
    ensure!(
        image.slice(0x4b0480, 12)? == [0x83, 0xc7, 4, 0x81, 0xc3, 0, 0x2d, 0, 0, 0x83, 0xff, 8],
        "cinematic opacity actor stride changed"
    );
    super::stack_array(image, -0x24, &[(0x4b0344, 7, 7), (0x4b037a, 1, 7)])?
        .chunks_exact(4)
        .map(|row| {
            let begin = u32::from(pe::half(row, 0)?);
            let end = u32::from(pe::half(row, 2)?);
            ensure!(
                begin < end && end <= 36000,
                "invalid cinematic opacity window"
            );
            Ok(world::CinematicOpacity { begin, end })
        })
        .collect()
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
    let captions = pe::word(image.slice(0x8df978 + source.language.slot() * 4, 4)?, 0)?;
    let voice = pe::word(image.slice(0x4b04de, 4)?, 0)?;
    image
        .slice(0x8df990, styles.len() * 12)?
        .chunks_exact(12)
        .zip(styles)
        .map(|(row, at)| {
            let style = image.slice(at, 16)?;
            ensure!(
                style[..8] == [0x66, 0xc7, 0x86, 0x98, 0xf8, 9, 0, 0]
                    && style[9..15] == [0xc6, 0x86, 0x9a, 0xf8, 9, 0],
                "unknown cinematic dialogue style at {at:#x}"
            );
            let text = pe::word(image.slice(captions + pe::word(row, 8)? * 4, 4)?, 0)?;
            Ok(world::CinematicDialogue {
                tick: pe::word(row, 0)?,
                duration: u16::from(style[8]),
                speaker: style[15],
                voice: voice
                    .checked_add(pe::word(row, 4)?)
                    .context("world dialogue voice overflow")?,
                text: bank.menu(text, encoding_rs::WINDOWS_1252)?,
            })
        })
        .collect()
}

fn rules(source: &Source, image: &pe::Image) -> Result<BTreeMap<u16, SceneRule>> {
    let windows = windows::read(image)?;
    let fog_scene = pe::word(image.slice(0x4b7786, 4)?, 0)?;
    let fog_color = super::fog_color(image, 0x4b77d8, 0x4b77da)?;
    let mut rules = BTreeMap::new();
    for id in 513..=526 {
        let mut presentation = world::CinematicPresentation {
            fog_color: (u32::from(id) == fog_scene).then_some(fog_color),
            fade: fade::read(image, id)?,
            actors: actors::read(image, id, &windows)?,
            audio: Vec::new(),
            initial_audio: Vec::new(),
            end_audio: Vec::new(),
        };
        audio::read(image, id, &mut presentation)?;
        rules.insert(
            id,
            SceneRule {
                presentation,
                dialogue: dialogue(source, id)?,
            },
        );
    }
    Ok(rules)
}

pub(crate) fn localized(source: &Source, english: &Path, stage: &Path) -> Result<()> {
    for id in 513..=526 {
        let lines = dialogue(source, id)?;
        if lines.is_empty() {
            continue;
        }
        let key: document::cinematics::Key = resonance_importer::authoring::native_key(
            english,
            document::cinematics::BINDINGS,
            id.into(),
        )?;
        let mut scene: document::Presentation =
            resonance_importer::authoring::read_json(english, &key.entry_path())?;
        ensure!(
            scene.dialogue.len() == lines.len(),
            "world dialogue count changed"
        );
        for (line, translated) in scene.dialogue.iter_mut().zip(lines) {
            line.text = translated.text;
        }
        resource(stage, &key, &scene)?;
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
        strip.gravity = Parameter::Uniform(0.333);
        strip.damping = Parameter::Uniform(0.766);
        strip.attraction = 0.03;
    }
    for clip in &mut scene.clips {
        clip.pose_chains = vec!["cape-left".into(), "cape-right".into()];
    }
}

pub(super) fn cook(source: &Source, library: &Path) -> Result<BTreeMap<u16, SceneRule>> {
    let image = source.executable.as_ref();
    ensure!(
        image.text(0x86ff58)? == "e%02d.pac",
        "cinematic source filename template changed"
    );
    let rules = rules(source, image)?;
    let mut effects = Vec::new();
    for scene in rules.values() {
        for sound in scene
            .presentation
            .actions()
            .filter_map(world::CinematicAudio::sound)
        {
            effects.push(u32::try_from(*sound)?);
        }
    }
    audio_effects::bind_unused(source, library, effects)?;
    let (names, catalogue) = Catalogue::read(library)?;
    let indices = super::motion_indices(image)?;
    let (mut models, mut uv_tracks, mut opacity_tracks, mut lines) = (0, 0, 0, 0);
    for (&id, rule) in &rules {
        let names = &names[&id];
        let key = catalogue.bindings.target(u32::from(id))?;
        let owner = key.as_str();
        let bytes = source.require(&format!("e{:02}.pac", id - 513))?;
        let directory = Package::parse(&bytes)?;
        let camera = field_scene::camera(
            &source.require(
                directory
                    .reference(0)?
                    .context("missing cinematic camera")?,
            )?,
        )?;
        let camera_path = format!("{owner}/camera.glb");
        output::write(&library.join(&camera_path), &camera)?;
        let camera = CameraMotion::decode(&camera)?;
        let mut actors = BTreeMap::new();
        let mut scene_actors = BTreeMap::new();
        for (&slot, name) in &names.actors {
            let bytes = source.require(
                directory
                    .reference(usize::from(slot))?
                    .context("missing cinematic actor package")?,
            )?;
            let actor = Package::parse(&bytes)?;
            let motions = super::motions(&actor, &indices)?;
            let actor_key =
                document::ModelKey::new(format!("world/models/cinematics/{}/{name}", names.name))?;
            let (mut scene, mut native) = preview_model::part(
                source,
                library,
                actor.reference(0)?.context("missing cinematic body")?,
                actor_key.as_str(),
                "body",
                &motions,
            )
            .with_context(|| format!("world cinematic {id} actor {slot}"))?;
            if native.uses_half_range_color() {
                crate::battle_effects::normalize_model_color(library, &scene, &mut native)?;
            }
            if name == "lloyd-and-washtub" {
                thoda_washtub(&mut scene);
            }
            for (mesh, material) in native
                .meshes
                .iter()
                .filter(|mesh| !mesh.indices.is_empty())
                .zip(&mut scene.materials)
            {
                let record = &native.materials.records[usize::from(mesh.material)];
                // Apply the native test to cutout images only. On opaque
                // textures a cutoff would clip the controller's actor fade.
                if record
                    .draw_textures(mesh)
                    .any(|texture| native.materials.textures[texture].alpha[..255].contains(&true))
                {
                    material.alpha_cutoff = record.alpha_cutoff()?;
                }
            }
            resource(
                library,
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
        let document =
            catalogue.presentation(controls(image, &catalogue, id)?, rule, camera_path, actors)?;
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
        resource(library, key, &document)?;
    }
    output::json(
        &library.join(document::cinematics::BINDINGS),
        &catalogue.bindings,
    )?;
    eprintln!(
        "  World cinematics: 14 scenes, {models} actors, {uv_tracks} UV tracks, {opacity_tracks} opacity tracks and {lines} dialogue lines"
    );
    Ok(rules)
}
