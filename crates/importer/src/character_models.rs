//! Party field models and their reusable editable motions.
use crate::mesh_mappings::{ModelAlias, ModelTarget};
use crate::output::clip;

use crate::{
    character_dynamics, dol, field_core,
    native_archive::{member, read_named},
    text, world_gpl, world_motion, world_texture,
};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    AppearanceTextures, AtlasChannel, ScenePart,
    field::{
        FIELD_SERVICE_MOTION_RESOURCE_BASE, ServiceMotion, ServiceMotionBinding, document::Model,
    },
};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
    sync::LazyLock,
};
use symphonia_constants::PartyCharacterId;

#[derive(Deserialize)]
pub(crate) struct Costume {
    pub name: String,
    body: Option<String>,
    battle: Option<String>,
}

impl Costume {
    fn body_name(&self) -> &str {
        self.body.as_deref().unwrap_or(&self.name)
    }
    pub(crate) fn battle_name(&self) -> &str {
        self.battle.as_deref().unwrap_or(&self.name)
    }
}

type Costumes = BTreeMap<u8, BTreeMap<u8, Costume>>;

pub(crate) fn costumes() -> Result<&'static Costumes> {
    static NAMES: LazyLock<serde_json::Result<Costumes>> =
        LazyLock::new(|| serde_json::from_str(include_str!("costume-names.json")));
    NAMES.as_ref().map_err(anyhow::Error::new)
}

pub(crate) fn costume(character: u8, variant: u8) -> Result<&'static Costume> {
    costumes()?
        .get(&character)
        .and_then(|rows| rows.get(&variant))
        .context("unnamed party costume")
}

pub(crate) fn dynamics(
    name: &str,
    mesh: &[u8],
    bindings: &[(u16, String)],
    bones: &[String],
) -> Result<resonance_content::secondary_motion::Definition> {
    let names = bindings
        .iter()
        .map(|(_, name)| name.clone())
        .collect::<Vec<_>>();
    character_dynamics::bind(name, &world_gpl::glb_json(mesh)?, &names, bones)
}

pub(crate) fn party_dynamics(
    character: u8,
    mesh: &[u8],
    bindings: &[(u16, String)],
    bones: &[String],
) -> Result<resonance_content::secondary_motion::Definition> {
    let tags = [
        "llo00", "col00", "gen00", "ref00", "shi00", "zel00", "pre00", "reg00", "kra00",
    ];
    let tag = character
        .checked_sub(1)
        .and_then(|i| tags.get(usize::from(i)))
        .context("unknown party model")?;
    dynamics(tag, mesh, bindings, bones)
}

pub(crate) fn party_body_name(character: u8, variant: u8) -> Result<&'static str> {
    Ok(costume(character, variant)?.body_name())
}

pub(crate) fn body_materials(part: &mut ScenePart, character: u8, variant: u8) {
    // These two outfits blend their untextured accent draws.
    if matches!((character, variant), (1, 2) | (7, 4)) {
        return;
    }
    world_gpl::opaque_untextured(part);
}

/// The native party body, used when a field animates that body as scenery.
pub(crate) fn party_package(extracted: &Path, character: u8, variant: u8) -> Result<Vec<u8>> {
    ensure!(
        (1..=9).contains(&character) && variant < 5,
        "party body outside native catalogue"
    );
    let exe = fs::read(extracted.join("disc1/sys/main.dol"))?;
    let pointer = dol::u32(
        dol::slice(
            &exe,
            0x801f_ace4 + u32::from(character - 1) * 20 + u32::from(variant) * 4,
            4,
        )?,
        0,
    )?;
    let filename = text::string(&exe, pointer)?;
    read_named(&extracted.join("disc1/files"), &filename)
}

pub(crate) fn party_body(extracted: &Path, character: u8, variant: u8) -> Result<Vec<u8>> {
    let package = party_package(extracted, character, variant)?;
    let body = member(&package, 0, 2)?.context("missing party body")?;
    Ok(body.to_vec())
}

/// Native joint IDs and source names for a party body.
pub(crate) fn party_joint_bindings(
    extracted: &Path,
    character: u8,
    variant: u8,
) -> Result<Vec<(u16, String)>> {
    world_gpl::animation_bindings(&party_body(extracted, character, variant)?)
}

