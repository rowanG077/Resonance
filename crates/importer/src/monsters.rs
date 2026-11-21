//! Native Monster Book records and model owners in the shared catalogue format.
use crate::prelude::*;
use crate::preview_model;
use crate::{battle_enemy_media, le::signed};
use resonance_content::{
    battle_enemy::document as enemy,
    menu_data::{Element, MONSTER_BOOK_PATH},
    model_preview, monster,
    resources::Key,
};
use symphonia_constants::MonsterId;

pub(crate) const CATEGORY_NAMES: u32 = 0x8b93c4;

pub(crate) fn count(image: &PeImage) -> Result<usize> {
    instruction!(image, 0x514405, "unsupported enemy catalogue bound";
        [0x3d] => count: u32, [0x7c] => _: u8);
    let count = count as usize;
    ensure!((1..=4096).contains(&count), "invalid enemy catalogue count");
    ensure!(
        image.word(0x8e5b50 + count as u32 * 4)? == 0,
        "unterminated enemy directory"
    );
    Ok(count)
}

pub(crate) fn known(id: u16) -> Option<MonsterId> {
    u8::try_from(id)
        .ok()
        .and_then(|id| MonsterId::try_from(id).ok())
}

/// The additional Steam enemies use the same names as their model dynamics.
pub(crate) fn symbol(id: u16) -> String {
    known(id)
        .and_then(MonsterId::resource_name)
        .map(str::to_owned)
        .unwrap_or_else(|| format!("model-{id:04}"))
}

pub(crate) fn key(id: u16) -> Result<monster::Key> {
    monster::Key::new(format!("monsters/{}", symbol(id)))
}

pub(crate) fn enemy_key(id: u16) -> Result<enemy::Key> {
    enemy::Key::new(format!("battle/enemies/{}", symbol(id)))
}

pub(crate) fn preview_key(id: u16) -> Result<model_preview::Key> {
    model_preview::Key::new(format!("models/previews/monsters/{}", symbol(id)))
}

pub(crate) fn bindings<T: Resource>(
    count: usize,
    key: fn(u16) -> Result<Key<T>>,
) -> Result<NativeBindings<T>> {
    NativeBindings::new(read_rows(0..u16::try_from(count)?, |id| {
        Ok((u32::from(id), key(id)?))
    })?)
}

pub(crate) fn package(image: &PeImage, id: u16) -> Result<&str> {
    image.pointer(0x8e5b50 + u32::from(id) * 4)
}

/// All three development cooks use the catalogue's order and ignore duplicate IDs.
pub(crate) struct Selection<'a> {
    source: &'a Source,
    ids: Vec<u16>,
}

impl<'a> Selection<'a> {
    pub fn new(
        source: &'a Source,
        selected: Option<&[u16]>,
        invalid: &'static str,
    ) -> Result<Self> {
        let end = u16::try_from(count(&source.executable)?)?;
        ensure!(
            selected.is_none_or(|ids| ids.iter().all(|&id| id < end)),
            invalid
        );
        let ids = (0..end)
            .filter(|id| selected.is_none_or(|ids| ids.contains(id)))
            .collect();
        Ok(Self { source, ids })
    }

    /// The effects and rule passes report all failures before rejecting the stage.
    pub fn visit(self, owner: &str, mut emit: impl FnMut(u16, &[u8]) -> Result<()>) -> Vec<u16> {
        let mut failures = Vec::new();
        for id in self.ids {
            if let Err(error) = self.source.enemy(id).and_then(|bytes| emit(id, &bytes)) {
                eprintln!("  Enemy {id} {owner}: {error:#}");
                failures.push(id);
            }
        }
        failures
    }
}

