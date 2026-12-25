//! The authoring view of the same inventory and composition used by gameplay.
//! A request can name a translated owner, a media member or an effect program.
use super::*;
use crate::{
    action::Effect,
    media::{self, Binding, export},
};

/// Physical patches are layer operations. Only their targets are assets.
fn public(name: &str) -> bool {
    !matches!(name, DESCRIPTOR | MANIFEST | "overlay.sym")
        && !name.ends_with(COLLECTION_SUFFIX)
        && !name.ends_with(".patch.sym")
        && !name.ends_with(".patch.jsonc")
        && !name.ends_with(".patch")
}

mod check;
mod describe;
mod destination;

pub use crate::media::links::Role;
pub use check::check_mods;
pub use describe::describe;

fn document_hint(registry: &Registry, key: &str) -> String {
    if let Some(target) = resonance_formats::document_patch_target(key) {
        return format!("Use the target document {target}");
    }
    if !key.ends_with(".jsonc") {
        let path = format!("{key}.jsonc");
        if registry.owner(&path).is_ok() {
            return format!("Try {path}");
        }
        let paths = registry
            .descriptors
            .iter()
            .filter_map(|owner| owner.pattern.path(key).ok())
            .collect::<Vec<_>>();
        if !paths.is_empty() {
            return format!("Use a document path such as {}", paths.join(" or "));
        }
    }
    "Choose a public path from assets list".into()
}

pub enum Kind {
    File,
    Script,
    Messages,
    Document,
    Media(Binding),
    Program,
    Removed,
}

impl Kind {
    fn file(name: &str) -> Self {
        match media::extension(name) {
            "sym" => Self::Script,
            "messages" => Self::Messages,
            "jsonc" => Self::Document,
            "flac" | "ktx2" | "glb" | "m1v" => Self::Media(Binding::file(name)),
            _ => Self::File,
        }
    }

    /// Only effect programs redirect to an owning document. Localized
    /// members always name media, never programs in a translated bank.
    fn resolve(library: &Library, name: &str, key: &str) -> Result<(Self, String)> {
        if let Some(entry) = library.media(key) {
            return Ok((Self::Media(entry.clone()), key.into()));
        }
        if key.contains('#') {
            (name == key && key.starts_with(Effect::ROOT))
                .require_with(|| format!("unknown media {name}"))?;
            let bank = library.resource_entry(Effect::FAMILY, key)?;
            return Ok((Self::Program, bank));
        }
        media::validate_reference(key)?;
        let kind = if library.contains_key(key) {
            Self::file(key)
        } else {
            Self::Removed
        };
        Ok((kind, key.into()))
    }
}

/// Include translations actually supplied, even for inactive languages.
pub fn list(root: &Path, mods: &[PathBuf]) -> Result<BTreeSet<String>> {
    let inputs = Inputs::paths(root, mods)?;
    let mut names = BTreeSet::new();
    for inventory in &inputs.inventories {
        for (path, kind) in &inventory.entries {
            if matches!(kind, selection::Kind::Text | selection::Kind::Audio) {
                names.insert(selection::localized_target(path));
            }
        }
    }
    let english = Language::English.name();
    let library = inputs.select(Some((english, english)))?;
    for (name, file) in &library.index.files {
        if public(name) && (file.layer.is_some() || file.document.is_some()) {
            names.insert(name.to_string());
        }
    }
    for (bank, effect) in library.catalogue::<Effect>()?.iter() {
        for program in effect.program_names() {
            names.insert(format!("{bank}#{program}"));
        }
    }
    Ok(names)
}

pub struct Asset {
    pub library: Library,
    pub name: String,
    /// Path in the selected namespace. A program belongs to its bank document.
    pub owner: String,
    pub kind: Kind,
    pub roles: BTreeSet<Role>,
    pub consumers: Vec<String>,
    pub source: Contribution,
    pub replacement: String,
    packages: Vec<PackageInventory>,
    translation: std::cell::OnceCell<export::Translation>,
}

