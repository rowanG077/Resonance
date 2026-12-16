//! Shared field actors selected by native tables, with readable known names.
use crate::mesh_mappings::ModelTarget;
use crate::output::{self, clip};
use crate::{
    character_models, compression, dol, field_core, field_local_models, native_archive, text,
    world_gpl, world_motion, world_texture,
};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    AppearanceTextures, AtlasChannel,
    field::{
        collision_mesh,
        document::{AnimationTarget, Model, SharedAnimationBinding},
    },
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};
use symphonia_constants::FieldModelId;

pub(crate) fn native_bank(extracted: &Path, exe: &[u8]) -> Result<Vec<u8>> {
    grouped_bank(extracted, exe, 2)
}

pub(crate) fn member(bank: &[u8], id: u32) -> Result<&[u8]> {
    ensure!(id >> 16 == 2, "resource {id} is not in the NPC bank");
    native_archive::group_member(bank, (id & 0xffff) as usize)?
        .with_context(|| format!("missing NPC resource {id}"))
}

/// Unnamed source slots keep their own resource; equal bytes do not assign owners.
pub(crate) fn npc_mappings(extracted: &Path) -> Result<BTreeMap<u32, ModelTarget>> {
    let exe = fs::read(extracted.join("disc1/sys/main.dol"))?;
    let bank = native_bank(extracted, &exe)?;
    let mut mappings = BTreeMap::new();
    for index in 0..dol::u32(&bank, 0)? {
        let id = 0x20000 + index;
        if FieldModelId::try_from(id).is_ok() || dol::u32(&bank, 8 + index as usize * 8)? == 0 {
            continue;
        }
        if field_core::optional_section(member(&bank, id)?, 0)?.is_some() {
            mappings.insert(id, ModelTarget::Model(format!("unidentified/model-{id}")));
        }
    }
    Ok(mappings)
}

pub(crate) fn motion_only_target() -> AnimationTarget {
    AnimationTarget::Shared {
        name: "characters/colette/package-131328".into(),
        motion: "animations/characters/colette/package-131328.glb".into(),
    }
}

/// The native Colette package has three motions but no body of its own.
pub(crate) fn cook_motion_only_npc(
    extracted: &Path,
    library: &Path,
) -> Result<(AnimationTarget, Vec<SharedAnimationBinding>)> {
    let exe = fs::read(extracted.join("disc1/sys/main.dol"))?;
    let bank = native_bank(extracted, &exe)?;
    let package = member(&bank, 131328)?;
    let mesh = fs::read(library.join("models/field/characters/colette/meshes/body.glb"))?;
    let joints = character_models::party_joint_bindings(extracted, 2, 0)?;
    let mappings = crate::mesh_mappings::mesh_mappings()?;
    let actors = mappings
        .0
        .values()
        .filter(|target| {
            target.name().starts_with("characters/colette") && !target.name().contains("/wings")
        })
        .map(|target| target.key())
        .collect::<Result<Vec<_>>>()?;
    ensure!(!actors.is_empty(), "motion-only NPC has no Colette actors");
    let name = "characters/colette/package-131328";
    let mut shared = BTreeMap::<Vec<u8>, String>::new();
    let mut bindings = Vec::new();
    for (index, suffix) in [(2, ""), (8, "-walk"), (9, "-run")] {
        let bytes = field_core::optional_section(package, index)?
            .context("motion-only NPC lacks expected motion")?;
        let native = world_motion::expand(bytes)?;
        let bytes = world_motion::encode_bound(&native, &mesh, &joints)?;
        let motion = output::shared_path(&mut shared, bytes, |bytes| {
            let path = format!("animations/{name}{suffix}.glb");
            output::write(&library.join(&path), bytes)?;
            Ok(path)
        })?;
        bindings.push(SharedAnimationBinding {
            actors: actors.clone(),
            parts: vec![0, 1],
            motion,
            joint_map: None,
            resource_slot: 4 + index as u16 * 4,
            pose_chains: Vec::new(),
        });
    }
    Ok((motion_only_target(), bindings))
}

