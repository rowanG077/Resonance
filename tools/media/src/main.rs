//! Optional texture conversion and document inspection.
use anyhow::{Context, Result, ensure};
use clap::{Parser, Subcommand, ValueEnum};
use resonance_asset_writer::{
    gpu, ktx2,
    texture::{self, Pixels},
};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Parser)]
#[command(
    name = "resonance-texture",
    version,
    about = "Convert textures and inspect asset documents"
)]
struct Args {
    #[command(subcommand)]
    command: Command,
}
#[derive(Subcommand)]
enum Command {
    /// Print selected model or material documents as a JSON array in argument order.
    Documents {
        #[arg(long)]
        library: PathBuf,
        #[arg(required = true)]
        paths: Vec<String>,
    },
    /// Decode one existing mip to PNG.
    Decode {
        input: PathBuf,
        #[arg(long)]
        output: PathBuf,
        #[arg(long, default_value_t = 0)]
        mip: usize,
    },
    /// Preserve supplied pixel levels; never resize or generate mips.
    Convert {
        input: PathBuf,
        #[arg(long)]
        output: PathBuf,
        #[arg(long, value_enum, default_value_t = Format::default())]
        format: Format,
        #[arg(long, value_enum)]
        transfer: Transfer,
        #[arg(long)]
        base_only: bool,
    },
}
#[derive(Clone, Copy, Default, ValueEnum)]
enum Format {
    Rgba8,
    #[default]
    Bc7,
}
#[derive(Clone, Copy, ValueEnum)]
enum Transfer {
    Linear,
    Srgb,
}

fn regular(path: &Path) -> Result<()> {
    for ancestor in std::path::absolute(path)?.ancestors() {
        match fs::symlink_metadata(ancestor) {
            Ok(metadata) => ensure!(
                !metadata.file_type().is_symlink(),
                "symbolic links are unsupported: {}",
                ancestor.display()
            ),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => (),
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}
fn read(path: &Path) -> Result<Vec<u8>> {
    regular(path)?;
    let metadata = fs::metadata(path)?;
    ensure!(
        metadata.is_file() && metadata.len() <= texture::MAX_BYTES as u64,
        "expected bounded image: {}",
        path.display()
    );
    fs::read(path).with_context(|| format!("read {}", path.display()))
}
fn load(path: &Path) -> Result<Vec<Pixels>> {
    let bytes = read(path)?;
    match path
        .extension()
        .and_then(|x| x.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("png") => Ok(vec![texture::png(&bytes)?]),
        Some("dds") => texture::dds::decode(&bytes),
        Some("ktx2") => texture::ktx2(&bytes),
        _ => anyhow::bail!("expected PNG, DDS or KTX2: {}", path.display()),
    }
    .with_context(|| format!("decode {}", path.display()))
}
fn encode(levels: &[Pixels], format: Format, transfer: Transfer) -> Result<Vec<u8>> {
    texture::validate_levels(levels)?;
    let bytes = match format {
        Format::Rgba8 => ktx2::encode_levels(
            levels[0].width,
            levels[0].height,
            &levels.iter().map(|p| p.rgba.as_slice()).collect::<Vec<_>>(),
        )?,
        Format::Bc7 => gpu::encode(levels)?,
    };
    let bytes = ktx2::with_transfer(bytes, matches!(transfer, Transfer::Srgb))?;
    let decoded = texture::ktx2(&bytes)?;
    if matches!(format, Format::Rgba8) {
        ensure!(
            decoded == levels,
            "lossless encoding changed pixels or mips"
        );
    }
    ensure!(
        levels.iter().zip(&decoded).all(|(a, b)| a
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .zip(b.rgba.as_chunks::<4>().0)
            .all(|(a, b)| a[3] != 0 || b[3] == 0)),
        "encoding changed zero alpha"
    );
    Ok(bytes)
}
fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    regular(path)?;
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, bytes).with_context(|| format!("write {}", path.display()))
}
fn output(input: &Path, path: &Path, extension: &str, bytes: &[u8]) -> Result<()> {
    regular(path)?;
    ensure!(
        path.extension().is_some_and(|x| x == extension),
        "output must end in .{extension}"
    );
    ensure!(
        !path.try_exists()? || !same_file::is_same_file(input, path)?,
        "output cannot overwrite input"
    );
    write(path, bytes)
}
fn main() -> Result<()> {
    match Args::parse().command {
        Command::Documents { library, paths } => {
            let mut snapshot = resonance_content::library::Library::open(&library, &[])?.snapshot();
            let mut documents = Vec::new();
            for path in paths {
                ensure!(
                    path.ends_with(".jsonc"),
                    "expected a JSONC document: {path}"
                );
                documents.push(snapshot.json::<serde_json::Value>(
                    &path,
                    resonance_content::preparation::JSON_LIMIT,
                )?);
            }
            println!("{}", serde_json::to_string(&documents)?);
        }
        Command::Decode {
            input,
            output: path,
            mip,
        } => {
            let levels = load(&input)?;
            output(
                &input,
                &path,
                "png",
                &levels.get(mip).context("requested mip is absent")?.png()?,
            )?;
        }
        Command::Convert {
            input,
            output: path,
            format,
            transfer,
            base_only,
        } => {
            let mut levels = load(&input)?;
            if base_only {
                levels.truncate(1);
            }
            output(&input, &path, "ktx2", &encode(&levels, format, transfer)?)?;
        }
    }
    Ok(())
}
