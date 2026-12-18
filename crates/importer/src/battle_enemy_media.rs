//! Enemy models from native battle packages, sharing identical motion files.
use crate::output::{self, clip};
use crate::{
    battle_equipment, character_dynamics, dol, enemy_package::EnemyPackages, world_gpl,
    world_motion, world_texture,
};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    CullFace, ScenePart, TextureAnimation,
    animation::{Motion, Skeleton},
    battle_model::document::{Model, enemy::Variant},
    model_behavior::ModelBehaviorBinding,
    model_preview::{ModelPreview, PreviewPart},
    secondary_motion::{
        ChainDefinition, Definition as SecondaryMotion, Parameter, PlaneDefinition,
    },
};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
use symphonia_constants::MonsterId;

#[derive(Deserialize)]
struct PreviewSelector {
    #[serde(default)]
    monsters: Vec<MonsterId>,
}

#[derive(Deserialize)]
struct PreviewRule {
    select: PreviewSelector,
    module: String,
    function: String,
}

fn preview_behavior(id: MonsterId) -> Result<Option<ModelBehaviorBinding>> {
    let rules: Vec<PreviewRule> =
        serde_json::from_str(include_str!("../../../scripts/preview/bindings.json"))?;
    let mut selected = rules
        .into_iter()
        .filter(|rule| rule.select.monsters.contains(&id));
    let behavior = selected.next().map(|rule| ModelBehaviorBinding {
        module: rule.module,
        function: rule.function,
    });
    ensure!(
        selected.next().is_none(),
        "duplicate enemy preview behavior"
    );
    Ok(behavior)
}

pub(crate) fn member(package: &[u8], field: usize) -> Result<Option<&[u8]>> {
    let start = dol::u32(package, field)? as usize;
    if start == 0 {
        return Ok(None);
    }
    ensure!(
        start >= 0x1e8 && start < package.len(),
        "invalid enemy member"
    );
    let mut end = package.len();
    for at in (0x18..0x1e8).step_by(4) {
        let other = dol::u32(package, at)? as usize;
        if other > start && other < end {
            end = other;
        }
    }
    Ok(Some(&package[start..end]))
}

fn enemy_blend(scene: &mut ScenePart, alpha: &[bool]) {
    for material in &mut scene.materials {
        material.blend |= material
            .color
            .as_ref()
            .is_some_and(|binding| alpha.get(binding.texture).copied().unwrap_or(false))
            || material.multiply.is_some();
    }
}