/// Return selected model bodies for field-local motion remaps without cooking media.
pub(crate) fn npc_native_bodies(extracted: &Path, ids: &[u32]) -> Result<BTreeMap<u32, Vec<u8>>> {
    let exe = fs::read(extracted.join("disc1/sys/main.dol"))?;
    let bank = native_bank(extracted, &exe)?;
    ids.iter()
        .map(|&id| {
            let body = field_core::optional_section(member(&bank, id)?, 0)?
                .context("NPC model has no body")?;
            Ok((id, body.to_vec()))
        })
        .collect()
}

fn palette(model: &[u8]) -> Result<Option<&[u8]>> {
    if dol::u32(model, 0)? == 0 {
        return Ok(None);
    }
    Ok(Some(world_texture::model_palette(model)?))
}

fn atlas_variant(model: &[u8]) -> Result<Option<AtlasChannel>> {
    let Some(index) = model.get(0x0e).and_then(|value| value.checked_sub(1)) else {
        return Ok(None);
    };
    let tpl = palette(model)?.context("variant channel has no TPL")?;
    let count = dol::u32(tpl, 4)? as usize;
    ensure!(
        usize::from(index) < count,
        "variant channel exceeds model textures"
    );
    let table = dol::u32(tpl, 8)? as usize;
    let descriptor = dol::u32(tpl, table + usize::from(index) * 8)? as usize;
    let width = dol::u16(tpl, descriptor + 2)?;
    let height = dol::u16(tpl, descriptor)?;
    let frames = match (width == 128, height) {
        (true, 256) | (false, 512) => 2,
        (true, 512) | (false, 1024) => 4,
        _ => return Ok(None),
    };
    Ok(Some(AtlasChannel {
        texture: usize::from(index),
        frames,
    }))
}

/// Convert a model with the console's texture wrapping. The caller owns texture paths and reuse.
pub(crate) fn textured_model(
    model: &[u8],
    palette: Option<&[u8]>,
    mut texture: impl FnMut(usize, &[resonance_asset_writer::texture::Pixels]) -> Result<String>,
) -> Result<(Vec<u8>, resonance_content::ScenePart)> {
    let mut pixels = Vec::new();
    if let Some(tpl) = palette {
        for index in 0..dol::u32(tpl, 4)? as usize {
            pixels.push(world_texture::tpl_pixels(tpl, index, 0, false, true)?);
        }
    }
    let alpha = pixels
        .iter()
        .map(|levels| world_texture::has_alpha(&levels[0].rgba))
        .collect();
    let sizes: Vec<_> = pixels
        .iter()
        .map(|levels| [levels[0].width, levels[0].height])
        .collect();
    let (mut mesh, mut part) =
        world_gpl::static_model(model, vec![String::new(); pixels.len()], alpha)?;
    let wrapped =
        world_gpl::console_wrap(&mut mesh, &mut part, &sizes).context("model textures")?;
    for (index, mut levels) in pixels.into_iter().enumerate() {
        if wrapped[index] != [false; 2] {
            levels = resonance_asset_writer::texture::console_wrapped(&levels, wrapped[index]);
        }
        part.textures[index] = texture(index, &levels)?;
    }
    Ok((mesh, part))
}

fn write_shared(
    library: &Path,
    path: String,
    bytes: Vec<u8>,
    shared: &mut BTreeMap<[u8; 32], String>,
) -> Result<String> {
    use sha2::{Digest, Sha256};
    let key: [u8; 32] = Sha256::digest(&bytes).into();
    output::shared_path(shared, key, |_| {
        output::write(&library.join(&path), &bytes)?;
        Ok(path)
    })
}

pub(crate) fn convert_named(library: &Path, id: FieldModelId, package: &[u8]) -> Result<()> {
    convert(
        library,
        id.raw(),
        id.resource_name().context("unnamed field model")?,
        package,
    )
}

