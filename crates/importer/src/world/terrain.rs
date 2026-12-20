//! Named terrain tiles, collision and Steam water animation.
use super::*;
use crate::output::Stage;
use resonance_content::{
    Required, TextureAnimation, TextureInterpolation, TextureSequence, TextureStep, media::Binding,
};

/// Collision meshes and encounter selectors use this same surface order.
pub(super) fn surface(native: u32) -> Result<world::TerrainSurface> {
    use world::TerrainSurface::*;
    let surfaces = [
        Barrier, Grassland, Road, Wasteland, Snowfield, Desert, Forest, DeepForest, Barrier,
        Barrier, Beach, Water, Barrier, Bridge, Barrier, Pier,
    ];
    lookup!(surfaces[native as usize] => "unknown world collision surface {native}").copied()
}

pub(super) fn filename(template: &str, row: u8, column: u8) -> Result<String> {
    native!(parts = template.split("%c").collect::<Vec<_>>() =>
        parts.len() == 3 && parts.iter().all(|part| !part.contains('%')),
        "invalid terrain filename template");
    let name = format!(
        "{}{}{}{}{}",
        parts[0], row as char, parts[1], column as char, parts[2]
    );
    crate::source::validate_name(&name)?;
    Ok(name)
}

struct Animations {
    slots: BTreeMap<String, [u8; 6]>,
    channels: [TextureInterpolation; 6],
    scroll: TextureSequence,
    waves: TextureSequence,
}
impl Animations {
    fn read(source: &Source) -> Result<Self> {
        let image = source.image();
        native!(pe image; name: text @ 0x86ffe8 =>
            name.eq_ignore_ascii_case("fieldanm.bin"), "world water directory changed");
        native!(bytes = source.require(name)? =>
            bytes.len() == 231 * 16, "unexpected world texture directory length");
        let mut slots = BTreeMap::new();
        for (index, record) in bytes.chunks_exact(16).enumerate() {
            let name = image.slice(0x7a2e70 + index as u32 * 8, 8)?;
            let name = terminated(name, "unterminated world terrain stem")?;
            let name = std::str::from_utf8(name)?.to_ascii_lowercase();
            if name.is_empty() {
                continue;
            }
            name.bytes()
                .all(|b| b.is_ascii_alphanumeric())
                .require("invalid world terrain stem")?;
            declare!(slots, name => record[8..14].try_into()?, "duplicate world terrain stem");
        }
        // The fieldanm.bin channels use two diagonal scroll matrices or a
        // shared vertical atlas. Both animation types advance together.
        let mut channels = [TextureInterpolation::Step; 6];
        for (index, channel) in channels.iter_mut().enumerate() {
            *channel = match image.case(0x4b7108, 6, index)? {
                0x4b6f70 | 0x4b6fd3 => TextureInterpolation::Scroll,
                0x4b7036 => TextureInterpolation::Step,
                _ => anyhow::bail!("unknown terrain animation channel"),
            };
        }
        let speed = image.double_as_float(0x882b38)?;
        let period = speed.recip().round() as u16;
        let cycle = image.byte(0x4b713a)?;
        let height = image.double_as_float(0x882ac0)?;
        let hold = (f32::from(cycle) * height).round() as u8;
        (period > 0 && hold > 0).require("empty terrain animation")?;
        Ok(Self {
            slots,
            channels,
            scroll: vec![TextureStep::Scroll {
                ticks: period.into(),
                step: [speed; 2],
                origin: [0.; 2],
            }]
            .try_into()?,
            waves: TextureSequence::sampled(map_rows(0..cycle, |tick| {
                [0., f32::from(tick / hold) * height]
            }))?,
        })
    }

    fn tracks(&self, package: &str, native: &crate::model::Model) -> Result<Vec<TextureAnimation>> {
        let stem = package
            .rsplit_once('.')
            .context("world tile has no extension")?
            .0
            .to_ascii_lowercase();
        let slots = lookup!(self.slots[&stem] => "world terrain has no water record")?;
        if slots.iter().all(|&slot| slot == 0) {
            return Ok(Vec::new());
        }
        let images = native.materials.uv_images();
        let mut result = Vec::new();
        let mut active = BTreeMap::new();
        for (index, &slot) in slots.iter().enumerate() {
            let Some(channel) = slot.checked_sub(1) else {
                continue;
            };
            let targets = lookup!(images[&channel] => "terrain animated UV channel has no image")?;
            for &texture in targets {
                let interpolation = self.channels[index];
                // All channel settings, including the sequence, are determined by the interpolation.
                if let Some(old) = active.insert(texture, interpolation) {
                    (old == interpolation).require("terrain image has conflicting UV channels")?;
                    continue;
                }
                let track = TextureAnimation {
                    texture,
                    interpolation,
                    delay_ticks: 0,
                    loop_start: 0,
                    sequence: match interpolation {
                        TextureInterpolation::Scroll => self.scroll.clone(),
                        TextureInterpolation::Step => self.waves.clone(),
                    },
                };
                track.validate()?;
                result.push(track);
            }
        }
        Ok(result)
    }
}

/// A continent shares identical mip chains while every tile slot keeps its own name.
#[derive(Default)]
struct Textures {
    files: BTreeMap<Vec<u8>, String>,
    members: BTreeMap<String, Binding>,
}

