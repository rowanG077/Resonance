//! Resolve each bank's native slot bindings before publishing its sprite sheets.
use super::*;
use crate::{
    effect_atlas::frames,
    package::{Package, scene_reference},
};
use resonance_content::battle_effect::EffectTexture;

#[derive(Clone, Copy)]
pub(crate) enum AtlasBank<'a> {
    Common,
    Techniques,
    Scene(&'a [u8]),
    Arena(&'a Package<'a>),
    Enemy(&'a [u8]),
}

pub(crate) struct Atlases<'a> {
    source: &'a Source,
    library: &'a Path,
    directory: effect_atlas::Directory,
    residents: BTreeMap<u8, String>,
}

impl<'a> Atlases<'a> {
    pub(crate) fn read(source: &'a Source, library: &'a Path) -> Result<Self> {
        let image = &source.executable;
        Ok(Self {
            source,
            library,
            directory: effect_atlas::Directory::read(image)?,
            residents: effect_atlas::residents(source, image)?,
        })
    }

    pub(crate) fn textures(
        &self,
        owner: &str,
        bank: &mut Definition,
        kind: AtlasBank<'_>,
    ) -> Result<BTreeMap<u8, Vec<EffectTexture>>> {
        let mut slots = frames::plans(bank)?;
        // The HUD always reads the first page of the secondary enemy atlas.
        if matches!(kind, AtlasBank::Enemy(_)) {
            slots.entry(14).or_default();
        }
        let mut sheets = effect_atlas::Sheets::new(owner);
        let mut textures = BTreeMap::new();
        for (slot, plans) in slots {
            let resident = self.residents.get(&slot).map(String::as_str);
            let mut name = match kind {
                AtlasBank::Scene(bytes) if slot == 6 => {
                    scene_reference(bytes, 8)?.context("scene atlas is absent")?
                }
                AtlasBank::Scene(_) => resident.context("unbound scene resident atlas")?,
                AtlasBank::Arena(package) if slot == 9 => {
                    package.name(10, "missing local arena atlas")?
                }
                AtlasBank::Arena(_) => {
                    resident.with_context(|| format!("unbound arena atlas {slot}"))?
                }
                AtlasBank::Enemy(bytes) if resident.is_none() => {
                    let field = match slot {
                        2 => 0x1d0,
                        14 => 0x1d4,
                        _ => anyhow::bail!("unbound enemy effect texture slot {slot}"),
                    };
                    monsters::reference(bytes, field)?
                        .with_context(|| format!("missing enemy effect atlas {slot}"))?
                }
                _ => resident.with_context(|| format!("unbound resident effect atlas {slot}"))?,
            };
            let package;
            let mut opacity = None;
            let mut portrait = None;
            match (kind, slot) {
                (AtlasBank::Arena(_), 9) if name.to_ascii_lowercase().ends_with(".pac") => {
                    package = self.source.package(name)?;
                    ensure!(
                        package.len() == 2,
                        "paired arena atlas must have color and opacity images"
                    );
                    name = package.name(0, "missing arena color atlas")?;
                    opacity = Some(package.name(1, "missing arena opacity atlas")?);
                }
                (AtlasBank::Enemy(_), 14) => {
                    let path = format!("{owner}/textures/portrait.ktx2");
                    let icon =
                        crate::ui_images::cook(self.source, self.library, name, &path, false)?;
                    ensure!(
                        [icon.width, icon.height] == [32, 32],
                        "invalid enemy HUD portrait: {name}"
                    );
                    portrait = Some(icon);
                }
                _ => {}
            }
            // Paired art shares one frame plan. Keep source order so the
            // packed sheets contain the color pages before opacity pages.
            let mut layers = Vec::new();
            for layer in std::iter::once((name, "", portrait))
                .chain(opacity.map(|name| (name, "-alpha", None)))
            {
                layers.push(effect_atlas::cook(
                    self.source,
                    &mut sheets,
                    bank,
                    &self.directory,
                    slot,
                    &plans,
                    layer,
                )?);
            }
            // Set zero is for fixed artwork. Each layer appends one set per
            // sprite in declaration order, even when their page counts differ.
            for (index, plan) in plans.iter().enumerate() {
                if let Declaration::Particle { visual, .. } = &mut bank.templates[plan.member] {
                    visual.texture = ParticleTexture::Atlas {
                        slot,
                        dual: opacity.is_some() && visual.texture.dual(),
                        palette_set: (index + 1).try_into()?,
                    };
                }
            }
            if matches!((kind, slot), (AtlasBank::Common, 0)) {
                super::fixed_atlas::append(
                    self.source,
                    self.library,
                    name,
                    self.directory.get(name),
                    owner,
                    &mut layers[0],
                )?;
            }
            textures.insert(slot, layers);
        }
        sheets.write(self.library)?;
        Ok(textures)
    }
}
