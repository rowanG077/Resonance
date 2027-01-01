//! Inspect the game's selected layers without opening a window or an audio device.
use super::Args;
use anyhow::{Context, Result, ensure};
use resonance_content::{
    library::{
        self, Library,
        editable::{self, Asset, Kind},
    },
    media::{Binding, export},
};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

#[derive(clap::Subcommand)]
pub(super) enum Command {
    /// Set up a mod without loading the game.
    #[command(subcommand)]
    Mod(ModCommand),
    /// Discover or extract individual assets from the enabled layers.
    #[command(
        subcommand,
        after_help = "Put --assets, --no-default-mods and --mod before the assets command."
    )]
    Assets(Operation),
}

#[derive(clap::Subcommand)]
pub(super) enum ModCommand {
    /// Create mod.jsonc and README.md without overwriting existing files.
    Init { directory: PathBuf },
}

#[derive(clap::Subcommand)]
pub(super) enum Operation {
    /// Print a collection for a named animation GLB. Run from the mod root.
    IndexGlb {
        bank: String,
        #[arg(value_name = "_packed/FILE.glb")]
        file: String,
    },
    /// Print public names and paths, optionally restricted to a prefix or bank.
    List { prefix: Option<String> },
    /// Show JSONC fields, types, defaults and choices without loading any mods.
    Describe {
        #[arg(value_name = "DOCUMENT.jsonc")]
        name: String,
        /// A field or dotted path, such as field_use or field_use.hp.
        field: Option<String>,
    },
    /// Print a typed no-op patch for an inherited document.
    Patch {
        #[arg(value_name = "DOCUMENT.jsonc")]
        name: String,
    },
    /// Extract one asset as an editable replacement. Existing files are preserved.
    Export {
        #[arg(value_name = "PATH_OR_NAME")]
        name: String,
        /// Existing mod root containing mod.jsonc. Use `mod init` to create one.
        #[arg(long, value_name = "MOD")]
        to: PathBuf,
    },
}

impl Args {
    /// Only commands that read the library need to select layers.
    pub(super) fn run_asset_command(&mut self) -> Result<bool> {
        use Command::*;
        if !self.no_default_mods
            && !matches!(
                self.command,
                Some(Mod(_) | Assets(Operation::IndexGlb { .. } | Operation::Describe { .. }))
            )
        {
            self.mods = library::select_mods(&self.mods_directory, &self.mods)?;
        }
        match (&self.command, &self.check_mods) {
            (Some(_), Some(_)) => anyhow::bail!("choose either assets or --check-mods"),
            (Some(command), None) => command.run(self)?,
            (None, Some(path)) => check_mods(self, path.as_deref())?,
            (None, None) => return Ok(false),
        }
        Ok(true)
    }
}

impl Command {
    fn run(&self, args: &Args) -> Result<()> {
        match self {
            Self::Mod(ModCommand::Init { directory }) => {
                library::check_mod_root(&args.mods_directory, directory)?;
                library::init_mod(directory)?;
                println!("{}", directory.join(library::MANIFEST).display());
            }
            Self::Assets(Operation::IndexGlb { bank, file }) => {
                io::stdout().write_all(&export::index_glb(bank, file)?)?;
            }
            Self::Assets(Operation::List { prefix }) => {
                let names = editable::list(&args.assets, &args.mods)?;
                let mut out = io::stdout().lock();
                for name in names {
                    if prefix.as_ref().is_some_and(|p| !name.starts_with(p)) {
                        continue;
                    }
                    writeln!(out, "{name}")?;
                }
            }
            Self::Assets(Operation::Describe { name, field }) => {
                let description = editable::describe(name, field.as_deref())?;
                io::stdout().write_all(description.as_bytes())?;
            }
            Self::Assets(Operation::Patch { name }) => {
                let asset = Asset::open(&args.assets, &args.mods, name)?;
                let template = asset.patch_template()?;
                let path = Path::new(&asset.owner).with_extension("patch.sym");
                eprintln!("Save in mod   {}", path.display());
                io::stdout().write_all(template.as_bytes())?;
            }
            Self::Assets(Operation::Export { name, to }) => {
                let asset = Asset::open(&args.assets, &args.mods, name)?;
                library::check_mod_root(&args.mods_directory, to)?;
                let path = asset.destination(to)?;
                save(&path, &args.assets, &asset)
                    .with_context(|| format!("export {name} to {}", path.display()))?;
                println!("{}", path.display());
            }
        }
        Ok(())
    }
}