pub(crate) fn convert(library: &Path, id: u32, name: &str, package: &[u8]) -> Result<()> {
    convert_package(
        library,
        &ModelTarget::Model(name.to_owned()),
        package,
        Some(id),
        false,
    )
    .with_context(|| format!("resource {id} ({name})"))
}

pub(crate) fn convert_package(
    library: &Path,
    target: &ModelTarget,
    package: &[u8],
    native_resource: Option<u32>,
    battle: bool,
) -> Result<()> {
    let name = target.model();
    let mut owner_media = BTreeMap::new();
    let shared = &mut owner_media;
    let body = field_core::optional_section(package, 0)?.context("NPC has no body")?;
    ensure!(world_gpl::is_model(body), "invalid native actor model");
    let base = format!("models/field/{name}");
    let textured = |model: &[u8], layer: &str, shared: &mut BTreeMap<[u8; 32], String>| {
        textured_model(model, palette(model)?, |index, levels| {
            output::shared_path(shared, world_texture::texture_key(levels), |_| {
                let path = format!("{base}/textures/{layer}-texture-{index}.ktx2");
                output::write(
                    &library.join(&path),
                    &resonance_asset_writer::gpu::encode(levels)?,
                )?;
                Ok(path)
            })
        })
    };
    let (mesh, mut body_part) =
        textured(body, "body", shared).with_context(|| format!("model {name} body"))?;
    body_part.mesh = write_shared(
        library,
        format!("{base}/meshes/body.glb"),
        mesh.clone(),
        shared,
    )?;
    body_part.appearance = Some(AppearanceTextures {
        eyes: body[0x0c].checked_sub(1).map(usize::from),
        mouth: body[0x0d].checked_sub(1).map(usize::from),
        variant: atlas_variant(body)?,
        costume: None,
    });
    world_gpl::opaque_untextured(&mut body_part);
    body_part.prepare_bones(&mesh)?;
    let bindings = world_gpl::animation_bindings(body)?;
    if name.starts_with("characters/") {
        body_part.secondary_motion = character_models::dynamics(
            name.strip_prefix("characters/").unwrap(),
            &mesh,
            &bindings,
            &body_part.bone_names,
        )?;
    }
    let mut clips = Vec::new();
    let mut unique = BTreeMap::<Vec<u8>, String>::new();
    let count = dol::u32(package, 0)? as usize;
    for index in 2..count {
        let Some(native) = field_core::optional_section(package, index)? else {
            continue;
        };
        let slot = if battle {
            (index - 2) as u16
        } else {
            4 + index as u16 * 4
        };
        let expanded = if dol::u32(native, 0)? == 0x007b_7960 {
            native.to_vec()
        } else {
            let Some(header) = native.get(..9) else {
                continue;
            };
            let packed = u32::from_le_bytes(header[1..5].try_into()?) as usize;
            if !matches!(header[0], 0 | 1 | 3) || packed == 0 || packed > native.len() - 9 {
                // Actor packages may use unused trailing slots for other
                // model data. Only resource-wrapped motions are clips.
                continue;
            }
            compression::decode(native)
                .with_context(|| format!("model {name} motion slot {slot}"))?
        };
        let glb = world_motion::encode_bound(&expanded, &mesh, &bindings)
            .with_context(|| format!("model {name} motion slot {slot}"))?;
        let signature = character_models::motion_signature(&glb)?;
        let path = output::shared_path(&mut unique, signature, |_| {
            let label = if battle {
                resonance_content::battle_motion::name(slot).to_owned()
            } else {
                match slot {
                    12 => "idle".into(),
                    36 => "walk".into(),
                    40 => "run".into(),
                    _ => format!("motion-{slot}"),
                }
            };
            write_shared(
                library,
                format!("{base}/animations/{label}.glb"),
                glb,
                shared,
            )
        })?;
        let mut binding = clip(path, slot, None);
        if !body_part.secondary_motion.is_empty() {
            binding.pose_chains = character_models::pose_chains(
                &expanded,
                &bindings,
                &body_part.bone_names,
                &body_part.secondary_motion,
            )
            .with_context(|| format!("model {name} pose chains for motion slot {slot}"))?;
        }
        clips.push(binding);
    }
    body_part.clips = clips.clone();
    let mut parts = vec![body_part];
    if let Some(outline) = field_core::optional_section(package, 1)? {
        let (normalized, own_palette) = world_gpl::layered_model(body, outline)?;
        let (outline_mesh, part) = if own_palette {
            textured(&normalized, "outline", shared)
        } else {
            // An outline drawing the body's textures would need the same wrap.
            let scaled = |binding: &Option<resonance_content::TextureBinding>| {
                binding
                    .as_ref()
                    .is_some_and(|b| b.scale != resonance_content::TextureBinding::unscaled())
            };
            ensure!(
                !parts[0]
                    .materials
                    .iter()
                    .any(|m| scaled(&m.color) || scaled(&m.multiply)),
                "model {name} outline shares console-wrapped textures"
            );
            world_gpl::static_model(
                &normalized,
                parts[0].textures.clone(),
                vec![false; parts[0].textures.len()],
            )
        }
        .with_context(|| format!("model {name} outline"))?;
        let mut part = part;
        part.mesh = write_shared(
            library,
            format!("{base}/meshes/outline.glb"),
            outline_mesh,
            shared,
        )?;
        part.resource = 1;
        if let Some(variant) = atlas_variant(&normalized)? {
            part.appearance = Some(AppearanceTextures {
                eyes: None,
                mouth: None,
                variant: Some(variant),
                costume: None,
            });
        }
        part.secondary_motion = parts[0].secondary_motion.clone();
        part.clips = clips;
        world_gpl::outline(&mut part, 65536);
        parts.push(part);
    }
    let hidden_geometry = parts[0]
        .bone_names
        .iter()
        .filter(|name| name.starts_with("kk"))
        .cloned()
        .collect();
    let collision = if battle || count <= 30 {
        Default::default()
    } else {
        field_local_models::actor_collision(package)?
    };
    let collision = if collision
        .floors
        .iter()
        .chain(&collision.solids)
        .any(|group| !group.triangles.is_empty())
    {
        let path = write_shared(
            library,
            format!("{base}/collision.glb"),
            collision_mesh::encode_model(&collision)?,
            shared,
        )?;
        Some(path)
    } else {
        None
    };
    let document = Model {
        character: None,
        native_resource,
        service_motions: Default::default(),
        parts,
        collision,
        hidden_geometry,
    };
    output::resource(library, &target.key()?, &document)
}