fn field_model(character: u8, variant: u8) -> Result<ModelTarget> {
    let (variants, costume) = costumes()?
        .get(&character)
        .and_then(|variants| Some((variants, variants.get(&variant)?)))
        .context("native party costume has no declared field model")?;
    let base = crate::characters::source_key(u32::from(character))?;
    let body = costume.body_name();
    let model = if variant == 0 || body == "default" {
        base.to_string()
    } else {
        format!("{base}/{body}")
    };
    // The story selector still owns its named field model when it reuses another body.
    if variant == 3
        && (costume.body.is_some()
            || variants
                .range(..variant)
                .any(|(_, earlier)| earlier.body_name() == body))
    {
        Ok(ModelTarget::Alias(ModelAlias {
            name: format!("{base}/story"),
            model,
        }))
    } else {
        Ok(ModelTarget::Model(model))
    }
}

/// Party IDs and costume aliases for the shared mesh mapping document.
pub(crate) fn party_model_mappings() -> Result<BTreeMap<u32, ModelTarget>> {
    let mut mappings = BTreeMap::new();
    for (&character, variants) in costumes()? {
        for &variant in variants.keys() {
            let resource =
                resonance_content::appearance::costume_resource(u32::from(character), variant);
            mappings.insert(resource, field_model(character, variant)?);
        }
    }
    Ok(mappings)
}

pub(crate) fn source_key(
    character: u8,
    costume: u8,
) -> Result<resonance_content::field::document::ModelKey> {
    field_model(character, costume)?.key()
}

pub(crate) fn inline_name(exe: &[u8], address: u32, width: usize) -> Result<String> {
    let row = dol::slice(exe, address, width)?;
    let end = row
        .iter()
        .position(|&byte| byte == 0)
        .context("unterminated resource name")?;
    Ok(std::str::from_utf8(&row[..end])?.to_owned())
}

type TexturePaths = (Vec<String>, Vec<bool>, Vec<(u32, u32)>);

pub(crate) fn texture_paths(
    tpl: &[u8],
    base: &str,
    layer: &str,
    mut emit: Option<&mut dyn FnMut(String, Vec<u8>) -> Result<()>>,
) -> Result<TexturePaths> {
    let count = dol::u32(tpl, 4)? as usize;
    let mut paths = Vec::new();
    let mut alpha = Vec::new();
    let mut sizes = Vec::new();
    for index in 0..count {
        let levels = world_texture::tpl_pixels(tpl, index, 0, false, emit.is_some())?;
        let image = &levels[0];
        let path = format!("{base}/textures/{layer}-texture-{index}.ktx2");
        alpha.push(world_texture::has_alpha(&image.rgba));
        sizes.push((image.width, image.height));
        if let Some(emit) = emit.as_mut() {
            emit(path.clone(), resonance_asset_writer::gpu::encode(&levels)?)?;
        }
        paths.push(path);
    }
    Ok((paths, alpha, sizes))
}

pub(crate) fn appearance(model: &[u8], sizes: &[(u32, u32)]) -> Result<Option<AppearanceTextures>> {
    let mut slots = [None; 14];
    for (index, &value) in model
        .get(0x0c..0x19)
        .context("missing model selectors")?
        .iter()
        .enumerate()
    {
        slots[index + usize::from(index >= 3)] = value.checked_sub(1).map(usize::from);
    }
    ensure!(
        slots.iter().flatten().all(|&index| index < sizes.len()),
        "character selector exceeds texture palette"
    );
    let variant = slots[2].and_then(|index| {
        let (width, height) = sizes[index];
        let frames = match (width == 128, height) {
            (true, 256) | (false, 512) => 2,
            (true, 512) | (false, 1024) => 4,
            _ => return None,
        };
        Some(AtlasChannel {
            texture: index,
            frames,
        })
    });
    let appearance = AppearanceTextures {
        eyes: slots[0],
        mouth: slots[1],
        variant,
        costume: slots[4],
    };
    Ok((appearance.eyes.is_some()
        || appearance.mouth.is_some()
        || appearance.variant.is_some()
        || appearance.costume.is_some())
    .then_some(appearance))
}

