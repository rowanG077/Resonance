use anyhow::{Context, Result, ensure};
use clap::{Parser, Subcommand};
use nod::{
    common::PartitionKind,
    read::{DiscOptions, DiscReader, PartitionOptions},
};
use std::{
    collections::BTreeSet,
    fs,
    io::Read,
    path::{Component, Path, PathBuf},
};

mod saves;

#[derive(Parser)]
#[command(
    name = "resonance-import",
    version,
    about = "Cook the editable asset library, optionally extracting both disc images first"
)]
struct Args {
    /// Original GameCube disc 1 image (RVZ, ISO or GCM).
    #[arg(value_name = "DISC_1", requires = "disc2")]
    disc1: Option<PathBuf>,
    /// Original GameCube disc 2 image; only its nine additional files are read.
    #[arg(value_name = "DISC_2", requires = "disc1")]
    disc2: Option<PathBuf>,
    /// Output library to overwrite, also the engine's default asset directory.
    #[arg(long, default_value = "local/all-assets")]
    output: PathBuf,
    /// Automatic mods directory, matching the game's --mods-directory option.
    #[arg(long, global = true, default_value = "local/mods")]
    mods_directory: PathBuf,
    /// Player data root containing saves/, matching the game's --save-directory.
    #[arg(long, global = true)]
    save_directory: Option<PathBuf>,
    /// Cook assets without converting older player saves and preferences.
    #[arg(long, global = true)]
    skip_save_migration: bool,
    #[command(subcommand)]
    command: Option<Action>,
}

#[derive(Subcommand)]
enum Action {
    /// Upgrade older saves, preferences and bundled Ghost Wolf using an already cooked library.
    MigrateSaves {
        #[arg(long, default_value = "local/all-assets")]
        assets: PathBuf,
    },
    /// Decode native effect declarations for an external observation.
    InspectEffectTemplates,
    /// Observe original projectile rows with their current declared artwork.
    InspectEnemyProjectiles {
        #[arg(long)]
        package: PathBuf,
        #[arg(long)]
        assets: PathBuf,
        #[arg(long)]
        original: u8,
    },
    /// Bind one observed package motion to its receiving party body.
    BindFixtureMotion {
        #[arg(long)]
        extracted: PathBuf,
        #[arg(long)]
        package: PathBuf,
        #[arg(long)]
        package_clip: u16,
        #[arg(long)]
        character: u8,
        #[arg(long)]
        costume: u8,
        #[arg(long)]
        output: PathBuf,
    },
    /// Convert the extracted GameCube source into the editable asset library.
    CookAll {
        #[arg(long, default_value = EXTRACTED_DISCS)]
        extracted: PathBuf,
        #[arg(long, default_value = "local/all-assets")]
        output: PathBuf,
    },
    /// Extract one original GameCube disc into a source directory.
    Extract {
        #[arg(long)]
        disc: PathBuf,
        /// Destination for this disc (default: local/extracted-discs/disc1 or disc2).
        #[arg(long)]
        output: Option<PathBuf>,
    },
}

const EXTRACTED_DISCS: &str = "local/extracted-discs";

