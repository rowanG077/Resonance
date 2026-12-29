//! Optional GameCube enhancements for a complete Steam library. Both US discs carry
//! the same inputs. Everything generated here belongs to one ordinary mod.
mod battle;
mod field;
mod music;
mod scenery;
mod terrain;
mod wings;
mod world;

use crate::{output, publication};
use anyhow::{Context, Result, ensure};
use nod::{
    common::PartitionKind,
    read::{DiscOptions, DiscReader, FileReader, PartitionMeta, PartitionOptions, PartitionReader},
};
use resonance_content::library::{MANIFEST, Manifest};
use std::{io::Read, path::Path};

const MOD: &str = "000001-gamecube-augmentation";
const MARKER: &str = ".resonance-gamecube";

// Keep exact texels for the masks. Refraction interprets two channels as
// signed offsets, so even a small compression error changes sample positions.
fn lossless_texture(tpl: &[u8], index: usize) -> Result<Vec<u8>> {
    let image = crate::world_texture::tpl_base_image(tpl, index)?;
    Ok(resonance_asset_writer::ktx2::encode_rgba8(
        image.width,
        image.height,
        &image.rgba,
    )?)
}

/// The data partition of either US revision 0 disc.
pub struct Disc {
    partition: Box<dyn PartitionReader>,
    meta: PartitionMeta,
}

impl Disc {
    pub fn open(path: &Path) -> Result<Self> {
        let path = output::checked(path)?;
        let disc = DiscReader::new(&path, &DiscOptions::default())
            .with_context(|| format!("open disc image {}", path.display()))?;
        let header = disc.header();
        ensure!(
            header.is_gamecube()
                && header.game_id_str() == "GQSEAF"
                && header.disc_version == 0
                && header.disc_num <= 1,
            "expected GameCube GQSEAF revision 0"
        );
        let mut partition =
            disc.open_partition_kind(PartitionKind::Data, &PartitionOptions::default())?;
        let meta = partition.meta()?;
        let mut disc = Self { partition, meta };
        // Check the shared model bank before starting a full Steam import.
        disc.file("npc_all.bin")?;
        Ok(disc)
    }

    fn file(&mut self, name: &str) -> Result<FileReader<'_>> {
        let fst = self.meta.fst().map_err(anyhow::Error::msg)?;
        let (_, node) = fst
            .find(name)
            .with_context(|| format!("missing GameCube resource {name}"))?;
        Ok(self.partition.open_file(node)?)
    }

    fn read(&mut self, name: &str) -> Result<Vec<u8>> {
        self.read_limited(name, u64::MAX)
    }

    fn read_limited(&mut self, name: &str, max_bytes: u64) -> Result<Vec<u8>> {
        let mut file = self.file(name)?;
        ensure!(
            file.len() <= max_bytes,
            "oversized GameCube resource {name}"
        );
        let mut data = Vec::new();
        file.read_to_end(&mut data)?;
        Ok(data)
    }

    /// Replace only our own numbered layer after the merged library opens.
    pub fn install(mut self, assets: &Path, mods: &Path) -> Result<()> {
        publication::install_mod(assets, mods, MOD, MARKER, |stage| {
            let manifest = Manifest::new(
                "gamecube-augmentation",
                "GameCube Augmentation",
                "Adds GameCube music, terrain, scenery, angel wings and battle effects to the Steam library.",
            );
            output::json(&stage.join(MANIFEST), &manifest)?;
            output::write(
                &stage.join("README.md"),
                include_bytes!("augment/README.md"),
            )?;

            type Pass = fn(&mut Disc, &Path, &Path) -> Result<usize>;
            let passes: [(&str, Pass); 7] = [
                ("terrain textures", terrain::install),
                ("world assets", world::install),
                ("field effects", field::install),
                ("scenery masks", scenery::install),
                ("wing models", wings::install),
                ("battle enhancements", battle::install),
                ("music tracks", music::install),
            ];
            for (name, install) in passes {
                let count =
                    install(&mut self, assets, stage).with_context(|| format!("augment {name}"))?;
                eprintln!("  {count} {name}");
            }
            Ok(())
        })
    }
}
