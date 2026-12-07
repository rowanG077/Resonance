//! The checkpoint's independent CPU branches over one captured namespace.
use super::*;
use resonance_content::field::document;

pub(super) struct Scripts {
    pub assets: Vec<symphonia_script::authored::AssetReference>,
    pub authored: Option<resonance_game::authored::FieldEvent>,
    pub services: Arc<resonance_game::authored::FieldServices>,
}

pub(super) fn prepare_scripts(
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