/// One named shared NPC/prop, without recooking the whole resource bank.
pub fn cook_field_npc_model(extracted: &Path, library: &Path, id: u32) -> Result<()> {
    ensure!(id >> 16 == 2, "resource {id} is not in the NPC bank");
    let aliases: BTreeMap<u32, String> =
        serde_json::from_str(include_str!("mesh-model-aliases.json"))?;
    ensure!(
        !aliases.contains_key(&id),
        "NPC model {id} is an alias; cook its physical owner instead"
    );
    let exe = fs::read(extracted.join("disc1/sys/main.dol"))?;
    let bank = native_bank(extracted, &exe)?;
    let additions = npc_mappings(extracted)?;
    let name = match FieldModelId::try_from(id)
        .ok()
        .and_then(FieldModelId::resource_name)
    {
        Some(name) => name,
        None => match additions
            .get(&id)
            .context("NPC has no body; use its animation route")?
        {
            ModelTarget::Model(name) => name,
            ModelTarget::Alias(alias) => {
                anyhow::bail!("NPC {id} reuses {}; cook that owner", alias.model)
            }
        },
    };
    let package = member(&bank, id)?;
    convert(library, id, name, package)
}

/// Group one is the shared field-effect bank; group two is the NPC bank.
pub(crate) fn grouped_bank(extracted: &Path, exe: &[u8], group: u32) -> Result<Vec<u8>> {
    ensure!(matches!(group, 1 | 2), "invalid field model group {group}");
    let name = text::pointer(exe, 0x801f_86b8 + (group - 1) * 12)?;
    ensure!(!name.contains(['/', '\\']), "invalid field model bank name");
    let bytes = native_archive::read_named(&extracted.join("disc1/files"), &name)?;
    if bytes.starts_with(b"MSCF") {
        compression::cabinet(&bytes)
    } else {
        Ok(bytes)
    }
}

