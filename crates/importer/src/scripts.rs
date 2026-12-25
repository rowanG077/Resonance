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
            .chain(
                resonance_script_content::MENU_SCREENS
                    .iter()
                    .map(|&(path, source)| (path.to_owned(), source.as_bytes())),
            )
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

/// Stage just the stock menu as a mod over an existing import. Keep the
/// installed language tables and platform-specific script definitions.
pub fn cook_menu(layer: &Path) -> Result<()> {
    let destination = crate::Destination::new(layer, &[])?;
    for (path, source) in resonance_script_content::menu_files() {
        resonance_content::validate_asset_path(&path)?;
        crate::output::write(&destination.path().join(path), source.as_bytes())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use resonance_content::{
        library::Library,
        menu_screen::{Key, Screen},
    };
    use symphonia_script_compiler::{ScriptKind, script_kind};

    #[test]
    fn menu_layer_matches_cooked_screens_and_modules() -> Result<()> {
        let base = tempfile::tempdir()?;
        let layer = tempfile::tempdir()?;
        crate::descriptor::cook(base.path())?;
        cook_menu(layer.path())?;
        resonance_content::library::init_mod(layer.path())?;
        assert!(!layer.path().join("scripts/std").exists());
        let installed = Library::open_paths(base.path(), &[layer.path().to_owned()])?;
        let screens = installed.catalogue::<Screen>()?;
        let main = Key::new("menus/main")?;
        assert_eq!(screens.get(&main)?.module, "menu::main");
        assert_eq!(
            screens.get(&main)?.paint.as_deref(),
            Some("menu::paint::main")
        );
        let modules =
            resonance_content::preparation::scripts(&mut installed.snapshot(), &|| false)?;
        let mut menus = BTreeSet::new();
        for (name, source) in &modules {
            if script_kind(name, source)? == ScriptKind::Menu {
                menus.insert(name.as_str());
            }
        }
        let mut linked = BTreeSet::new();
        let mut commands = Vec::new();
        for screen in screens.values() {
            linked.insert(screen.module.as_str());
            linked.extend(screen.paint.as_deref());
            if let Some(entry) = screen.entries.get(&main) {
                commands.push((entry.order, entry.label.as_str()));
            }
        }
        assert_eq!(linked, menus);
        commands.sort_unstable();
        let labels = [
            "tech", "unison", "strategy", "status", "synopsis", "items", "ex_skill", "equip",
            "cooking", "system",
        ];
        let expected = (10..).step_by(10).zip(labels).collect::<Vec<_>>();
        assert_eq!(commands, expected);
        let cooked = tempfile::tempdir()?;
        cook(cooked.path())?;
        for (path, source) in resonance_script_content::menu_files() {
            assert_eq!(
                crate::output::read(&cooked.path().join(&path))?,
                source.as_bytes(),
                "{path}"
            );
        }
        Ok(())
    }
}