fn save(path: &Path, base: &Path, asset: &Asset) -> Result<()> {
    library::reject_links(path)?;
    ensure!(!path.try_exists()?, "destination already exists");
    let parent = path.parent().context("missing export directory")?;
    let absolute = std::path::absolute(parent)?;
    let ancestor = absolute
        .ancestors()
        .find(|p| p.exists())
        .context("missing destination root")?;
    let base = base.canonicalize()?;
    ensure!(
        !ancestor.canonicalize()?.starts_with(&base),
        "choose a mod directory outside the base library"
    );
    let mut input = asset.reader()?;
    fs::create_dir_all(parent)?;
    library::reject_links(parent)?;
    ensure!(
        !parent.canonicalize()?.starts_with(base),
        "cannot export into the base library"
    );
    let mut output = tempfile::NamedTempFile::new_in(parent)?;
    io::copy(&mut input, output.as_file_mut())?;
    output.persist_noclobber(path)?;
    Ok(())
}

fn check_mods(args: &Args, requested: Option<&str>) -> Result<()> {
    let mut reported = false;
    let mut report = |library: &Library| -> Result<()> {
        resonance_game::check_library(library)?;
        if !reported {
            for (index, (root, package)) in args.mods.iter().zip(library.manifests()).enumerate() {
                eprintln!(
                    "Mod {}  {} {} ({})  {}",
                    index + 1,
                    package.title,
                    package.version,
                    package.name,
                    root.display()
                );
            }
            reported = true;
        }
        eprintln!(
            "Checked {} documents, {} layer overrides (text: {}, audio: {})",
            library.document_paths().count(),
            library.overrides().count(),
            library.language(),
            library.audio_language(),
        );
        Ok(())
    };
    let Some(name) = requested else {
        return editable::check_mods(&args.assets, &args.mods, args.all_languages, report);
    };
    ensure!(
        !args.all_languages,
        "use --check-mods --all-languages without an asset name"
    );
    let asset = Asset::open(&args.assets, &args.mods, name)?;
    let library = &asset.library;
    library.check_media_references()?;
    report(library)?;
    let path = asset.owner.as_str();
    if matches!(asset.kind, Kind::Removed) {
        eprintln!("{path} was removed by {}", asset.source);
        return Ok(());
    }
    if matches!(asset.kind, Kind::Program) {
        eprintln!("Effect program {} belongs to {path}", asset.name);
    }
    eprintln!("{path} supplied by {}", asset.source);
    for entry in asset.overrides() {
        eprintln!("  {} -> {}", entry.previous, entry.replacement);
    }
    for role in &asset.roles {
        eprintln!("Role          {role:?}");
    }
    if let Kind::Media(entry) = &asset.kind {
        inspect_media(entry);
    }
    if let Some(ty) = asset.patch_type()? {
        eprintln!("Patch type    {ty}");
    }
    asset.verify()?;
    eprintln!("Save in mod   {}", asset.replacement);
    for (property, source) in library
        .property_sources(path)
        .filter(|(key, _)| *key != "$")
    {
        eprintln!("  {property} from {source}");
    }
    for consumer in &asset.consumers {
        eprintln!("Referenced by {consumer}");
    }
    if let Some(bytes) = asset.document_bytes() {
        println!("{}", std::str::from_utf8(bytes)?);
    }
    Ok(())
}

fn inspect_media(entry: &Binding) {
    if let Some(clock) = entry.silence() {
        eprintln!(
            "Silence       {} frames, {} Hz, {} channel(s)",
            clock.frames, clock.sample_rate, clock.channels
        );
    } else {
        eprintln!("Source        {}", entry.source);
        if let Some(clip) = entry.clip() {
            eprintln!("Clip          {clip}");
        }
        if let Some([x, y, w, h]) = entry.region() {
            eprintln!("Region        {x}, {y}, {w}, {h}");
        }
    }
}