pub(crate) fn grouped_member(bank: &[u8], id: u32) -> Result<&[u8]> {
    if let Some(member) = native_archive::group_member(bank, (id & 0xffff) as usize)? {
        return Ok(member);
    }
    native_archive::group_member(bank, 0)?
        .with_context(|| format!("field model {id} has no native bank member"))
}

pub(crate) fn expanded_member(bytes: &[u8]) -> Result<Vec<u8>> {
    let bytes = if bytes.starts_with(b"MSCF") {
        compression::cabinet(bytes)
    } else if bytes.len() >= 9
        && matches!(bytes[0], 0 | 1 | 3)
        && u32::from_le_bytes(bytes[1..5].try_into()?) as usize + 9 == bytes.len()
    {
        compression::decode(bytes)
    } else {
        Ok(bytes.to_vec())
    }?;
    if dol::u32(&bytes, 0)? == 31 {
        return Ok(bytes);
    }
    // Some effect resources are a bare GPL with its palette rather than a
    // 31-member actor package. Give the existing model converter one body.
    ensure!(
        world_gpl::is_model(&bytes),
        "field effect is neither an actor package nor a bare GPL"
    );
    let mut package = vec![0; 4 + 31 * 4];
    let body_at = package.len() as u32;
    package[..4].copy_from_slice(&31u32.to_be_bytes());
    package[4..8].copy_from_slice(&body_at.to_be_bytes());
    package.extend(bytes);
    Ok(package)
}

/// Find each named bank-zero package once. Repeated MAP entries must have the
/// same source bytes; the readable output name is maintained independently.
pub(crate) fn field_sources(
    extracted: &Path,
    exe: &[u8],
    wanted: &BTreeSet<u32>,
) -> Result<BTreeMap<u32, Vec<u8>>> {
    if wanted.is_empty() {
        return Ok(BTreeMap::new());
    }
    let rows = dol::slice(exe, field_core::PHASES, field_core::FIELD_COUNT * 24)?;
    let mut found = BTreeMap::<u32, (usize, Vec<u8>)>::new();
    for (field, row) in rows.as_chunks::<24>().0.iter().enumerate() {
        let Some(archive) = field_core::native_archive(extracted, exe, row, field)? else {
            continue;
        };
        let Some(bank) = field_core::optional_section(&archive, 7)? else {
            continue;
        };
        for (id, package) in field_model_entries(bank)? {
            let id = u32::from(id);
            if !wanted.contains(&id) {
                continue;
            }
            if let Some((source, previous)) = found.get(&id) {
                ensure!(
                    previous == package,
                    "field model {id} differs between fields {source} and {field}"
                );
            } else {
                found.insert(id, (field, package.to_vec()));
            }
        }
    }
    Ok(found
        .into_iter()
        .map(|(id, (_, bytes))| (id, bytes))
        .collect())
}

// These two field selectors use sym_corp.bin and minini.bin in the DOL's
// standalone table. Other small field selectors resolve through MAP section 7.
fn uses_standalone_model(id: u32) -> bool {
    id == FieldModelId::EncounterSkullIselia.raw() || id == FieldModelId::Noishe.raw()
}