impl Asset {
    /// Resolve a request once for inspection and export. Message tables are
    /// already public files and keep their language prefix in the namespace.
    pub fn open(root: &Path, mods: &[PathBuf], name: &str) -> Result<Self> {
        let (language, key) = match media::split_language(name) {
            (Some(id), path) if !path.ends_with(".messages") => (Some(id), path),
            _ => (None, name),
        };
        (public(key)
            && (!(language.is_some()
                && (key.ends_with(".sym") || key.starts_with("localization/")))))
        .require_with(|| {
            format!("{name} is a layer input. Choose a public asset from assets list")
        })?;
        let english = Language::English.name();
        let audio = localization::audio_resource(key);
        let (text, dub) = match language {
            Some(id) if key.contains('#') => (id, id),
            Some(id) if audio => (english, id),
            Some(id) => (id, english),
            None => (english, english),
        };
        let mut inputs = Inputs::paths(root, mods)?;
        // Keep only mod declarations for export, independent of the selected language.
        let mut packages = vec![PackageInventory::default()];
        packages.extend(
            inputs.inventories[1..]
                .iter_mut()
                .map(|inventory| std::mem::take(&mut inventory.package)),
        );
        let library = inputs.select(Some((text, dub)))?;
        let (kind, owner) = Kind::resolve(&library, name, key)?;
        if let Some(id) = language {
            let selected = if library
                .media(key)
                .map_or(audio, |entry| entry.extension() == "flac")
            {
                library.audio_language()
            } else {
                library.language()
            };
            (selected == id).require_with(|| format!("unknown language {id:?} for {key}"))?;
        }
        let (mut roles, consumers) = library.asset_usage(key);
        let file = match &kind {
            Kind::Media(entry) if key.contains('#') => {
                // Named GLBs are motions, even when not yet referenced.
                if entry.extension() == "glb" {
                    roles.insert(Role::Motion);
                }
                media::loose_path(&owner, entry.extension())?
            }
            _ => owner.clone(),
        };
        let source = library.provenance(&owner, "$").with_context(|| {
            format!(
                "unknown asset {name}. {}",
                document_hint(library.index.registry, key)
            )
        })?;
        let replacement = match language {
            Some(id) => format!("localization/{id}/{file}"),
            None => file,
        };
        validate_path(&replacement)?;
        Ok(Self {
            library,
            name: name.into(),
            owner,
            kind,
            roles,
            consumers,
            source,
            replacement,
            packages,
            translation: Default::default(),
        })
    }

    pub fn document_bytes(&self) -> Option<&[u8]> {
        Some(&self.library.index.document(&self.owner)?.bytes)
    }

    pub fn overrides(&self) -> &[Override] {
        self.library.index.files[self.owner.as_str()]
            .overrides
            .as_deref()
            .map_or(&[], Vec::as_slice)
    }

    /// Only inherited documents accept typed patches. Translations use sparse edits.
    pub fn patch_type(&self) -> Result<Option<&str>> {
        if !matches!(self.kind, Kind::Document) || self.name != self.owner {
            return Ok(None);
        }
        self.library.document_script_type(&self.owner).map(Some)
    }

    /// A patch that preserves the inherited document until the author changes it.
    pub fn patch_template(&self) -> Result<String> {
        let ty = self.patch_type()?.with_context(|| {
            format!(
                "{} cannot take a typed patch. Choose an inherited .jsonc document outside localization/",
                self.name
            )
        })?;
        let short = ty.rsplit("::").next().unwrap();
        Ok(format!(
            "script assets;
use {ty};

pub fn patch(original: {short}) -> {short} {{
    let mut edited = original;
    return edited;
}}
"
        ))
    }

    // Computing the difference requires an unlocalized selection. Reuse it
    // for the order check and the write, and skip it entirely for inspection.
    fn translation(&self) -> Result<&export::Translation> {
        if let Some(value) = self.translation.get() {
            return Ok(value);
        }
        let value = export::translation(&self.library, &self.owner)?;
        Ok(self.translation.get_or_init(|| value))
    }

    /// Only targeted inspection opens payloads. Validate scripts with their
    /// messages joined, even when the resulting diff cannot be exported.
    pub fn verify(&self) -> Result<()> {
        let path = &self.owner;
        if matches!(self.kind, Kind::Script | Kind::Messages) {
            self.library
                .snapshot()
                .read(path, crate::preparation::JSON_LIMIT)?;
        } else if matches!(&self.kind, Kind::Media(entry) if entry.silence().is_none()) {
            self.reader()
                .with_context(|| format!("check media {}", self.name))?;
        }
        crate::skit::document::portraits::check_selected(&self.library, path, &self.consumers)
    }

    /// Check existing declarations and enabled edit order without running
    /// any additional scripts in the destination.
    pub fn destination(&self, root: &Path) -> Result<PathBuf> {
        match self.kind {
            Kind::Removed => anyhow::bail!("{} was removed by {}", self.name, self.source),
            Kind::Program => anyhow::bail!(
                "{} is a program in {}. Patch the bank or explicitly export {}",
                self.name,
                self.owner,
                self.replacement
            ),
            _ => {}
        }
        destination::preflight(self, root)
    }

    pub fn reader(&self) -> Result<StreamReader> {
        let path = &self.owner;
        match &self.kind {
            Kind::Document if self.name != *path => {
                Ok(StreamReader::from_bytes(self.translation()?.bytes.clone()))
            }
            Kind::Document => export::document(&self.library, path),
            Kind::Script => self
                .library
                .script_source(path)
                .map(StreamReader::from_bytes),
            Kind::Media(binding) => export::media(&self.library, path, binding, &self.roles),
            Kind::File | Kind::Messages => self.library.snapshot().open_stream(path),
            Kind::Program | Kind::Removed => anyhow::bail!("{} has no standalone file", self.name),
        }
    }
}
