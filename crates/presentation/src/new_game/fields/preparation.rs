//! The checkpoint's independent CPU branches over one captured namespace.
use super::*;
use resonance_content::{diagnostics::Diagnostics, field::document, library::Snapshot};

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
        let mut audio_view = capture.view();
        let mut screen_view = capture.view();
        let script_view = capture.view();
        let scripts = scope.spawn(|| prepare_scripts(script_view, &definition, text, cancelled));
        let audio_definition = &definition.audio;
        let script = &definition.script;
        let audio = scope.spawn(move || -> Result<_> {
            audio_cache.capture_named(
                audio_definition,
                &mut audio_view,
                diagnostics.clone(),
                cancelled,
            )
        });
        let screen = scope.spawn(move || -> Result<_> {
            resonance_game::screen_resources::capture_program(
                &mut screen_view,
                script,
                diagnostics,
                cancelled,
            )
        });
        let scene = definition.capture_scene(&mut scene_view, field, cancelled, common, captured);
        // Publish graphics and prepare motion without waiting for either compiler.
        // Join every worker even if another branch failed.
        let scripts = scripts
            .join()
            .map_err(|_| anyhow::anyhow!("field script preparation panicked"));
        let screen = screen
            .join()
            .map_err(|_| anyhow::anyhow!("field screen preparation panicked"));
        let audio = audio
            .join()
            .map_err(|_| anyhow::anyhow!("field audio preparation panicked"));
        let scene = scene?;
        let program = screen??;
        let mut scripts = scripts??;
        for asset in program.assets() {
            scripts.assets.push(
                scene_view
                    .library()
                    .asset_reference(&asset.kind, &asset.path)?,
            );
        }
        let program = resonance_game::field::PreparedProgram::for_field(program, &definition)?;
        Ok((scene, audio??, program, scripts))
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
