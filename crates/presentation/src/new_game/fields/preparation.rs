//! The checkpoint's independent CPU branches over one captured namespace.
use super::*;
use crate::loading::joined;
use resonance_content::field::document;

pub(super) struct Captured {
    pub snapshot: Snapshot,
    pub assets: FieldAssets,
    pub audio: Arc<crate::field_audio::Assets>,
    pub program: resonance_game::field::PreparedProgram,
    pub scripts: Scripts,
}

pub(super) struct Scripts {
    pub assets: Vec<symphonia_script::authored::AssetReference>,
    pub authored: Option<resonance_game::authored::FieldEvent>,
    pub services: Arc<resonance_game::authored::FieldServices>,
}

fn prepare_scripts(
    mut snapshot: Snapshot,
    definition: &document::Definition,
    text: &GameText,
    cancelled: &impl Fn() -> bool,
) -> Result<Scripts> {
    use resonance_content::preparation;
    let sources = preparation::scripts(&mut snapshot, cancelled)?;
    let library = snapshot.library().clone();
    let resources = ScriptResources::new(&library, Some(text), |path| {
        ensure!(!cancelled(), "field script preparation cancelled");
        snapshot.read(path, preparation::ASSET_LIMIT)
    });
    compile_scripts(&sources, definition, resources)
}

pub(super) fn compile_scripts(
    sources: &std::collections::BTreeMap<String, String>,
    definition: &document::Definition,
    mut resources: ScriptResources<'_, impl FnMut(&str) -> Result<Arc<[u8]>>>,
) -> Result<Scripts> {
    use resonance_game::authored::{FieldEvent, FieldServices};
    let services = Arc::new(FieldServices::prepare(
        sources,
        &mut resources,
        &definition.interactions,
    )?);
    let authored = definition
        .entry
        .as_ref()
        .map(|entry| FieldEvent::prepare(entry, sources, &mut resources))
        .transpose()?;
    Ok(Scripts {
        assets: resources.assets,
        authored,
        services,
    })
}

pub(super) fn capture(
    snapshot: Snapshot,
    (field, definition): (&document::Key, document::Definition),
    cache: &mut Cache,
    text: &GameText,
    diagnostics: &Diagnostics,
    cancelled: &(impl Fn() -> bool + Sync),
    captured: &mut dyn FnMut(&mut Snapshot, &mut FieldAssets) -> Result<()>,
) -> Result<Captured> {
    let startup = cache.common.get();
    let common = startup.as_ref().and_then(|common| common.field.as_ref());
    let audio_cache = &mut cache.audio;
    let capture = snapshot.concurrent();
    let mut scene_view = capture.view();
    let (scene, audio, program, scripts) = std::thread::scope(|scope| -> Result<_> {
        let scripts = scope.spawn(|| prepare_scripts(capture.view(), &definition, text, cancelled));
        let audio = scope.spawn(|| {
            audio_cache.capture_named(
                &definition.audio,
                &mut capture.view(),
                diagnostics.clone(),
                cancelled,
            )
        });
        let screen = scope.spawn(|| {
            resonance_game::screen_resources::capture_program(
                &mut capture.view(),
                &definition.script,
                diagnostics,
                cancelled,
            )
        });
        let scene = definition.capture_scene(&mut scene_view, field, cancelled, common, captured);
        // Publish graphics and prepare motion without waiting for either compiler.
        // Join every worker even if another branch failed.
        let scripts = joined(scripts, "field script");
        let screen = joined(screen, "field screen");
        let audio = joined(audio, "field audio");
        let scene = scene?;
        let program = screen?;
        let mut scripts = scripts?;
        for asset in program.assets() {
            scripts.assets.push(
                scene_view
                    .library()
                    .asset_reference(&asset.kind, &asset.path)?,
            );
        }
        let program = resonance_game::field::PreparedProgram::for_field(program, &definition)?;
        Ok((scene, audio?, program, scripts))
    })?;
    drop(scene_view);
    let snapshot = capture.finish()?;
    ensure!(!cancelled(), "field preparation cancelled");
    Ok(Captured {
        snapshot,
        assets: scene,
        audio,
        program,
        scripts,
    })
}