// Variants place the rewards between the vitals and combat stats. The base
// record stores rewards separately, in the enemy metadata.
fn stats(vitals: &[u8], combat: &[u8], rewards: &[u8], level: u8) -> Result<monster::MonsterStats> {
    Ok(monster::MonsterStats {
        hp: word(vitals, 0)?,
        tp: u16::try_from(signed(vitals, 8)?)?,
        initial_hp: word(vitals, 4)?,
        initial_tp: u16::try_from(signed(vitals, 10)?)?,
        attack: u16::try_from(signed(combat, 0)?)?,
        thrust: signed(combat, 2)?,
        defense: u16::try_from(signed(combat, 4)?)?,
        intelligence: signed(combat, 6)?,
        accuracy: signed(combat, 8)?,
        evasion: signed(combat, 10)?,
        luck: combat[12],
        level,
        experience: word(rewards, 0)?,
        gald: word(rewards, 4)?,
    })
}

pub(crate) fn catalogue(source: &Source, library: &Path) -> Result<()> {
    let menu = source.menu()?;
    let names = menu.directory(0x8e4008)?;
    let locations = menu.directory(0x8e3ff0)?;
    let categories = menu.directory(CATEGORY_NAMES)?;
    let bindings = bindings(count(menu.image)?, key)?;
    for (index, key) in bindings.iter() {
        let id = u16::try_from(index)?;
        let row = menu.image.slice(0x8e4020 + index * 12, 12)?;
        let bytes = source.enemy(id)?;
        let metadata = metadata(&bytes)?;
        let stats_at = usize::from(half(&bytes, 6)?);
        let base = lookup!(bytes[stats_at..stats_at + 57] => "enemy statistics exceed package")?;
        let mut statistics = vec![stats(
            &base[32..],
            &base[44..],
            &metadata[0x40..],
            base[29],
        )?];
        let variants = usize::from(metadata[0x1f3]);
        ensure!(variants < 16, "too many enemy variants");
        if variants != 0 {
            let start = word(&bytes, 0x1e0)? as usize;
            ensure!(start >= 0x1f8, "enemy variants overlap header");
            for row in lookup!(bytes[start..start + variants * 36] => "truncated enemy variants")?
                .as_chunks::<36>()
                .0
            {
                statistics.push(stats(row, &row[20..], &row[12..], row[33])?);
            }
        }
        let family = half(metadata, 0x2a)?;
        ensure!(family < 13 && row[9] < 54, "invalid enemy family/location");
        let attack = metadata[0];
        ensure!(attack <= 8, "invalid attack element");
        let affinities: [i8; 9] = std::array::from_fn(|i| metadata[1 + i] as i8);
        let elements = |test: fn(i8) -> bool| {
            Element::ALL
                .into_iter()
                .enumerate()
                .filter_map(|(i, e)| test(affinities[i + 1]).then_some(e))
                .collect::<Vec<_>>()
        };
        let item = |at| {
            let id = half(metadata, at)?;
            (id != 0)
                .then(|| crate::items::source_key(u32::from(id)))
                .transpose()
        };
        let record = monster::Monster {
            data: monster::Data {
                number: id + 1,
                name: menu.caption(names, word(row, 0)?)?,
                location: menu.caption(locations, u32::from(row[9]))?,
                category: menu.caption(categories, u32::from(family))?,
                unseen_count_group: row[8],
                statistics,
                drops: [item(0x48)?, item(0x4a)?],
                drop_chances: [metadata[0x4e], metadata[0x4f]],
                bonus_drops: Default::default(),
                grade: half(metadata, 0x1f6)? as i16,
                steal: item(0x4c)?,
                steal_chance: metadata[0x50],
                attack_element: attack.checked_sub(1).map(|i| Element::ALL[usize::from(i)]),
                affinities,
                weaknesses: elements(|v| v == 1),
                resistances: elements(|v| v > 1),
            },
            preview: preview_key(id)?,
        };
        library.publish(key, &record)?;
    }
    let captions = menu.directory(0x8b943c)?;
    let ranks = menu.directory(0x8b93dc)?;
    let mut labels = captions! {
        |i| menu.caption(captions, i);
        0 => [unknown_stat], 6 => [number],
        9 => [unknown_item, title, hp, tp, attack, experience, gald, defense, drops, steal,
              location, attack_element, weak, strong],
        26 => [battle_rank],
    }?;
    labels.extend(captions!(|i| menu.caption(ranks, i); 0 => [normal, hard, mania])?);
    library.save(monster::BINDINGS, &bindings)?;
    library.save(MONSTER_BOOK_PATH, &monster::Labels { labels })
}

