//! Read named resources directly from the installed Steam archive.
use crate::prelude::*;
use crate::{
    archive::{Directory, Entry},
    formations::Encounters,
    package::Resident,
    text,
};
use std::{
    fs,
    path::PathBuf,
    sync::{Arc, Mutex, OnceLock},
};
use symphonia_script::message::TextEncoding;

const BATTLE: &str = "btlusual.pac";
const SYSTEM: &str = "SYSTEM.PAC";
const SOUND: &str = "allphd.pak";
const TEXT: &str = "TOS_TEXT.TXB";
const ARCHIVES: &str = "P12E/Data/TOS_Server/Archive/Release";

/// Archive lookups are case-insensitive. Compare only the final suffix,
/// without allocating a lower-case copy of a package member.
pub(crate) fn extension(name: &str, suffix: &str) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case(suffix))
}

pub(crate) fn scenario_encoding(name: &str) -> TextEncoding {
    // The untranslated skit debugger retains its original Japanese code page.
    if name.eq_ignore_ascii_case("FC_C004.skp") {
        TextEncoding::ShiftJis
    } else {
        TextEncoding::WesternWithShiftJisSymbols
    }
}

pub use resonance_content::localization::Language;

pub(crate) type Cached<T> = OnceLock<Result<T>>;

pub(crate) fn cached<T>(cell: &Cached<T>, read: impl FnOnce() -> Result<T>) -> Result<&T> {
    cell.get_or_init(read)
        .as_ref()
        .map_err(|error| anyhow::anyhow!("{error:#}"))
}

// Keep each derived table beside its cache owner and decoder. Language
// views may share an archive, so group by the package supplying the bytes.
macro_rules! resources {
    ($cache:ident($source:ident) { $($owner:expr => {
        $($name:ident: $ty:ty = $read:expr;)+
    })+ }) => {
        #[derive(Default)]
        struct $cache { $($( $name: Cached<$ty>, )+)+ }
        impl Source {
            $($(pub fn $name(&self) -> Result<&$ty> {
                let $source = self;
                cached(&$owner.$name, || $read)
            })+)+
        }
    };
}

resources! { Resources(source) {
    source.resources(BATTLE) => {
        battle: Resident = source.package(BATTLE);
        martial: crate::battle_martial::Catalogue = crate::battle_martial::read(source);
        encounters: Encounters = Encounters::read(source);
    }
    source.resources(SYSTEM) => { system: Resident = source.package(SYSTEM); }
    source.resources(SOUND) => { sound: Resident = source.package(SOUND); }
    source.resources(TEXT) => {
        text: text::Bank = text::Bank::parse(&source.require(TEXT)?);
    }
}}

resources! { Tables(source) {
    source.install.tables => {
        roster: Vec<crate::battle_party_mappings::Member> = crate::battle_party_mappings::read(source.image());
        atlas: crate::effect_atlas::Directory = crate::effect_atlas::Directory::read(source.image());
        artes: crate::techniques::Artes = crate::techniques::Artes::read(source.image());
        fields: crate::field_directory::Fields =
            crate::field_directory::Fields::read(&source.localized(Language::English));
    }
}}

struct Archive {
    directory: Directory,
    data: Mutex<fs::File>,
    resources: Resources,
}

impl Archive {
    fn open(root: &Path, region: &str) -> Result<Self> {
        let root = root.join(ARCHIVES).join(region).join("WIN");
        let data = fs::File::open(root.join("TLFILE.TLDAT"))?;
        let directory = Directory::parse(
            &fs::read(root.join("FILEHEADER.TOFHDB"))?,
            data.metadata()?.len(),
        )
        .with_context(|| format!("read Steam archive {}", root.display()))?;
        Ok(Self {
            directory,
            data: Mutex::new(data),
            resources: Resources::default(),
        })
    }

    fn read(&self, name: &str, entry: &Entry) -> Result<Vec<u8>> {
        let extension = name
            .rsplit_once('.')
            .context("resource needs an extension")?
            .1;
        entry
            .extension()
            .eq_ignore_ascii_case(extension)
            .require_with(|| {
                format!("Steam resource hash matched a different extension: {name}")
            })?;
        entry
            .read(&mut *self.data.lock().unwrap())
            .with_context(|| format!("read Steam resource {name}"))
    }
}

#[derive(Default)]
struct SharedResources {
    packages: BTreeMap<String, Arc<[u8]>>,
    size: u64,
}

/// A language view shares one installation, including the executable and
/// its derived tables. Only resources actually replaced in a regional
/// archive have a separate cache entry.
struct Installation {
    root: PathBuf,
    executable: PeImage,
    archives: Vec<Archive>,
    shared: Mutex<SharedResources>,
    tables: Tables,
}

/// One conversion pass always reads one installation and publishes to
/// one staging directory. A focused update can also read a previous
/// library. Translation passes read the shared English results.
#[derive(Clone, Copy)]
pub(crate) struct Import<'a> {
    pub source: &'a Source,
    pub output: &'a Path,
    previous: Option<output::Inputs<'a>>,
}

impl<'a> Import<'a> {
    pub fn with_inputs(self, inputs: impl Into<output::Inputs<'a>>) -> Self {
        Self {
            previous: Some(inputs.into()),
            ..self
        }
    }

