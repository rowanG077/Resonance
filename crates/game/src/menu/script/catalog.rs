//! Resolve the final menu namespace before starting a menu or a prediction.
mod link;

use super::{Page, Service, editor};
use crate::authored::{self, Resources};
use anyhow::{Context, Result, ensure};
use resonance_content::requirements;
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
use symphonia_script::compiler::{ScriptKind, SourceResolver, Target};
use symphonia_script::{
    Program,
    authored::{SCREEN_KIND, ScreenInterface, TextReferenceKind, Type},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Caller {
    Engine,
    Menu,
    Event,
}

/// The installed command belongs to its parent, in final display order.
/// Keep the authored key for callers and resolve its caption just once.
#[derive(Debug, Clone)]
pub(super) struct Link {
    pub key: Key,
    pub access: Service,
    pub entry: menu_screen::Entry,
    pub translation: Option<String>,
}

/// A controller, its optional painter and its granted capabilities are
/// installed together. Aliases share code but keep their own images and links.
#[derive(Debug, Clone)]
pub struct InstalledScreen {
    pub program: Arc<Program>,
    pub paint: Option<super::Paint>,
    pub(super) access: Service,
    pub(super) images: std::collections::BTreeSet<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Catalog {
    pub screens: BTreeMap<Key, InstalledScreen>,
    // A standalone scene can expose root links even without installing Main.
    pub(super) commands: BTreeMap<Key, Arc<[Link]>>,
    pub font: Option<Arc<BitmapFont>>,
    pub library: Option<Library>,
}

pub(super) fn stock_files() -> BTreeMap<String, Arc<[u8]>> {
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
        let screens = library.catalogue::<Screen>()?;
        let mut links = BTreeMap::<Key, Vec<Link>>::new();
        let art = LazyLock::new(|| library.document::<MenuArt>("ui/menu.jsonc").ok());
        for (key, screen) in screens.iter() {
            let mut link = |name: &'_ str, drawing: bool| -> Result<Arc<Program>> {
                let cache_key = (name.to_owned(), drawing);
                if let Some(program) = compiled.get(&cache_key) {
                    return Ok(program.clone());
                }
                let target = if drawing {
                    Target::Painter(&painters)
                } else {
                    Target::Program(&natives)
                };
                let module = target.compile(name, sources)?;
                requirements!("expected `script menu;` for {name}" =>
                    module.kind == ScriptKind::Menu
                );
                authored::prepare_resources(&module.program, &mut resources)?;
                let program = Arc::new(module.program);
                compiled.insert(cache_key, program.clone());
                Ok(program)
            };
            let program = link(&screen.module, false)
                .with_context(|| format!("prepare {} from {}", key.entry_path(), screen.module))?;
            let paint = match &screen.paint {
                Some(name) => Some(super::Paint {
                    module: Arc::from(name.as_str()),
                    program: link(name, true)
                        .with_context(|| format!("prepare {} from {name}", key.entry_path()))?,
                    library: library.clone(),
                    session: None,
                    context: None,
                }),
                None => None,
            };
            for (parent, entry) in &screen.entries {
                let translation = art
                    .as_ref()
                    .and_then(|art| art.labels.get(&entry.label))
                    .cloned();
                resources
                    .message(translation.as_deref().unwrap_or(&entry.label))
                    .with_context(|| format!("entry label in {} for {parent}", key.entry_path()))?;
                links.entry(parent.clone()).or_default().push(Link {
                    key: key.clone(),
                    access: screen.access,
                    entry: entry.clone(),
                    translation,
                });
            }
            catalog.screens.insert(
                key.clone(),
                InstalledScreen {
                    program,
                    paint,
                    access: screen.access,
                    images: screen.images.keys().cloned().collect(),
                },
            );
        }
        for (parent, mut rows) in links {
            // Key order breaks ties because catalogue traversal is sorted.
            rows.sort_by_key(|row| row.entry.order);
            catalog.commands.insert(parent, rows.into());
        }
        // Editor access always carries the editor contract, even on an alias.
        for (key, screen) in screens.iter() {
            let editor = Page::editor(screen.access).is_some();
            if let Some(access) = Page::required_access(key.as_str()) {
                requirements!("stock editor {key} requires {access:?} access" =>
                    screen.access == access
                );
            } else if Page::ENGINE_ROOTS.contains(&key.as_str()) {
                ensure!(!editor, "engine screen {key} cannot request editor access");
            } else if screen.access == Service::Script && screen.entries.is_empty() {
                // Only explicit script callers determine this screen's interface.
                continue;
            }
            catalog.screens[key].check(
                key,
                Caller::Engine,
                editor.then_some(&editor::INTERFACE),
            )?;
        }
        // Resolve forward references only after every mod override is in place.
        for ((module, _), program) in &compiled {
            catalog
                .check_screen_links(program, Caller::Menu)
                .with_context(|| format!("check menu links in {module}"))?;
        }
        catalog.font = font;
        Ok(catalog)
    }

    pub(super) fn screen(&self, key: &Key) -> Result<&InstalledScreen> {
        self.screens
            .get(key)
            .with_context(|| format!("unprepared menu screen {key}"))
    }

    pub(crate) fn check_event_links(&self, program: &Program) -> Result<()> {
        self.check_screen_links(program, Caller::Event)
    }

    fn check_screen_links(&self, program: &Program, caller: Caller) -> Result<()> {
        let Some(module) = program.authored() else {
            return Ok(());
        };
        for asset in module.assets.iter().filter(|a| a.kind == SCREEN_KIND) {
            let key = Key::new(&asset.path)?;
            self.screen(&key)?.check(
                &key,
                caller,
                module.screen_assets.get(&asset.index).map(Arc::as_ref),
            )?;
        }
        Ok(())
    }

    pub(super) fn links(&self, parent: &str) -> &[Link] {
        self.commands.get(parent).map_or(&[], AsRef::as_ref)
    }
}

