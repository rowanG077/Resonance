//! Import-time description of the port's packed battle sprite images.
//!
//! The source rectangle is in the original effect's pixel coordinates. These
//! tables locate its pixels in a packed RGBA image; they do not define the
//! rendering style or replace the shared GameCube material contract.
use super::{package::Package, pe, source::Source, texture};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    battle_effect::{
        EffectImage, EffectOperation, EffectTexture, declaration::Declaration,
        document::Definition, visual::ParticleTexture,
    },
    font::UiTexture,
};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) mod frames;
mod sheets;
pub(crate) use sheets::Sheets;

// Some packages retain the particle program but omit a shared sprite strip
// from their DDS. These are other Steam copies with the same atlas coordinates
// and frame sequence. Select by the source cell, before animation/birth UVs
// are repacked, so the rest of each sheet keeps its own palettes and art.
fn shared_strip(sheet: &str, uv: frames::Rect) -> Option<&'static str> {
    Some(match (sheet, uv) {
        ("sea12_pic004", [1, 1, 30, 30]) => "bb03_00_pic004_pic000.totexb_d",
        ("corp07_pic001", [128, 0, 32, 32]) => "corp06_pic002_pic000.totexb_d",
        ("corp07_pic001", [0, 64, 32, 32]) => "hum02_pic003_pic000.totexb_d",
        ("corp22_pic004", [65, 33, 62, 62]) => "corp21_pic004_pic000.totexb_d",
        ("elem20_pic002", [0, 32, 32, 32]) => "elem19_pic001_pic000.totexb_d",
        ("mech05_pic001" | "bm00_00_pic001", [0, 64, 64, 64]) => "mech06_pic001_pic000.totexb_d",
        ("be22_pic009" | "be23_pic009", [129, 129, 62, 62]) => "ba04_pic009_pic000.totexb_d",
        ("inse08_pic001" | "inse09_pic001" | "inse15_pic001", [65, 128, 32, 32]) => {
            "beast07_pic001_pic000.totexb_d"
        }
        ("bb07_pic004", [0 | 128, 0, 64, 160]) => "BTLmagic_014_pic000_pic000.totexb_d",
        // Both enemy casts share Genis's complete effect program. Their
        // packed sheets omit different strips, including all six lightning
        // panels. Keep each cast's populated rings and flashes in place.
        (
            "btlmagic_097_pic000" | "btlmagic_098_pic000",
            [128, 64, 64, 64] | [1, 129, 62, 62] | [257 | 281, 97, 6, 30],
        )
        | ("btlmagic_097_pic000", [1, 65, 62, 62])
        | (
            "btlmagic_098_pic000",
            [65, 255, 62, -62] | [256, 128, 128, 64] | [321 | 385, 65, 62, 62] | [384, 192, 8, 64],
        ) => "BTLmagic_080_pic000_pic000.totexb_d",
        ("btlmagic_112_pic000", [33, 1, 62, 62])
        | ("btlmagic_101_pic000" | "btlmagic_112_pic000", [65, 65, 190, 30] | [1, 65, 62, 62]) => {
            "BTLmagic_114_pic000_pic000.totexb_d"
        }
        _ => return None,
    })
}

fn decode(source: &Source, name: &str) -> Result<texture::Decoded> {
    let descriptor = texture::Descriptor::read(&source.require(name)?)?;
    descriptor.decode(&source.require(&descriptor.payload)?)
}

/// Native loader bindings. These slot numbers never reach the renderer as
/// edition-specific behavior; they select ordinary cooked artwork.
pub(crate) fn residents(source: &Source, image: &pe::Image) -> Result<BTreeMap<u8, String>> {
    for (address, bytes) in [
        (
            0x4c3116,
            &[0x68, 0x70, 9, 0x87, 0, 0xb9, 0xdc, 0xd7, 0x8e, 0][..],
        ),
        (0x46731e, &[0x8b, 0x1d, 0xec, 0xd7, 0x8e, 0]),
        (
            0x46732d,
            &[0xc7, 0x45, 0xe8, 10, 0, 11, 21, 0xc6, 0x45, 0xec, 1],
        ),
        (0x46738c, &[0x8b, 0x43, 0x14]),
        (0x4673b6, &[0x68, 10, 0, 0, 13]),
        (0x4673fe, &[0x0f, 0xbe, 0x44, 0x35, 0xe8]),
        (0x467412, &[0x89, 0x8c, 0x83, 0x4c, 0xb2, 0x15, 0]),
    ] {
        ensure!(
            image.slice(address, bytes.len())? == bytes,
            "Steam resident artwork consumer changed at {address:#x}"
        );
    }
    let bytes = source.require(image.text(0x870970)?)?;
    let package = Package::parse(&bytes)?;
    let directory = Package::parse(package.member(4)?.context("missing resident textures")?)?;
    ensure!(directory.len() == 5, "resident texture directory changed");
    [10, 0, 11, 21, 1]
        .into_iter()
        .enumerate()
        .map(|(member, slot)| {
            let name = directory
                .reference(member)?
                .context("missing resident texture")?;
            Ok((slot, name.to_owned()))
        })
        .collect()
}