/// Publish each shared field model from its native source.
pub fn cook(extracted: &Path, library: &Path) -> Result<()> {
    let aliases: BTreeMap<u32, String> =
        serde_json::from_str(include_str!("mesh-model-aliases.json"))?;
    let mut selected = FieldModelId::ALL
        .into_iter()
        .filter(|id| {
            (id.raw() >> 16 <= 2 || service_source(id.raw()).is_some())
                && !aliases.contains_key(&id.raw())
        })
        .filter_map(|id| id.resource_name().map(|name| (id.raw(), name.to_owned())))
        .collect::<BTreeMap<_, _>>();
    for (id, target) in npc_mappings(extracted)? {
        if let ModelTarget::Model(name) = target {
            selected.insert(id, name);
        }
    }
    if selected.is_empty() {
        return Ok(());
    }
    let exe = fs::read(extracted.join("disc1/sys/main.dol"))?;
    let field_ids = selected
        .keys()
        .copied()
        .filter(|id| *id >> 16 == 0)
        .collect::<BTreeSet<_>>();
    let mut fields = field_sources(extracted, &exe, &field_ids)?;
    let effects = selected
        .keys()
        .any(|id| *id >> 16 == 1)
        .then(|| grouped_bank(extracted, &exe, 1))
        .transpose()?;
    let npcs = selected
        .keys()
        .any(|id| *id >> 16 == 2)
        .then(|| native_bank(extracted, &exe))
        .transpose()?;
    let mut selected = selected.into_iter().collect::<Vec<_>>();
    selected.sort_by_key(|(id, _)| (FieldModelId::try_from(*id).is_err(), *id));
    for (id, name) in selected {
        if service_source(id).is_some() {
            convert(library, id, &name, &service_package(extracted, &exe, id)?)
                .with_context(|| format!("convert field service model {id} ({name})"))?;
            continue;
        }
        let package = match id >> 16 {
            0 if uses_standalone_model(id) => standalone_package(extracted, &exe, id)?,
            0 => fields
                .remove(&id)
                .with_context(|| format!("field model {id} has no MAP source"))?,
            1 => expanded_member(grouped_member(
                effects.as_deref().context("missing effect bank")?,
                id,
            )?)?,
            2 => member(npcs.as_deref().context("missing NPC bank")?, id)?.to_vec(),
            _ => unreachable!(),
        };
        convert(library, id, &name, &package)
            .with_context(|| format!("convert shared field model {id} ({name})"))?;
    }
    Ok(())
}

/// The first member of MAP section 7 maps each following actor package to a script ID.
pub(crate) fn field_model_entries(bank: &[u8]) -> Result<Vec<(u16, &[u8])>> {
    let count = dol::u32(bank, 0)? as usize;
    ensure!(
        count > 0 && count <= bank.len().saturating_sub(4) / 4,
        "invalid field model bank"
    );
    let starts = (0..count)
        .map(|index| dol::u32(bank, 4 + index * 4).map(|value| (value & !3) as usize))
        .collect::<Result<Vec<_>>>()?;
    if count == 1 && starts[0] == 0 {
        return Ok(Vec::new());
    }
    ensure!(
        starts
            .iter()
            .all(|&at| at >= 4 + count * 4 && at < bank.len()),
        "field model bank offset is invalid"
    );
    let end = |at| {
        starts
            .iter()
            .copied()
            .filter(|&other| other > at)
            .min()
            .unwrap_or(bank.len())
    };
    let ids = bank
        .get(starts[0]..end(starts[0]))
        .context("field model IDs exceed bank")?;
    ensure!(ids.len() >= (count - 1) * 2, "truncated field model IDs");
    (1..count)
        .map(|index| {
            let id = dol::u16(ids, (index - 1) * 2)?;
            Ok((id, &bank[starts[index]..end(starts[index])]))
        })
        .collect()
}