fn motion_path(base: &str, slot: u16, service: bool) -> String {
    let name: String = match (slot, service) {
        (12, false) => "idle".into(),
        (36, false) => "walk".into(),
        (40, false) => "run".into(),
        (20, true) => "field-service-open-door".into(),
        (24, true) => "field-service-pull-door".into(),
        (32, true) => "field-service-hold-block".into(),
        (36, true) => "field-service-push-block".into(),
        (40, true) => "field-service-pull-block".into(),
        (52, true) => "field-service-cast-ring".into(),
        _ => format!("motion-{slot}"),
    };
    format!("{base}/animations/{name}.glb")
}

fn store_motion(
    base: &str,
    slot: u16,
    service: bool,
    encoded: Vec<u8>,
    files: &mut BTreeMap<String, Vec<u8>>,
    local: &mut Vec<(Vec<u8>, String)>,
) -> Result<String> {
    let signature = (!service).then(|| motion_signature(&encoded)).transpose()?;
    if let Some(signature) = &signature
        && let Some((_, path)) = local.iter().find(|(bytes, _)| bytes == signature)
    {
        return Ok(path.clone());
    }
    let path = motion_path(base, slot, service);
    ensure!(
        files.insert(path.clone(), encoded).is_none(),
        "duplicate party motion path {path}"
    );
    if let Some(signature) = signature {
        local.push((signature, path.clone()));
    }
    Ok(path)
}

/// Project the initial native pose through the same media naming as the model cook.
pub(crate) fn source_start_idle(root: &Path) -> Result<ServiceMotionBinding> {
    let exe = fs::read(root.join("disc1/sys/main.dol"))?;
    let base = source_key(1, 0)?;
    let body = party_body(root, 1, 0)?;
    let (paths, alpha, _) = texture_paths(
        world_texture::model_palette(&body)?,
        base.as_str(),
        "body",
        None,
    )?;
    let (glb, _) = world_gpl::static_model(&body, paths, alpha)?;
    let bindings = world_gpl::animation_bindings(&body)?;
    let name = inline_name(&exe, 0x8017_e4c0, 12)?;
    let motions = read_named(&root.join("disc1/files"), &name)?;
    let mut files = BTreeMap::new();
    let mut local = Vec::new();
    for source_slot in 2..31 {
        let Some(native) = member(&motions, source_slot, 31)? else {
            continue;
        };
        let slot = 4 + source_slot as u16 * 4;
        let expanded = world_motion::expand(native)?;
        let encoded = world_motion::encode_bound(&expanded, &glb, &bindings)?;
        let motion = store_motion(base.as_str(), slot, false, encoded, &mut files, &mut local)?;
        if slot == 116 {
            return Ok(ServiceMotionBinding { motion, slot });
        }
    }
    anyhow::bail!("native initial party pose is absent")
}

/// Compare authored curves without the costume's slightly different bind pose.
pub(crate) fn motion_signature(glb: &[u8]) -> Result<Vec<u8>> {
    let chunks = resonance_asset_writer::gltf::Glb::read(glb)?;
    let json: serde_json::Value = serde_json::from_slice(chunks.json)?;
    let nodes = json["nodes"].as_array().context("motion has no nodes")?;
    let channels = json["animations"][0]["channels"]
        .as_array()
        .context("motion has no channels")?;
    let targets = channels
        .iter()
        .map(|channel| -> Result<&str> {
            let index = channel["target"]["node"]
                .as_u64()
                .context("motion channel lacks node")? as usize;
            nodes
                .get(index)
                .and_then(|node| node["name"].as_str())
                .context("unnamed motion target")
        })
        .collect::<Result<Vec<_>>>()?;
    let mut signature = serde_json::to_vec(&serde_json::json!({
        "animations": json["animations"],
        "accessors": json["accessors"],
        "bufferViews": json["bufferViews"],
        "targets": targets,
    }))?;
    signature.extend_from_slice(chunks.binary()?);
    Ok(signature)
}

