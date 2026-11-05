//! Resolve the final menu namespace before starting a menu or a prediction.
mod link;

use super::{Mode, Page, Service, editor};
use crate::authored::{self, Resources};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    diagnostics::Diagnostics,
    font::{BitmapFont, DialogueArt, Spacing},
    library::{DESCRIPTOR, Descriptor, GAME, Library, Source, VERSION},
    menu::MenuArt,
    menu_screen::{self, Key, Screen},
    preparation,
    prepared::Files,
};
use std::{
    collections::BTreeMap,
    sync::{Arc, LazyLock},
};
use symphonia_script::{
    Program,
    authored::{SCREEN_KIND, ScreenInterface, TextReferenceKind, Type},
};
use symphonia_script_compiler::{ScriptKind, SourceResolver, compile};

// Direct engine calls have no script asset to check at link time.
const ENGINE_ROOTS: &[&str] = &[
    "menus/title",
    "menus/battle",
    "menus/shop",
    "menus/crafting",
    "menus/casino",
    Page::Main.screen(),
    Page::Slots(Mode::Save).screen(),
    Page::Slots(Mode::Load).screen(),
    Page::Customize.screen(),
    Page::GradeShop.screen(),
    // The battle command strip and the shop open these editors directly.
    Page::Tech.screen(),
    Page::Unison.screen(),
    Page::Strategy.screen(),
    Page::Equip.screen(),
    // Item destinations are selected by gameplay data.
    Page::Collection.screen(),
    Page::Monsters.screen(),
    Page::Figurines.screen(),
    Page::Manual.screen(),
    Page::WorldMap.screen(),
    Page::Rename.screen(),
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Caller {
    Engine,
    Menu,
    Event,
}

/// Multiple screens can select the same immutable program. Each open instance
/// creates its own VM and uses its own screen's labels and images.
#[derive(Debug, Clone, Default)]
pub struct Catalog {
    pub programs: BTreeMap<Key, Arc<Program>>,
    pub paints: BTreeMap<Key, super::Paint>,
    pub entries: BTreeMap<Key, Vec<Key>>,
    pub screens: BTreeMap<Key, Screen>,
    pub font: Option<Arc<BitmapFont>>,
    pub library: Option<Library>,
}

fn stock_files() -> BTreeMap<String, Arc<[u8]>> {
    resonance_script_content::menu_files()
        .map(|(path, source)| (path, Arc::from(source.as_bytes())))
        .collect()
}

fn menu_library(mut files: BTreeMap<String, Arc<[u8]>>) -> Result<Library> {
    let descriptor = serde_json::to_vec(&Descriptor {
        version: VERSION,
        game: GAME.into(),
    })?;
    files.insert(DESCRIPTOR.to_owned(), descriptor.into());
    Library::from_sources(Source::memory("menus", files)?, &[])
}

impl Catalog {
    /// Public field services are independent of the controller's asset key.
    pub(super) fn destination(&self, key: &Key) -> Result<Option<Page>> {
        let access = self
            .screens
            .get(key)
            .with_context(|| format!("unknown menu screen {key}"))?
            .access;
        ensure!(
            access != Service::Scene,
            "page operation unavailable on {key}"
        );
        Ok(Page::EDITORS
            .iter()
            .find(|(service, _)| *service == access)
            .map(|(_, page)| *page))
    }

    pub(super) fn automatic_editor(&self, key: &Key) -> bool {
        self.screens
            .get(key)
            .is_some_and(|s| !matches!(s.access, Service::Script | Service::Scene))
    }

    /// Link the published controllers once for callers without a cooked screen.
    /// Keep these separate so a mod's command list never acquires implicit links.
    pub fn stock() -> Result<Arc<Self>> {
        static STOCK: LazyLock<Result<Arc<Catalog>>> = LazyLock::new(|| {
            let library = menu_library(stock_files())?;
            let sources = preparation::scripts(&mut library.snapshot(), &|| false)?;
            Catalog::from_sources(&library, &sources).map(Arc::new)
        });
        STOCK
            .as_ref()
            .cloned()
            .map_err(|error| anyhow::anyhow!("prepare stock menus: {error:#}"))
    }

    pub fn prepare(files: &Files) -> Result<Self> {
        let library = files.library().context("missing menu library")?;
        require_screens(library)?;
        Self::from_sources(library, &files.script_sources()?)
    }

    fn from_sources(library: &Library, sources: &impl SourceResolver) -> Result<Self> {
        // A headless script fixture can omit UI artwork. If the dialogue
        // document is present its selected font must resolve, including mods.
        let font = if library.contains_key(DialogueArt::PATH) {
            let (_, font) = DialogueArt::select(library, |_| Ok(()))?;
            Some(Arc::new(font.clone()))
        } else {
            None
        };
        let natives = super::native_declarations();
        let mut resources = ScreenResources {
            library,
            font: font.as_deref(),
            spacing: Spacing::Menu,
        };
        let painters = super::paint::native_declarations();
        // Keep the two host capability sets separate even if a manifest names
        // the same module for both passes.
        let mut compiled = BTreeMap::<(String, bool), Arc<Program>>::new();
        let mut catalog = Self {
            library: Some(library.clone()),
            ..Self::default()
        };
        for (key, screen) in library.catalogue::<Screen>()?.iter() {
            let mut link = |name: &'_ str, drawing: bool| -> Result<Arc<Program>> {
                let cache_key = (name.to_owned(), drawing);
                if let Some(program) = compiled.get(&cache_key) {
                    return Ok(program.clone());
                }
                let module = if drawing {
                    symphonia_script_compiler::compile_menu_painter(name, sources, &painters)?
                } else {
                    compile(name, sources, &natives)?
                };
                ensure!(
                    module.kind == ScriptKind::Menu,
                    "expected `script menu;` for {name}"
                );
                authored::prepare_resources(&module.program, &mut resources)?;
                let program = Arc::new(module.program);
                compiled.insert(cache_key, program.clone());
                Ok(program)
            };
            let program = link(&screen.module, false)
                .with_context(|| format!("prepare {} from {}", key.entry_path(), screen.module))?;
            if let Some(name) = &screen.paint {
                catalog.paints.insert(
                    key.clone(),
                    super::Paint {
                        module: Arc::from(name.as_str()),
                        program: link(name, true)
                            .with_context(|| format!("prepare {} from {name}", key.entry_path()))?,
                        library: library.clone(),
                        session: None,
                        context: None,
                    },
                );
            }
            for (parent, entry) in &screen.entries {
                resources
                    .message(catalog.label(entry).0)
                    .with_context(|| format!("entry label in {} for {parent}", key.entry_path()))?;
                catalog
                    .entries
                    .entry(parent.clone())
                    .or_default()
                    .push(key.clone());
            }
            catalog.screens.insert(key.clone(), screen.clone());
            catalog.programs.insert(key.clone(), program);
        }
        // Editor access always carries the editor contract, even on an alias.
        for (key, screen) in &catalog.screens {
            let editor = catalog.automatic_editor(key);
            if let Some((access, _)) = Page::EDITORS
                .iter()
                .find(|(_, page)| page.screen() == key.as_str())
            {
                ensure!(
                    screen.access == *access,
                    "stock editor {key} requires {access:?} access"
                );
            } else if ENGINE_ROOTS.contains(&key.as_str()) {
                ensure!(!editor, "engine screen {key} cannot request editor access");
            } else if screen.access == Service::Script && screen.entries.is_empty() {
                // Only explicit script callers determine this screen's interface.
                continue;
            }
            catalog.controller(key, Caller::Engine, editor.then_some(&editor::INTERFACE))?;
        }
        // Resolve forward references only after every mod override is in place.
        for ((module, _), program) in &compiled {
            catalog
                .check_screen_links(program, Caller::Menu)
                .with_context(|| format!("check menu links in {module}"))?;
        }
        for (parent, children) in &mut catalog.entries {
            // Catalogue traversal is in key order. Preserve that order for ties.
            children.sort_by_key(|child| catalog.screens[child].entries[parent].order);
        }
        catalog.font = font;
        Ok(catalog)
    }

    /// Both static linking and dynamic dispatch use the final installed
    /// controller. Check the contract before changing any caller state.
    pub(super) fn controller(
        &self,
        key: &Key,
        caller: Caller,
        expected: Option<&ScreenInterface>,
    ) -> Result<&Arc<Program>> {
        let target = self
            .programs
            .get(key)
            .with_context(|| format!("unprepared menu screen {key}"))?;
        let actual = interface(target);
        ensure!(
            expected == actual,
            "screen interface mismatch for {key}: expected {}, installed {}",
            describe(expected),
            describe(actual)
        );
        if caller == Caller::Event {
            ensure!(
                self.screens[key].access != Service::Scene,
                "screen {key} requires script access or a typed editor request when opened with ui::open"
            );
        }
        Ok(target)
    }

    pub(crate) fn check_event_links(&self, program: &Program) -> Result<()> {
        self.check_screen_links(program, Caller::Event)
    }

    fn check_screen_links(&self, program: &Program, caller: Caller) -> Result<()> {
        let Some(module) = program.authored() else {
            return Ok(());
        };
        for asset in module
            .assets
            .iter()
            .filter(|asset| asset.kind == SCREEN_KIND)
        {
            self.controller(
                &Key::new(&asset.path)?,
                caller,
                module.screen_assets.get(&asset.index).map(Arc::as_ref),
            )?;
        }
        Ok(())
    }

    /// Stock captions use keys from the active menu artwork. A mod can also
    /// supply its own translated caption directly on an incoming link.
    pub(super) fn label<'a>(&'a self, entry: &'a menu_screen::Entry) -> (&'a str, bool) {
        self.library
            .as_ref()
            .and_then(|library| library.document::<MenuArt>("ui/menu.jsonc").ok())
            .and_then(|art| art.labels.get(&entry.label))
            .map_or((&entry.label, false), |label| (label.as_str(), true))
    }
}

