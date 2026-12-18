use anyhow::Result;
use clap::{Parser, Subcommand};
use resonance_importer::{augment::Disc, check_separate_directory};
use std::{io::Read, path::PathBuf};

const STEAM_ASSETS: &str = "local/steam-assets";

#[derive(Parser)]
#[command(
    name = "resonance-import",
    version,
    about = "Import Symphonia game data into the editable asset library"
)]
struct Args {
    /// Automatic mods directory, matching the game's --mods-directory option.
    #[arg(long, global = true, default_value = "local/mods")]
    mods_directory: PathBuf,
    /// Player data root containing saves/, matching the game's --save-directory.
    #[arg(long, global = true)]
    save_directory: Option<PathBuf>,
    #[command(subcommand)]
    command: Action,
}

#[derive(Subcommand)]
enum Action {
    /// Import an installed Steam copy with all five text languages.
    Steam {
        #[arg(value_name = "STEAM_DIRECTORY")]
        directory: PathBuf,
        #[arg(long, default_value = STEAM_ASSETS)]
        output: PathBuf,
        /// Install the GameCube enhancements mod from either US disc.
        #[arg(long, value_name = "DISC", conflicts_with = "category")]
        gamecube: Option<PathBuf>,
        /// Recook one category in a library that already contains its dependencies.
        #[arg(long)]
        category: Option<resonance_steam_importer::Category>,
        /// Limit a category to these native IDs (repeat for enemy categories).
        #[arg(long, requires = "category")]
        id: Vec<u16>,
    },
    /// Install the GameCube enhancements mod over an existing Steam library.
    Augment {
        /// Either US GameCube disc image (RVZ, ISO, GCM or GCZ).
        disc: PathBuf,
        #[arg(long, default_value = STEAM_ASSETS)]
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
}

fn main() -> Result<()> {
    let args = Args::parse();
    let mods = &args.mods_directory;
    if let Ok(root) = args
        .save_directory
        .map(Ok)
        .unwrap_or_else(resonance_persistence::default_directory)
    {
        let mut outputs = vec![mods.as_path()];
        if let Action::Steam { output, .. } = &args.command {
            outputs.push(output);
        }
        for name in ["saves", "quicksaves", "backups"] {
            check_separate_directory(&root.join(name), &outputs)?;
        }
    }
    match args.command {
        Action::Augment { disc, assets } => {
            check_separate_directory(mods, &[&assets, &disc])?;
            Disc::open(&disc)?.install(&assets, mods)?;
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
                &resonance_importer::output::read(&package)?,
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
        Action::Steam {
            directory,
            output,
            category,
            id,
            gamecube,
        } => {
            check_separate_directory(mods, &[&output, &directory])?;
            if let Some(category) = category {
                resonance_steam_importer::cook_category(&directory, &output, category, &id)?;
            } else {
                let source = gamecube
                    .as_deref()
                    .map(|disc| {
                        check_separate_directory(&output, &[disc])?;
                        check_separate_directory(mods, &[disc])?;
                        Disc::open(disc)
                    })
                    .transpose()?;
                resonance_steam_importer::cook_all(&directory, &output)?;
                if let Some(source) = source {
                    source.install(&output, mods)?;
                }
                let example = mods.join("000100-ghost-wolf");
                if resonance_importer::install_ghost_wolf(&output, &example)? {
                    println!("Installed Ghost Wolf: {}", example.display());
                }
            }
            println!("Cooked Steam assets: {}", output.display());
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
    }
    Ok(())
}
