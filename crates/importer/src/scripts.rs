//! Generated known-ID definitions and authored runtime behaviors.
use anyhow::{Context, Result};
use std::{collections::BTreeSet, path::Path, sync::LazyLock};
use symphonia_script::{
    NativeCall, Program, message,
    scenario::{Analysis, Header, calls},
};
use symphonia_script_compiler::scenario::{self, Definitions};

/// Field and world entry documents discover dependencies from the same native ABI.
pub(crate) struct Scenario {
    program: Program,
    analysis: Analysis,
    pub(crate) messages: Vec<message::Message>,
}

fn messages(bytes: &[u8], header: Header) -> Result<Vec<message::Message>> {
    Ok(message::parse(
        bytes
            .get(header.auxiliary_offset()..)
            .context("native scenario message offset exceeds source")?,
    )?)
}

impl Scenario {
    pub(crate) fn read(bytes: &[u8]) -> Result<Self> {
        let (program, analysis) = Program::decode_with_analysis(bytes)?;
        let messages = messages(bytes, analysis.header)?;
        Ok(Self {
            program,
            analysis,
            messages,
        })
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

    pub(crate) fn effects(&self) -> Result<BTreeSet<u32>> {
        use resonance_content::field_audio::{FOOTSTEP_EFFECTS, ServiceCue};
        let mut effects: BTreeSet<u32> = ServiceCue::ALL.iter().map(|cue| *cue as u32).collect();
        effects.extend(FOOTSTEP_EFFECTS);
        for (call, position) in [
            (NativeCall::PlaySoundSimple, 0),
            (NativeCall::PlaySound, 0),
            (NativeCall::PlayActorSound, 1),
            (NativeCall::SetActorAmbientSound, 1),
        ] {
            effects.extend(self.ids(call, position)?);
        }
        Ok(effects)
    }

    pub(crate) fn voices(&self) -> Result<BTreeSet<u32>> {
        let mut voices = self.ids(NativeCall::PlayVoice, 0)?;
        voices.retain(|voice| voice >> 16 != 0);
        for token in self.messages.iter().flat_map(|message| &message.tokens) {
            if let message::Token::Control {
                opcode: 9,
                expression,
            } = token
            {
                let voice = expression
                    .constant()
                    .context("dynamic scenario message voice")?;
                if let Ok(id) = u32::try_from(voice) {
                    voices.insert(id);
                }
            }
        }
        Ok(voices)
    }
}

/// Original scenarios share the compiler's maintained native namespaces and
/// exact bytecode roundtrip, with the domain supplied by the native producer.
pub(crate) fn scenario_files(
    owner: &str,
    bytes: &[u8],
    context: scenario::Context,
) -> Result<Vec<(String, Vec<u8>)>> {
    static DEFINITIONS: LazyLock<Result<Definitions, String>> = LazyLock::new(|| {
        Definitions::from_sources(&resonance_script_content::modules()).map_err(|e| e.to_string())
    });
    let definitions = DEFINITIONS.as_ref().map_err(|e| anyhow::anyhow!(e))?;
    let source = scenario::decompile_with_context(bytes, definitions, context)
        .with_context(|| format!("decompile original scenario {owner}"))?;
    let header = symphonia_script::scenario::parse_header(bytes)?;
    let messages = messages(bytes, header)?;
    let script_path = format!("{owner}/scenario.sym");
    let messages_path = format!("{owner}/messages.jsonc");
    let mut files = vec![(script_path, source.source.into_bytes())];
    if !messages.is_empty() {
        files.push((
            messages_path,
            resonance_asset_writer::json::encode(&messages)?,
        ));
    }
    Ok(files)
}

pub(crate) fn scenario(
    root: &Path,
    library: &Path,
    owner: &str,
    bytes: &[u8],
    context: scenario::Context,
) -> Result<()> {
    let files = scenario_files(owner, bytes, context)?;
    let script_path = format!("{owner}/scenario.sym");
    let messages_path = format!("{owner}/messages.jsonc");
    crate::output::clear_scopes(
        library,
        &[root],
        &[
            crate::output::Scope::File(&script_path),
            crate::output::Scope::File(&messages_path),
        ],
    )?;
    crate::output::write_files(library, files)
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
