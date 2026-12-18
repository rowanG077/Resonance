//! Script-selected field actors and animation banks.
use crate::{
    character_models, compression, dol, field_core, field_npc_models, mesh_mappings,
    native_archive, shared_animations, text, world_gpl, world_motion,
};
use anyhow::{Context, Result, ensure};
use resonance_content::field::document::{
    ANIMATION_BINDINGS, ANIMATIONS, Actor, Actors, AnimationBinding, ModelBinding,
};
use std::{
    cell::Cell,
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};
use symphonia_constants::{FIRST_SHARED_FIELD_RESOURCE, FieldAnimationId};
use symphonia_script::{NativeCall, Op, Program, scenario};

const GROUPS: u32 = 0x801f_86b8;
const STANDALONE: u32 = 0x801f_85e4;
const LOCAL_BASE: u32 = 0xffee_0000;

fn source_name(exe: &[u8], id: u32) -> Result<String> {
    let address = if id >> 16 == 0 {
        STANDALONE + id * 4
    } else {
        GROUPS + ((id >> 16) - 1) * 12
    };
    let name = text::pointer(exe, address)?;
    ensure!(
        !name.is_empty() && !name.contains(['/', '\\']),
        "invalid native resource name {name:?}"
    );
    Ok(name)
}

pub(crate) fn resource(extracted: &Path, exe: &[u8], id: u32) -> Result<Vec<u8>> {
    let name = source_name(exe, id)?;
    let bytes = native_archive::read_named(&extracted.join("disc1/files"), &name)?;
    let bytes = if id >> 16 == 0 {
        bytes
    } else {
        field_npc_models::grouped_member(&bytes, id)?.to_vec()
    };
    if bytes.starts_with(b"MSCF") {
        compression::cabinet(&bytes)
    } else if bytes
        .first()
        .is_some_and(|value| matches!(value, 0 | 1 | 3))
        && bytes.len() >= 9
        && u32::from_le_bytes(bytes[1..5].try_into()?) as usize + 9 == bytes.len()
    {
        compression::decode(&bytes)
    } else {
        Ok(bytes)
    }
}

/// Resolve a native script resource without exposing archive structure to callers.
pub(crate) fn read_shared_resource(extracted: &Path, id: u32) -> Result<Vec<u8>> {
    let exe = fs::read(extracted.join("disc1/sys/main.dol"))?;
    resource(extracted, &exe, id)
}

fn declarations(
    program: &Program,
    analysis: &scenario::Analysis,
    allow_unresolved: bool,
) -> Result<BTreeSet<u32>> {
    let call = NativeCall::ResolveScriptResource;
    let args = scenario::calls::analyzed_arguments(program, analysis, call)?;
    let finite = if args.values().any(|values| values[0].is_none()) {
        scenario::calls::finite_arguments(program, analysis, call)
    } else {
        BTreeMap::new()
    };
    let mut ids = BTreeSet::new();
    for (pc, value) in args {
        if let Some(id) = value[0] {
            ids.insert(u32::try_from(id)?);
        } else if let Some(possible) = finite.get(&pc) {
            for &id in possible {
                ids.insert(u32::try_from(id)?);
            }
        } else if !allow_unresolved {
            anyhow::bail!("dynamic field resource selector at script PC {pc:#x}");
        }
    }
    Ok(ids)
}

fn service_models(program: &Program, analysis: &scenario::Analysis) -> Vec<u32> {
    let mut save_point = false;
    let mut treasures = false;
    for &pc in analysis.instructions.keys() {
        let Some((op, _)) = program.instruction(pc) else {
            continue;
        };
        save_point |= [
            NativeCall::CreateSavePoint,
            NativeCall::CreateSealedSavePoint,
        ]
        .into_iter()
        .any(|call| op == Op::Native(call as u8));
        treasures |= op == Op::Native(NativeCall::CreateTreasureChest as u8);
    }
    let mut resources = Vec::new();
    if save_point {
        resources.push(resonance_content::field::SAVE_POINT_RESOURCE);
    }
    if treasures {
        resources
            .extend((0..3).map(|kind| resonance_content::field::TREASURE_RESOURCE_BASE + kind));
    }
    resources
}

