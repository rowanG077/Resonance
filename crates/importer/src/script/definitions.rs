//! Symbols follow the same selectors as the cooked bindings. The bytecode keeps
//! its native operands, including the owner byte of packed title IDs.
use crate::{audio_effects, figurines, techniques, titles};
use anyhow::{Context, Result};
use resonance_script_content::EnumMembers;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::LazyLock,
};
use symphonia_constants::{
    EffectId, FigurineId, FormationId, ItemId, KnownId, MonsterId, PartyCharacterId, ServiceCue,
    TechniqueId, TitleId,
};
use symphonia_script_compiler::scenario::{self, Definitions};

pub(crate) fn definitions() -> Result<&'static Scripts> {
    static SCRIPTS: LazyLock<Result<Scripts>> = LazyLock::new(steam_scripts);
    SCRIPTS.as_ref().map_err(|e| anyhow::anyhow!("{e:#}"))
}

fn steam_scripts() -> Result<Scripts> {
    let mut figurines = EnumMembers::new();
    for id in 0..u16::try_from(figurines::COUNT)? {
        let (name, original) = figurines::identity(id)?;
        figurines.insert(
            i64::from(id),
            original.map_or_else(|| symbol(name), |id| id.name().into()),
        );
    }
    let mut techniques = EnumMembers::new();
    for (id, key) in techniques::native_bindings()?.iter() {
        let slug = key.as_str().trim_start_matches("battle/artes/");
        let name = match TechniqueId::try_from(id) {
            Ok(original) if original.resource_name() == Some(slug) => original.name().into(),
            _ => symbol(slug),
        };
        techniques.insert(i64::from(id), name);
    }
    Scripts::new(BTreeMap::from([
        (EffectId::TYPE_NAME, effect_symbols()?),
        (TitleId::TYPE_NAME, title_symbols()),
        (FigurineId::TYPE_NAME, figurines),
        (TechniqueId::TYPE_NAME, techniques),
        (
            ItemId::TYPE_NAME,
            with_changes::<ItemId>(&[
                (528, "FreePass"),
                (529, "TheaterTicket"),
                (530, "ForgetMeNot"),
            ]),
        ),
        (
            MonsterId::TYPE_NAME,
            with_changes::<MonsterId>(&[
                (251, "ShadowMagnius"),
                (252, "ShadowForcystus"),
                (253, "ShadowPronyma"),
                (254, "YuanTheHero"),
                (255, "KratosTheHero"),
                (256, "MithosTheHero"),
            ]),
        ),
        (
            FormationId::TYPE_NAME,
            with_changes::<FormationId>(&[
                (801, "ShadowMagniusAndShadowForcystusAndShadowPronyma"),
                (802, "YuanTheHeroAndKratosTheHeroAndMithosTheHero"),
            ]),
        ),
    ]))
}

fn effect_symbols() -> Result<EnumMembers> {
    // Keep shared script names such as TreasureChest for the TreasureOpen service.
    // Other low selectors can be unrelated battle aliases in the Steam library.
    let mut symbols = EnumMembers::new();
    for cue in ServiceCue::ALL {
        let effect = EffectId::try_from(i32::from(cue))?;
        symbols.insert(effect.script_value(), effect.name().into());
    }
    // The Holy Song and Elemental Summoner awards (fields 10 and 237) use
    // STR_SE streams 12 and 13 for the respective GameCube fanfares.
    for (native, effect) in [
        (0x800c, EffectId::AcquisitionFanfare),
        (0x800d, EffectId::LearningFanfare),
    ] {
        symbols.insert(i64::from(audio_effects::id(native)?), effect.name().into());
    }
    Ok(symbols)
}

fn symbol(slug: &str) -> String {
    let mut name = String::new();
    for word in slug.split('-') {
        let mut chars = word.chars();
        if let Some(initial) = chars.next() {
            name.push(initial.to_ascii_uppercase());
            name.push_str(chars.as_str());
        }
    }
    name
}