fn tile(
    job: Import<'_>,
    animations: &Animations,
    textures: &mut Textures,
    resource: &str,
    owner: &str,
    alternate: bool,
) -> Result<String> {
    let source = job.source;
    native!(package = source.package(resource)? =>
        package.len() == 7 && package.member(5)?.is_none() && package.member(6)?.is_none(),
        "invalid world tile package");
    let collision = source.require(package.name(4, "world tile has no collision")?)?;
    let mut groups = crate::field_core::collision_groups(&collision, false)?;
    for group in &mut groups {
        group.surface = surface(group.surface)?.index() as u32;
    }
    (!groups.is_empty()).require("world tile collision is empty")?;
    let (terrain, cell) = owner.rsplit_once('/').context("missing terrain owner")?;
    let prefix = if alternate { "alternate-" } else { "" };
    let path = format!("{owner}/{prefix}collision.glb");
    job.output
        .save_bytes(&path, &world::collision_mesh::encode(&groups)?)?;
    let mut parts = Vec::new();
    for slot in [0, 2] {
        let Some(body) = package.reference(slot)? else {
            continue;
        };
        package
            .reference(slot + 1)?
            .is_none()
            .require("unexpected terrain motion")?;
        let label = format!("{prefix}part-{}", parts.len());
        let (mut part, native, _) =
            job.model(owner)
                .with_textures(body, &label, |index, bytes| {
                    let member = format!("{cell}-{label}-slot-{index}");
                    let page = textures.files.len();
                    let source = crate::output::shared_path(&mut textures.files, bytes, |bytes| {
                        let path = format!("_packed/{terrain}/texture-{page}.ktx2");
                        job.output.save_bytes(&path, bytes)?;
                        Ok(path)
                    })?;
                    let entry = Binding::file(source);
                    declare!(textures.members, member.clone() => entry,
                    "duplicate terrain texture {terrain}#{member}");
                    Ok(format!("{terrain}#{member}"))
                })?;
        part.resource = slot as u16;
        native.order_by_group(&mut part);
        for ((_, record), material) in native.draws().zip(&mut part.materials) {
            material.alpha_cutoff = record.alpha_cutoff()?;
            material.depth_write = slot == 0;
        }
        if slot == 2 {
            part.texture_animations = animations.tracks(resource, &native)?;
        }
        parts.push(part);
    }
    let filename = if alternate {
        "alternate.jsonc"
    } else {
        "terrain.jsonc"
    };
    let document = format!("{owner}/{filename}");
    job.output.save(
        &document,
        &document::Terrain {
            collision: path,
            parts,
        },
    )?;
    Ok(document)
}

pub(super) fn cook(job: Import<'_>) -> Result<()> {
    let image = job.source.image();
    let animations = Animations::read(job.source)?;
    let templates = [0x86ffa0, 0x86ffac, 0x86ffb8, 0x86ffc4];
    native!(axis = image.text(0x919494)? =>
        axis.len() >= world::TILE_COLUMNS && axis.bytes().all(|b| b.is_ascii_alphanumeric())
            && axis.bytes().collect::<BTreeSet<_>>().len() == axis.len(),
        "invalid world tile axis");
    let mut count = [0usize; 2];
    for (index, name) in ["sylvarant", "tethe-alla"].into_iter().enumerate() {
        let base = image.text(templates[index * 2])?;
        let variant = image.text(templates[index * 2 + 1])?;
        let mut textures = Textures::default();
        let terrain = read_rows(0..world::TILE_COLUMNS * world::TILE_ROWS, |cell| {
            let (column, row) = (cell % world::TILE_COLUMNS, cell / world::TILE_COLUMNS);
            let owner = format!("world/{name}/terrain/column-{column:02}-row-{row:02}");
            let resource =
                |template| filename(template, axis.as_bytes()[row], axis.as_bytes()[column]);
            let mut publish = |resource: &str, alternate| {
                tile(job, &animations, &mut textures, resource, &owner, alternate)
                    .with_context(|| format!("world {name} tile {column},{row}"))
            };
            let base = publish(&resource(base)?, false)?;
            let variant = resource(variant)?;
            let alternate = job
                .source
                .contains(&variant)?
                .then(|| publish(&variant, true))
                .transpose()?;
            count[0] += 1;
            count[1] += usize::from(alternate.is_some());
            Ok(document::Tile {
                column: column as u8,
                row: row as u8,
                base,
                alternate,
            })
        })?;
        crate::media::write(
            job.output,
            &format!("world/{name}/terrain"),
            &textures.members,
        )?;
        let continent = document::Continent { terrain };
        let path = format!("world/{name}/continent.jsonc");
        continent.validate(&path)?;
        job.output.save(path, &continent)?;
    }
    eprintln!(
        "  World terrain: {} base tiles and {} story variants",
        count[0], count[1]
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires RESONANCE_TEST_STEAM pointing to an installed Steam copy"]
    fn ossa_trail_draws_mountain_underlays_before_their_translucent_tops() -> Result<()> {
        let source = crate::tests::english_source()?;
        let output = tempfile::tempdir()?;
        tile(
            source.stage(output.path()),
            &Animations::read(source)?,
            &mut Textures::default(),
            "62.pac",
            "terrain/ossa",
            false,
        )?;
        let terrain: document::Terrain = output.path().load("terrain/ossa/terrain.jsonc")?;
        let mut draws: Vec<_> = terrain.parts[0].materials.iter().enumerate().collect();
        draws.sort_by_key(|(_, material)| material.draw_order);
        assert_eq!(
            draws
                .into_iter()
                .map(|(index, _)| index)
                .collect::<Vec<_>>(),
            [0, 1, 8, 9, 5, 6, 4, 3, 7, 2]
        );
        Ok(())
    }
}