pub(crate) fn animation_name(id: u32) -> String {
    FieldAnimationId::try_from(id)
        .ok()
        .and_then(FieldAnimationId::resource_name)
        .map(str::to_owned)
        .unwrap_or_else(|| {
            let group = id >> 16;
            if (3..=11).contains(&group) {
                let party = [
                    "lloyd", "colette", "genis", "raine", "sheena", "zelos", "presea", "regal",
                    "kratos",
                ];
                format!(
                    "characters/{}/unassigned-motion-{}",
                    party[group as usize - 3],
                    id as u16
                )
            } else {
                format!("unassigned/motion-{id}")
            }
        })
}

/// The script and MAP entries that select this field's resources. Native headers are
/// read on first use so scoped actor imports can honor installed standalone model overrides.
#[derive(Default)]
pub(crate) struct Resources {
    declared: BTreeMap<u32, Cell<Option<u32>>>,
    local_models: BTreeSet<u32>,
    local_banks: BTreeMap<u32, String>,
    services: Vec<u32>,
}

impl Resources {
    pub(crate) fn read(archive: &[u8], allow_unresolved: bool) -> Result<Self> {
        let script = field_core::optional_section(archive, 6)?.context("field has no script")?;
        let (program, analysis) = Program::decode_with_analysis(script)?;
        let mut result = Self {
            declared: declarations(&program, &analysis, allow_unresolved)?
                .into_iter()
                .map(|id| (id, Cell::new(None)))
                .collect(),
            services: service_models(&program, &analysis),
            ..Self::default()
        };
        if let Some(bank) = field_core::optional_section(archive, 7)? {
            for (id, bytes) in field_npc_models::field_model_entries(bank)? {
                let id = u32::from(id);
                if world_motion::indexed_joints(bytes).is_ok() {
                    result.local_banks.insert(id, animation_name(id));
                } else {
                    result.local_models.insert(id);
                }
            }
        }
        Ok(result)
    }

    pub(crate) fn declared(&self) -> impl Iterator<Item = u32> + '_ {
        self.declared.keys().copied()
    }

    fn external(&self) -> impl Iterator<Item = u32> + '_ {
        self.declared()
            .filter(|id| !self.local_models.contains(id) && !self.local_banks.contains_key(id))
    }

    pub(crate) fn header(&self, extracted: &Path, exe: &[u8], id: u32) -> Result<u32> {
        let header = &self.declared[&id];
        if let Some(value) = header.get() {
            return Ok(value);
        }
        let value = dol::u32(&resource(extracted, exe, id)?, 0)?;
        header.set(Some(value));
        Ok(value)
    }

    pub(crate) fn animation_banks(
        &self,
        extracted: &Path,
        exe: &[u8],
    ) -> Result<BTreeMap<u32, String>> {
        let mut banks = self.local_banks.clone();
        for id in self.external() {
            if self.header(extracted, exe, id)? == 0x007b_7960 {
                banks.insert(id, animation_name(id));
            }
        }
        Ok(banks)
    }
}