fn animate_body(parts: &mut [PreviewPart], metadata: &[u8]) -> Result<()> {
    let settings = metadata
        .get(0xfa..0x102)
        .context("missing enemy texture animation settings")?;
    let mut animations = Vec::new();
    for channel in 0..2 {
        let texture = usize::from(settings[2 + channel]);
        let amount = i32::from(settings[4 + channel] as i8);
        let rate = i32::from(settings[6 + channel] as i8);
        let (delay_ticks, offsets) = match settings[channel] {
            0 => continue,
            1 => {
                ensure!(amount > 0 && rate >= 0, "invalid enemy texture atlas");
                let interval = rate as usize + 1;
                let frames = amount as usize;
                (
                    1,
                    (0..frames * interval)
                        .map(|tick| [0., (tick / interval) as f32 / frames as f32])
                        .collect(),
                )
            }
            2 => {
                let mut phase = [0i32; 2];
                let mut offsets = Vec::new();
                loop {
                    offsets.push(phase.map(|value| value as f32 / 1000.));
                    phase[0] = (phase[0] + amount).rem_euclid(1000);
                    phase[1] = (phase[1] + rate).rem_euclid(1000);
                    if phase == [0; 2] {
                        break;
                    }
                }
                (0, offsets)
            }
            mode => anyhow::bail!("unsupported enemy texture animation mode {mode}"),
        };
        animations.push(TextureAnimation {
            texture,
            interpolation: if settings[channel] == 2 {
                resonance_content::TextureInterpolation::Scroll
            } else {
                resonance_content::TextureInterpolation::Step
            },
            delay_ticks,
            loop_start: 0,
            offsets,
        });
    }
    for part in parts {
        part.scene.texture_animations = animations
            .iter()
            .filter(|animation| {
                part.scene.materials.iter().any(|material| {
                    [&material.color, &material.multiply]
                        .into_iter()
                        .flatten()
                        .any(|binding| binding.texture == animation.texture)
                })
            })
            .cloned()
            .collect();
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChainTuning {
    models: Vec<String>,
    chains: Vec<String>,
    attraction: f32,
    gravity: f32,
    damping: f32,
    #[serde(default)]
    taper: bool,
    #[serde(default)]
    weighted_root: bool,
    #[serde(default)]
    lock_y: bool,
    collision_plane: Option<PlaneDefinition>,
}

fn tune_chains(model: &str, chains: &mut [ChainDefinition]) -> Result<()> {
    let rules: Vec<ChainTuning> =
        serde_json::from_str(include_str!("enemy-secondary-tuning.json"))?;
    let mut tuned = BTreeSet::new();
    for rule in rules
        .into_iter()
        .filter(|rule| rule.models.iter().any(|name| name == model))
    {
        for name in &rule.chains {
            let chain = chains
                .iter_mut()
                .find(|chain| &chain.name == name)
                .with_context(|| format!("missing authored enemy chain {model}/{name}"))?;
            ensure!(tuned.insert(name.clone()), "duplicate enemy chain tuning");
            let mut gravity = rule.gravity;
            let mut damping = rule.damping;
            if rule.weighted_root {
                gravity *= 1.66;
                damping *= 1.66;
            }
            let mut gravities = Vec::new();
            let mut dampings = Vec::new();
            for _ in &chain.joints {
                gravities.push(gravity);
                dampings.push(damping);
                if rule.taper {
                    gravity /= 1.2;
                    damping /= 1.2;
                }
            }
            chain.attraction = rule.attraction;
            chain.gravity = if rule.taper {
                Parameter::PerJoint(gravities)
            } else {
                Parameter::Uniform(gravities[0])
            };
            chain.damping = if rule.taper {
                Parameter::PerJoint(dampings)
            } else {
                Parameter::Uniform(dampings[0])
            };
            chain.lock_rotation_y = rule.lock_y;
            chain.collision_plane = rule.collision_plane.clone();
        }
    }
    Ok(())
}

fn posed_chains(
    motion: &[u8],
    bindings: &[(u16, String, String)],
    dynamics: &SecondaryMotion,
) -> Result<Vec<String>> {
    // The native name table is optional and sometimes malformed; the motion
    // encoder itself falls back to binding IDs in that case.
    let names = world_motion::shared_track_names(motion, bindings).unwrap_or_else(|_| {
        bindings
            .iter()
            .map(|(id, name, _)| (*id, name.clone()))
            .collect()
    });
    let count = usize::from(dol::u16(motion, 12)?);
    let mut posed = BTreeSet::new();
    for index in 0..count {
        let at = 36 + index * 16;
        if dol::u16(motion, at + 8)? > 2
            && let Some(name) = names.get(&dol::u16(motion, at + 10)?)
        {
            posed.insert(name.as_str());
        }
    }
    let mut selected = dynamics
        .chains
        .iter()
        .filter(|chain| {
            chain
                .joints
                .first()
                .is_some_and(|joint| posed.contains(joint.as_str()))
        })
        .map(|chain| chain.name.clone())
        .collect::<Vec<_>>();
    selected.sort();
    Ok(selected)
}

fn secondary_chains(
    glb: &[u8],
    bindings: &[(u16, String, String)],
    model: &str,
) -> Result<SecondaryMotion> {
    let skeleton = Skeleton::from_glb(glb)?;
    ensure!(
        skeleton.bones.len() == bindings.len(),
        "enemy bone binding count differs"
    );
    let mut children = vec![Vec::new(); skeleton.bones.len()];
    for (index, bone) in skeleton.bones.iter().enumerate() {
        if let Some(parent) = bone.parent {
            children[usize::from(parent)].push(index);
        }
    }
    let mut used = BTreeSet::new();
    let mut chains = Vec::new();
    for (root, (_, _, source)) in bindings.iter().enumerate() {
        if !source.starts_with("AB_ROOT") {
            continue;
        }
        let chain = character_dynamics::read_chain(root, source, |node| {
            let next = match children[node].as_slice() {
                [] => None,
                [next] => Some(*next),
                _ => anyhow::bail!("enemy secondary chain branches"),
            };
            Ok((&bindings[node].2, next))
        })?;
        let parameter = |values: Vec<f32>| {
            if values.iter().all(|value| *value == values[0]) {
                Parameter::Uniform(values[0])
            } else {
                Parameter::PerJoint(values)
            }
        };
        chains.push(ChainDefinition {
            name: character_dynamics::chain_name(source, &mut used),
            joints: chain
                .joints
                .iter()
                .map(|joint| skeleton.bones[usize::from(joint.node)].name.clone())
                .collect(),
            gravity: parameter(chain.joints.iter().map(|joint| joint.gravity).collect()),
            damping: parameter(chain.joints.iter().map(|joint| joint.damping).collect()),
            attraction: chain.attraction,
            pose_attraction: 0.2,
            preserve_rotation: chain.preserve_rotation,
            lock_rotation_x: false,
            lock_rotation_y: false,
            collision_plane: None,
        });
    }
    if !chains.is_empty() {
        tune_chains(model, &mut chains)?;
    }
    let definition = SecondaryMotion { chains };
    definition.prepare(
        &skeleton
            .bones
            .iter()
            .map(|bone| bone.name.clone())
            .collect::<Vec<_>>(),
    )?;
    Ok(definition)
}

fn nested_section(package: &[u8], index: usize) -> Result<Option<&[u8]>> {
    let count = dol::u32(package, 0)? as usize;
    ensure!(
        (5..=6).contains(&count),
        "unsupported carried model package"
    );
    let section = crate::native_archive::member(package, index, count)?;
    ensure!(
        section.is_none_or(|bytes| !bytes.is_empty()),
        "invalid carried model section"
    );
    Ok(section)
}

pub(crate) fn attachment_metadata(package: &[u8], slot: u8) -> Result<&[u8]> {
    let carried = member(package, 0x160 + usize::from(slot) * 4)?
        .context("enemy attachment package is missing")?;
    nested_section(carried, 0)?
        .filter(|data| data.len() >= 0x1c)
        .context("enemy attachment metadata is missing")
}

fn carried_pose_clips(
    package: &[u8],
    attachments: usize,
) -> Result<BTreeMap<usize, BTreeSet<u16>>> {
    let start = usize::from(dol::u16(package, 14)?);
    let end = usize::from(dol::u16(package, 16)?);
    let commands = package
        .get(start..end)
        .context("enemy carried pose commands exceed package")?;
    let mut clips = BTreeMap::<usize, BTreeSet<u16>>::new();
    for at in (0..commands.len().saturating_sub(15)).step_by(2) {
        if dol::u16(commands, at + 2)? != 25 {
            continue;
        }
        let slot = usize::from(dol::u16(commands, at + 4)?);
        let clip = dol::u16(commands, at + 6)?;
        let rate = f32::from_bits(dol::u32(commands, at + 8)?);
        let repeat = dol::u32(commands, at + 12)?;
        let field = 0x20 + usize::from(clip) * 4;
        if slot < attachments
            && field < 0x160
            && dol::u32(package, field)? != 0
            && rate.is_finite()
            && rate > 0.
            && repeat <= 1
        {
            clips.entry(slot).or_default().insert(clip);
        }
    }
    Ok(clips)
}

/// Carried parts and outlines share textures already emitted by this monster.
fn shared_model_textures(
    model: &[u8],
    base: &str,
    layer: &str,
    files: &mut BTreeMap<String, Vec<u8>>,
) -> Result<(Vec<String>, Vec<bool>)> {
    let tpl = world_texture::model_palette(model)?;
    let directory = format!("{base}/textures/");
    (0..dol::u32(tpl, 4)? as usize)
        .map(|index| {
            let (texture, alpha) = world_texture::tpl_texture(tpl, index)?;
            let path = if let Some((path, _)) = files
                .iter()
                .find(|(path, old)| path.starts_with(&directory) && **old == texture)
            {
                path.clone()
            } else {
                let path = format!("{directory}{layer}-texture-{index}.ktx2");
                files.insert(path.clone(), texture);
                path
            };
            Ok((path, alpha))
        })
        .collect()
}

#[derive(Clone, Copy)]
struct AttachmentSource<'a> {
    package: &'a [u8],
    metadata: &'a [u8],
    body: &'a [u8],
    name: &'a str,
    base: &'a str,
    bones: &'a [String],
}

fn carried_attachment(
    AttachmentSource {
        package,
        metadata,
        body,
        name,
        base,
        bones,
    }: AttachmentSource<'_>,
    files: &mut BTreeMap<String, Vec<u8>>,
    motions: &mut BTreeMap<Vec<u8>, String>,
    slot: usize,
    resource: u16,
    additional: bool,
    pose_clips: Option<&BTreeSet<u16>>,
) -> Result<PreviewPart> {
    let carried = member(package, 0x160 + slot * 4)?.context("enemy carried model is missing")?;
    ensure!(
        nested_section(carried, 0)?.is_some()
            && nested_section(carried, 2)?.is_none()
            && nested_section(carried, 4)?.is_none(),
        "enemy has layered carried model"
    );
    let model = nested_section(carried, if additional { 5 } else { 1 })?
        .context("enemy carried geometry is missing")?;
    let (source, _) = world_gpl::layered_model(body, model)?;
    let (paths, alpha) = shared_model_textures(&source, base, &format!("part-{resource}"), files)?;
    let (glb, mut scene) = world_gpl::static_model(&source, paths, alpha.clone())?;
    enemy_blend(&mut scene, &alpha);
    if scene.materials.is_empty() {
        scene.textures.clear();
    }
    scene.mesh = if let Some((path, _)) = files
        .iter()
        .find(|(path, old)| path.starts_with(&format!("{base}/meshes/part-")) && **old == glb)
    {
        path.clone()
    } else {
        let path = format!("{base}/meshes/part-{resource}.glb");
        files.insert(path.clone(), glb.clone());
        path
    };
    if !additional && let Some(motion) = nested_section(carried, 3)? {
        let native = world_gpl::animation_bindings(&source)?;
        let encoded = world_motion::encode_bound(motion, &glb, &native)
            .with_context(|| format!("enemy {name} carried motion {slot}"))?;
        ensure!(
            !Motion::decode(&encoded)?.tracks.is_empty(),
            "enemy carried motion has no bound tracks"
        );
        let path = output::shared_path(motions, encoded, |encoded| {
            let path = format!("battle/enemies/{name}/attachment-{slot}-layer-0-animation-0.glb");
            ensure!(
                files.insert(path.clone(), encoded.clone()).is_none(),
                "duplicate carried motion"
            );
            Ok(path)
        })?;
        scene.clips.push(clip(path, 0, None));
    }
    if !additional && let Some(pose_clips) = pose_clips {
        let bindings = world_gpl::animation_bindings(&source)?;
        for &slot_id in pose_clips {
            let motion = member(package, 0x20 + usize::from(slot_id) * 4)?
                .context("enemy carried pose has no native motion")?;
            ensure!(
                dol::u32(motion, 0)? == 0x007b_7960,
                "invalid carried pose motion"
            );
            let encoded = world_motion::encode_bound(motion, &glb, &bindings)
                .with_context(|| format!("enemy {name} carried pose {slot_id}"))?;
            ensure!(
                !Motion::decode(&encoded)?.tracks.is_empty(),
                "enemy carried pose has no bound tracks"
            );
            let path =
                format!("battle/enemies/{name}/attachment-{slot}-layer-0-animation-{slot_id}.glb");
            ensure!(
                files.insert(path.clone(), encoded).is_none(),
                "duplicate carried pose"
            );
            scene.clips.push(clip(path, slot_id, None));
        }
    }
    scene.resource = resource;
    let additive = additional || metadata[0x124 + slot * 24] & 0x10 != 0;
    for material in &mut scene.materials {
        material.draw_order += u32::from(resource) * resonance_content::field::MODEL_DRAW_SPAN;
        if additive {
            material.cull = CullFace::None;
            material.blend = true;
            material.depth_write = false;
        }
    }
    let bone = bones
        .iter()
        .find(|bone| bone.starts_with(&format!("kk0{slot}")))
        .with_context(|| format!("enemy carried model has no kk0{slot} attachment joint"))?;
    Ok(PreviewPart {
        scene,
        animation: None,
        attached_to: Some(bone.clone()),
        additive,
        uv_offsets: Vec::new(),
    })
}

type VariantModels = (BTreeMap<u8, Variant>, BTreeMap<String, Vec<u8>>);

fn variant_models(package: &[u8], id: u8, name: &str) -> Result<VariantModels> {
    let profile = package
        .get(usize::from(dol::u16(package, 4)?)..)
        .context("enemy profile exceeds package")?;
    let equipped = usize::from(
        *profile
            .get(0x1e4)
            .context("missing enemy attachment count")?,
    );
    ensure!(equipped <= 8, "enemy has more than eight carried models");
    let slots = (equipped..8)
        .filter(|slot| dol::u32(package, 0x160 + slot * 4).is_ok_and(|offset| offset != 0))
        .collect::<Vec<_>>();
    if slots.is_empty() {
        return Ok((BTreeMap::new(), BTreeMap::new()));
    }
    ensure!(equipped != 0, "weapon variant has no equipped attachment");
    let body = member(package, 0x18)?.context("enemy body is missing")?;
    let mut variants = BTreeMap::new();
    let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for slot in slots {
        let carried = member(package, 0x160 + slot * 4)?.context("weapon variant is missing")?;
        ensure!(
            nested_section(carried, 2)?.is_none() && nested_section(carried, 4)?.is_none(),
            "layered weapon variant needs a decoder"
        );
        let settings =
            nested_section(carried, 0)?.context("weapon variant settings are missing")?;
        let model = nested_section(carried, 1)?.context("weapon variant geometry is missing")?;
        let (source, _) = world_gpl::layered_model(body, model)?;
        let stem = format!("battle/enemies/{name}/weapon-variant-{slot}-layer-0");
        let tpl = world_texture::model_palette(&source)?;
        let mut images = Vec::new();
        let mut alpha = Vec::new();
        for index in 0..dol::u32(tpl, 4)? as usize {
            let (texture, transparent) = world_texture::tpl_texture(tpl, index)?;
            images.push(texture);
            alpha.push(transparent);
        }
        let provisional = (0..images.len())
            .map(|index| format!("{stem}-texture-{index}.ktx2"))
            .collect();
        let (glb, mut scene) = world_gpl::static_model(&source, provisional, alpha.clone())?;
        enemy_blend(&mut scene, &alpha);
        scene.mesh = format!("{stem}.glb");
        ensure!(
            files.insert(scene.mesh.clone(), glb.clone()).is_none(),
            "duplicate variant mesh"
        );
        scene.textures = Vec::new();
        for (index, texture) in images.into_iter().enumerate() {
            let path = if let Some((path, _)) = files
                .iter()
                .find(|(path, bytes)| path.ends_with(".ktx2") && **bytes == texture)
            {
                path.clone()
            } else {
                let path = format!("{stem}-texture-{index}.ktx2");
                ensure!(
                    files.insert(path.clone(), texture).is_none(),
                    "duplicate variant texture"
                );
                path
            };
            scene.textures.push(path);
        }
        let trail = crate::battle_trails::assign(
            (crate::battle_trails::Family::Enemy, id.into()),
            slot as u8,
            battle_equipment::trail(&glb, settings)?,
        )?;
        ensure!(trail.is_some(), "weapon variant has no trail endpoints");
        let animation = battle_equipment::texture_animation(settings)?;
        let mut selected = None;
        if let Some(motion) = nested_section(carried, 3)? {
            let native = world_gpl::animation_bindings(&source)?;
            let encoded = world_motion::encode_bound(motion, &glb, &native)?;
            ensure!(
                !Motion::decode(&encoded)?.tracks.is_empty(),
                "weapon variant motion has no bound tracks"
            );
            let path = format!("{stem}-animation-0.glb");
            ensure!(
                files.insert(path.clone(), encoded).is_none(),
                "duplicate variant motion"
            );
            scene.clips.push(clip(path, 0, None));
            scene.autoplay = true;
            selected = Some(0);
        }
        let part = PreviewPart {
            scene,
            animation: selected,
            attached_to: None,
            additive: profile[0x124] & 0x10 != 0,
            uv_offsets: Vec::new(),
        };
        let model = Model {
            attachment_nodes: BTreeMap::new(),
            independent_layers: BTreeSet::new(),
            layers: vec![part],
        };
        ensure!(
            variants
                .insert(
                    slot as u8,
                    Variant {
                        model,
                        trail,
                        animation
                    }
                )
                .is_none(),
            "duplicate weapon variant"
        );
    }
    Ok((variants, files))
}

/// Final alternate weapon artwork, sharing its native decoder with the media cook.
pub(crate) fn variant_artwork(
    package: &[u8],
    id: u8,
    library: &Path,
    name: &str,
) -> Result<BTreeMap<u8, Variant>> {
    let (variants, files) = variant_models(package, id, name)?;
    ensure!(
        files.keys().all(|path| library.join(path).exists()),
        "weapon variant media is missing"
    );
    Ok(variants)
}

fn convert(
    package: &[u8],
    id: u8,
    motions: &mut BTreeMap<Vec<u8>, String>,
) -> Result<BTreeMap<String, Vec<u8>>> {
    let monster = MonsterId::try_from(id)?;
    let name = monster.resource_name().context("enemy has no name")?;
    ensure!(package.starts_with(b"em8\0"), "invalid enemy package");
    let body = member(package, 0x18)?.context("enemy body is missing")?;
    let outline = member(package, 0x1c)?;
    let metadata = package
        .get(usize::from(dol::u16(package, 4)?)..)
        .context("enemy metadata exceeds package")?;
    ensure!(metadata.len() >= 0x1e8, "truncated enemy metadata");
    let attachments = usize::from(metadata[0x1e4]);
    let secondary_flags = dol::u16(metadata, 0xb4)? & 0x8400;
    ensure!(attachments <= 8, "enemy has more than eight carried models");
    let base = format!("meshes/monsters/{name}");
    let mut files = BTreeMap::new();
    let mut paths = Vec::new();
    let mut alpha = Vec::new();
    let tpl = world_texture::model_palette(body)?;
    for index in 0..dol::u32(tpl, 4)? as usize {
        let path = format!("{base}/textures/body-texture-{index}.ktx2");
        let (texture, transparent) = world_texture::tpl_texture(tpl, index)?;
        files.insert(path.clone(), texture);
        paths.push(path);
        alpha.push(transparent);
    }
    let (glb, mut body_part) = world_gpl::static_model(body, paths.clone(), alpha.clone())?;
    let bindings = world_gpl::named_animation_bindings(body)?;
    body_part.secondary_motion = secondary_chains(&glb, &bindings, name)?;
    enemy_blend(&mut body_part, &alpha);
    body_part.mesh = format!("{base}/meshes/body.glb");
    files.insert(body_part.mesh.clone(), glb.clone());
    let mut meshes = vec![glb];
    let mut motion_bindings = vec![bindings];
    let mut parts = vec![PreviewPart {
        scene: body_part,
        animation: None,
        attached_to: None,
        additive: false,
        uv_offsets: Vec::new(),
    }];
    if let Some(outline) = outline {
        let (outline, owned_palette) = world_gpl::layered_model(body, outline)?;
        let (outline_paths, outline_alpha) = if owned_palette {
            shared_model_textures(&outline, &base, "outline", &mut files)?
        } else {
            (paths, alpha)
        };
        let (glb, mut outline_part) =
            world_gpl::static_model(&outline, outline_paths, outline_alpha.clone())?;
        let bindings = world_gpl::named_animation_bindings(&outline)?;
        outline_part.secondary_motion = secondary_chains(&glb, &bindings, name)?;
        enemy_blend(&mut outline_part, &outline_alpha);
        outline_part.mesh = format!("{base}/meshes/outline.glb");
        outline_part.resource = 1;
        world_gpl::outline(&mut outline_part, 65536);
        files.insert(outline_part.mesh.clone(), glb.clone());
        meshes.push(glb);
        motion_bindings.push(bindings);
        parts.push(PreviewPart {
            scene: outline_part,
            animation: None,
            attached_to: None,
            additive: false,
            uv_offsets: Vec::new(),
        });
    }
    if secondary_flags != 0 {
        let secondary = member(package, 0x180)?.context("enemy secondary body is missing")?;
        let (source, _) = world_gpl::layered_model(body, secondary)?;
        let tpl = world_texture::model_palette(&source)?;
        let mut textures = Vec::new();
        let mut alpha = Vec::new();
        for index in 0..dol::u32(tpl, 4)? as usize {
            let (texture, transparent) = world_texture::tpl_texture(tpl, index)?;
            let path = format!("{base}/textures/part-2-texture-{index}.ktx2");
            ensure!(
                files.insert(path.clone(), texture).is_none(),
                "duplicate secondary texture"
            );
            textures.push(path);
            alpha.push(transparent);
        }
        let anchor = if secondary_flags & 0x8000 != 0 {
            Some(
                parts[0]
                    .scene
                    .bone_names
                    .iter()
                    .find(|name| name.starts_with("pa00"))
                    .context("enemy secondary body has no pa00 anchor")?
                    .clone(),
            )
        } else {
            None
        };
        for (index, model) in [
            (false, Some(source.as_ref())),
            (true, member(package, 0x198)?),
        ] {
            let Some(model) = model else { continue };
            let model = if index {
                std::borrow::Cow::Owned(world_gpl::with_primary_palette(&source, model)?)
            } else {
                std::borrow::Cow::Borrowed(source.as_ref())
            };
            let (glb, mut scene) =
                world_gpl::static_model(&model, textures.clone(), alpha.clone())?;
            enemy_blend(&mut scene, &alpha);
            let resource = u16::try_from(parts.len())?;
            scene.resource = resource;
            scene.mesh = format!("{base}/meshes/part-{resource}.glb");
            for material in &mut scene.materials {
                material.draw_order +=
                    u32::from(resource) * resonance_content::field::MODEL_DRAW_SPAN;
            }
            if index {
                world_gpl::outline(&mut scene, 0);
            }
            files.insert(scene.mesh.clone(), glb.clone());
            motion_bindings.push(world_gpl::named_animation_bindings(&model)?);
            meshes.push(glb);
            parts.push(PreviewPart {
                scene,
                animation: None,
                attached_to: anchor.clone(),
                additive: false,
                uv_offsets: Vec::new(),
            });
        }
    }
    animate_body(&mut parts, metadata)?;
    let count = (dol::u32(package, 0x14)? as usize).max(31);
    ensure!(
        count <= (0x160 - 0x20) / 4,
        "enemy motion count exceeds table"
    );
    for slot in 0..count {
        let field = 0x20 + slot * 4;
        if dol::u32(package, field)? == 0 {
            continue;
        }
        let motion = member(package, field)?.context("missing enemy motion")?;
        ensure!(dol::u32(motion, 0)? == 0x007b_7960, "invalid enemy motion");
        for (index, part) in parts.iter_mut().enumerate() {
            if index >= 2 && slot < usize::from(metadata[0xbd]) {
                continue;
            }
            // Equal track counts do not imply equal joint order. Native names
            // take precedence over IDs, just as they do for partial motions.
            let native = motion_bindings[index]
                .iter()
                .map(|(id, _, raw)| (*id, raw.clone()))
                .collect::<Vec<_>>();
            let encoded = world_motion::encode_bound(motion, &meshes[index], &native)
                .with_context(|| format!("enemy {id} part {index} motion {slot}"))?;
            if index >= 2 && Motion::decode(&encoded)?.tracks.is_empty() {
                continue;
            }
            let path = output::shared_path(motions, encoded, |encoded| {
                let prefix = if index == 0 {
                    "".to_owned()
                } else {
                    format!("part-{index}-")
                };
                let path = format!("{base}/animations/{prefix}motion-{slot}.glb");
                files.insert(path.clone(), encoded.clone());
                Ok(path)
            })?;
            let mut bound = clip(path.clone(), slot as u16, None);
            if !part.scene.secondary_motion.is_empty() {
                bound.pose_chains = posed_chains(
                    motion,
                    &motion_bindings[index],
                    &part.scene.secondary_motion,
                )?;
            }
            part.scene.clips.push(bound);
        }
    }
    for (index, part) in parts.iter_mut().enumerate() {
        let initial = if index < 2 {
            0
        } else {
            u16::from(metadata[0xbd])
        };
        part.animation = part
            .scene
            .clips
            .iter()
            .any(|clip| clip.resource_slot == initial)
            .then_some(initial);
        part.scene.autoplay = part.animation.is_some();
    }
    if attachments != 0 {
        let bones = parts[0].scene.bone_names.clone();
        let pose_clips = carried_pose_clips(package, attachments)?;
        let source = AttachmentSource {
            package,
            metadata,
            body,
            name,
            base: &base,
            bones: &bones,
        };
        for slot in 0..attachments {
            let resource = u16::try_from(parts.len())?;
            parts.push(carried_attachment(
                source,
                &mut files,
                motions,
                slot,
                resource,
                false,
                pose_clips.get(&slot),
            )?);
        }
        let first = member(package, 0x160)?.context("first enemy carried model is missing")?;
        if dol::u32(first, 0)? == 6 && nested_section(first, 5)?.is_some() {
            let resource = u16::try_from(parts.len())?;
            parts.push(carried_attachment(
                source, &mut files, motions, 0, resource, true, None,
            )?);
        }
    }
    let (_, variant_files) = variant_models(package, id, name)?;
    for (path, bytes) in variant_files {
        ensure!(
            files.insert(path, bytes).is_none(),
            "duplicate weapon variant media"
        );
    }
    let number = |at| -> Result<f32> { Ok(f32::from_bits(dol::u32(metadata, at)?)) };
    let hidden_geometry = parts[0]
        .scene
        .bone_names
        .iter()
        .filter(|name| {
            name.get(..2).is_some_and(|prefix| {
                prefix.eq_ignore_ascii_case("kk") || prefix.eq_ignore_ascii_case("pa")
            })
        })
        .cloned()
        .collect();
    let preview = ModelPreview {
        scale: number(0x11c)?,
        elevation: number(0x120)?,
        parts,
        hidden_geometry,
        behavior: preview_behavior(monster)?,
    };
    preview.validate_definition()?;
    files.insert(
        format!("models/previews/monsters/{name}/model.jsonc"),
        resonance_asset_writer::json::encode(&preview)?,
    );
    Ok(files)
}

/// Convert each selected enemy into its own media, independently of selection.
pub fn cook(root: &Path, library: &Path, ids: &[u8]) -> Result<()> {
    ensure!(!ids.is_empty(), "no battle enemies selected");
    let packages = EnemyPackages::open(&root.join("disc1"))?;
    let mut ids = ids.to_vec();
    ids.sort_unstable();
    ensure!(
        ids.windows(2).all(|pair| pair[0] != pair[1]),
        "battle enemy selected twice"
    );
    let workers = crate::parallel::workers();
    for (batch_index, batch) in ids.chunks(workers).enumerate() {
        let native = batch
            .iter()
            .map(|&id| packages.read(id))
            .collect::<Result<Vec<_>>>()?;
        let prepared = crate::parallel::map(&native, |index, package| {
            let id = batch[index];
            eprintln!(
                "  [{}/{} jobs] Enemy media: {} ({id})",
                batch_index * workers + index + 1,
                ids.len(),
                MonsterId::try_from(id)?
                    .resource_name()
                    .unwrap_or("unnamed")
            );
            let mut local_motions = BTreeMap::new();
            let files = convert(package, id, &mut local_motions)
                .with_context(|| format!("enemy {id} media"))?;
            Ok(files)
        })?;
        for files in prepared {
            output::write_files(library, files)?;
        }
    }
    Ok(())
}
