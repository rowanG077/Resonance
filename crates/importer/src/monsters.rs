//! Native Monster Book records and model owners in the shared catalogue format.
use crate::prelude::*;
use crate::{battle_enemy_media, le::signed};
use crate::{
    preview_model,
    source::{Cached, cached},
};
use resonance_content::{
    battle_enemy::document as enemy,
    menu_data::{Element, MONSTER_BOOK_PATH},
    model_preview,
    monster::{self, Affinity},
    resources::Key,
};
use symphonia_constants::MonsterId;

pub(crate) const CATEGORY_NAMES: u32 = 0x8b93c4;

pub(crate) fn count(image: &PeImage) -> Result<usize> {
    instruction!(image, 0x514405, "unsupported enemy catalogue bound";
        [0x3d] => count: u32, [0x7c] => _: u8);
    let count = count as usize;
    (1..=4096)
        .contains(&count)
        .require("invalid enemy catalogue count")?;
    (image.word(0x8e5b50 + count as u32 * 4)? == 0).require("unterminated enemy directory")?;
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

/// All conversions for a single EM8 share these checked, borrowed records.
/// Leave unrelated sections unopened during focused model or effect updates.
pub(crate) struct Enemy<'a> {
    pub id: u16,
    pub name: String,
    pub bytes: &'a [u8],
    pub metadata: &'a [u8],
    sections: [Cached<&'a [u8]>; 8],
    carried: [Cached<Option<Package<'a>>>; 8],
    attached: Cached<&'a [[u8; 40]]>,
}

impl<'a> Enemy<'a> {
    pub(crate) fn read(id: u16, bytes: &'a [u8]) -> Result<Self> {
        Ok(Self {
            id,
            name: symbol(id),
            bytes,
            metadata: metadata(bytes)?,
            sections: Default::default(),
            carried: Default::default(),
            attached: Default::default(),
        })
    }

    pub(crate) fn body(&self) -> Result<&'a str> {
        reference(self.bytes, 0x18)?.context("enemy has no body")
    }

    pub(crate) fn section(&self, field: usize) -> Result<&'a [u8]> {
        cached(&self.sections[(field - 4) / 2], || {
            let start = usize::from(half(self.bytes, field)?);
            (start >= 0x1f8).require("enemy section overlaps header")?;
            span(self.bytes, start, 20)
        })
        .copied()
    }

    pub(crate) fn carried(&self, slot: u8) -> Result<Option<&Package<'a>>> {
        let entry =
            lookup!(self.carried[usize::from(slot)] => "enemy ribbon slot exceeds directory")?;
        Ok(cached(entry, || {
            member(self.bytes, 0x160 + usize::from(slot) * 4)?
                .map(Package::parse)
                .transpose()
        })?
        .as_ref())
    }

    pub(crate) fn attachments(&self) -> Result<&'a [[u8; 40]]> {
        cached(&self.attached, || {
            let count = usize::from(self.metadata[0x1f2]);
            if count == 0 {
                return Ok(&[][..]);
            }
            member(self.bytes, 0x1d8)?
                .context("missing attached-model table")?
                .as_chunks::<40>()
                .0
                .get(..count)
                .context("truncated attached-model table")
        })
        .copied()
    }

    /// The count omits some standard reaction slots retained in the table.
    pub(crate) fn motion_table(&self) -> Result<&'a [[u8; 4]]> {
        let count = (word(self.bytes, 0x14)? as usize).max(31);
        (count <= 80).require("enemy motion count exceeds directory")?;
        Ok(self.bytes[0x20..0x20 + count * 4].as_chunks::<4>().0)
    }
}

