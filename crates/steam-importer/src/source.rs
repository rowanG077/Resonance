//! Read named resources directly from the installed Steam archive.
use crate::{archive::Directory, pe, text};
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
};
use symphonia_script::message::TextEncoding;

const ARCHIVES: &str = "P12E/Data/TOS_Server/Archive/Release";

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
    data: std::sync::Mutex<fs::File>,
    text: OnceLock<Result<text::Bank>>,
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
            data: std::sync::Mutex::new(data),
            text: OnceLock::new(),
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

#[derive(Clone)]
pub(crate) struct Source {
    pub root: PathBuf,
    pub executable: Arc<pe::Image>,
    pub language: Language,
    archives: Arc<[Archive]>,
}

impl Source {
    pub fn open(root: &Path) -> Result<Self> {
        let executable = fs::read(root.join("TOS.exe")).context("Steam input needs TOS.exe")?;
        let executable = pe::Image::parse(executable).context("read Steam executable")?;
        if root.join("steam_appid.txt").try_exists()? {
            ensure!(
                fs::read_to_string(root.join("steam_appid.txt"))?.trim() == "372360",
                "expected Steam app 372360"
            );
        }
        let archives = Language::ALL
            .into_iter()
            .map(|language| {
                Archive::open(root, &format!("R{:02}", language.slot()))
                    .with_context(|| format!("open Steam {} archive", language.name()))
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(Self {
            root: root.to_owned(),
            executable: Arc::new(executable),
            language: Language::English,
            archives: archives.into(),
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

    pub fn text(&self) -> Result<&text::Bank> {
        // All language slots normally share the English archive's bank.
        // Cache by archive so a regional replacement stays local to its readers.
        const NAME: &str = "TOS_TEXT.TXB";
        let archive = if self.has_localized(NAME) {
            self.selected()
        } else {
            &self.archives[0]
        };
        archive
            .text
            .get_or_init(|| text::Bank::parse(&self.require(NAME)?))
            .as_ref()
            .map_err(|error| anyhow::anyhow!("{error:#}"))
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
        ensure!(
            name.to_ascii_lowercase().ends_with(".bin"),
            "scenario needs a .bin reference"
        );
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
    ensure!(
        !name.is_empty()
            && name.len() <= 255
            && name != "."
            && name != ".."
            && name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.')),
        "invalid Steam resource name {name:?}"
    );
    Ok(())
}
