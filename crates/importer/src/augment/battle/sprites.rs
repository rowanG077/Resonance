//! Isolated Steam pages with missing RGB or coverage. These are native
//! emitter indices paired with Steam template names. Page order differs
//! across imports, so resolve each destination through its actual binding.
use super::{Definition, NativeBank, ParticleTexture, read_json};
use crate::{dol, native_archive, output, world_texture};
use anyhow::{Context, Result, ensure};
use resonance_content::battle_effect::document::{COMMON, TECHNIQUES};
use std::path::Path;
use symphonia_constants::{BattleSequenceId, MonsterId};

#[derive(Clone, Copy)]
pub(super) struct Sprite(u8, &'static str);

pub(super) const SPELLS: &[(BattleSequenceId, Sprite)] = {
    use BattleSequenceId::*;
    &[
        (Permaguard, Sprite(4, "additive-orbit")),
        (IndignationJudg, Sprite(15, "additive-orbit")),
        (SummonFire, Sprite(7, "additive-billboard-quad-3")),
        (PowBlade, Sprite(4, "additive-billboard-quad-4")),
        (PowDevastation, Sprite(7, "additive-billboard-quad-4")),
        (PowSpear, Sprite(5, "additive-billboard-quad-4")),
    ]
};

pub(super) const ENEMIES: &[(MonsterId, Sprite)] = &[
    (MonsterId::Fenrir, Sprite(0, "additive-quad")),
    (
        MonsterId::HellKnight,
        Sprite(1, "additive-billboard-quad-2"),
    ),
    (MonsterId::Spearman, Sprite(4, "alpha-shell")),
];

pub(super) fn resident(assets: &Path, output: &Path, usual: &[u8]) -> Result<usize> {
    let member = |index| {
        native_archive::member(usual, index, dol::u32(usual, 0)? as usize)?
            .context("missing resident effect member")
    };
    let tpl = native_archive::member(member(4)?, 4, 5)?.context("missing resident atlas")?;
    for (path, bank, sprite) in [
        (COMMON, 2, Sprite(4, "additive-billboard-quad-2")),
        (TECHNIQUES, 3, Sprite(137, "additive-billboard-quad-19")),
    ] {
        let mut effects = read_json(assets, path)?;
        if sprite.restore(output, path, &mut effects, member(bank)?, tpl)? {
            super::write_effects(assets, output, path, &effects)?;
        }
    }
    Ok(2)
}

impl Sprite {
    /// Only changes to the logical UV dimensions require a document override.
    pub(super) fn restore(
        self,
        output: &Path,
        path: &str,
        bank: &mut Definition,
        source: &[u8],
        tpl: &[u8],
    ) -> Result<bool> {
        let Self(actor, name) = self;
        let native = NativeBank::read(source)?;
        let disc = native.simple_particle(actor)?;
        let state = &disc.template()?.state;
        let index = bank
            .template_names
            .iter()
            .position(|key| key == name)
            .with_context(|| format!("missing particle {name}"))?;
        let declaration = &mut bank.templates[index];
        let ParticleTexture::Atlas {
            slot, palette_set, ..
        } = declaration.particle_visual()?.texture
        else {
            anyhow::bail!("missing atlas for {name}")
        };
        let target = &mut declaration.template_mut()?.state;
        let textures = &mut bank.artwork.as_mut().context("missing artwork")?.textures;
        let atlas = textures
            .get(&slot)
            .and_then(|layers| layers.first())
            .context("missing atlas")?;
        let page = atlas.palette_image(palette_set, target.palettes[0])?;
        let image = atlas.images[page].clone();
        image.validate()?;
        let destination = resonance_content::media::loose_path(&image.path, "ktx2")
            .with_context(|| format!("{path}: invalid sprite binding for {name}"))?;
        let [x, y, width, height] = state.uv;
        let [u, v, w, h] = target.uv;
        // An orbit can choose any cell in a strip. Keep the whole strip.
        let left = u32::try_from(x - u)?;
        let top = u32::try_from(y - v)?;
        let cols = u32::try_from(i64::from(image.size[0]) + i64::from(width - w))?;
        let rows = u32::try_from(i64::from(image.size[1]) + i64::from(height - h))?;
        target.uv = [u, v, width, height];

        // The native shader takes RGB from the first palette and alpha
        // independently from the second. Steam stores those in one image.
        let step = usize::from(native.actor(actor)?[6]);
        let layer = |index| -> Result<_> {
            let capacity = world_texture::tpl_palette_capacity(tpl, index)?;
            let stride = if step == 0 { capacity } else { step };
            let offset = stride * usize::from(state.palettes[index]);
            let tail =
                step != 0 && offset + capacity > world_texture::tpl_palette_entries(tpl, index)?;
            Ok(world_texture::tpl_pixels(tpl, index, offset, tail, false)?.remove(0))
        };
        let rgb = layer(0)?;
        let alpha = layer(1)?;
        ensure!(
            rgb.width == alpha.width
                && rgb.height == alpha.height
                && left + cols <= rgb.width
                && top + rows <= rgb.height,
            "sprite {name} exceeds atlas"
        );
        let mut pixels = Vec::new();
        for row in top..top + rows {
            for col in left..left + cols {
                let at = ((row * rgb.width + col) * 4) as usize;
                pixels.extend_from_slice(&rgb.rgba[at..at + 3]);
                pixels.push(alpha.rgba[at + 3]);
            }
        }
        let bytes = resonance_asset_writer::ktx2::encode_rgba8(cols, rows, &pixels)?;
        output::write(&output.join(destination), &bytes)?;
        if image.size == [cols, rows] {
            return Ok(false);
        }
        // Keep any opacity layer bound to the same sprite in sync.
        for binding in textures.values_mut().flatten().flat_map(|t| &mut t.images) {
            if *binding == image {
                binding.size = [cols, rows];
            }
        }
        Ok(true)
    }
}
