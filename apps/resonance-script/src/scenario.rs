//! Readable original-VM source, matching binary export and lossless assembly.
use crate::{SourceTree, reject_symlinks};
use anyhow::{Context as _, Result, anyhow, ensure};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};
use symphonia_script::compiler::scenario::{Context, Definitions, Source, decompile};
use symphonia_script::{
    message::TextEncoding,
    scenario::{self, BINARY_LIMIT},
};

const SOURCE_LIMIT: usize = 64 * 1024 * 1024;

#[derive(Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
enum Operation {
    Disassemble,
    Assemble,
    Decompile,
    Compile,
}

#[derive(clap::Args)]
pub struct Scenario {
    operation: Operation,
    input: PathBuf,
    target: PathBuf,
    #[arg(long)]
    assets: Option<PathBuf>,
    /// Translation table for compile.
    #[arg(long)]
    messages: Option<PathBuf>,
    /// Decode UTF-8 text during decompile.
    #[arg(long)]
    utf8: bool,
}

impl Scenario {
    pub fn run(&self) -> Result<()> {
        use Operation::*;
        let input = &self.input;
        let target = &self.target;
        let assets = self.assets.as_deref();
        ensure!(
            !self.utf8 || self.operation == Decompile,
            "--utf8 requires decompile"
        );
        ensure!(
            self.messages.is_none() || self.operation == Compile,
            "--messages requires compile"
        );
        reject_symlinks(target)?;
        let (from, to) = match self.operation {
            Disassemble => ("ssb", "ssasm"),
            Assemble => ("ssasm", "ssb"),
            Decompile => ("ssb", "sym"),
            Compile => ("sym", "ssb"),
        };
        ensure!(
            input.extension() == Some(from.as_ref()) && target.extension() == Some(to.as_ref()),
            "expected .{from} input and .{to} output"
        );
        let definitions = || match assets {
            Some(root) => Ok::<_, anyhow::Error>(Definitions::from_sources(&SourceTree::load(
                root.join("scripts"),
            )?)?),
            None => Ok(Definitions::from_sources(
                &resonance_script_content::modules(),
            )?),
        };
        let mut diagnostics = Vec::new();
        let path = || format!("scenario {}", input.display());
        let encoded = match self.operation {
            Compile => {
                read_scenario(input, assets, self.messages.as_deref())?
                    .compile(&definitions()?)?
                    .0
            }
            Decompile => {
                let bytes = read_input(input, BINARY_LIMIT)?;
                let context = assets
                    .and_then(|root| {
                        let root = fs::canonicalize(root).ok()?;
                        let input = fs::canonicalize(input).ok()?;
                        input.strip_prefix(root).ok().map(Context::from_path)
                    })
                    .unwrap_or_else(|| Context::from_path(input));
                let encoding = if self.utf8 {
                    TextEncoding::Utf8
                } else {
                    TextEncoding::ShiftJis
                };
                decompile(&bytes, &definitions()?, context, encoding)?
                    .source
                    .into_bytes()
            }
            Disassemble => {
                let bytes = read_input(input, BINARY_LIMIT)?;
                let (listing, analysis) = scenario::disassemble(&bytes).with_context(path)?;
                ensure!(
                    listing.len() <= SOURCE_LIMIT,
                    "{}: assembly exceeds source size limit",
                    input.display()
                );
                ensure!(
                    scenario::assemble(&listing).with_context(path)? == bytes,
                    "{}: disassembly did not preserve every input byte",
                    input.display()
                );
                diagnostics = analysis.diagnostics;
                listing.into_bytes()
            }
            Assemble => {
                let bytes = read_input(input, SOURCE_LIMIT)?;
                let source = std::str::from_utf8(&bytes).with_context(path)?;
                let encoded = scenario::assemble(source).with_context(path)?;
                // Check the VM admission contract before replacing a runnable file.
                diagnostics = scenario::Analysis::decode(&encoded)
                    .with_context(path)?
                    .diagnostics;
                encoded
            }
        };
        let limit = if to == "ssb" {
            BINARY_LIMIT
        } else {
            SOURCE_LIMIT
        };
        ensure!(
            encoded.len() <= limit,
            "{}: output exceeds {limit} bytes",
            input.display()
        );
        let parent = target
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        fs::create_dir_all(parent).with_context(|| parent.display().to_string())?;
        let path = || target.display().to_string();
        let mut temporary = tempfile::NamedTempFile::new_in(parent).with_context(path)?;
        temporary.write_all(&encoded).with_context(path)?;
        temporary.as_file().sync_all().with_context(path)?;
        temporary.persist(target).with_context(path)?;
        println!("Wrote {} ({} bytes)", target.display(), encoded.len());
        for d in diagnostics {
            println!("{:?}: {}: {}", d.severity, d.code, d.message);
        }
        Ok(())
    }
}