fn interface(program: &Program) -> Option<&ScreenInterface> {
    program.authored()?.screen.as_deref()
}

fn describe(signature: Option<&ScreenInterface>) -> String {
    signature.map_or_else(
        || "ui::Screen".to_owned(),
        |ty| format!("ui::Screen<{}, {}>", ty.request.name, ty.result.name),
    )
}

fn require_screens(library: &Library) -> Result<()> {
    ensure!(
        !library.catalogue::<Screen>()?.is_empty(),
        "no menu screens in this library. Import the game with the current version of Resonance"
    );
    Ok(())
}

/// Check the same composed sources as gameplay, including localized messages
/// and script patches. This does not start a VM, scene, or graphics device.
pub fn check(library: &Library) -> Result<()> {
    require_screens(library)?;
    let mut snapshot = library.snapshot();
    menu_screen::capture_images(&mut snapshot, &Diagnostics::new(true), &|| false)?;
    let sources = preparation::scripts(&mut snapshot, &|| false)?;
    let catalog = Catalog::from_sources(library, &sources)?;
    catalog.check_field_links(&sources, &mut snapshot)?;
    // Only the game checker needs a complete library.
    for &root in ENGINE_ROOTS {
        ensure!(
            catalog.screens.contains_key(root),
            "missing engine menu screen {root}"
        );
    }
    if let Some(font) = catalog.font {
        snapshot
            .read(&font.texture, preparation::ASSET_LIMIT)
            .with_context(|| format!("dialogue font refers to {}", font.texture))?;
    }
    Ok(())
}

