//! Native actor-to-motion bindings contributed by a field's selected banks.
use crate::mesh_mappings::ModelTarget;
use crate::{
    character_attachments, character_models, dol, field_actors, field_core, field_npc_models,
    mesh_mappings, shared_animations, world_gpl,
};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    field::document::{ANIMATION_BINDINGS, AnimationBinding, AnimationJoint, Model},
    secondary_motion::Definition,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

#[derive(Clone)]
struct Rig {
    name: resonance_content::field::document::ModelKey,
    joints: Vec<(u16, String, String)>,
    parts: Vec<u16>,
    dynamics: Definition,
}

#[derive(Default)]
pub(crate) struct Bindings {
    rigs: BTreeMap<u32, Vec<Rig>>,
    labels: BTreeMap<u32, BTreeMap<u16, String>>,
}

fn source_labels(
    extracted: &Path,
    library: &Path,
    id: u32,
    name: &str,
    native: &[u8],
    cache: &mut Bindings,
) -> Result<BTreeMap<u16, String>> {
    if let Some(labels) = cache.labels.get(&id) {
        return Ok(labels.clone());
    }
    let labels = shared_animations::track_names(extracted, library, native, name)
        .with_context(|| format!("animation {id} ({name}) source labels"))?;
    cache.labels.insert(id, labels.clone());
    Ok(labels)
}

fn selected_rigs(
    extracted: &Path,
    library: &Path,
    banks: &BTreeMap<u32, String>,
    resources: &field_actors::Resources,
    cache: &mut Bindings,
) -> Result<Vec<Rig>> {
    let models = mesh_mappings::mesh_mappings()?.0;
    let mut selected = resources
        .declared()
        .filter(|id| models.contains_key(id) && !banks.contains_key(id))
        .collect::<BTreeSet<_>>();
    // The field loader offers every party costume, and Colette's equipped wings
    // are a service model even when the script does not request them explicitly.
    selected.extend(
        models
            .keys()
            .copied()
            .filter(|id| (1..=9).contains(id) || id >> 24 == 0x23),
    );
    selected.insert(0x2200_0000);
    let mut rigs = Vec::new();
    for id in selected {
        if let Some(rig) = cache.rigs.get(&id) {
            rigs.extend(rig.clone());
            continue;
        }
        let model: &ModelTarget = models
            .get(&id)
            .with_context(|| format!("unmapped model {id}"))?;
        let mut outline_joints = None;
        let (joints, parts) = if id == 0x2200_0000 {
            let exe = fs::read(extracted.join("disc1/sys/main.dol"))?;
            let joints = character_attachments::wing_animation_bindings(extracted, &exe)?;
            let names = world_gpl::animation_target_bindings(joints.clone());
            let named = joints
                .into_iter()
                .zip(names)
                .map(|((id, source), (_, name))| (id, name, source))
                .collect();
            (named, vec![0])
        } else if (1..=9).contains(&id) || id >> 24 == 0x23 {
            let character = if id <= 9 { id as u8 } else { (id & 0xff) as u8 };
            let variant = if id <= 9 { 0 } else { ((id >> 8) & 0xff) as u8 };
            let body = character_models::party_body(extracted, character, variant)?;
            (world_gpl::named_animation_bindings(&body)?, vec![0, 1])
        } else {
            let package = field_actors::read_shared_resource(extracted, id)?;
            let (body, parts) = if world_gpl::is_model(&package) {
                (&package[..], vec![0])
            } else {
                let body = field_core::optional_section(&package, 0)
                    .with_context(|| format!("model {id} body section"))?
                    .with_context(|| format!("model {id} has no native body"))?;
                let parts = if let Some(outline) = field_core::optional_section(&package, 1)
                    .with_context(|| format!("model {id} outline section"))?
                {
                    outline_joints = Some(world_gpl::named_animation_bindings(outline)?);
                    vec![0, 1]
                } else {
                    vec![0]
                };
                (body, parts)
            };
            (world_gpl::named_animation_bindings(body)?, parts)
        };
        let dynamics =
            if model.name().starts_with("characters/") && !model.name().contains("/wings") {
                let path = model.key()?.entry_path();
                let model: Model = crate::authoring::read_json(library, &path)
                    .with_context(|| format!("read actor dynamics from {path}"))?;
                model
                    .parts
                    .into_iter()
                    .next()
                    .context("actor model has no body")?
                    .secondary_motion
            } else {
                Definition::default()
            };
        let mut rig = Rig {
            name: model.key()?,
            joints,
            parts,
            dynamics,
        };
        let mut variants = Vec::new();
        // Some native outlines have distinct joint labels; a body map cannot
        // target both parts even when their binding IDs are identical.
        if let Some(joints) = outline_joints.filter(|joints| joints != &rig.joints) {
            rig.parts = vec![0];
            let mut outline = rig.clone();
            outline.joints = joints;
            outline.parts = vec![1];
            variants.push(outline);
        }
        variants.push(rig);
        cache.rigs.insert(id, variants.clone());
        rigs.extend(variants);
    }
    Ok(rigs)
}