/// The entry and its included parts share one table. Its marker can be in any part.
pub fn read_scenario(
    input: &Path,
    assets: Option<&Path>,
    mut messages: Option<&Path>,
) -> Result<Source> {
    let bytes = read_part(input, assets, &mut messages)?;
    let text = std::str::from_utf8(&bytes).with_context(|| input.display().to_string())?;
    let source = Source::load(&input.display().to_string(), text, |part| {
        read_part(Path::new(part), assets, &mut messages)
    })?;
    ensure!(
        messages.is_none(),
        "{}: --messages requires a localized scenario",
        input.display()
    );
    Ok(source)
}

fn read_part(input: &Path, assets: Option<&Path>, messages: &mut Option<&Path>) -> Result<Vec<u8>> {
    let mut source = read_input(input, SOURCE_LIMIT)?;
    let invalid = |message: &str| anyhow!("scenario {}: {message}", input.display());
    let Some(separator) = symphonia_script::compiler::message_separator(&source) else {
        return Ok(source);
    };
    let table = if let Some(path) = messages.take() {
        path.to_owned()
    } else {
        let root = assets.ok_or_else(|| {
            invalid("localized scenario requires --assets ROOT or --messages FILE")
        })?;
        reject_symlinks(root)?;
        let path = fs::canonicalize(input)?;
        let relative = path
            .strip_prefix(fs::canonicalize(root)?)
            .map_err(|_| invalid("scenario outside --assets ROOT requires --messages FILE"))?;
        root.join("localization/english")
            .join(relative)
            .with_extension("messages")
    };
    let remaining = SOURCE_LIMIT
        .checked_sub(source.len() + separator.len())
        .ok_or_else(|| invalid("localized scenario exceeds source size limit"))?;
    let messages = read_messages(&table, Some((remaining, input)))?;
    source.extend_from_slice(separator.as_bytes());
    source.extend_from_slice(messages.as_bytes());
    Ok(source)
}

/// A translation has exactly one wire format, whether loaded by the editor
/// or during scenario export. A binary export also bounds the joined source.
pub(super) fn read_messages(table: &Path, scenario: Option<(usize, &Path)>) -> Result<String> {
    let limit = scenario.map_or(usize::MAX, |(limit, _)| limit);
    let text = String::from_utf8(read_input(table, limit)?).with_context(|| match scenario {
        Some((_, entry)) => format!(
            "scenario {}: scenario messages are not UTF-8",
            entry.display()
        ),
        None => table.display().to_string(),
    })?;
    symphonia_script::compiler::validate_messages(&table.display().to_string(), &text)?;
    Ok(text)
}

fn read_input(input: &Path, limit: usize) -> Result<Vec<u8>> {
    reject_symlinks(input)?;
    let path = || input.display().to_string();
    ensure!(
        fs::symlink_metadata(input).with_context(path)?.is_file(),
        "source path is not a regular file: {}",
        input.display()
    );
    let mut bytes = Vec::new();
    let file = fs::File::open(input).with_context(path)?;
    file.take((limit as u64).saturating_add(1))
        .read_to_end(&mut bytes)
        .with_context(path)?;
    ensure!(
        bytes.len() <= limit,
        "{}: input exceeds {limit} bytes",
        input.display()
    );
    Ok(bytes)
}