fn with_changes<T: KnownId>(changes: &[(i64, &str)]) -> EnumMembers {
    T::ALL
        .iter()
        .map(|id| (id.script_value(), id.name().into()))
        .chain(changes.iter().map(|&(id, name)| (id, name.into())))
        .collect()
}

fn title_symbols() -> EnumMembers {
    let mut symbols = EnumMembers::new();
    for (member, (inserted, appended)) in PartyCharacterId::ALL.into_iter().zip([
        ("UnrivaledBlade", "Guardian"),
        ("Twinsies", "GeniusResearcher"),
        ("ImNotCold", "NobleSon"),
        ("ChosenBeauty", "Vagabond"),
        ("StarStraddler", "BlastiaHunter"),
        ("AltamiranRider", "SwordForHire"),
        ("GentleWarmth", "PlushChanneler"),
        ("TheDuke", "KnightAcademyInstructor"),
        ("SteelDemon", "TransformingAgent"),
    ]) {
        let owner = member.raw() - 1;
        let base = i64::from(owner) << 8;
        let insertion = titles::insertion(member);
        let mut count = 0;
        for &title in TitleId::ALL
            .iter()
            .filter(|id| id.raw() >> 8 == u16::from(owner))
        {
            let name = match title {
                TitleId::LloydBlank11 => "LloydPalmacostaPro",
                TitleId::LloydBlank12 => "LloydBlank13",
                _ => title.name(),
            };
            symbols.insert(
                base + i64::from(title.local_selector(Some(insertion))),
                name.into(),
            );
            count += 1;
        }
        symbols.insert(
            base + i64::from(insertion),
            format!("{}{inserted}", member.name()),
        );
        symbols.insert(base + count + 2, format!("{}{appended}", member.name()));
    }
    symbols
}

/// Use the same script definitions for publishing and both directions of conversion.
pub(crate) struct Scripts {
    files: BTreeMap<String, String>,
    definitions: Definitions,
}

impl Scripts {
    fn new(enums: BTreeMap<&str, EnumMembers>) -> Result<Self> {
        let files = resonance_script_content::files_with_enums(&enums);
        let definitions = Definitions::from_resolver(|module| {
            let path = format!("{}.sym", module.replace("::", "/"));
            files.get(&path).map(String::as_str)
        })?;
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
        let destination = crate::output::Destination::new(library, &[])?;
        crate::output::check_layout(destination.path())?;
        crate::output::Destination::new(&destination.path().join("scripts"), &[])?.clear()?;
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

    #[cfg(test)]
    pub fn compile(
        &self,
        path: &str,
        source: &str,
    ) -> Result<(
        symphonia_script::Program,
        symphonia_script::scenario::Analysis,
    )> {
        Ok(scenario::compile_program(path, source, &self.definitions)?)
    }

    pub fn scenario_file_utf8(
        &self,
        owner: &str,
        bytes: &[u8],
        context: scenario::Context,
    ) -> Result<(String, Vec<u8>)> {
        let source = scenario::decompile_utf8_with_context(bytes, &self.definitions, context)
            .with_context(|| format!("decompile original scenario {owner}"))?;
        let path = format!("{owner}/scenario.sym");
        resonance_content::validate_asset_path(&path)?;
        Ok((path, source.source.into_bytes()))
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

/// Publish the platform-independent scripts for a standalone test library.
pub fn cook_scripts(library: &Path) -> Result<()> {
    static DEFAULTS: LazyLock<Result<Scripts>> = LazyLock::new(|| Scripts::new(BTreeMap::new()));
    DEFAULTS
        .as_ref()
        .map_err(|e| anyhow::anyhow!("{e:#}"))?
        .cook(library)
}

/// Stage just the stock menu as a mod over an existing import. Keep the
/// installed language tables and platform-specific script definitions.
pub(crate) fn cook_menu(layer: &Path) -> Result<()> {
    let destination = crate::output::Destination::new(layer, &[])?;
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
        cook_scripts(cooked.path())?;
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