pub(crate) fn global_rigs(
    extracted: &Path,
    library: &Path,
) -> Result<BTreeMap<String, Vec<AnimationJoint>>> {
    let mut sources = Vec::new();
    for (path, standalone) in [
        ("bindings/field-models.jsonc", false),
        ("bindings/standalone-models.jsonc", true),
    ] {
        let mappings: resonance_content::resources::NativeBindings<Model> =
            crate::authoring::read_json(library, path)?;
        sources.extend(
            mappings
                .iter()
                .map(|(id, key)| (id, key.clone(), standalone)),
        );
    }
    let mut seen = BTreeSet::new();
    let mut selected = Vec::new();
    for (id, target, standalone) in sources {
        let mut model: Model = crate::authoring::read_json(library, &target.entry_path())?;
        model.parts.retain(|part| seen.insert(part.mesh.clone()));
        if !model.parts.is_empty() {
            selected.push((id, standalone, model.parts));
        }
    }
    let exe = fs::read(extracted.join("disc1/sys/main.dol"))?;
    let effects = field_npc_models::grouped_bank(extracted, &exe, 1)?;
    let npcs = field_npc_models::native_bank(extracted, &exe)?;
    let wanted = selected
        .iter()
        .filter(|(id, standalone, _)| !standalone && *id > 9 && *id < 65536)
        .map(|(id, _, _)| *id)
        .collect();
    let embedded = field_npc_models::field_sources(extracted, &exe, &wanted)?;
    let output = crate::parallel::map(&selected, |_, (id, standalone, parts)| {
        let (id, standalone) = (*id, *standalone);
        let mut output = BTreeMap::new();
        let package = if !standalone && ((1..=9).contains(&id) || id >> 24 == 0x23) {
            character_models::party_package(
                extracted,
                id as u8,
                if id <= 9 { 0 } else { (id >> 8) as u8 },
            )?
        } else if !standalone && field_npc_models::service_source(id).is_some() {
            field_npc_models::service_package(extracted, &exe, id)?
        } else if let Some(package) = embedded.get(&id).filter(|_| !standalone) {
            package.clone()
        } else if id == 0x2200_0000 {
            let joints = character_attachments::wing_animation_bindings(extracted, &exe)?;
            let names = world_gpl::animation_target_bindings(joints.clone());
            output.insert(
                parts[0].mesh.clone(),
                joints
                    .into_iter()
                    .zip(names)
                    .map(|((id, source), (_, name))| AnimationJoint {
                        id,
                        name,
                        source: Some(source),
                        animated: false,
                    })
                    .collect(),
            );
            return Ok(output);
        } else if id >> 16 == 1 {
            field_npc_models::expanded_member(field_npc_models::grouped_member(&effects, id)?)?
        } else if id >> 16 == 2 {
            field_npc_models::member(&npcs, id)?.to_vec()
        } else {
            field_actors::read_shared_resource(extracted, id)?
        };
        for part in parts {
            let body = if world_gpl::is_model(&package) {
                &package[..]
            } else {
                field_core::optional_section(&package, usize::from(part.resource))?
                    .context("animation rig has no native part")?
            };
            output.insert(
                part.mesh.clone(),
                world_gpl::named_animation_bindings(body)?
                    .into_iter()
                    .map(|(id, name, source)| AnimationJoint {
                        id,
                        name,
                        source: Some(source),
                        animated: false,
                    })
                    .collect(),
            );
        }
        Ok(output)
    })?;
    Ok(output.into_iter().flatten().collect())
}