fn local_bindings(
    extracted: &Path,
    exe: &[u8],
    archive: &[u8],
    root: &str,
    models: &BTreeMap<u32, crate::mesh_mappings::ModelTarget>,
    actors: &mut Actors,
    indices: &[usize],
) -> Result<()> {
    let mut selected = BTreeMap::<String, (u32, String)>::new();
    for (&id, model) in models {
        let key = model.key()?;
        if (1..=9).contains(&id)
            || id >> 24 == 0x23
            || actors.models.iter().any(|binding| {
                matches!(binding, ModelBinding::Shared(name) if name == &key)
                    || matches!(binding,ModelBinding::Local(actor) if actor.model==key)
            })
        {
            selected.insert(model.name().to_owned(), (id, model.model().to_owned()));
        }
    }
    let npc_ids = selected
        .values()
        .map(|(id, _)| *id)
        .filter(|id| id >> 16 == 2)
        .collect::<Vec<_>>();
    let npc_bodies = field_npc_models::npc_native_bodies(extracted, &npc_ids)?;
    let field_bank = field_core::optional_section(archive, 7)?
        .map(field_npc_models::field_model_entries)
        .transpose()?
        .unwrap_or_default()
        .into_iter()
        .map(|(id, package)| (u32::from(id), package))
        .collect::<BTreeMap<_, _>>();
    let mut rigs = BTreeMap::new();
    for (name, (id, _owner)) in &selected {
        if name == "characters/colette/wings/equipped" {
            continue;
        }
        let (body, parts) = if (1..=9).contains(id) || id >> 24 == 0x23 {
            let character = if *id <= 9 {
                *id as u8
            } else {
                (*id & 0xff) as u8
            };
            let variant = if *id <= 9 {
                0
            } else {
                ((*id >> 8) & 0xff) as u8
            };
            (
                character_models::party_body(extracted, character, variant)?,
                vec![0, 1],
            )
        } else {
            let package = if let Some(package) = field_bank.get(id) {
                package.to_vec()
            } else if field_npc_models::service_source(*id).is_some() {
                field_npc_models::service_package(extracted, exe, *id)?
            } else if *id >> 16 == 0 {
                field_npc_models::standalone_package(extracted, exe, *id)?
            } else {
                resource(extracted, exe, *id)?
            };
            let bare = world_gpl::is_model(&package);
            let body = if *id >> 16 == 2 {
                npc_bodies
                    .get(id)
                    .with_context(|| format!("shared actor {id} has no native body"))?
                    .clone()
            } else if bare {
                package.clone()
            } else {
                field_core::optional_section(&package, 0)?
                    .with_context(|| format!("shared actor {id} has no native body"))?
                    .to_vec()
            };
            let parts = if !bare && field_core::optional_section(&package, 1)?.is_some() {
                vec![0, 1]
            } else {
                vec![0]
            };
            (body, parts)
        };
        let bindings = world_gpl::named_animation_bindings(&body)?;
        let raw = bindings
            .iter()
            .map(|(_, _, source)| source.clone())
            .collect::<Vec<_>>();
        let chains = crate::character_dynamics::chain_roots(&raw);
        rigs.insert(name.clone(), (bindings, parts, chains));
    }
    if selected.contains_key("characters/colette/wings/equipped") {
        let source = crate::character_attachments::wing_animation_bindings(extracted, exe)?;
        let targets = world_gpl::animation_target_bindings(source.clone());
        let bindings = source
            .into_iter()
            .zip(targets)
            .map(|((id, raw), (_, target))| (id, target, raw))
            .collect();
        rigs.insert(
            "characters/colette/wings/equipped".into(),
            (bindings, vec![0], Vec::new()),
        );
    }
    for &index in indices {
        let Some(motion) = field_core::optional_section(archive, 16 + index)? else {
            continue;
        };
        if dol::u32(motion, 0)? != 0x007b_7960 {
            continue;
        }
        let motion = world_motion::Decoded::read(motion)?;
        let animated = motion.indexed_animated_joints();
        let source_names = motion.indexed_track_names();
        let mut groups =
            BTreeMap::<(Vec<(String, String)>, Vec<String>, Vec<u16>), Vec<String>>::new();
        for (name, (bindings, parts, chains)) in &rigs {
            let mut map = bindings
                .iter()
                .filter_map(|(id, target, _)| Some((target.clone(), source_names.get(id)?.clone())))
                .collect::<Vec<_>>();
            if map.is_empty() {
                continue;
            }
            map.sort();
            let mut pose = chains
                .iter()
                .filter(|(raw, _)| {
                    bindings
                        .iter()
                        .any(|(id, _, source)| source == raw && animated.contains(id))
                })
                .map(|(_, name)| name.clone())
                .collect::<Vec<_>>();
            pose.sort();
            groups
                .entry((map, pose, parts.clone()))
                .or_default()
                .push(name.clone());
        }
        let target = actors
            .local_animations
            .entry(LOCAL_BASE + index as u32)
            .or_default();
        for ((joints, pose_chains, parts), mut names) in groups {
            names.sort();
            target.push(AnimationBinding {
                actors: names
                    .into_iter()
                    .map(|name| {
                        resonance_content::field::document::ModelKey::new(format!(
                            "models/field/{name}"
                        ))
                    })
                    .collect::<Result<_>>()?,
                parts,
                motion: format!("{root}/animations/local-motion-{index}.glb"),
                joints: joints
                    .into_iter()
                    .map(|(target, source)| (target, Some(source)))
                    .collect::<BTreeMap<_, _>>()
                    .into(),
                resource_slot: 12,
                pose_chains,
            });
        }
    }
    Ok(())
}