fn main() -> Result<()> {
    let args = Args::parse();
    let Some(command) = args.command else {
        let extracted = Path::new(EXTRACTED_DISCS);
        let saves = saves::directory(
            args.save_directory,
            &[extracted, &args.output, &args.mods_directory],
        )?;
        if let (Some(disc1), Some(disc2)) = (&args.disc1, &args.disc2) {
            resonance_importer::check_separate_directory(
                &args.mods_directory,
                &[disc1, disc2, extracted, &args.output],
            )?;
            resonance_importer::Destination::new(&args.output, &[disc1, disc2, extracted])?;
            for image in [disc1, disc2] {
                image
                    .canonicalize()
                    .with_context(|| format!("open disc image {}", image.display()))?;
            }
            for directory in ["disc1", "disc2"] {
                resonance_importer::Destination::new(&extracted.join(directory), &[disc1, disc2])?;
            }
            eprintln!("Reading disc 1: {}", disc1.display());
            extract(disc1, None, Some(0))?;
            eprintln!("Reading disc 2 supplement: {}", disc2.display());
            extract(disc2, None, Some(1))?;
        }
        eprintln!("Cooking asset library: {}", args.output.display());
        cook(
            extracted,
            &args.output,
            &args.mods_directory,
            saves.as_deref().filter(|_| !args.skip_save_migration),
        )?;
        return Ok(());
    };
    match command {
        Action::MigrateSaves { assets } => {
            ensure!(
                !args.skip_save_migration,
                "cannot skip migration with migrate-saves"
            );
            let root = saves::directory(args.save_directory, &[&assets, &args.mods_directory])?
                .context("specify --save-directory")?;
            resonance_importer::upgrade_ghost_wolf(
                &assets,
                &args.mods_directory.join("000100-ghost-wolf"),
            )
            .context("upgrade bundled Ghost Wolf mod")?;
            saves::migrate(&root, &assets, &args.mods_directory)?;
        }
        Action::InspectEnemyProjectiles {
            package,
            assets,
            original,
        } => {
            use resonance_content::{diagnostics::Diagnostics, library::Library, prepared::Files};
            use sha2::{Digest, Sha256};
            let mut snapshot = Library::open(&assets, &[])?.snapshot();
            let rows = resonance_importer::inspect_enemy_projectiles(
                &fs::read(package)?,
                original,
                |path| snapshot.read(path, resonance_content::preparation::ASSET_LIMIT),
            )?;
            let files = Files::from_snapshot(snapshot, || false, Diagnostics::new(true))?;
            let pins = files
                .iter()
                .map(|(path, bytes)| {
                    (
                        path,
                        Sha256::digest(bytes)
                            .iter()
                            .map(|byte| format!("{byte:02x}"))
                            .collect::<String>(),
                    )
                })
                .collect::<std::collections::BTreeMap<_, _>>();
            println!("{}", serde_json::json!({"projectiles":rows,"files":pins}));
        }
        Action::InspectEffectTemplates => {
            let mut bytes = Vec::new();
            std::io::stdin().read_to_end(&mut bytes)?;
            println!("{}", resonance_importer::inspect_effect_templates(&bytes)?);
        }
        Action::BindFixtureMotion {
            extracted,
            package,
            package_clip,
            character,
            costume,
            output,
        } => {
            println!(
                "{}",
                resonance_importer::bind_fixture_motion(
                    &extracted,
                    &package,
                    package_clip,
                    character,
                    costume,
                    &output
                )?
            );
        }
        Action::CookAll { extracted, output } => {
            let saves = saves::directory(
                args.save_directory,
                &[&extracted, &output, &args.mods_directory],
            )?;
            cook(
                &extracted,
                &output,
                &args.mods_directory,
                saves.as_deref().filter(|_| !args.skip_save_migration),
            )?;
        }
        Action::Extract { disc, output } => {
            let target = output
                .as_deref()
                .unwrap_or_else(|| Path::new(EXTRACTED_DISCS));
            saves::directory(args.save_directory, &[target])?;
            resonance_importer::check_separate_directory(&args.mods_directory, &[target])?;
            extract(&disc, output.as_deref(), None)?
        }
    }
    Ok(())
}

fn cook(extracted: &Path, output: &Path, mods: &Path, saves: Option<&Path>) -> Result<()> {
    resonance_importer::check_separate_directory(mods, &[extracted, output])?;
    resonance_importer::cook_all(extracted, output)?;
    finish_cook(output, mods, saves)
}

fn finish_cook(assets: &Path, mods: &Path, saves: Option<&Path>) -> Result<()> {
    let output = mods.join("000100-ghost-wolf");
    if resonance_importer::install_ghost_wolf(assets, &output)
        .context("install bundled Ghost Wolf mod")?
    {
        println!("Installed Ghost Wolf: {}", output.display());
    } else {
        println!("Kept existing Ghost Wolf files: {}", output.display());
    }
    println!("Cooked assets: {}", assets.display());
    if let Some(root) = saves {
        saves::migrate(root, assets, mods).context(
            "assets cooked, but player data migration is incomplete. Retry with migrate-saves",
        )?;
    }
    Ok(())
}