impl InstalledScreen {
    /// Both static linking and dynamic dispatch use the final installed
    /// controller. Check the contract before changing any caller state.
    pub(super) fn check(
        &self,
        key: &Key,
        caller: Caller,
        expected: Option<&ScreenInterface>,
    ) -> Result<()> {
        let actual = interface(&self.program);
        ensure!(
            expected == actual,
            "screen interface mismatch for {key}: expected {}, installed {}",
            describe(expected),
            describe(actual)
        );
        if caller == Caller::Event {
            ensure!(
                self.access != Service::Scene,
                "screen {key} requires script access or a typed editor request when opened with ui::open"
            );
        }
        Ok(())
    }
}

pub(super) fn interface(program: &Program) -> Option<&ScreenInterface> {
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
    for &root in Page::ENGINE_ROOTS {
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
        use TextReferenceKind::*;
        use resonance_content::{characters, items};
        let library = self.library;
        match ty {
            Type::I32 => self.message("0123456789-")?,
            Type::TextReference {
                kind: Character, ..
            } => {
                for character in library.catalogue::<characters::Entry>()?.values() {
                    self.message(&character.name)?;
                }
            }
            Type::TextReference { kind: Item, .. } => {
                for item in library.catalogue::<items::Entry>()?.values() {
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

#[cfg(any(test, feature = "test-support"))]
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

    #[cfg(test)]
    pub(in super::super) fn main_screen(entries: &[(&str, &str)]) -> Result<crate::menu::Menu> {
        let mut menu = crate::menu::Menu::new(Page::Main, None, false);
        menu.install_scripts(Arc::new(prepare(&library(entries)?)?))?;
        Ok(menu)
    }

    #[cfg(test)]
    pub(in super::super) fn prepare(library: &Library) -> Result<Catalog> {
        prepare_with(library, Diagnostics::default())
    }

    fn prepare_with(library: &Library, diagnostics: Diagnostics) -> Result<Catalog> {
        let mut snapshot = library.snapshot();
        menu_screen::capture_images(&mut snapshot, &Diagnostics::new(true), &|| false)?;
        preparation::scripts(&mut snapshot, &|| false)?;
        Catalog::prepare(&Files::from_snapshot(snapshot, || false, diagnostics)?)
    }

    impl Catalog {
        /// Prepare just the authored screens under test, including their painters.
        pub fn fixture(entries: &[(&str, &str)]) -> Result<Self> {
            prepare_with(&library(entries)?, Diagnostics::new(true))
        }

        #[cfg(test)]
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
    #[cfg(test)]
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
        let files = library(&menu_pack! {
            screen "main" => "screen";
            manifest "z" => &entry(1);
            manifest "a" => &entry(1);
            manifest "k" => &entry(0);
            script "screen" => "script menu; pub task run() {}";
        })?;
        let catalog = prepare(&files)?;
        let main = Key::new("menus/main")?;
        let children = &catalog.commands[&main];
        let keys: Vec<_> = children.iter().map(|link| link.key.as_str()).collect();
        observe!("resolved screen order";
            keys => ["menus/k", "menus/a", "menus/z"];
            Arc::ptr_eq(&catalog.screens[&main].program, &catalog.screens[&children[0].key].program);
        );
        Ok(())
    }

    #[cfg(test)]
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

    #[cfg(test)]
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
        script_faults! { |source, reason| {
            let files = library(&menu_pack! {
                screen "main" => "screen";
                script "screen" => source;
            })?;
            rejected(&files, reason);
        }
            "pub task run()" => "script menu; task run() {}";
            "expected `script menu;`" => "script field; pub task run() {}";
            "missing menu-screen resource menus/missing" => missing;
            "screen interface mismatch for menus/main" =>
                "script menu; pub task run(x: i32) -> i32 { return x; }";
        }
        Ok(())
    }
}