/// Convert one field's script IDs into its editable actor selections.
///
/// Shared models, mesh mappings/groups, and shared animation banks must be
/// cooked first. Ordinary fields with only shared actors need no special case.
/// Native field-owned actor packages are written before their selections.
pub fn cook(extracted: &Path, library: &Path, id: u32) -> Result<()> {
    let (exe, archive) = field_core::read(extracted, id)?;
    let resources = Resources::read(&archive, matches!(id, 544 | 545))?;
    cook_from_source(
        extracted,
        library,
        id,
        &exe,
        &archive,
        &resources,
        &Default::default(),
    )
}

pub(crate) fn cook_from_source(
    extracted: &Path,
    library: &Path,
    id: u32,
    exe: &[u8],
    archive: &[u8],
    resources: &Resources,
    mappings: &shared_animations::BankMappings,
) -> Result<()> {
    let models = mesh_mappings::mesh_mappings()?;
    let root = format!("fields/{}", field_core::field_name(id as usize));
    let mut actors = Actors::default();
    let mut native_models = BTreeMap::new();
    actors.dynamic_resources = matches!(id, 544 | 545);
    actors.local_resources.extend(
        resources
            .local_models
            .iter()
            .chain(resources.local_banks.keys())
            .copied(),
    );
    let mut selected_banks = resources.local_banks.clone();
    actors.models.push(ModelBinding::Group {
        group: "party".into(),
    });
    // Native field model entries are loaded before script-selected resources.
    if id != 184 {
        for resource_id in &resources.local_models {
            let key = models
                .0
                .get(resource_id)
                .with_context(|| format!("field {id} has unnamed model {resource_id}"))?
                .key()?;
            native_models.insert(*resource_id, key.clone());
            actors.models.push(ModelBinding::Local(Actor {
                model: key,
                hidden_geometry: None,
            }));
        }
    }
    for resource_id in resources.external() {
        if resource_id < FIRST_SHARED_FIELD_RESOURCE {
            let standalone: resonance_content::resources::NativeBindings<
                resonance_content::field::document::Model,
            > = crate::authoring::read_json(library, "bindings/standalone-models.jsonc")?;
            if let Ok(key) = standalone.target(resource_id) {
                native_models.insert(
                    resonance_content::field::STANDALONE_MODEL_RESOURCE_BASE | resource_id,
                    key.clone(),
                );
                actors.models.push(ModelBinding::Local(Actor {
                    model: key.clone(),
                    hidden_geometry: None,
                }));
                continue;
            }
        }
        let header = resources.header(extracted, exe, resource_id)?;
        if header == 0x007b_7960 {
            let name = animation_name(resource_id);
            selected_banks.insert(resource_id, name);
        } else if let Some(model) = models.0.get(&resource_id) {
            if let std::collections::btree_map::Entry::Vacant(e) = native_models.entry(resource_id)
            {
                e.insert(model.key()?);
                actors.models.push(ModelBinding::Local(Actor {
                    model: model.key()?,
                    hidden_geometry: None,
                }));
            }
        } else if header == 0x0020_af30 {
            // Script-selected TPL images belong to their visual owner,
            // not the actor catalogue (for example Iselia title art).
        } else {
            ensure!(
                id == 184,
                "field {id} uses unconverted script resource {resource_id}"
            );
        }
    }
    actors.animations.extend(selected_banks.values().cloned());
    let local_models = crate::field_local_models::local_models(id, archive)?;
    let has_local = !local_models.is_empty();
    for (_, original, actor) in &local_models {
        native_models.insert(*original, actor.model.clone());
        actors.models.push(ModelBinding::Local(actor.clone()));
    }
    let local_motion_indices: Vec<_> = crate::field_local_models::local_motion_sections(archive)?
        .into_iter()
        .map(|(index, _)| index)
        .collect();
    let bind_local_motion = has_local && !local_motion_indices.is_empty();
    // The field actor service loads Colette's independent wing attachment in
    // every field, regardless of whether the script explicitly requests it.
    let wings = models
        .0
        .get(&0x2200_0000)
        .context("missing maintained wing source")?
        .key()?;
    native_models.insert(0x2200_0000, wings.clone());
    actors.models.push(ModelBinding::Shared(wings));
    for &resource in &resources.services {
        let model = models
            .0
            .get(&resource)
            .with_context(|| format!("field service model {resource} has no mapping"))?;
        native_models.insert(resource, model.key()?);
        actors.models.push(ModelBinding::Shared(model.key()?));
    }
    actors.native_models = resonance_content::resources::NativeBindings::new(native_models)?;
    if id == 184 || bind_local_motion {
        let indices = if id == 184 {
            &[0usize, 1, 13][..]
        } else {
            &local_motion_indices
        };
        local_bindings(
            extracted,
            exe,
            archive,
            &root,
            &models.0,
            &mut actors,
            indices,
        )?;
    }
    if bind_local_motion {
        for index in &local_motion_indices {
            let path = format!("{root}/animations/local-motion-{index}.glb");
            ensure!(
                library.join(&path).is_file(),
                "field {id} actors require {path}"
            );
        }
    }
    for path in [
        "bindings/field-models.jsonc",
        "bindings/field-model-groups.jsonc",
        "bindings/field-model-joints.jsonc",
    ] {
        ensure!(
            crate::authoring::document_exists(library, path),
            "field {id} actors require {path}"
        );
    }
    for (&resource, target) in &models.0 {
        let key = target.key()?;
        if !((1..=9).contains(&resource)
            || resource >> 24 == 0x23
            || actors.models.iter().any(|binding| {
                matches!(binding, ModelBinding::Shared(name) if name == &key)
                    || matches!(binding, ModelBinding::Local(actor) if actor.model == key)
            }))
        {
            continue;
        }
        let path = target.key()?.entry_path();
        ensure!(
            library.join(&path).is_file(),
            "field {id} actors require {path}"
        );
    }
    if !selected_banks.is_empty() {
        for path in [ANIMATIONS, ANIMATION_BINDINGS] {
            ensure!(
                crate::authoring::document_exists(library, path),
                "field {id} actors require {path}"
            );
        }
        for &bank in selected_banks.keys() {
            let path = mappings.read(library)?.motion(bank)?;
            ensure!(
                library.join(&path).is_file(),
                "field {id} actors require {path}"
            );
        }
    }
    if has_local {
        crate::field_local_models::cook_local_models(
            extracted,
            library,
            id,
            (exe, archive),
            &selected_banks,
            mappings,
        )?;
    }
    // Only low IDs can collide with the independent standalone catalogue.
    actors
        .local_resources
        .retain(|id| *id < FIRST_SHARED_FIELD_RESOURCE);
    crate::output::json(&library.join(format!("{root}/actors.jsonc")), &actors)
}
