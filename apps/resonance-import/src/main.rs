use anyhow::Result;
use clap::{Parser, Subcommand};
use resonance_content::battle_projectile::Projectile;
use resonance_importer::{augment::Disc, check_separate_directory};
use std::{
    io::Read,
    path::{Path, PathBuf},
};

#[derive(Parser)]
#[command(
    name = "resonance-import",
    version,
    about = "Import Symphonia game data into the editable asset library"
)]
struct Args {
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

/// Compare native rows with the same expanded defaults as observed action tracks.
fn observed_projectiles(rows: &[Projectile]) -> Result<serde_json::Value> {
    let mut graph = symphonia_script::schema::Graph::default();
    let schema = graph.register::<Vec<Projectile>>();
    graph
        .normalize(schema, serde_json::to_value(rows)?)
        .map_err(anyhow::Error::msg)
}

fn main() -> Result<()> {
    let args = Args::parse();
    let assets = Path::new("local/steam-assets");
    let mods = Path::new("local/mods");
    if matches!(args.command, Action::Steam { .. } | Action::Augment { .. })
        && let Some(root) = args
            .save_directory
            .or_else(|| resonance_formats::save::default_directory().ok())
    {
        for name in ["saves", "quicksaves", "backups"] {
            check_separate_directory(&root.join(name), &[assets, mods])?;
        }
    }
    match args.command {
        Action::Augment { disc } => {
            check_separate_directory(mods, &[assets, &disc])?;
            Disc::open(&disc)?.install(assets, mods)?;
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
            let rows = observed_projectiles(&rows)?;
            println!("{}", serde_json::json!({"projectiles":rows,"files":pins}));
        }
        Action::Steam {
            directory,
            category,
            id,
            gamecube,
        } => {
            check_separate_directory(mods, &[assets, &directory])?;
            if let Some(category) = category {
                resonance_steam_importer::cook_category(&directory, assets, category, &id)?;
            } else {
                let source = gamecube
                    .as_deref()
                    .map(|disc| {
                        check_separate_directory(assets, &[disc])?;
                        check_separate_directory(mods, &[disc])?;
                        Disc::open(disc)
                    })
                    .transpose()?;
                resonance_steam_importer::cook_all(&directory, assets)?;
                if let Some(source) = source {
                    source.install(assets, mods)?;
                }
                let example = mods.join("000100-ghost-wolf");
                if resonance_importer::install_ghost_wolf(assets, &example)? {
                    println!("Installed Ghost Wolf: {}", example.display());
                } else {
                    println!(
                        "Kept existing Ghost Wolf files in {}. To refresh after an upgrade, move this folder outside {} and rerun the full Steam import.",
                        example.display(),
                        mods.display()
                    );
                }
            }
            println!("Cooked Steam assets: {}", assets.display());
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

#[test]
fn native_projectiles_expand_sparse_defaults_and_keep_explicit_values() -> Result<()> {
    use serde_json::json;
    let effect = json!({"bank":0, "member":0});
    let rows: Vec<Projectile> = serde_json::from_value(json!([{
        "velocity":[0,0,1], "motion":{"velocity_jitter":[0,2,0]},
        "contact":{"shape":{"kind":"box"}, "recoil_direction":"travel", "radius":1,"height":1},
        "birth_effect":effect, "ground_effect":effect, "trail_effect":effect
    }]))?;
    let observed = observed_projectiles(&rows)?;
    let row = &observed[0];
    assert_eq!(row["clamp_ground"], false);
    assert_eq!(row["contact"]["survives_contact"], false);
    assert_eq!(row["spawn_offset"], json!([0.0, 0.0, 0.0]));
    assert_eq!(row["motion"]["velocity_jitter"], json!([0.0, 2.0, 0.0]));
    Ok(())
}