pub(crate) enum Layer {
    Color,
    Opacity,
    Portrait(UiTexture),
}

/// Repack sprite frames into the GC image/palette contract. Until this step,
/// palette_set carries the import-only native palette stride, preventing the
/// shared decoder from interning declarations with different image bindings.
pub(crate) fn cook(
    source: &Source,
    sheets: &mut Sheets,
    bank: &mut Definition,
    name: &str,
    table: Option<&Table>,
    slot: u8,
    layer: Layer,
) -> Result<EffectTexture> {
    let decoded = decode(source, name)?;
    let (suffix, fixed_image) = match layer {
        Layer::Color => ("", None),
        Layer::Opacity => ("-alpha", None),
        Layer::Portrait(icon) => ("", Some(icon)),
    };
    let fixed_page = fixed_image.as_ref().map(|_| 0);
    let mut texture = EffectTexture {
        images: fixed_image.into_iter().map(Into::into).collect(),
        sampler: resonance_content::texture::Sampler {
            wrap: [resonance_content::TextureWrap::Clamp; 2],
            ..Default::default()
        },
        // Non-particle artwork (weapon trails and wing sparkles) uses set zero
        // in the shared renderer. Each repacked particle selects another set.
        palette_sets: vec![vec![fixed_page; 256]],
    };
    // A dual-stage draw identifies a bank with separate color and coverage.
    // Steam packs the mask into A even for draws that request color alone.
    // Both resident sheets and three actor sheets can be referenced by
    // color-only programs with no dual-stage draw to identify the format.
    let filename = name.to_ascii_lowercase();
    let sheet = filename
        .strip_suffix("_pic000.totexb_d")
        .unwrap_or(&filename);
    let separate_mask = matches!(
        sheet,
        "btlusual_pic001" | "btlusual_pic004" | "elem07_pic002" | "elem08_pic002" | "be15_pic001"
    ) || bank.templates.iter().any(|entry| {
        entry
            .particle_visual()
            .is_ok_and(|v| v.texture.slot() == Some(slot) && v.texture.dual())
    });
    for member in 0..bank.templates.len() {
        let Declaration::Particle { template, visual } = &bank.templates[member] else {
            continue;
        };
        if visual.texture.slot() != Some(slot) {
            continue;
        }
        let color_only = separate_mask && !visual.texture.dual() && visual.scene_sample.is_none();
        let shared = shared_strip(sheet, template.state.uv)
            .map(|name| decode(source, name))
            .transpose()?;
        // Shared strips already occupy the original coordinates. The local
        // remap directory belongs only to the local image.
        let (image, table) = match &shared {
            Some(shared) => (&shared.levels[0], None),
            None => (&decoded.levels[0], table),
        };
        // A zero native stride uses sixteen bytes per selector.
        let stride = match visual.texture.palette_set() {
            0 => 16,
            stride => u16::from(stride),
        };
        let mut plan = frames::Plan::read(bank, member)
            .with_context(|| format!("sprite template {member}, slot {slot}, {name}"))?;
        let choices = if sheets.bank == "battle/enemies/commander-knight-0103/effects/sprites"
            && bank.template_names[member] == "additive-billboard-ribbon"
        {
            // Lightning Spear uses Kvar's purple-white fork for every selector.
            // Each panel is 32 pixels tall and the three share a one-pixel border.
            plan.template.state.uv[3] = 32;
            let index = texture.images.len();
            texture.images.push(EffectImage {
                path: "battle/enemies/kvar-0217/effects/sprites#lightning-fork".into(),
                size: [64, 98],
                source: None,
                region: None,
            });
            vec![Some(index); 256]
        } else {
            // These palettes can carry half-range coverage. The older actor
            // masks also round the midpoint up to 8/15 during compression.
            // Selectors are reused on full-range art, so check the entire page
            // (all frames and borders) before expanding. Scene copies use byte A.
            let mask_limit = match (slot, stride, plan.template.state.palettes) {
                (6, 32, [_, 9 | 11]) | (2, 32, [5, 1]) => Some(127),
                (2, 16, [_, 4 | 15]) => Some(136),
                _ => None,
            };
            let mut indices = BTreeMap::new();
            let mut choices = Vec::with_capacity(256);
            let member_name = sheets.name(&bank.template_names[member]);
            let palettes = table
                .map(|t| t.palettes(&plan))
                .transpose()?
                .unwrap_or_default();
            for selector in 0..256u16 {
                let mut key = selector * stride / 16;
                // Selectors without a remap all use the same original page.
                if !palettes.contains(&key) {
                    key = u16::MAX;
                }
                if let Some(&index) = indices.get(&key) {
                    choices.push(Some(index));
                    continue;
                }
                let mut pixels = plan.image(image, table, key).with_context(|| {
                    format!("sprite template {member}, slot {slot}, palette {key}, {name}")
                })?;
                if color_only {
                    for pixel in pixels.rgba.chunks_exact_mut(4) {
                        pixel[3] = 255;
                    }
                } else if visual.texture.dual()
                    && visual.scene_sample.is_none()
                    && let Some(limit) = mask_limit
                    && pixels.rgba.iter().skip(3).step_by(4).all(|&a| a <= limit)
                {
                    for pixel in pixels.rgba.chunks_exact_mut(4) {
                        pixel[3] = pixel[3].saturating_mul(2);
                    }
                }
                let sprite = if selector == 0 {
                    format!("{member_name}{suffix}")
                } else if key == u16::MAX {
                    format!("{member_name}{suffix}-default")
                } else {
                    format!("{member_name}{suffix}-palette-{selector}")
                };
                let index = texture.images.len();
                texture.images.push(EffectImage {
                    path: sheets.add(sprite, pixels)?,
                    size: plan.size,
                    source: None,
                    region: None,
                });
                indices.insert(key, index);
                choices.push(Some(index));
            }
            choices
        };
        let set = texture.palette_sets.len();
        texture.palette_sets.push(choices);
        for event in bank.programs.iter_mut().flatten() {
            if let EffectOperation::Spawn {
                particle, birth, ..
            } = &mut event.operation
                && usize::from(*particle) == member
            {
                plan.rewrite_birth(birth)?;
            }
        }
        if let Declaration::Particle { template, visual } = &mut bank.templates[member] {
            *template = plan.template;
            // The repacked image now contains the selected color and coverage.
            visual.texture = ParticleTexture::Atlas {
                slot,
                dual: false,
                palette_set: set.try_into()?,
            };
        }
    }
    ensure!(
        !texture.images.is_empty(),
        "effect atlas has no sprite images"
    );
    Ok(texture)
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Remap {
    /// Native palette byte offset divided by sixteen, not the actor selector.
    pub palette: u16,
    pub source: [f32; 4],
    pub packed: [f32; 4],
}

impl Remap {
    fn matches(&self, rectangle: [f32; 4]) -> bool {
        self.source
            .iter()
            .zip(rectangle)
            .all(|(a, b)| (a - b).abs() <= 0.0001f32)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Table {
    pub rows: Vec<Remap>,
}

#[derive(Default)]
pub(crate) struct Directory(BTreeMap<String, Table>);

impl Directory {
    pub(crate) fn read(image: &pe::Image) -> Result<Self> {
        // The constructor installs 113 name/table pairs. Check every call and
        // destination as well as the terminator; a scan for plausible floats
        // would also admit unrelated tables in this part of the executable.
        const START: u32 = 0x6fb458;
        const END: u32 = 0x6fbd2c;
        ensure!(
            image.slice(END, 17)?
                == [
                    0x33, 0xc0, 0xa3, 0x78, 0x16, 0xd9, 1, 0xa3, 0x7c, 0x16, 0xd9, 1, 0x5f, 0x8b,
                    0xe5, 0x5d, 0xc3
                ],
            "Steam atlas directory terminator changed"
        );
        for (address, bytes) in [
            (0x594767, &[0xb9, 9, 0, 0, 0][..]),
            (0x594be5, &[0x43, 0x8d, 0x14, 0xdb, 0x83, 0x3c, 0x90, 0]),
            // The draw consumer passes palette byte offset >> 4.
            (0x594cf5, &[0xc1, 0xe8, 4, 0x68, 0x98, 2, 0xb2, 0]),
        ] {
            ensure!(
                image.slice(address, bytes.len())? == bytes,
                "Steam atlas consumer changed at {address:#x}"
            );
        }
        ensure!(
            f64::from_le_bytes(image.slice(0x882be8, 8)?.try_into()?) == f64::from(0.0001f32),
            "Steam atlas rectangle tolerance changed"
        );
        let mut directory = BTreeMap::new();
        for (index, address) in (START..END).step_by(20).enumerate() {
            let instruction = image.slice(address, 20)?;
            ensure!(
                [0, 5, 10, 15].map(|i| instruction[i]) == [0x68, 0xb9, 0xbf, 0xe8]
                    && pe::word(instruction, 11)? == 0x1d912f0 + index as u32 * 8
                    && (address + 20).wrapping_add(pe::word(instruction, 16)?) == 0x594560,
                "Steam atlas initializer changed at {address:#x}"
            );
            let name = image.text(pe::word(instruction, 6)?)?;
            ensure!(
                name.ends_with(".TOTEXB_D"),
                "unexpected atlas resource {name}"
            );
            let table = Table::read(image, pe::word(instruction, 1)?)?;
            ensure!(
                directory.insert(name.to_ascii_uppercase(), table).is_none(),
                "duplicate atlas resource {name}"
            );
        }
        Ok(Self(directory))
    }

    pub(crate) fn get(&self, name: &str) -> Option<&Table> {
        self.0.get(&name.to_ascii_uppercase())
    }
}

impl Table {
    /// Only remaps matching a source cell of this template introduce a variant.
    fn palettes(&self, plan: &frames::Plan) -> Result<BTreeSet<u16>> {
        let mut palettes = BTreeSet::new();
        for &rect in &plan.rectangles {
            for [x, y, w, h] in plan.quads(rect)? {
                let quad = [x, y, x + w, y + h].map(|v| v as f32);
                for row in &self.rows {
                    if row.matches(quad) {
                        palettes.insert(row.palette);
                    }
                }
            }
        }
        Ok(palettes)
    }

    fn read(image: &pe::Image, address: u32) -> Result<Self> {
        let mut rows = Vec::new();
        // Largest installed table has 991 rows. Bound malformed input even
        // when a caller uses the PE reader without the installed-build guard.
        for index in 0..4096 {
            let bytes = image.slice(address + index * 36, 36)?;
            let palette = pe::word(bytes, 0)? as i32;
            if palette < 0 {
                return Ok(Self { rows });
            }
            let mut coordinates = [0.; 8];
            for (i, value) in coordinates.iter_mut().enumerate() {
                *value = f32::from_bits(pe::word(bytes, (i + 1) * 4)?);
                ensure!(value.is_finite(), "nonfinite atlas rectangle");
            }
            rows.push(Remap {
                palette: palette.try_into()?,
                source: coordinates[..4].try_into()?,
                packed: coordinates[4..].try_into()?,
            });
        }
        anyhow::bail!("unterminated Steam atlas table at {address:#x}")
    }

    /// Reference evaluator for cook-time normalization. Each row
    /// matches only corners zero and three and rewrites all four.
    /// A later row may match the result of an earlier row.
    pub(crate) fn remap(&self, palette: u16, quads: &mut [[[f32; 2]; 4]]) {
        for row in &self.rows {
            if row.palette != palette {
                continue;
            }
            for quad in &mut *quads {
                let rectangle = [quad[0][0], quad[0][1], quad[3][0], quad[3][1]];
                if row.matches(rectangle) {
                    let [x1, y1, x2, y2] = row.packed;
                    *quad = [[x1, y1], [x2, y1], [x1, y2], [x2, y2]];
                }
            }
        }
    }
}