pub(crate) fn pose_chains(
    native: &[u8],
    bindings: &[(u16, String)],
    friendly: &[String],
    dynamics: &resonance_content::secondary_motion::Definition,
) -> Result<Vec<String>> {
    let count = usize::from(dol::u16(native, 12)?);
    let names = (|| -> Result<Vec<String>> {
        ensure!(
            dol::u32(native, 16)? != 0 && dol::u32(native, 20)? != 0,
            "motion has no name table"
        );
        let mut cursor = dol::u32(native, 20)? as usize;
        let mut names = Vec::with_capacity(count);
        for _ in 0..count {
            let tail = native
                .get(cursor..)
                .context("motion joint names exceed source")?;
            let end = tail
                .iter()
                .position(|&byte| byte == 0)
                .context("unterminated motion joint name")?;
            let (label, invalid) = encoding_rs::SHIFT_JIS.decode_without_bom_handling(&tail[..end]);
            ensure!(!invalid, "invalid native motion joint name");
            names.push(label.into_owned());
            cursor += end + 1;
        }
        Ok(names)
    })()
    .ok();
    // A malformed nominal table does not invalidate the track IDs.
    let use_names = names.as_ref().is_some_and(|names| {
        names
            .iter()
            .any(|name| bindings.iter().any(|(_, joint)| joint == name))
    });
    let animated = (0..count)
        .filter(|&track| dol::u16(native, 36 + track * 16 + 8).is_ok_and(|keys| keys > 2))
        .filter_map(|track| {
            if use_names {
                let name = names.as_ref()?.get(track)?;
                bindings.iter().position(|(_, joint)| joint == name)
            } else {
                let id = dol::u16(native, 36 + track * 16 + 10).ok()?;
                bindings.iter().position(|(binding, _)| *binding == id)
            }
        })
        .filter_map(|index| friendly.get(index).map(String::as_str))
        .collect::<BTreeSet<_>>();
    let mut selected = dynamics
        .chains
        .iter()
        .filter(|chain| {
            chain
                .joints
                .first()
                .is_some_and(|root| animated.contains(root.as_str()))
        })
        .map(|chain| chain.name.clone())
        .collect::<Vec<_>>();
    selected.sort();
    Ok(selected)
}