pub(crate) fn standalone_package(extracted: &Path, exe: &[u8], id: u32) -> Result<Vec<u8>> {
    const STANDALONE: u32 = 0x801f_85e4;
    const GROUPS: u32 = 0x801f_86b8;
    ensure!(id < (GROUPS - STANDALONE) / 4, "no standalone model {id}");
    let filename = text::pointer(exe, STANDALONE + id * 4)?;
    ensure!(
        !filename.is_empty() && !filename.contains(['/', '\\']),
        "invalid standalone model filename"
    );
    let files = extracted.join("disc1/files");
    let path = if files.join(&filename).is_file() {
        files.join(&filename)
    } else {
        fs::read_dir(&files)?
            .map(|entry| entry.map(|entry| entry.path()))
            .collect::<std::io::Result<Vec<_>>>()?
            .into_iter()
            .find(|path| {
                path.file_name()
                    .is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case(&filename))
            })
            .with_context(|| format!("standalone model {filename} is missing"))?
    };
    let bytes = fs::read(path)?;
    Ok(if bytes.starts_with(b"MSCF") {
        compression::cabinet(&bytes)?
    } else {
        bytes
    })
}

/// Fixed native service models used by save points and treasure chests.
pub(crate) fn service_source(id: u32) -> Option<u32> {
    if id == resonance_content::field::SAVE_POINT_RESOURCE {
        Some(0x8017_a52c)
    } else {
        id.checked_sub(resonance_content::field::TREASURE_RESOURCE_BASE)
            .filter(|&kind| kind < 3)
            .map(|kind| 0x8017_a538 + kind * 12)
    }
}

pub(crate) fn service_package(extracted: &Path, exe: &[u8], id: u32) -> Result<Vec<u8>> {
    let address = service_source(id).context("resource is not a field service model")?;
    let name = text::string(exe, address)?;
    ensure!(
        !name.contains('/') && !name.contains(char::from(92)),
        "invalid field service filename"
    );
    let bytes = crate::native_archive::read_named(&extracted.join("disc1/files"), &name)?;
    if bytes.starts_with(b"MSCF") {
        compression::cabinet(&bytes)
    } else {
        Ok(bytes)
    }
}

/// Read a standalone field model's native GPL body for clip bindings.
pub(crate) fn standalone_model_body(extracted: &Path, id: u32) -> Result<Vec<u8>> {
    let exe = fs::read(extracted.join("disc1/sys/main.dol"))?;
    let package = standalone_package(extracted, &exe, id)?;
    Ok(field_core::optional_section(&package, 0)?
        .context("standalone model has no body")?
        .to_vec())
}

/// Select one script-ID package from a field's native model bank.
pub fn cook_field_model(extracted: &Path, library: &Path, field_id: u32, id: u32) -> Result<()> {
    ensure!(
        (field_id as usize) < field_core::FIELD_COUNT,
        "field ID is outside native catalogue"
    );
    ensure!(
        FieldModelId::try_from(id).is_ok(),
        "unknown native field model selector {id}"
    );
    let mappings = crate::mesh_mappings::mesh_mappings()?;
    let target = mappings.0.get(&id).context("unnamed field model")?;
    let exe = fs::read(extracted.join("disc1/sys/main.dol"))?;
    let publish = |package: &[u8]| convert_package(library, target, package, Some(id), false);
    if service_source(id).is_some() {
        return publish(&service_package(extracted, &exe, id)?);
    }
    if uses_standalone_model(id) {
        return publish(&standalone_package(extracted, &exe, id)?);
    }
    if id >> 16 == 1 {
        let bank = grouped_bank(extracted, &exe, 1)?;
        return publish(&expanded_member(grouped_member(&bank, id)?)?);
    }
    ensure!(id <= u16::MAX as u32, "field model ID is too large");
    let rows = dol::slice(&exe, field_core::PHASES, field_core::FIELD_COUNT * 24)?;
    let row = &rows[field_id as usize * 24..][..24];
    let archive = field_core::native_archive(extracted, &exe, row, field_id as usize)?
        .context("field has no native archive")?;
    let bank = field_core::optional_section(&archive, 7)?.context("field has no model bank")?;
    let (_, package) = field_model_entries(bank)?
        .into_iter()
        .find(|&(resource, _)| u32::from(resource) == id)
        .with_context(|| format!("field {field_id} has no model {id} in its MAP bank"))?;
    publish(package)
}