    pub fn previous(self) -> Option<output::Inputs<'a>> {
        self.previous
    }

    pub fn inputs(self) -> output::Inputs<'a> {
        self.previous.unwrap_or_else(|| self.output.into())
    }
}

#[derive(Clone)]
pub(crate) struct Source {
    pub language: Language,
    install: Arc<Installation>,
}

impl Source {
    pub fn stage<'a>(&'a self, output: &'a Path) -> Import<'a> {
        Import {
            source: self,
            output,
            previous: None,
        }
    }

    pub fn open(root: &Path) -> Result<Self> {
        let executable = fs::read(root.join("TOS.exe")).context("Steam input needs TOS.exe")?;
        let executable = PeImage::parse(executable).context("read Steam executable")?;
        if root.join("steam_appid.txt").try_exists()? {
            (fs::read_to_string(root.join("steam_appid.txt"))?.trim() == "372360")
                .require("expected Steam app 372360")?;
        }
        let archives = read_rows(Language::ALL, |language| {
            Archive::open(root, &format!("R{:02}", language.slot()))
                .with_context(|| format!("open Steam {} archive", language.name()))
        })?;
        let install = Installation {
            root: root.to_owned(),
            executable,
            archives,
            shared: Default::default(),
            tables: Default::default(),
        };
        Ok(Self {
            language: Language::English,
            install: Arc::new(install),
        })
    }

    pub fn root(&self) -> &Path {
        &self.install.root
    }
    pub fn image(&self) -> &PeImage {
        &self.install.executable
    }

    pub fn localized(&self, language: Language) -> Self {
        Self {
            language,
            install: self.install.clone(),
        }
    }

    fn regional(&self, name: &str) -> Option<(&Archive, &Entry)> {
        if self.language == Language::English {
            return None;
        }
        let archive = &self.install.archives[self.language.slot() as usize - 1];
        Some((archive, archive.directory.find(name)?))
    }

    pub fn has_localized(&self, name: &str) -> bool {
        self.regional(name).is_some()
    }

    fn find(&self, name: &str) -> Option<(&Archive, &Entry)> {
        self.regional(name).or_else(|| {
            let base = &self.install.archives[0];
            Some((base, base.directory.find(name)?))
        })
    }

    fn resources(&self, name: &str) -> &Resources {
        &self
            .regional(name)
            .map_or(&self.install.archives[0], |(archive, _)| archive)
            .resources
    }

    pub fn package(&self, name: &str) -> Result<Resident> {
        Resident::parse(self.require(name)?)
    }

    pub fn actor_package(&self, name: &str) -> Result<Option<Resident>> {
        (!extension(name, "tomdlb_d"))
            .then(|| self.package(name))
            .transpose()
    }

    pub fn enemy(&self, id: u16) -> Result<Arc<[u8]>> {
        self.shared(crate::monsters::package(self.image(), id)?)
    }

    /// The field and enemy directories are used across several passes and
    /// languages. Keep a single resource budget for this shared working set.
    /// A regional replacement is read only for that language.
    pub fn shared(&self, name: &str) -> Result<Arc<[u8]>> {
        if self.has_localized(name) {
            return Ok(self.require(name)?.into());
        }
        let mut cache = self.install.shared.lock().unwrap();
        if let Some(bytes) = cache.packages.get(name) {
            return Ok(bytes.clone());
        }
        let bytes: Arc<[u8]> = self.require(name)?.into();
        let size = cache.size + bytes.len() as u64;
        if size <= crate::archive::RESOURCE_LIMIT {
            cache.packages.insert(name.to_owned(), bytes.clone());
            cache.size = size;
        }
        Ok(bytes)
    }

    pub fn menu(&self) -> Result<text::Menu<'_>> {
        Ok(text::Menu {
            image: self.image(),
            bank: self.text()?,
            slot: self.language.slot(),
        })
    }

    pub fn contains(&self, name: &str) -> Result<bool> {
        validate_name(name)?;
        Ok(self.find(name).is_some())
    }

    pub fn read(&self, name: &str) -> Result<Option<Vec<u8>>> {
        validate_name(name)?;
        self.find(name)
            .map(|(archive, entry)| archive.read(name, entry))
            .transpose()
    }

    pub(crate) fn read_encoded(&self, name: &str) -> Result<Option<(Vec<u8>, TextEncoding)>> {
        Ok(self
            .read(name)?
            .map(|bytes| (bytes, scenario_encoding(name))))
    }

    pub fn scenario(&self, name: &str) -> Result<(Vec<u8>, TextEncoding)> {
        extension(name, "bin").require("scenario needs a .bin reference")?;
        if let Some(resource) = self.read_encoded(&format!("{name}_"))? {
            return Ok(resource);
        }
        self.read_encoded(name)?
            .with_context(|| format!("missing Steam scenario {name}"))
    }

    pub fn require(&self, name: &str) -> Result<Vec<u8>> {
        self.read(name)?
            .with_context(|| format!("missing Steam resource {name}"))
    }
}

pub(crate) fn validate_name(name: &str) -> Result<()> {
    (!name.is_empty()
        && name.len() <= 255
        && name != "."
        && name != ".."
        && (name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))))
    .require_with(|| format!("invalid Steam resource name {name:?}"))
}