/// One native body owner writes its meshes, textures, motions and model metadata.
pub fn cook(root: &Path, library: &Path, selected: Option<u8>) -> Result<()> {
    let exe = fs::read(root.join("disc1/sys/main.dol"))?;
    let costumes = costumes()?;
    if let Some(id) = selected {
        ensure!((1..=9).contains(&id), "invalid party character {id}");
    }
    let ids = (1_u8..=9)
        .filter(|id| selected.is_none_or(|wanted| wanted == *id))
        .collect::<Vec<_>>();
    crate::parallel::for_each(&ids, |index, &id| {
        let mut files = BTreeMap::new();
        let name = PartyCharacterId::try_from(id)?
            .resource_name()
            .context("unnamed party character")?;
        eprintln!(
            "  [{}/{} jobs] Character models: {name}",
            index + 1,
            ids.len()
        );
        let motions_name = inline_name(&exe, 0x8017_e4c0 + u32::from(id - 1) * 12, 12)?;
        let service_name = inline_name(&exe, 0x8017_a33c + u32::from(id - 1) * 16, 16)?;
        let motions = read_named(&root.join("disc1/files"), &motions_name)?;
        let services = read_named(&root.join("disc1/files"), &service_name)?;
        let mut seen_bodies = BTreeSet::new();
        for variant in 0..5_u8 {
            let Some(costume) = costumes.get(&id).and_then(|row| row.get(&variant)) else {
                continue;
            };
            let pointer = dol::u32(
                dol::slice(
                    &exe,
                    0x801f_ace4 + u32::from(id - 1) * 20 + u32::from(variant) * 4,
                    4,
                )?,
                0,
            )?;
            let filename = text::string(&exe, pointer)?;
            if !seen_bodies.insert(filename.clone()) {
                continue;
            }
            ensure!(
                costume.body.is_none(),
                "distinct costume aliases another body"
            );
            let package = read_named(&root.join("disc1/files"), &filename)?;
            let body = member(&package, 0, 2)?.context("missing character body")?;
            let outline = member(&package, 1, 2)?.context("missing character outline")?;
            let base = if variant == 0 {
                format!("models/field/characters/{name}")
            } else {
                format!("models/field/characters/{name}/{}", costume.name)
            };
            let (body_paths, body_alpha, sizes) = texture_paths(
                world_texture::model_palette(body)?,
                &base,
                "body",
                Some(&mut |path, bytes| {
                    files.insert(path, bytes);
                    Ok(())
                }),
            )?;
            let (body_glb, mut body_part) =
                world_gpl::static_model(body, body_paths.clone(), body_alpha.clone())?;
            body_part.mesh = format!("{base}/meshes/body.glb");
            files.insert(body_part.mesh.clone(), body_glb.clone());
            body_materials(&mut body_part, id, variant);
            body_part.appearance = appearance(body, &sizes)?;
            body_part.prepare_bones(&body_glb)?;
            let bindings = world_gpl::animation_bindings(body)?;
            let dynamics = party_dynamics(id, &body_glb, &bindings, &body_part.bone_names)?;
            body_part.secondary_motion = dynamics.clone();

            let (normalized_outline, own_outline) = world_gpl::layered_model(body, outline)?;
            let (outline_paths, outline_alpha, _) = if own_outline {
                texture_paths(
                    world_texture::model_palette(&normalized_outline)?,
                    &base,
                    "outline",
                    Some(&mut |path, bytes| {
                        files.insert(path, bytes);
                        Ok(())
                    }),
                )?
            } else {
                (body_paths, body_alpha, sizes)
            };
            let (outline_glb, mut outline_part) =
                world_gpl::static_model(&normalized_outline, outline_paths, outline_alpha)?;
            outline_part.mesh = format!("{base}/meshes/outline.glb");
            files.insert(outline_part.mesh.clone(), outline_glb);
            outline_part.resource = 1;
            outline_part.secondary_motion = dynamics.clone();
            world_gpl::outline(&mut outline_part, 65536);

            let mut requests = Vec::new();
            for source_slot in 2..31 {
                if let Some(bytes) = member(&motions, source_slot, 31)? {
                    requests.push((4 + source_slot as u16 * 4, None, None, bytes));
                }
            }
            for motion in ServiceMotion::ALL {
                let slot = motion as u16;
                let source_slot = usize::from((slot - 4) / 4);
                if let Some(bytes) = field_core::optional_section(&services, source_slot)? {
                    requests.push((
                        slot,
                        Some(FIELD_SERVICE_MOTION_RESOURCE_BASE + u32::from(id)),
                        Some(motion),
                        bytes,
                    ));
                }
            }
            let mut service_motions = BTreeMap::new();
            let mut used_slots = BTreeSet::new();
            let mut local_motions: Vec<(Vec<u8>, String)> = Vec::new();
            for (slot, bank, service, native) in requests {
                ensure!(
                    used_slots.insert((slot, bank)),
                    "duplicate party motion request"
                );
                let expanded = world_motion::expand(native)?;
                let encoded = world_motion::encode_bound(&expanded, &body_glb, &bindings)
                    .with_context(|| {
                        format!("convert {name} costume {} motion {slot}", costume.name)
                    })?;
                let selected_chains =
                    pose_chains(&expanded, &bindings, &body_part.bone_names, &dynamics)?;
                let path = store_motion(
                    &base,
                    slot,
                    service.is_some(),
                    encoded,
                    &mut files,
                    &mut local_motions,
                )?;
                if let Some(role) = service {
                    service_motions.insert(
                        role,
                        ServiceMotionBinding {
                            motion: path.clone(),
                            slot,
                        },
                    );
                }
                let mut binding = clip(path, slot, bank);
                binding.pose_chains = selected_chains;
                body_part.clips.push(binding.clone());
                outline_part.clips.push(binding);
            }
            let hidden_geometry = body_part
                .bone_names
                .iter()
                .filter(|joint| joint.starts_with("kk"))
                .cloned()
                .collect();
            let document = Model {
                character: Some(resonance_content::characters::Key::new(format!(
                    "characters/{name}"
                ))?),
                native_resource: Some(resonance_content::appearance::costume_resource(
                    u32::from(id),
                    variant,
                )),
                service_motions,
                parts: vec![body_part, outline_part],
                collision: None,
                hidden_geometry,
            };
            files.insert(
                format!("{base}/model.jsonc"),
                resonance_asset_writer::json::encode(&document)?,
            );
        }
        crate::output::write_files(library, files)
    })
}
