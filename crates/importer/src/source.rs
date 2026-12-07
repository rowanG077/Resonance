//! Read named resources directly from the installed Steam archive.
use crate::prelude::*;
use crate::{archive::Directory, package::Resident, text};
use std::{
    fs,
    path::PathBuf,
    sync::{Arc, Mutex, OnceLock},
};
use symphonia_script::message::TextEncoding;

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

struct Archive {
    directory: Directory,
    data: Mutex<fs::File>,
    text: OnceLock<Result<text::Bank>>,
    battle: OnceLock<Result<Resident>>,
    system: OnceLock<Result<Resident>>,
    sound: OnceLock<Result<Resident>>,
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
            text: OnceLock::new(),
            battle: OnceLock::new(),
            system: OnceLock::new(),
            sound: OnceLock::new(),
        })
    }

    fn read(&self, name: &str) -> Result<Option<Vec<u8>>> {
        let Some(entry) = self.directory.find(name) else {
            return Ok(None);
        };
        let extension = name
            .rsplit_once('.')
            .context("resource needs an extension")?
            .1;
        ensure!(
            entry.extension().eq_ignore_ascii_case(extension),
            "Steam resource hash matched a different extension: {name}"
        );
        entry
            .read(&mut *self.data.lock().unwrap())
            .map(Some)
            .with_context(|| format!("read Steam resource {name}"))
    }
}

#[derive(Default)]
struct SharedResources {
    packages: BTreeMap<String, Arc<[u8]>>,
    size: u64,
}

#[derive(Clone)]
pub(crate) struct Source {
    pub root: PathBuf,
    pub executable: Arc<PeImage>,
    pub language: Language,
    archives: Arc<[Archive]>,
    shared: Arc<Mutex<SharedResources>>,
}

impl Source {
    pub fn open(root: &Path) -> Result<Self> {
        let executable = fs::read(root.join("TOS.exe")).context("Steam input needs TOS.exe")?;
        let executable = PeImage::parse(executable).context("read Steam executable")?;
        if root.join("steam_appid.txt").try_exists()? {
            requirements!("expected Steam app 372360" =>
                fs::read_to_string(root.join("steam_appid.txt"))?.trim() == "372360"
            );
        }
        let archives = read_rows(Language::ALL, |language| {
            Archive::open(root, &format!("R{:02}", language.slot()))
                .with_context(|| format!("open Steam {} archive", language.name()))
        })?;
        Ok(Self {
            root: root.to_owned(),
            executable: Arc::new(executable),
            language: Language::English,
            archives: archives.into(),
            shared: Default::default(),
        })
    }

    pub fn localized(&self, language: Language) -> Self {
        Self {
            language,
            ..self.clone()
        }
    }

    fn selected(&self) -> &Archive {
        &self.archives[self.language.slot() as usize - 1]
    }

    pub fn has_localized(&self, name: &str) -> bool {
        self.language != Language::English && self.selected().directory.find(name).is_some()
    }

    // A replacement in a localized archive belongs to that region. All other
    // readers share the English copy, including its validated directory.
    fn cached<T>(
        &self,
        name: &str,
        slot: impl FnOnce(&Archive) -> &OnceLock<Result<T>>,
        decode: impl FnOnce(Vec<u8>) -> Result<T>,
    ) -> Result<&T> {
        let archive = if self.has_localized(name) {
            self.selected()
        } else {
            &self.archives[0]
        };
        slot(archive)
            .get_or_init(|| decode(self.require(name)?))
            .as_ref()
            .map_err(|error| anyhow::anyhow!("{error:#}"))
    }

    pub fn text(&self) -> Result<&text::Bank> {
        self.cached(
            "TOS_TEXT.TXB",
            |archive| &archive.text,
            |bytes| text::Bank::parse(&bytes),
        )
    }

    pub fn package(&self, name: &str) -> Result<Resident> {
        Resident::parse(self.require(name)?)
    }

    pub fn actor_package(&self, name: &str) -> Result<Option<Resident>> {
        (!extension(name, "tomdlb_d"))
            .then(|| self.package(name))
            .transpose()
    }

    pub fn battle(&self) -> Result<&Resident> {
        self.cached("btlusual.pac", |archive| &archive.battle, Resident::parse)
    }

    pub fn system(&self) -> Result<&Resident> {
        self.cached("SYSTEM.PAC", |archive| &archive.system, Resident::parse)
    }

    pub fn sound(&self) -> Result<&Resident> {
        self.cached("allphd.pak", |archive| &archive.sound, Resident::parse)
    }

    pub fn enemy(&self, id: u16) -> Result<Arc<[u8]>> {
        self.shared(crate::monsters::package(&self.executable, id)?)
    }

    /// The field and enemy directories are used across several passes and
    /// languages. Keep a single resource budget for this shared working set.
    /// A regional replacement is read only for that language.
    pub fn shared(&self, name: &str) -> Result<Arc<[u8]>> {
        if self.has_localized(name) {
            return Ok(self.require(name)?.into());
        }
        let mut cache = self.shared.lock().unwrap();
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
            image: &self.executable,
            bank: self.text()?,
            slot: self.language.slot(),
        })
    }

    pub fn contains(&self, name: &str) -> Result<bool> {
        validate_name(name)?;
        Ok(self.has_localized(name) || self.archives[0].directory.find(name).is_some())
    }

    pub fn read(&self, name: &str) -> Result<Option<Vec<u8>>> {
        validate_name(name)?;
        if self.language != Language::English
            && let Some(bytes) = self.selected().read(name)?
        {
            return Ok(Some(bytes));
        }
        self.archives[0].read(name)
    }

    pub(crate) fn read_encoded(&self, name: &str) -> Result<Option<(Vec<u8>, TextEncoding)>> {
        Ok(self
            .read(name)?
            .map(|bytes| (bytes, scenario_encoding(name))))
    }

    pub fn scenario(&self, name: &str) -> Result<(Vec<u8>, TextEncoding)> {
        ensure!(extension(name, "bin"), "scenario needs a .bin reference");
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
    requirements!("invalid Steam resource name {name:?}" =>
        !name.is_empty(), name.len() <= 255, name != ".", name != "..",
        name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
    );
    Ok(())
}