/// Enemy package resources use absolute little-endian offsets to filenames.
pub(crate) fn reference(bytes: &[u8], at: usize) -> Result<Option<&str>> {
    let offset = word(bytes, at)? as usize;
    if offset == 0 {
        return Ok(None);
    }
    let name = lookup!(bytes[offset..] => "enemy resource exceeds package")?;
    let end = name
        .iter()
        .take(260)
        .position(|&b| b == 0)
        .context("unterminated enemy filename")?;
    let name = std::str::from_utf8(&name[..end])?;
    crate::source::validate_name(name)?;
    ensure!(!name.is_empty(), "empty enemy filename");
    Ok(Some(name))
}

// EM8 combines a halfword section table and an absolute word directory.
// Embedded members are bounded by the metadata and statistics sections.
// For section payloads all eight halfword entries are boundaries.
fn span(bytes: &[u8], start: usize, half_end: usize) -> Result<&[u8]> {
    let header = lookup!(bytes[..0x1f8] => "truncated Steam word")?;
    let halves = header[4..half_end]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&v| usize::from(u16::from_le_bytes(v)));
    let words = header[0x18..]
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&v| u32::from_le_bytes(v) as usize);
    let end = halves
        .chain(words)
        .filter(|&offset| offset > start)
        .fold(bytes.len(), usize::min);
    lookup!(bytes[start..end] => "enemy section exceeds package")
}

pub(crate) fn section(bytes: &[u8], field: usize) -> Result<&[u8]> {
    let start = usize::from(half(bytes, field)?);
    ensure!(start >= 0x1f8, "enemy section overlaps header");
    span(bytes, start, 20)
}

pub(crate) fn member(bytes: &[u8], field: usize) -> Result<Option<&[u8]>> {
    let start = word(bytes, field)? as usize;
    if start == 0 {
        return Ok(None);
    }
    ensure!(
        (0x1f8..bytes.len()).contains(&start),
        "enemy member exceeds package"
    );
    span(bytes, start, 8).map(Some)
}

pub(crate) fn attachments<'a>(bytes: &'a [u8], metadata: &[u8]) -> Result<&'a [[u8; 40]]> {
    let count = usize::from(metadata[0x1f2]);
    if count == 0 {
        return Ok(&[]);
    }
    member(bytes, 0x1d8)?
        .context("missing attached-model table")?
        .as_chunks::<40>()
        .0
        .get(..count)
        .context("truncated attached-model table")
}

pub(crate) fn metadata(bytes: &[u8]) -> Result<&[u8]> {
    ensure!(bytes.starts_with(b"em8\0"), "invalid enemy package");
    let at = usize::from(half(bytes, 4)?);
    ensure!(at >= 0x1f8, "enemy metadata overlaps header");
    lookup!(bytes[at..at + 0x200] => "truncated enemy metadata")
}

pub(crate) fn models(source: &Source, library: &Path) -> Result<()> {
    models_selected(source, library, None)
}