const SUPPLEMENT: [&str; 9] = [
    "EV/sce_084_090.afs",
    "EV/sce_091_100.afs",
    "EV/sce_101_110.afs",
    "EV/sce_111_120.afs",
    "EV/sce_121_132.afs",
    "MOV/as2.h4m",
    "MOV/as3.h4m",
    "MOV/s09.h4m",
    "MOV/s10.h4m",
];

fn extract(disc_path: &Path, output: Option<&Path>, expected_disc: Option<u8>) -> Result<()> {
    let disc = DiscReader::new(disc_path, &DiscOptions::default())
        .with_context(|| format!("open disc image {}", disc_path.display()))?;
    let header = disc.header();
    ensure!(
        header.game_id_str() == "GQSEAF"
            && header.disc_version == 0
            && header.is_gamecube()
            && header.disc_num <= 1,
        "expected GameCube GQSEAF revision 0"
    );
    if let Some(number) = expected_disc {
        ensure!(
            header.disc_num == number,
            "expected disc {} at {}, found disc {}",
            number + 1,
            disc_path.display(),
            header.disc_num + 1
        );
    }
    let output = output.map(Path::to_path_buf).unwrap_or_else(|| {
        Path::new(EXTRACTED_DISCS).join(format!("disc{}", u16::from(header.disc_num) + 1))
    });
    let supplement_only = header.disc_num == 1;
    let destination = resonance_importer::Destination::new(&output, &[disc_path])?;
    let mut partition =
        disc.open_partition_kind(PartitionKind::Data, &PartitionOptions::default())?;
    let meta = partition.meta()?;
    let fst = meta.fst().map_err(anyhow::Error::msg)?;
    let files = || {
        fst.iter().filter(|(_, node, name)| {
            node.is_file() && (!supplement_only || SUPPLEMENT.contains(&name.as_str()))
        })
    };
    let mut missing = BTreeSet::from(SUPPLEMENT);
    let mut total = 0;
    for (_, _, name) in files() {
        if supplement_only {
            ensure!(
                missing.remove(name.as_str()),
                "duplicate disc two supplement entry: {name}"
            );
        }
        ensure!(
            !name.is_empty()
                && !name.contains(['\\', ':'])
                && Path::new(&name)
                    .components()
                    .all(|part| matches!(part, Component::Normal(_))),
            "unsafe disc path {name}"
        );
        total += 1;
    }
    ensure!(
        !supplement_only || missing.is_empty(),
        "disc two supplement is incomplete: missing {missing:?}"
    );
    destination.clear()?;
    if !supplement_only {
        fs::create_dir_all(output.join("sys"))?;
        for (name, bytes) in [
            ("boot.bin", meta.raw_boot.as_slice()),
            ("bi2.bin", meta.raw_bi2.as_slice()),
            ("apploader.img", meta.raw_apploader.as_ref()),
            ("main.dol", meta.raw_dol.as_ref()),
            ("fst.bin", meta.raw_fst.as_ref()),
        ] {
            fs::write(output.join("sys").join(name), bytes)?;
        }
    }
    for (index, (_, node, name)) in files().enumerate() {
        let mut bytes = Vec::new();
        partition.open_file(node)?.read_to_end(&mut bytes)?;
        let target = output.join("files").join(&name);
        fs::create_dir_all(target.parent().expect("file has a parent"))?;
        fs::write(target, bytes)?;
        let count = index + 1;
        if count % 100 == 0 || count == total {
            eprintln!(
                "  [{count}/{total} files] Extracting {}: {name}",
                disc_path.display()
            );
        }
    }
    eprintln!("Read {total} source files from {}", disc_path.display());
    Ok(())
}
