//! Load the title background using the host's local time.
use super::camera;
use bevy::prelude::{PerspectiveProjection, Projection, Resource};
use resonance_content::{diagnostics::Diagnostics, library::Library, prepared::Files};
use std::sync::Arc;
#[cfg(test)]
mod tests;

pub(super) fn vertical_fov(aspect_ratio: f32) -> f32 {
    // The title's forest and pond end at the sides of the authored camera shot.
    // Keep that horizontal framing on wide displays without stretching the art.
    let fov = 27_f32.to_radians();
    let authored_aspect = resonance_content::WIDTH as f32 / resonance_content::HEIGHT as f32;
    if aspect_ratio <= authored_aspect {
        return fov;
    }
    2. * ((fov * 0.5).tan() * authored_aspect / aspect_ratio).atan()
}

pub(super) fn projection(aspect_ratio: f32) -> Projection {
    Projection::custom(camera::TitleProjection(PerspectiveProjection {
        fov: vertical_fov(aspect_ratio),
        aspect_ratio,
        near: camera::FIELD_NEAR,
        far: camera::FIELD_FAR,
        ..Default::default()
    }))
}

#[derive(Resource)]
pub(super) struct Scene {
    pub assets: resonance_content::field::FieldAssets,
    pub glow: resonance_content::effect::SpriteRecipe,
}

pub(super) struct Prepared {
    pub scene: Scene,
    pub events: resonance_events::EventRuntime,
    pub art: resonance_content::TitleAssets,
    pub audio: super::audio::PlaybackAssets,
    pub boot: Option<resonance_content::BootAssets>,
    pub files: Arc<Files>,
    pub menu_scripts: Arc<resonance_game::menu::script::Catalog>,
}

pub(super) fn prepare(
    library: &Library,
    boot: bool,
    diagnostics: Diagnostics,
) -> anyhow::Result<Prepared> {
    let hour = match time::OffsetDateTime::now_local() {
        Ok(now) => now.hour(),
        Err(error) => {
            if bevy::log::tracing::dispatcher::has_been_set() {
                bevy::log::warn!(
                    "Cannot read the host's local time ({error}); using the day title field"
                );
            } else {
                eprintln!("Cannot read the host's local time ({error}); using the day title field");
            }
            12
        }
    };
    capture(library, boot, hour, diagnostics, || false)
}

fn capture(
    library: &Library,
    boot: bool,
    hour: u8,
    diagnostics: Diagnostics,
    cancelled: impl Fn() -> bool + Sync,
) -> anyhow::Result<Prepared> {
    use anyhow::{Context as ContextExt, ensure};
    use resonance_content::{
        effect::{FieldEffects, sprite::ORB_SPRITE},
        field::document,
        preparation,
    };
    let mut snapshot = library.snapshot();
    let (definition, boot) = resonance_content::startup::capture(&mut snapshot, boot, &cancelled)?;
    let map = if (7..19).contains(&hour) {
        &definition.day_field
    } else {
        &definition.night_field
    };
    let field = document::Definition::read(&mut snapshot, map)?;
    let capture = snapshot.concurrent();
    let (mut assets, audio, program) = std::thread::scope(|scope| -> anyhow::Result<_> {
        let mut scripts = capture.view();
        let script = &field.script;
        let cancelled = &cancelled;
        let worker = scope.spawn(move || {
            resonance_content::scenario::capture_program(&mut scripts, script, cancelled)
        });
        let mut scene = capture.view();
        let assets = field.capture_scene(&mut scene, map, cancelled, None, &mut |_, _| Ok(()))?;
        preparation::ui(&mut scene, &diagnostics, cancelled)?;
        let audio = super::audio::PlaybackAssets::capture(
            &mut scene,
            &definition,
            diagnostics.clone(),
            cancelled,
        )?;
        let program = worker
            .join()
            .map_err(|_| anyhow::anyhow!("title script preparation panicked"))??;
        Ok((assets, audio, program))
    })?;
    let mut snapshot = capture.finish()?;
    let references = program
        .assets()
        .iter()
        .map(|asset| library.asset_reference(&asset.kind, &asset.path))
        .collect::<anyhow::Result<Vec<_>>>()?;
    document::script::capture(&mut snapshot, &mut assets, &references, &cancelled)?;
    let files = Arc::new(Files::from_snapshot(snapshot, &cancelled, diagnostics)?);
    ensure!(
        !assets.texture_animations.is_empty(),
        "title field {map} is missing native UV controllers"
    );
    let effects: FieldEffects = files
        .json::<resonance_content::field::settings::Settings>(&assets.effects)?
        .effects;
    effects.validate()?;
    let glow = effects
        .sprites
        .get(&ORB_SPRITE)
        .context("missing title glow sprite")?
        .clone();
    let events = resonance_game::title_events::start(program, &assets, &files)?;
    // The title scenario captured the full script tree. Load and Customize
    // can open while common gameplay assets are still being prepared.
    let menu_scripts = Arc::new(resonance_game::menu::script::Catalog::prepare(&files)?);
    ensure!(!cancelled(), "title preparation cancelled");
    Ok(Prepared {
        scene: Scene { assets, glow },
        events,
        art: definition.artwork,
        audio,
        boot,
        files,
        menu_scripts,
    })
}