pub(crate) fn models_selected(
    source: &Source,
    library: &Path,
    selected: Option<&[u16]>,
) -> Result<()> {
    let selection = Selection::new(source, selected, "enemy model selection exceeds catalogue")?;
    for id in selection.ids {
        eprintln!("  Monster model: {} ({id})", symbol(id));
        let bytes = source.enemy(id)?;
        let metadata = metadata(&bytes)?;
        let owner = format!("meshes/monsters/{}", symbol(id));
        let body = reference(&bytes, 0x18)?.context("enemy has no body")?;
        let outline = reference(&bytes, 0x1c)?.unwrap_or_default();
        let motions = battle_motions(&bytes)?;
        let (mut preview, _) =
            preview_model::cook(source, library, [body, outline], &owner, &motions)?;
        for part in &mut preview.parts {
            select_idle(part, 0);
        }
        battle_enemy_media::animate_enemy_textures(
            &mut preview.parts,
            metadata[0x104..0x10c].try_into()?,
        )?;
        components(
            source,
            library,
            &bytes,
            metadata,
            &owner,
            &motions,
            &mut preview,
        )?;
        preview.scale = f32::from_bits(word(metadata, 0x128)?);
        preview.elevation = f32::from_bits(word(metadata, 0x12c)?);
        preview.hidden_geometry.extend(
            preview.parts[0]
                .scene
                .bone_names
                .iter()
                .filter(|name| {
                    name.get(..2).is_some_and(|prefix| {
                        prefix.eq_ignore_ascii_case("kk") || prefix.eq_ignore_ascii_case("pa")
                    })
                })
                .cloned(),
        );
        preview.hidden_geometry.sort();
        preview.hidden_geometry.dedup();
        if let Some(monster) = known(id) {
            preview.behavior = battle_enemy_media::preview_behavior(monster)?;
        }
        library.publish(&preview_key(id)?, &preview)?;
    }
    Ok(())
}

/// The source count excludes some standard reaction slots retained by the table.
fn battle_motions(bytes: &[u8]) -> Result<Vec<(u16, &str)>> {
    let count = (word(bytes, 0x14)? as usize).max(31);
    ensure!(count <= 80, "enemy motion count exceeds directory");
    preview_model::motions(count, |slot| reference(bytes, 0x20 + slot * 4))
}

fn select_idle(part: &mut model_preview::PreviewPart, slot: u16) {
    part.animation = part
        .scene
        .clips
        .iter()
        .any(|clip| clip.resource_slot == slot)
        .then_some(slot);
    part.scene.autoplay = part.animation.is_some();
}