/// Field-owned models exist after the scene pass; merge their native joint
/// selections once so dynamically requested banks work on these actors too.
pub fn cook(extracted: &Path, library: &Path) -> Result<()> {
    use resonance_content::field::document::{Actors, SharedBankBindings};
    let path = library.join(ANIMATION_BINDINGS);
    let mut bindings: SharedBankBindings =
        crate::authoring::read_json(library, ANIMATION_BINDINGS)?;
    let fields: resonance_content::resources::NativeBindings<
        resonance_content::field::document::Definition,
    > = crate::authoring::read_json(library, "bindings/fields.jsonc")?;
    let exe = fs::read(extracted.join("disc1/sys/main.dol"))?;
    let fields = fields
        .iter()
        .map(|(id, key)| (id, key.clone()))
        .collect::<Vec<_>>();
    let workers = crate::parallel::workers();
    for (batch_index, batch) in fields.chunks(workers).enumerate() {
        let prepared = crate::parallel::map(batch, |index, (id, name)| {
            let id = *id;
            eprintln!(
                "  [{}/{} jobs] Local rigs: {name} ({id})",
                batch_index * workers + index + 1,
                fields.len()
            );
            let mut field_rigs = Vec::new();
            let actors: Actors =
                crate::authoring::read_json(library, &format!("{name}/actors.jsonc"))
                    .with_context(|| format!("read field {id} ({name}) actors"))?;
            let locals = actors
                .native_models
                .iter()
                .filter(|(original, _)| {
                    resonance_content::field::LOCAL_MODEL_RESOURCES.contains(original)
                })
                .map(|(id, key)| (id, key.clone()))
                .collect::<Vec<_>>();
            if locals.is_empty() {
                return Ok(Vec::new());
            }
            let row = dol::slice(&exe, field_core::PHASES + id * 24, 24)?;
            let archive = field_core::native_archive(extracted, &exe, row, id as usize)?
                .with_context(|| format!("field {id} ({name}) local rig archive missing"))?;
            for (index, (original, key)) in locals.iter().enumerate() {
                eprintln!(
                    "    [{}/{} models] {key} ({original:#x})",
                    index + 1,
                    locals.len()
                );
                let section = 16
                    + (original - resonance_content::field::LOCAL_MODEL_RESOURCES.start) as usize;
                let package=field_core::optional_section(&archive,section)?.with_context(||format!("field {id} ({name}) native local source {original:#x}, section {section}, model {key} has no package"))?;
                let model: Model = crate::authoring::read_json(library, &key.entry_path())?;
                for part in model.parts {
                    let body = if world_gpl::is_model(package) {
                        package
                    } else {
                        field_core::optional_section(package, usize::from(part.resource))?
                            .context("local rig part missing")?
                    };
                    let names = resonance_content::animation::joint_names_from_glb(&fs::read(
                        library.join(&part.mesh),
                    )?)?;
                    let native = world_gpl::named_animation_bindings(body)?;
                    ensure!(
                        native.len() == names.len(),
                        "local native rig differs from {}",
                        part.mesh
                    );
                    field_rigs.push((
                        part.mesh,
                        native
                            .into_iter()
                            .zip(names)
                            .map(|((id, _, source), name)| AnimationJoint {
                                id,
                                name,
                                source: Some(source),
                                animated: false,
                            })
                            .collect(),
                    ));
                }
            }
            Ok(field_rigs)
        })?;
        for (mesh, joints) in prepared.into_iter().flatten() {
            bindings.rigs.insert(mesh, joints);
        }
    }
    crate::output::json(&path, &bindings)
}

pub(crate) struct Track {
    pub(crate) id: u16,
    pub(crate) name: Option<String>,
}

fn name_offset(motion: &[u8]) -> Result<Option<usize>> {
    if dol::u32(motion, 16)? == 0 || dol::u32(motion, 20)? == 0 {
        return Ok(None);
    }
    Ok(Some(dol::u32(motion, 20)? as usize))
}

pub(crate) fn source_names(motion: &[u8]) -> Result<Option<Vec<(u16, String)>>> {
    name_offset(motion)?
        .map(|offset| read_names(motion, offset))
        .transpose()
}

fn read_names(motion: &[u8], mut cursor: usize) -> Result<Vec<(u16, String)>> {
    let count = usize::from(dol::u16(motion, 12)?);
    let mut names = Vec::with_capacity(count);
    for index in 0..count {
        let tail = motion
            .get(cursor..)
            .context("field motion names exceed source")?;
        let end = tail
            .iter()
            .position(|&byte| byte == 0)
            .context("unterminated field motion joint name")?;
        let (name, invalid) = encoding_rs::SHIFT_JIS.decode_without_bom_handling(&tail[..end]);
        ensure!(!invalid, "invalid field motion joint name");
        names.push((dol::u16(motion, 36 + index * 16 + 10)?, name.into_owned()));
        cursor += end + 1;
    }
    Ok(names)
}

pub(crate) fn source_tracks(native: &[u8]) -> Result<Vec<Track>> {
    let count = usize::from(dol::u16(native, 12)?);
    if let Some(offset) = name_offset(native)?
        && let Ok(named) = read_names(native, offset)
    {
        return Ok(named
            .into_iter()
            .map(|(id, name)| Track {
                id,
                name: Some(name),
            })
            .collect());
    }
    (0..count)
        .map(|index| {
            Ok(Track {
                id: dol::u16(native, 36 + index * 16 + 10)?,
                name: None,
            })
        })
        .collect()
}

