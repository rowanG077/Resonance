//! Generated known-ID definitions and authored runtime behaviors.
use anyhow::{Context, Result};
use std::{collections::BTreeSet, path::Path, sync::LazyLock};
use symphonia_script::{
    NativeCall, Program,
    scenario::{Analysis, calls},
};
use symphonia_script_compiler::scenario::{self, Definitions};

/// Field and world entry documents discover dependencies from the same native ABI.
pub(crate) struct Scenario {
    program: Program,
    analysis: Analysis,
}

impl Scenario {
    pub(crate) fn read(bytes: &[u8]) -> Result<Self> {
        let (program, analysis) = Program::decode_with_analysis(bytes)?;
        Ok(Self { program, analysis })
    }

    pub(crate) fn ids(&self, call: NativeCall, position: usize) -> Result<BTreeSet<u32>> {
        let mut ids = BTreeSet::new();
        for args in calls::analyzed_arguments(&self.program, &self.analysis, call)?.into_values() {
            let id = args[position].with_context(|| format!("dynamic {call:?} resource ID"))?;
            if let Ok(id) = u32::try_from(id) {
                ids.insert(id);
            }
        }
        Ok(ids)
    }

    pub(crate) fn audio(&self) -> Result<calls::AudioSelectors> {
        use resonance_content::field_audio::{FOOTSTEP_EFFECTS, ServiceCue};
        let mut audio = calls::audio_selectors(&self.program, &self.analysis)?;
        anyhow::ensure!(!audio.dynamic, "dynamic scenario audio selector");
        audio
            .effects
            .extend(ServiceCue::ALL.iter().map(|cue| *cue as u32));
        audio.effects.extend(FOOTSTEP_EFFECTS);
        Ok(audio)
    }
}

/// Original scenarios share the compiler's maintained native namespaces and
/// exact bytecode roundtrip, with the domain supplied by the native producer.
pub(crate) fn scenario_file(
    owner: &str,
    bytes: &[u8],
    context: scenario::Context,
) -> Result<(String, Vec<u8>)> {
    static DEFINITIONS: LazyLock<Result<Definitions, String>> = LazyLock::new(|| {
        Definitions::from_sources(&resonance_script_content::modules()).map_err(|e| e.to_string())
    });
    let definitions = DEFINITIONS.as_ref().map_err(|e| anyhow::anyhow!(e))?;
    let source = scenario::decompile_with_context(bytes, definitions, context)
        .with_context(|| format!("decompile original scenario {owner}"))?;
    Ok((format!("{owner}/scenario.sym"), source.source.into_bytes()))
}

pub(crate) fn scenario(
    root: &Path,
    library: &Path,
    owner: &str,
    bytes: &[u8],
    context: scenario::Context,
) -> Result<()> {
    let (path, source) = scenario_file(owner, bytes, context)?;
    crate::output::clear_scopes(library, &[root], &[crate::output::Scope::File(&path)])?;
    crate::output::write(&library.join(path), &source)
}

pub fn cook(library: &Path) -> Result<()> {
    let files = resonance_script_content::files()
        .into_iter()
        .map(|(relative, source)| (format!("scripts/{relative}"), source.into_bytes()))
        .collect::<Vec<_>>();
    for (path, _) in &files {
        resonance_content::validate_asset_path(path)?;
    }
    crate::output::clear_scopes(library, &[], &[crate::output::Scope::Tree("scripts")])?;
    crate::output::write_files(library, files)
}