// Carried bodies retain their ordinary bone attachments; no menu-only renderer.
fn components(
    source: &Source,
    library: &Path,
    bytes: &[u8],
    metadata: &[u8],
    owner: &str,
    body_motions: &[(u16, &str)],
    preview: &mut resonance_content::model_preview::ModelPreview,
) -> Result<()> {
    let anchor = |prefix: &str| -> Result<String> {
        let matches = preview.parts[0]
            .scene
            .bone_names
            .iter()
            .filter(|name| name.to_ascii_lowercase().starts_with(prefix))
            .collect::<Vec<_>>();
        ensure!(
            matches.len() == 1,
            "missing or ambiguous monster anchor {prefix}"
        );
        Ok(matches[0].clone())
    };
    let count = usize::from(metadata[0x1f0]);
    ensure!(count <= 8, "too many carried monster bodies");
    let before_body = metadata[0x130] & 1 != 0;
    let flags = half(metadata, 0xb8)?;
    // Carried and secondary effects use half-range RGB and only an explicit
    // second resource adds an outline. Extra shells darken translucent water.
    let component = |bodies: [&str; 2],
                     owner: &str,
                     motions: &[(u16, &str)],
                     weapon: bool|
     -> Result<_> {
        let (mut model, mut native) =
            preview_model::cook_with_outline(source, library, bodies, owner, motions, |_, _| {
                Ok(false)
            })?;
        if weapon {
            crate::equipment::weapon_light(&mut model.parts[0].scene, &native);
        }
        crate::battle_effects::normalize_model_color(library, &model.parts[0].scene, &mut native)?;
        Ok(model.parts)
    };
    let mut added = Vec::new();
    if !before_body && flags & 0x8400 != 0 {
        let body = reference(bytes, 0x180)?.context("missing secondary monster body")?;
        let outline = reference(bytes, 0x198)?.unwrap_or_default();
        let slot = u16::from(metadata[0xc1]);
        let mut motions = body_motions
            .iter()
            .filter(|(id, _)| *id >= slot)
            .copied()
            .collect::<Vec<_>>();
        if !motions.iter().any(|(id, _)| *id == slot)
            && let Some(name) = reference(bytes, 0x1b0)?
        {
            motions.push((slot, name));
        }
        let parts = component(
            [body, outline],
            &format!("{owner}/secondary"),
            &motions,
            false,
        )?;
        let bone = if flags & 0x8000 != 0 {
            Some(anchor("pa00")?)
        } else {
            None
        };
        for mut part in parts {
            select_idle(&mut part, slot);
            part.attached_to = bone.clone();
            added.push(part);
        }
    }
    for slot in 0..count {
        let flags = metadata[0x130 + slot * 24];
        ensure!(
            before_body == (flags & 1 != 0),
            "mixed carried-body submission order"
        );
        let Some(member) = member(bytes, 0x160 + slot * 4)? else {
            continue;
        };
        let package = Package::parse(member)?;
        ensure!(
            matches!(package.len(), 5 | 6),
            "invalid carried-body directory"
        );
        let Some(body) = package.reference(1)? else {
            continue;
        };
        let outline = package.reference(2)?.unwrap_or("");
        let component_owner = format!("{owner}/carried-{slot}");
        let mut motions = carried_pose_motions(bytes, slot, body_motions)?;
        if let Some(idle) = package.reference(3)? {
            motions.insert(0, idle);
        }
        let motions = motions.into_iter().collect::<Vec<_>>();
        let parts = component([body, outline], &component_owner, &motions, true)?;
        let bone = anchor(&format!("kk0{slot}"))?;
        for mut part in parts {
            select_idle(&mut part, 0);
            part.attached_to = Some(bone.clone());
            part.additive = !before_body && flags & 0x10 != 0;
            for material in &mut part.scene.materials {
                material.depth_write = !part.additive;
            }
            added.push(part);
        }
        if slot == 0
            && !before_body
            && package.len() == 6
            && let Some(variant) = package.reference(5)?
        {
            let (scene, mut native) =
                preview_model::part(source, library, variant, &component_owner, "variant", &[])?;
            crate::battle_effects::normalize_model_color(library, &scene, &mut native)?;
            added.push(resonance_content::model_preview::PreviewPart {
                scene,
                animation: None,
                attached_to: Some(bone),
                additive: true,
                uv_offsets: Vec::new(),
            });
        }
    }
    let mut order = 0;
    let sequence = if before_body {
        (2..2 + added.len()).chain(0..2).collect::<Vec<_>>()
    } else {
        (0..2 + added.len()).collect()
    };
    preview.parts.extend(added);
    for index in sequence {
        let part = &mut preview.parts[index];
        part.scene.resource = index.try_into()?;
        for material in &mut part.scene.materials {
            material.draw_order += order;
        }
        order += part.scene.materials.len() as u32;
    }
    Ok(())
}

/// Native command 25 explicitly samples a body motion on a carried rig. This is
/// the same bounded command scan used by the GC media importer.
fn carried_pose_motions<'a>(
    bytes: &[u8],
    slot: usize,
    body: &[(u16, &'a str)],
) -> Result<BTreeMap<u16, &'a str>> {
    let start = usize::from(half(bytes, 14)?);
    let end = usize::from(half(bytes, 16)?);
    let commands = lookup!(bytes[start..end] => "enemy commands exceed package")?;
    let mut motions = BTreeMap::new();
    for at in (0..commands.len().saturating_sub(15)).step_by(2) {
        if half(commands, at + 2)? != 25 || usize::from(half(commands, at + 4)?) != slot {
            continue;
        }
        let clip = half(commands, at + 6)?;
        let rate = f32::from_bits(word(commands, at + 8)?);
        if rate.is_finite()
            && rate > 0.
            && half(commands, at + 14)? <= 1
            && let Some((_, name)) = body.iter().find(|(id, _)| *id == clip)
        {
            motions.insert(clip, *name);
        }
    }
    Ok(motions)
}