/// The native clip selects by exact original names when the two rigs share any;
/// otherwise its track IDs address the model's original binding IDs.
pub(crate) fn selected_tracks(
    joints: &[(u16, String, String)],
    tracks: &[Track],
) -> Vec<Option<usize>> {
    let by_name = tracks
        .iter()
        .filter_map(|track| track.name.as_deref())
        .any(|name| joints.iter().any(|(_, _, source)| source == name));
    let targets = tracks
        .iter()
        .map(|track| {
            if by_name {
                track
                    .name
                    .as_ref()
                    .and_then(|name| joints.iter().find(|(_, _, source)| source == name))
                    .map(|(id, _, _)| *id)
            } else {
                Some(track.id)
            }
        })
        .collect::<Vec<_>>();
    joints
        .iter()
        .map(|(id, _, _)| targets.iter().position(|target| *target == Some(*id)))
        .collect()
}

#[derive(Clone, Copy)]
pub(crate) struct BankSources<'a> {
    pub extracted: &'a Path,
    pub library: &'a Path,
    pub exe: &'a [u8],
    pub motions: &'a BTreeMap<u32, Vec<u8>>,
    pub known_labels: &'a BTreeMap<u32, BTreeMap<u16, String>>,
    pub mappings: &'a shared_animations::BankMappings,
}

/// Read one field's reusable animation selections and their native actor rigs.
/// The caller merges these rows across fields into the single library document.
pub(crate) fn native_bank_bindings(
    BankSources {
        extracted,
        library,
        exe,
        motions,
        known_labels,
        mappings,
    }: BankSources<'_>,
    field_id: u32,
    cache: &mut Bindings,
) -> Result<BTreeMap<u32, Vec<AnimationBinding>>> {
    ensure!(
        (field_id as usize) < field_core::FIELD_COUNT,
        "field ID {field_id} is outside native catalogue"
    );
    let row = dol::slice(exe, field_core::PHASES + field_id * 24, 24)?;
    let Some(archive) = field_core::native_archive(extracted, exe, row, field_id as usize)? else {
        return Ok(BTreeMap::new());
    };
    let resources = field_actors::Resources::read(&archive, true)?;
    let banks = resources.animation_banks(extracted, exe)?;
    if banks.is_empty() {
        return Ok(BTreeMap::new());
    }
    let rigs = selected_rigs(extracted, library, &banks, &resources, cache)?;
    let mut result = BTreeMap::new();
    for (id, name) in banks {
        let loaded;
        let native = if let Some(bytes) = motions.get(&id) {
            bytes.as_slice()
        } else {
            loaded = shared_animations::read_bank(extracted, Some((exe, &archive)), id)?;
            &loaded
        };
        let tracks = source_tracks(native)?;
        let labels = if let Some(labels) = known_labels.get(&id) {
            labels.clone()
        } else {
            source_labels(extracted, library, id, &name, native, cache)?
        };
        let target = tracks
            .iter()
            .map(|track| labels.get(&track.id).cloned())
            .collect::<Vec<_>>();
        let automatic = target.iter().flatten().collect::<BTreeSet<_>>();
        let path = mappings.read(library)?.motion(id)?;
        let mut groups = BTreeMap::<
            (Vec<u16>, BTreeMap<String, Option<String>>, Vec<String>),
            Vec<resonance_content::field::document::ModelKey>,
        >::new();
        for rig in &rigs {
            let selections = selected_tracks(&rig.joints, &tracks);
            let joints = rig
                .joints
                .iter()
                .zip(&selections)
                .filter_map(|((_, actor, _), track)| {
                    let desired = track.and_then(|index| target[index].clone());
                    let natural = automatic.contains(actor);
                    if desired.as_deref() == natural.then_some(actor.as_str()) {
                        None
                    } else {
                        Some((actor.clone(), desired))
                    }
                })
                .collect();
            let pose = character_models::pose_chains(
                native,
                &rig.joints
                    .iter()
                    .map(|(id, _, source)| (*id, source.clone()))
                    .collect::<Vec<_>>(),
                &rig.joints
                    .iter()
                    .map(|(_, friendly, _)| friendly.clone())
                    .collect::<Vec<_>>(),
                &rig.dynamics,
            )?;
            groups
                .entry((rig.parts.clone(), joints, pose))
                .or_default()
                .push(rig.name.clone());
        }
        let rows = groups
            .into_iter()
            .map(|((parts, joints, pose_chains), mut actors)| {
                actors.sort();
                AnimationBinding {
                    actors,
                    parts,
                    motion: path.clone(),
                    joints: joints.into(),
                    resource_slot: 12,
                    pose_chains,
                }
            })
            .collect();
        result.insert(id, rows);
    }
    Ok(result)
}