struct ScreenResources<'a> {
    library: &'a Library,
    font: Option<&'a BitmapFont>,
    spacing: Spacing,
}

impl Resources for ScreenResources<'_> {
    fn asset(
        &mut self,
        kind: &str,
        path: &str,
    ) -> Result<symphonia_script::authored::AssetReference> {
        self.library.asset_reference(kind, path)
    }

    fn message(&mut self, text: &str) -> Result<()> {
        if let Some(font) = self.font {
            font.validate_message(text, self.spacing)?;
        }
        Ok(())
    }

    fn substitution(&mut self, ty: Type) -> Result<()> {
        match ty {
            Type::I32 => self.message("0123456789-")?,
            Type::TextReference {
                kind: TextReferenceKind::Character,
                ..
            } => {
                for character in self
                    .library
                    .catalogue::<resonance_content::characters::Entry>()?
                    .values()
                {
                    self.message(&character.name)?;
                }
            }
            Type::TextReference {
                kind: TextReferenceKind::Item,
                ..
            } => {
                for item in self
                    .library
                    .catalogue::<resonance_content::items::Entry>()?
                    .values()
                {
                    if let Some(name) = item.text["name"].as_str() {
                        self.message(name)?;
                    }
                }
            }
            _ => anyhow::bail!("unsupported menu message parameter {ty:?}"),
        }
        Ok(())
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub(in super::super) fn library(entries: &[(&str, &str)]) -> Result<Library> {
        menu_library(
            entries
                .iter()
                .map(|&(path, source)| (path.to_owned(), Arc::from(source.as_bytes())))
                .collect(),
        )
    }

    pub(in super::super) fn main_screen(entries: &[(&str, &str)]) -> Result<crate::menu::Menu> {
        let mut menu = crate::menu::Menu::new(Page::Main, None, false);
        menu.install_scripts(Arc::new(prepare(&library(entries)?)?))?;
        Ok(menu)
    }

    pub(in super::super) fn prepare(library: &Library) -> Result<Catalog> {
        let mut snapshot = library.snapshot();
        menu_screen::capture_images(&mut snapshot, &Diagnostics::new(true), &|| false)?;
        preparation::scripts(&mut snapshot, &|| false)?;
        Catalog::prepare(&Files::from_snapshot(
            snapshot,
            || false,
            Default::default(),
        )?)
    }

    impl Catalog {
        pub(crate) fn stock_overlay(overrides: &[(&str, &str)]) -> Result<Self> {
            let mut files = stock_files();
            files.extend(
                overrides
                    .iter()
                    .map(|&(path, src)| (path.to_owned(), Arc::from(src.as_bytes()))),
            );
            prepare(&menu_library(files)?)
        }
    }

    /// Exercise a controller in the same graph as gameplay, including return routes.
    pub(crate) fn controller(name: &str, from: &str, to: &str) -> Result<Catalog> {
        let path = format!("scripts/menu/{name}.sym");
        if from.is_empty() {
            return Ok((*Catalog::stock()?).clone());
        }
        let mut files = stock_files();
        let source = std::str::from_utf8(&files[&path])?.replace("\r\n", "\n");
        assert!(source.contains(from), "patch target missing in {path}");
        files.insert(path, source.replace(from, to).into_bytes().into());
        prepare(&menu_library(files)?)
    }

    #[test]
    fn entries_sort_by_order_then_key_and_reuse_code() -> Result<()> {
        let entry = |order| {
            serde_json::json!({
                "module": "screen",
                "entries": {"menus/main": {"order": order, "label": "Go"}}
            })
            .to_string()
        };
        let files = library(&[
            ("menus/main/screen.jsonc", r#"{"module":"screen"}"#),
            ("menus/z/screen.jsonc", &entry(1)),
            ("menus/a/screen.jsonc", &entry(1)),
            ("menus/k/screen.jsonc", &entry(0)),
            ("scripts/screen.sym", "script menu; pub task run() {}"),
        ])?;
        let catalog = prepare(&files)?;
        let main = Key::new("menus/main")?;
        let children = &catalog.entries[&main];
        let keys: Vec<_> = children.iter().map(Key::as_str).collect();
        assert_eq!(keys, ["menus/k", "menus/a", "menus/z"]);
        assert!(Arc::ptr_eq(
            &catalog.programs[&main],
            &catalog.programs[&children[0]]
        ));
        Ok(())
    }

    #[track_caller]
    pub(in super::super) fn expect_error<T>(result: Result<T>, fragments: &[&str]) {
        let Err(error) = result else {
            panic!("expected failure containing {fragments:?}")
        };
        let message = format!("{error:#}");
        for fragment in fragments {
            assert!(
                message.contains(*fragment),
                "expected {fragment:?} in {message}"
            );
        }
    }

    #[track_caller]
    pub(super) fn rejected(files: &Library, reason: &str) {
        expect_error(check(files), &[reason]);
        expect_error(prepare(files), &[reason]);
    }

    #[test]
    fn preparation_and_validation_reject_invalid_menus() -> Result<()> {
        rejected(&library(&[])?, "no menu screens");
        for root in ["menus/title", "menus/equip", "menus/manual"] {
            let mut files = stock_files();
            files.remove(&format!("{root}/screen.jsonc"));
            expect_error(check(&menu_library(files)?), &[root]);
        }
        let missing = r#"script menu;
            use game::ui;
            asset Missing: ui::Screen = "menus/missing";
            pub task run() {}
        "#;
        for (source, reason) in [
            ("script menu; task run() {}", "pub task run()"),
            ("script field; pub task run() {}", "expected `script menu;`"),
            (missing, "missing menu-screen resource menus/missing"),
            (
                "script menu; pub task run(x: i32) -> i32 { return x; }",
                "screen interface mismatch for menus/main",
            ),
        ] {
            let files = library(&[
                ("menus/main/screen.jsonc", r#"{"module":"screen"}"#),
                ("scripts/screen.sym", source),
            ])?;
            rejected(&files, reason);
        }
        Ok(())
    }
}
