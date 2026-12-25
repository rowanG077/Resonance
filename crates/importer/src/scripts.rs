//! Generated known-ID definitions and authored runtime behaviors.
use anyhow::{Context, Result};
pub use resonance_script_content::EnumMembers;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::LazyLock,
};
use symphonia_script::{Program, scenario::Analysis};
use symphonia_script_compiler::scenario::{self, Definitions};

/// Use the same script definitions for publishing and both directions of conversion.
pub struct Scripts {
    files: BTreeMap<String, String>,
    definitions: Definitions,
}

impl Scripts {
    pub fn new(enums: BTreeMap<&str, EnumMembers>) -> Result<Self> {
        let files = resonance_script_content::files_with_enums(&enums);
        let definitions =
            Definitions::from_sources(&resonance_script_content::modules_from(files.clone()))?;
        Ok(Self { files, definitions })
    }

    pub fn cook(&self, library: &Path) -> Result<()> {
        let files = self
            .files
            .iter()
            .map(|(relative, source)| (format!("scripts/{relative}"), source.as_bytes()))
            .collect::<Vec<_>>();
        for (path, _) in &files {
            resonance_content::validate_asset_path(path)?;
        }
        let destination = crate::Destination::new(library, &[])?;
        crate::output::check_layout(destination.path())?;
        crate::Destination::new(&destination.path().join("scripts"), &[])?.clear()?;
        for (path, bytes) in files {
            crate::output::write(&library.join(path), bytes)?;
        }
        Ok(())
    }

    /// A partial cook must use the installed declarations, including shared
    /// commands that newly decompiled scenarios can now refer to by name.
    pub fn check_definitions(&self, library: &Path) -> Result<()> {
        for path in resonance_script_content::definitions().into_keys() {
            let source = &self.files[&path];
            let current = crate::output::read(&library.join("scripts").join(&path))?;
            anyhow::ensure!(
                current == source.as_bytes(),
                "incompatible script definitions in {path}"
            );
        }
        Ok(())
    }

    pub fn compile(&self, path: &str, source: &str) -> Result<(Program, Analysis)> {
        Ok(scenario::compile_program(path, source, &self.definitions)?)
    }

    pub fn scenario_file_utf8(
        &self,
        owner: &str,
        bytes: &[u8],
        context: scenario::Context,
    ) -> Result<(String, Vec<u8>)> {
        source_file(
            owner,
            scenario::decompile_utf8_with_context(bytes, &self.definitions, context),
        )
    }

    pub fn messages_utf8(
        &self,
        region: &[u8],
        context: scenario::Context,
    ) -> Result<(String, BTreeSet<String>)> {
        Ok(scenario::decompile_utf8_messages(
            region,
            &self.definitions,
            context,
        )?)
    }
}

fn scripts() -> Result<&'static Scripts> {
    static SCRIPTS: LazyLock<Result<Scripts>> = LazyLock::new(|| Scripts::new(BTreeMap::new()));
    SCRIPTS.as_ref().map_err(|e| anyhow::anyhow!("{e:#}"))
}

fn source_file(
    owner: &str,
    source: Result<scenario::Decompilation, symphonia_script_compiler::Diagnostic>,
) -> Result<(String, Vec<u8>)> {
    let source = source.with_context(|| format!("decompile original scenario {owner}"))?;
    let path = format!("{owner}/scenario.sym");
    resonance_content::validate_asset_path(&path)?;
    Ok((path, source.source.into_bytes()))
}

pub fn cook(library: &Path) -> Result<()> {
    scripts()?.cook(library)
}
