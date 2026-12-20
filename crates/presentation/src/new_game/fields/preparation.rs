//! The checkpoint's independent CPU branches over one captured namespace.
use super::*;
use resonance_content::field::document;

pub(super) struct Scripts {
    pub assets: Vec<symphonia_script::authored::AssetReference>,
    pub services: Arc<resonance_events::FieldScripts>,
}

pub(super) fn prepare_scripts(
    mut snapshot: Snapshot,
    definition: &document::Definition,
) -> Result<Scripts> {
    use resonance_content::preparation;
    let sources = preparation::scripts(&mut snapshot)?;
    let library = snapshot.library().clone();
    let resources = ScriptResources::new(&library, |path| {
        snapshot.check()?;
        snapshot.read(path, preparation::ASSET_LIMIT)
    });
    compile_scripts(&sources, definition, resources)
}

pub(super) fn compile_scripts(
    sources: &resonance_content::prepared::ScriptSources,
    definition: &document::Definition,
    mut resources: ScriptResources<'_, impl FnMut(&str) -> Result<Arc<[u8]>>>,
) -> Result<Scripts> {
    let services = resonance_game::authored::prepare_field(
        sources,
        &mut resources,
        &definition.interactions,
        definition.entry.as_ref(),
    )?;
    Ok(Scripts {
        assets: resources.assets,
        services,
    })
}