/// Always use catalogue order, even when the caller supplied duplicate IDs.
/// Keep processing independent owners for diagnostics before rejecting a stage.
pub(crate) fn visit(
    source: &Source,
    selected: Option<&[u16]>,
    owner: &str,
    mut emit: impl FnMut(&Enemy<'_>) -> Result<()>,
) -> Result<()> {
    let end = u16::try_from(count(source.image())?)?;
    selected
        .is_none_or(|ids| ids.iter().all(|&id| id < end))
        .require_with(|| format!("enemy {owner} selection exceeds catalogue"))?;
    let mut failures = Vec::new();
    for id in (0..end).filter(|id| selected.is_none_or(|ids| ids.contains(id))) {
        if let Err(error) = source
            .enemy(id)
            .and_then(|bytes| emit(&Enemy::read(id, &bytes)?))
        {
            eprintln!("  Enemy {id} {owner}: {error:#}");
            failures.push(id);
        }
    }
    failures
        .is_empty()
        .require_with(|| format!("enemy {owner} remain unconverted: {failures:?}"))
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

pub(crate) fn catalogue(job: Import<'_>) -> Result<()> {
    let menu = job.source.menu()?;
    let names = menu.directory(0x8e4008)?;
    let locations = menu.directory(0x8e3ff0)?;
    let categories = menu.directory(CATEGORY_NAMES)?;
    let bindings = bindings(count(menu.image)?, key)?;
    for (index, key) in bindings.iter() {
        let id = u16::try_from(index)?;
        let row = menu.image.slice(0x8e4020 + index * 12, 12)?;
        let bytes = job.source.enemy(id)?;
        let metadata = metadata(&bytes)?;
        let stats_at = usize::from(half(&bytes, 6)?);
        let base = lookup!(bytes[stats_at..stats_at + 57] => "enemy statistics exceed package")?;
        let mut statistics = vec![stats(
            &base[32..],
            &base[44..],
            &metadata[0x40..],
            base[29],
        )?];
        native!(le metadata; variants: size @ 0x1f3 => variants < 16, "too many enemy variants");
        if variants != 0 {
            let start = word(&bytes, 0x1e0)? as usize;
            (start >= 0x1f8).require("enemy variants overlap header")?;
            for row in lookup!(bytes[start..start + variants * 36] => "truncated enemy variants")?
                .as_chunks::<36>()
                .0
            {
                statistics.push(stats(row, &row[20..], &row[12..], row[33])?);
            }
        }
        let family = half(metadata, 0x2a)?;
        (family < 13 && row[9] < 54).require("invalid enemy family/location")?;
        native!(attack = metadata[0] => attack <= 8, "invalid attack element");
        let affinities: [Affinity; 9] = read_array(|i| {
            Ok(match metadata[1 + i] {
                0 => Affinity::Normal,
                1 => Affinity::Weak,
                2 => Affinity::Resistant,
                3 => Affinity::Absorb,
                4 => Affinity::Immune,
                code => bail!("unknown affinity {code} at slot {i} for {key}"),
            })
        })?;
        let item = |at| {
            let id = half(metadata, at)?;
            (id != 0)
                .then(|| crate::items::source_key(u32::from(id)))
                .transpose()
        };
        // Empty native slots can still carry a percentage, but never roll.
        let drop = |at, chance| -> Result<_> {
            Ok(item(at)?.map(|item| monster::ItemDrop { item, chance }))
        };
        let record = monster::Monster {
            data: monster::Data {
                number: id + 1,
                name: menu.caption(names, word(row, 0)?)?,
                location: menu.caption(locations, u32::from(row[9]))?,
                category: menu.caption(categories, u32::from(family))?,
                unseen_count_group: row[8],
                statistics,
                drops: [drop(0x48, metadata[0x4e])?, drop(0x4a, metadata[0x4f])?],
                bonus_drops: Default::default(),
                grade: half(metadata, 0x1f6)? as i16,
                steal: monster::Steal {
                    item: item(0x4c)?,
                    chance: metadata[0x50],
                },
                attack_element: attack.checked_sub(1).map(|i| Element::ALL[usize::from(i)]),
                affinities: affinities.into(),
            },
            preview: preview_key(id)?,
        };
        job.output.publish(key, &record)?;
    }
    native!(reader menu; directory { captions: 0x8b943c, ranks: 0x8b93dc });
    let mut labels = captions! {
        |i| menu.caption(captions, i);
        0 => [unknown_stat], 6 => [number],
        9 => [unknown_item, title, hp, tp, attack, experience, gald, defense, drops, steal,
              location, attack_element, weak, strong],
        26 => [battle_rank],
    }?;
    labels.extend(captions!(|i| menu.caption(ranks, i); 0 => [normal, hard, mania])?);
    job.output.save(monster::BINDINGS, &bindings)?;
    job.output
        .save(MONSTER_BOOK_PATH, &monster::Labels { labels })
}

/// Enemy package resources use absolute little-endian offsets to filenames.
pub(crate) fn reference(bytes: &[u8], at: usize) -> Result<Option<&str>> {
    let offset = word(bytes, at)? as usize;
    if offset == 0 {
        return Ok(None);
    }
    let name = lookup!(bytes[offset..] => "enemy resource exceeds package")?;
    let name = terminated(
        name.get(..260).unwrap_or(name),
        "unterminated enemy filename",
    )?;
    let name = std::str::from_utf8(name)?;
    crate::source::validate_name(name)?;
    (!name.is_empty()).require("empty enemy filename")?;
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

pub(crate) fn member(bytes: &[u8], field: usize) -> Result<Option<&[u8]>> {
    let start = word(bytes, field)? as usize;
    if start == 0 {
        return Ok(None);
    }
    (0x1f8..bytes.len())
        .contains(&start)
        .require("enemy member exceeds package")?;
    span(bytes, start, 8).map(Some)
}

pub(crate) fn metadata(bytes: &[u8]) -> Result<&[u8]> {
    bytes
        .starts_with(b"em8\0")
        .require("invalid enemy package")?;
    native!(le bytes; at: index @ 4 => at >= 0x1f8, "enemy metadata overlaps header");
    lookup!(bytes[at..at + 0x200] => "truncated enemy metadata")
}

impl Enemy<'_> {
    /// The full pass consumes the same prepared scene that was just published.
    /// A focused model refresh can drop it immediately.
    pub(crate) fn model(&self, job: Import<'_>) -> Result<model_preview::ModelPreview> {
        let metadata = self.metadata;
        let owner = format!("meshes/monsters/{}", self.name);
        let outline = reference(self.bytes, 0x1c)?.unwrap_or_default();
        let motions = preview_model::motions(self.motion_table()?.len(), |slot| {
            reference(self.bytes, 0x20 + slot * 4)
        })?;
        let (mut preview, _) = job
            .model(&owner)
            .preview([self.body()?, outline], &motions)?;
        for part in &mut preview.parts {
            select_idle(part, 0);
        }
        battle_enemy_media::animate_enemy_textures(
            &mut preview.parts,
            metadata[0x104..0x10c].try_into()?,
        )?;
        components(job, self, &owner, &motions, &mut preview)?;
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
        if let Some(monster) = known(self.id) {
            preview.behavior = preview_model::Subject::Monster(monster).behavior()?;
        }
        crate::corrections::Owner::Monster(self.id).preview(&mut preview);
        job.output.publish(&preview_key(self.id)?, &preview)?;
        Ok(preview)
    }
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
    job: Import<'_>,
    enemy: &Enemy<'_>,
    owner: &str,
    body_motions: &[(u16, &str)],
    preview: &mut resonance_content::model_preview::ModelPreview,
) -> Result<()> {
    let bytes = enemy.bytes;
    let metadata = enemy.metadata;
    let anchor = |prefix: &str| -> Result<String> {
        let matches = preview.parts[0]
            .scene
            .bone_names
            .iter()
            .filter(|name| name.to_ascii_lowercase().starts_with(prefix))
            .collect::<Vec<_>>();
        (matches.len() == 1)
            .require_with(|| format!("missing or ambiguous monster anchor {prefix}"))?;
        Ok(matches[0].clone())
    };
    native!(le metadata; count: size @ 0x1f0 => count <= 8, "too many carried monster bodies");
    let before_body = metadata[0x130] & 1 != 0;
    let flags = half(metadata, 0xb8)?;
    // Carried and secondary effects use half-range RGB and only an explicit
    // second resource adds an outline. Extra shells darken translucent water.
    let component =
        |bodies: [&str; 2], owner: &str, motions: &[(u16, &str)], weapon: bool| -> Result<_> {
            let (mut model, mut native) =
                job.model(owner)
                    .preview_with_outline(bodies, motions, |_, _| Ok(false))?;
            if weapon {
                crate::equipment::weapon_light(&mut model.parts[0].scene, &native);
            }
            crate::battle_effects::normalize_model_color(
                job.output,
                &model.parts[0].scene,
                &mut native,
            )?;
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
        native!(le metadata; flags: u8 @ 0x130 + slot * 24 =>
            before_body == (flags & 1 != 0), "mixed carried-body submission order");
        let Some(package) = enemy.carried(slot as u8)? else {
            continue;
        };
        matches!(package.len(), 5 | 6).require("invalid carried-body directory")?;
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
            let (scene, mut native, _) =
                job.model(&component_owner).part(variant, "variant", &[])?;
            crate::battle_effects::normalize_model_color(job.output, &scene, &mut native)?;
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
    native!(le bytes; index { start: 14, end: 16 });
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
