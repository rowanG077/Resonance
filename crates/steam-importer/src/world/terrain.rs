//! Named terrain tiles, collision and Steam water animation.
use super::*;
use resonance_content::{TextureAnimation, TextureInterpolation, media::Binding};

pub(super) fn filename(template: &str, row: u8, column: u8) -> Result<String> {
    let parts = template.split("%c").collect::<Vec<_>>();
    ensure!(
        parts.len() == 3 && parts.iter().all(|part| !part.contains('%')),
        "invalid terrain filename template"
    );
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
    scroll: Vec<[f32; 2]>,
    waves: Vec<[f32; 2]>,
}
impl Animations {
    fn read(source: &Source, image: &pe::Image) -> Result<Self> {
        let name = image.text(0x86ffe8)?;
        ensure!(
            name.eq_ignore_ascii_case("fieldanm.bin"),
            "world water directory changed"
        );
        let bytes = source.require(name)?;
        ensure!(
            bytes.len() == 231 * 16,
            "unexpected world texture directory length"
        );
        let mut slots = BTreeMap::new();
        for (index, record) in bytes.chunks_exact(16).enumerate() {
            let name = image.slice(0x7a2e70 + index as u32 * 8, 8)?;
            let end = name
                .iter()
                .position(|&b| b == 0)
                .context("unterminated world terrain stem")?;
            let name = std::str::from_utf8(&name[..end])?.to_ascii_lowercase();
            if name.is_empty() {
                continue;
            }
            ensure!(
                name.bytes().all(|b| b.is_ascii_alphanumeric()),
                "invalid world terrain stem"
            );
            ensure!(
                slots.insert(name, record[8..14].try_into()?).is_none(),
                "duplicate world terrain stem"
            );
        }
        // The fieldanm.bin channels use two diagonal scroll matrices or a
        // shared vertical atlas. Both animation types advance together.
        let mut channels = [TextureInterpolation::Step; 6];
        for (index, channel) in channels.iter_mut().enumerate() {
            *channel = match pe::word(image.slice(0x4b7108, 24)?, index * 4)? {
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
        ensure!(period > 0 && hold > 0, "empty terrain animation");
        Ok(Self {
            slots,
            channels,
            scroll: (0..period)
                .map(|tick| [f32::from(tick) * speed; 2])
                .collect(),
            waves: (0..cycle)
                .map(|tick| [0., f32::from(tick / hold) * height])
                .collect(),
        })
    }

    fn tracks(&self, package: &str, native: &crate::model::Model) -> Result<Vec<TextureAnimation>> {
        let stem = package
            .rsplit_once('.')
            .context("world tile has no extension")?
            .0
            .to_ascii_lowercase();
        let slots = self
            .slots
            .get(&stem)
            .context("world terrain has no water record")?;
        if slots.iter().all(|&slot| slot == 0) {
            return Ok(Vec::new());
        }
        let images = native.materials.uv_images();
        let mut result = Vec::new();
        for (index, &slot) in slots.iter().enumerate() {
            let Some(channel) = slot.checked_sub(1) else {
                continue;
            };
            let targets = images
                .get(&channel)
                .context("terrain animated UV channel has no image")?;
            for &texture in targets {
                let interpolation = self.channels[index];
                let track = TextureAnimation {
                    texture,
                    interpolation,
                    delay_ticks: 0,
                    loop_start: 0,
                    offsets: match interpolation {
                        TextureInterpolation::Scroll => self.scroll.clone(),
                        TextureInterpolation::Step => self.waves.clone(),
                    },
                };
                track.validate()?;
                if let Some(old) = result
                    .iter()
                    .find(|old: &&TextureAnimation| old.texture == texture)
                {
                    ensure!(
                        old.interpolation == track.interpolation
                            && old.delay_ticks == track.delay_ticks
                            && old.loop_start == track.loop_start
                            && old.offsets == track.offsets,
                        "terrain image has conflicting UV channels"
                    );
                } else {
                    result.push(track);
                }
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
    source: &Source,
    library: &Path,
    animations: &Animations,
    textures: &mut Textures,
    resource: &str,
    owner: &str,
    alternate: bool,
) -> Result<()> {
    let bytes = source.require(resource)?;
    let package = Package::parse(&bytes)?;
    ensure!(
        package.len() == 7 && package.member(5)?.is_none() && package.member(6)?.is_none(),
        "invalid world tile package"
    );
    let collision = source.require(
        package
            .reference(4)?
            .context("world tile has no collision")?,
    )?;
    let mut groups = crate::field_core::collision_groups(&collision, false)?;
    for group in &mut groups {
        group.surface = surface(group.surface)?.index() as u32;
    }
    ensure!(!groups.is_empty(), "world tile collision is empty");
    let (terrain, cell) = owner.rsplit_once('/').context("missing terrain owner")?;
    let prefix = if alternate { "alternate-" } else { "" };
    let path = format!("{owner}/{prefix}collision.glb");
    output::write(
        &library.join(&path),
        &world::collision_mesh::encode(&groups)?,
    )?;
    let mut parts = Vec::new();
    for slot in [0, 2] {
        let Some(body) = package.reference(slot)? else {
            continue;
        };
        ensure!(
            package.reference(slot + 1)?.is_none(),
            "unexpected terrain motion"
        );
        let label = format!("{prefix}part-{}", parts.len());
        let (mut part, native) = crate::model::cook_with_textures(
            source,
            library,
            body,
            owner,
            &label,
            None,
            |index, bytes| {
                let member = format!("{cell}-{label}-slot-{index}");
                let page = textures.files.len();
                let source =
                    resonance_importer::output::shared_path(&mut textures.files, bytes, |bytes| {
                        let path = format!("_packed/{terrain}/texture-{page}.ktx2");
                        output::write(&library.join(&path), bytes)?;
                        Ok(path)
                    })?;
                let entry = Binding::file(source);
                ensure!(
                    textures.members.insert(member.clone(), entry).is_none(),
                    "duplicate terrain texture {terrain}#{member}"
                );
                Ok(format!("{terrain}#{member}"))
            },
        )?;
        part.resource = slot as u16;
        native.order_by_group(&mut part);
        for (mesh, material) in native
            .meshes
            .iter()
            .filter(|mesh| !mesh.indices.is_empty())
            .zip(&mut part.materials)
        {
            material.alpha_cutoff =
                native.materials.records[usize::from(mesh.material)].alpha_cutoff()?;
            material.depth_write = slot == 0;
        }
        if slot == 2 {
            part.texture_animations = animations.tracks(resource, &native)?;
        }
        parts.push(part);
    }
    output::json(
        &library.join(owner).join(if alternate {
            "alternate.jsonc"
        } else {
            "terrain.jsonc"
        }),
        &document::Terrain {
            collision: path,
            parts,
        },
    )
}

pub(super) fn cook(source: &Source, library: &Path, image: &pe::Image) -> Result<()> {
    let animations = Animations::read(source, image)?;
    let templates = [0x86ffa0, 0x86ffac, 0x86ffb8, 0x86ffc4]
        .map(|address| image.text(address))
        .into_iter()
        .collect::<Result<Vec<_>>>()?;
    let axis = image.text(0x919494)?;
    ensure!(
        axis.len() >= world::TILE_COLUMNS
            && axis.bytes().all(|b| b.is_ascii_alphanumeric())
            && axis.bytes().collect::<BTreeSet<_>>().len() == axis.len(),
        "invalid world tile axis"
    );
    let mut count = [0, 0];
    for (index, name) in ["sylvarant", "tethe-alla"].into_iter().enumerate() {
        let mut terrain = Vec::new();
        let mut textures = Textures::default();
        for row in 0..world::TILE_ROWS {
            for column in 0..world::TILE_COLUMNS {
                let owner = format!("world/{name}/terrain/column-{column:02}-row-{row:02}");
                let base = filename(
                    templates[index * 2],
                    axis.as_bytes()[row],
                    axis.as_bytes()[column],
                )?;
                tile(
                    source,
                    library,
                    &animations,
                    &mut textures,
                    &base,
                    &owner,
                    false,
                )
                .with_context(|| format!("world {name} tile {column},{row}"))?;
                count[0] += 1;
                let alternate = filename(
                    templates[index * 2 + 1],
                    axis.as_bytes()[row],
                    axis.as_bytes()[column],
                )?;
                let alternate = if source.contains(&alternate)? {
                    tile(
                        source,
                        library,
                        &animations,
                        &mut textures,
                        &alternate,
                        &owner,
                        true,
                    )?;
                    count[1] += 1;
                    Some(format!("{owner}/alternate.jsonc"))
                } else {
                    None
                };
                terrain.push(document::Tile {
                    column: column as u8,
                    row: row as u8,
                    base: format!("{owner}/terrain.jsonc"),
                    alternate,
                });
            }
        }
        resonance_importer::media::write(
            library,
            &format!("world/{name}/terrain"),
            &textures.members,
        )?;
        let continent = document::Continent { terrain };
        let path = format!("world/{name}/continent.jsonc");
        continent.validate(&path)?;
        output::json(&library.join(path), &continent)?;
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
        let image = source.executable.as_ref();
        let output = tempfile::tempdir()?;
        tile(
            source,
            output.path(),
            &Animations::read(source, image)?,
            &mut Textures::default(),
            "62.pac",
            "terrain/ossa",
            false,
        )?;
        let terrain: document::Terrain =
            resonance_importer::authoring::read_json(output.path(), "terrain/ossa/terrain.jsonc")?;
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
