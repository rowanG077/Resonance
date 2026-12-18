//! Stored spells directly to scene rules, effect recipes and editable art.
//! Only native package shapes with direct conversions are admitted here.
#[path = "battle_scene_actions.rs"]
mod actions;

use crate::battle_effect_media::{self, AtlasEntry};
use crate::{
    battle_effect_recipes, battle_equipment, battle_projectiles, character_models, dol, output,
    rel::Rel, world_gpl, world_motion, world_texture,
};
use anyhow::{Context, Result, ensure};
use resonance_content::SceneClip;
use resonance_content::battle_effect::{
    EffectTexture,
    declaration::Declaration,
    document::{Artwork, Definition},
    visual::ParticleTexture,
};
use resonance_content::battle_model::document::Model;
use resonance_content::battle_projectile::DamageKind;
use resonance_content::battle_scene::{
    CameraBounds, PatternContact, PatternOrigin, PatternSpell, SceneProjectile, SpellRecipe,
    Texture,
};
use resonance_content::{battle_scene::document::Definition as Scene, font::UiTexture};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};
use symphonia_constants::BattleSequenceId;

pub(crate) fn member(package: &[u8], field: usize) -> Result<Option<&[u8]>> {
    let offsets = (4..0x114)
        .step_by(4)
        .map(|at| dol::u32(package, at).map(|offset| offset as usize))
        .collect::<Result<Vec<_>>>()?;
    let start = offsets[(field - 4) / 4];
    if start == 0 {
        return Ok(None);
    }
    ensure!(
        start >= 0x114 && start < package.len(),
        "invalid scene member pointer"
    );
    let end = offsets
        .into_iter()
        .filter(|&offset| offset > start && offset <= package.len())
        .min()
        .unwrap_or(package.len());
    Ok(Some(
        package
            .get(start..end)
            .context("scene member exceeds package")?,
    ))
}

fn package(root: &Path, module: &Rel, id: BattleSequenceId) -> Result<Vec<u8>> {
    let archive = fs::read(root.join("disc1/files/BTL/BTLmagic.dat"))?;
    let offsets = module.slice(5, 0xfe0, 0x1e4)?;
    let slot = usize::from(id.raw() - symphonia_constants::FIRST_SPELL_ACTION);
    let start = dol::u32(offsets, slot * 4)? as usize;
    let end = ((slot + 1)..0x1e4 / 4)
        .map(|at| dol::u32(offsets, at * 4))
        .collect::<Result<Vec<_>>>()?
        .into_iter()
        .map(|offset| offset as usize)
        .find(|&offset| offset > start)
        .context("stored scene has no package end")?;
    ensure!(
        start < end && end <= archive.len(),
        "stored scene package exceeds archive"
    );
    Ok(archive[start..end].to_vec())
}

fn stationary_projectiles(
    package: &[u8],
    parameters: &[u8],
    module: &Rel,
    id: BattleSequenceId,
) -> Result<Vec<SceneProjectile>> {
    let rows = member(package, 0xfc)?.context("stationary scene has no projectile rows")?;
    let count = rows.len() / 400;
    let row_start = dol::u32(package, 0xfc)? as usize;
    let row_end = dol::u32(package, 0x100)? as usize;
    ensure!(
        count > 0
            && (rows.len() == count * 400
                || row_start + count * 400 == row_end
                || (row_start + count * 400).next_multiple_of(32) == row_end),
        "projectile member is not 400-byte rows with package alignment"
    );
    let start = dol::u32(parameters, 0)? as usize;
    let end = dol::u32(parameters, 4)? as usize;
    let rules = parameters
        .get(start..end)
        .context("scene contact rules exceed parameter block")?;
    ensure!(
        rules.len().is_multiple_of(28),
        "misaligned scene contact rules"
    );
    let reset_scale = f32::from_bits(dol::u32(module.slice(4, 0xce8, 4)?, 0)?);
    let element_sounds = module.slice(5, 0x1404, 9)?;
    ensure!(
        reset_scale.is_finite(),
        "invalid native projectile reset scale"
    );
    rows[..count * 400]
        .as_chunks::<400>()
        .0
        .iter()
        .enumerate()
        .map(|(index, row)| {
            let kind = match row[17] {
                0 => DamageKind::Slash,
                1 => DamageKind::Thrust,
                2 => DamageKind::Magic,
                _ => anyhow::bail!("unsupported stationary projectile damage kind {}", row[17]),
            };
            let mut projectile = battle_projectiles::scene_record(row, reset_scale)?;
            if id == BattleSequenceId::Eruption
                && index == 1
                && row[0x14] == 1
                && row[0x8c..0x90] != [0; 4]
            {
                projectile.bindings.unsupported_reason =
                    Some("projectile response requires unsupported instance state".into());
            }
            let hits = rules
                .as_chunks::<28>()
                .0
                .iter()
                .map(|rule| {
                    let mut hit = battle_projectiles::scene_hit(rule, row[19])
                        .with_context(|| format!("stationary scene hit rule {rule:02x?}"))?;
                    hit.kind = kind;
                    if (1..=8).contains(&rule[2])
                        && hit.sound == Some(u16::from(element_sounds[usize::from(rule[2])]))
                    {
                        hit.sound = None;
                    }
                    Ok(Some(hit))
                })
                .collect::<Result<Vec<_>>>()?;
            // These callbacks use the second hit rule for their third carrier.
            let selected = if id == BattleSequenceId::Stalagmite {
                index
            } else if id == BattleSequenceId::SummonWind && index >= 2 {
                index - 1
            } else if id == BattleSequenceId::Grave && index == 1
                || matches!(
                    id,
                    BattleSequenceId::Explosion
                        | BattleSequenceId::FlameLance
                        | BattleSequenceId::ThunderBlade
                        | BattleSequenceId::Absolute
                        | BattleSequenceId::EarthBite
                        | BattleSequenceId::PrismSword
                        | BattleSequenceId::HolyLance
                        | BattleSequenceId::BloodyLance
                ) && index == 2
            {
                1
            } else {
                usize::from(row[18])
            };
            let hit = if hits.is_empty() && selected == 0
                || matches!(
                    id,
                    BattleSequenceId::StardustRain
                        | BattleSequenceId::InnocentEdge
                        | BattleSequenceId::LPunishment
                        | BattleSequenceId::ArchWind
                        | BattleSequenceId::PrismStars
                ) && hits.len() == 1
                    && selected == 1
            {
                None
            } else {
                hits.get(selected)
                    .cloned()
                    .context("scene projectile selects a missing contact rule")?
            };
            Ok(SceneProjectile {
                projectile,
                hit,
                hits,
                hit_errors: BTreeMap::new(),
                unsupported_reason: None,
            })
        })
        .collect()
}

fn native_camera(
    module: &Rel,
    color_offset: usize,
    camera_offset: usize,
) -> Result<(Option<[u8; 3]>, Option<CameraBounds>)> {
    let color = module.slice(4, color_offset, 4)?;
    ensure!(color[3] == 255, "invalid native stage tint alpha");
    let settings = module.slice(4, camera_offset, 8)?;
    let bounds = CameraBounds {
        minimum_distance: f32::from_bits(dol::u32(settings, 0)?),
        minimum_elevation: f32::from_bits(dol::u32(settings, 4)?),
    };
    bounds.validate()?;
    Ok((Some(color[..3].try_into()?), Some(bounds)))
}

fn fixed_camera(
    color: [u8; 3],
    distance: f32,
    elevation: f32,
) -> (Option<[u8; 3]>, Option<CameraBounds>) {
    (
        Some(color),
        Some(CameraBounds {
            minimum_distance: distance,
            minimum_elevation: elevation,
        }),
    )
}

// Ray's callback has one fixed nine-point schedule; the point table and heading
// are native REL data. Keep these small callback constants beside their reader.
fn ray_recipe(module: &Rel) -> Result<SpellRecipe> {
    let contacts = module
        .slice(4, 0x7dac, 9 * 12)?
        .as_chunks::<12>()
        .0
        .iter()
        .enumerate()
        .map(|(index, row)| {
            let mut offset = [0.; 3];
            for (axis, value) in offset.iter_mut().enumerate() {
                *value = f32::from_bits(dol::u32(row, axis * 4)?);
                ensure!(value.is_finite(), "non-finite Ray contact point");
            }
            Ok(PatternContact {
                tick: 60 + u16::try_from(index)? * 8,
                projectile: 1,
                hit_variant: 0,
                effect_member: 2,
                offset,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let recipe = PatternSpell {
        lifetime: 230,
        origin: PatternOrigin::SceneGround { toward_caster: 1. },
        heading_offset: f32::from_bits(dol::u32(module.slice(4, 0x7e28, 4)?, 0)?),
        startup_member: 1,
        startup_deferred: true,
        contacts,
    };
    recipe.validate()?;
    Ok(SpellRecipe::FixedPattern(recipe))
}

/// Convert a stored spell or skill's single cut-in page and its editable binding.
pub(crate) fn cutin(tpl: &[u8], owner: &str, kind: &str) -> Result<(Texture, (String, Vec<u8>))> {
    ensure!(
        dol::u32(tpl, 0)? == 0x0020_af30 && dol::u32(tpl, 4)? == 1,
        "unsupported {kind} cut-in"
    );
    let descriptor = dol::u32(tpl, dol::u32(tpl, 8)? as usize)? as usize;
    let (image, _) = world_texture::tpl_texture(tpl, 0)?;
    let path = format!("{owner}/cutin/palette-0.ktx2");
    Ok((
        Texture {
            images: vec![UiTexture {
                path: path.clone(),
                width: u32::from(dol::u16(tpl, descriptor + 2)?),
                height: u32::from(dol::u16(tpl, descriptor)?),
            }],
            sampler: world_texture::sampler(tpl, descriptor)?,
        },
        (path, image),
    ))
}

fn static_scene_models(
    package: &[u8],
    owner: &str,
    id: BattleSequenceId,
) -> Result<(BTreeMap<u8, Model>, crate::output::AssetFiles)> {
    if id == BattleSequenceId::Nurse {
        return nurse_models(package, owner);
    }
    if id == BattleSequenceId::SummonCorrineAndSummonHeart
        || (BattleSequenceId::SummonFire..=BattleSequenceId::SummonOrigin).contains(&id)
    {
        return summon_models(package, owner, id);
    }
    static_models(package, owner)
}

fn static_models(
    package: &[u8],
    owner: &str,
) -> Result<(BTreeMap<u8, Model>, crate::output::AssetFiles)> {
    let mut artwork = BTreeMap::new();
    let mut files = Vec::new();
    let mut store = |path: String, media: Vec<u8>| {
        if let Some((path, _)) = files.iter().find(|(_, previous)| *previous == media) {
            return String::clone(path);
        }
        files.push((path.clone(), media));
        path
    };
    let mut known = Vec::<(&[u8], Model)>::new();
    for slot in 0..10_u8 {
        let Some(model) = member(package, 12 + usize::from(slot) * 4)? else {
            continue;
        };
        if let Some((_, document)) = known.iter().find(|(source, _)| *source == model) {
            artwork.insert(slot, document.clone());
            continue;
        }
        let stem = format!("{owner}/models/model-{slot}-layer-0");
        let (glb, mut scene) = battle_effect_media::static_model(model, &stem, |path, pixels| {
            Ok(store(path, resonance_asset_writer::gpu::encode(&pixels)?))
        })?;
        scene.mesh = store(scene.mesh, glb);
        let document = battle_effect_media::effect_model([scene]);
        known.push((model, document.clone()));
        artwork.insert(slot, document);
    }
    Ok((artwork, files))
}

/// Summon bodies, outlines and portal motions use the same native slot indices.
fn summon_models(
    package: &[u8],
    owner: &str,
    id: BattleSequenceId,
) -> Result<(BTreeMap<u8, Model>, crate::output::AssetFiles)> {
    let (mut artwork, mut files) = static_models(package, owner)?;
    for slot in 0..10_u8 {
        let outline = member(package, 0x34 + usize::from(slot) * 4)?;
        let motions = (0..4)
            .map(|index| member(package, 0x5c + usize::from(slot) * 16 + index * 4))
            .collect::<Result<Vec<_>>>()?;
        if outline.is_none() && motions.iter().all(Option::is_none) {
            continue;
        }
        let body = member(package, 0xc + usize::from(slot) * 4)?
            .context("summon outline or motion has no body")?;
        let mut document = artwork.remove(&slot).context("summon model is absent")?;
        let primary = &mut document.layers[0].scene;
        world_gpl::opaque_untextured(primary);
        let mesh = files
            .iter()
            .find(|(path, _)| path == &primary.mesh)
            .map(|(_, bytes)| bytes.clone())
            .context("summon mesh is absent")?;
        primary.prepare_bones(&mesh)?;
        let bindings = world_gpl::animation_bindings(body)?;
        let dynamics = character_models::dynamics(owner, &mesh, &bindings, &primary.bone_names)?;
        primary.secondary_motion = dynamics.clone();
        let stem = format!("{owner}/models/model-{slot}-layer-0");
        for (index, motion) in motions.into_iter().enumerate() {
            let Some(motion) = motion else { continue };
            ensure!(dol::u32(motion, 0)? == 0x007b_7960, "invalid summon motion");
            let shared = match (id, slot, index) {
                (BattleSequenceId::SummonFire, 0, 0) => {
                    Some("meshes/figurines/efreet-0080/animations/idle.glb")
                }
                (BattleSequenceId::SummonFire, 0, 1) => {
                    Some("meshes/monsters/efreet-0197/animations/motion-32.glb")
                }
                (BattleSequenceId::SummonWind, 0, 0) => {
                    Some("meshes/monsters/sephie-0205/animations/motion-32.glb")
                }
                (BattleSequenceId::SummonWind, 1, 0) => {
                    Some("meshes/monsters/yutis-0206/animations/motion-30.glb")
                }
                (BattleSequenceId::SummonWind, 2, 0) => {
                    Some("meshes/monsters/fairess-0207/animations/motion-31.glb")
                }
                (BattleSequenceId::SummonEarth, 0, 0) => {
                    Some("meshes/monsters/gnome-0196/animations/motion-0.glb")
                }
                (BattleSequenceId::SummonEarth, 0, 1) => {
                    Some("meshes/monsters/gnome-0196/animations/motion-36.glb")
                }
                (BattleSequenceId::SummonEarth, 0, 2) => {
                    Some("meshes/monsters/gnome-0196/animations/motion-37.glb")
                }
                (BattleSequenceId::SummonIce, 0, 0) => {
                    Some("meshes/monsters/celsius-0199/animations/motion-0.glb")
                }
                (BattleSequenceId::SummonIce, 0, 1) => {
                    Some("meshes/monsters/celsius-0199/animations/motion-40.glb")
                }
                (BattleSequenceId::SummonIce, 0, 2) => {
                    Some("meshes/monsters/celsius-0199/animations/motion-41.glb")
                }
                (BattleSequenceId::SummonLightning, 0, 0) => {
                    Some("meshes/monsters/volt-0198/animations/motion-0.glb")
                }
                (BattleSequenceId::SummonLightning, 0, 1) => {
                    Some("meshes/monsters/volt-0198/animations/motion-31.glb")
                }
                (BattleSequenceId::SummonLightning, 1, 0) => {
                    Some("battle/enemies/volt-0198/attachment-0-layer-0-animation-0.glb")
                }
                (BattleSequenceId::SummonLight, 0, 0) => {
                    Some("meshes/figurines/luna-0084/animations/idle.glb")
                }
                (BattleSequenceId::SummonLight, 0, 1) => {
                    Some("meshes/monsters/luna-0200/animations/motion-34.glb")
                }
                (BattleSequenceId::SummonDarkness, 0, 0) => {
                    Some("meshes/figurines/shadow-0086/animations/idle.glb")
                }
                (BattleSequenceId::SummonDarkness, 0, 1) => {
                    Some("meshes/monsters/shadow-0202/animations/motion-12.glb")
                }
                (BattleSequenceId::SummonBirth, 0, 0) => {
                    Some("meshes/monsters/maxwell-0203/animations/motion-0.glb")
                }
                (BattleSequenceId::SummonBirth, 0, 1) => {
                    Some("meshes/monsters/maxwell-0203/animations/motion-34.glb")
                }
                (BattleSequenceId::SummonOrigin, 0, 0) => {
                    Some("meshes/monsters/origin-0204/animations/motion-0.glb")
                }
                (BattleSequenceId::SummonOrigin, 0, 1) => {
                    Some("meshes/monsters/origin-0204/animations/motion-12.glb")
                }
                _ => None,
            };
            let path = if let Some(shared) = shared {
                shared.to_owned()
            } else {
                let path = format!("{stem}-animation-{index}.glb");
                files.push((
                    path.clone(),
                    world_motion::encode_bound(motion, &mesh, &bindings)
                        .with_context(|| format!("summon {id} body motion {slot}/{index}"))?,
                ));
                path
            };
            primary.clips.push(output::clip(path, index as u16, None));
        }
        if let Some(outline) = outline {
            let (source, owns_palette) = world_gpl::layered_model(body, outline)?;
            let tpl_owner = if owns_palette { outline } else { body };
            let tpl = world_texture::model_palette(tpl_owner)?;
            let mut paths = if owns_palette {
                Vec::new()
            } else {
                primary.textures.clone()
            };
            let mut alpha = Vec::new();
            for index in 0..dol::u32(tpl, 4)? as usize {
                let (image, transparent) = world_texture::tpl_texture(tpl, index)?;
                if owns_palette {
                    let path = if let Some((path, _)) =
                        files.iter().find(|(_, previous)| previous == &image)
                    {
                        path.clone()
                    } else {
                        let path =
                            format!("{owner}/models/model-{slot}-layer-1-texture-{index}.ktx2");
                        files.push((path.clone(), image));
                        path
                    };
                    paths.push(path);
                }
                alpha.push(transparent);
            }
            let (outline_mesh, mut secondary) = world_gpl::static_model(&source, paths, alpha)?;
            secondary.mesh = format!("{owner}/models/model-{slot}-layer-1.glb");
            secondary.resource = 1;
            secondary.secondary_motion = dynamics;
            let outline_bindings = (id == BattleSequenceId::SummonWater && slot == 0)
                .then(|| world_gpl::animation_bindings(&source))
                .transpose()?;
            secondary.clips = primary
                .clips
                .iter()
                .enumerate()
                .map(|(index, clip)| -> Result<SceneClip> {
                    let mut clip = clip.clone();
                    if id == BattleSequenceId::SummonWater && slot == 0 && matches!(index, 0 | 2) {
                        let motion = member(package, 0x5c + index * 4)?
                            .context("Undine outline motion is absent")?;
                        let path = format!("{stem}-animation-{index}-variant-2.glb");
                        files.push((
                            path.clone(),
                            world_motion::encode_bound(
                                motion,
                                &outline_mesh,
                                outline_bindings
                                    .as_ref()
                                    .context("Undine outline rig is absent")?,
                            )
                            .with_context(|| format!("Undine outline motion {index}"))?,
                        ));
                        clip.motion = path;
                        return Ok(clip);
                    }
                    clip.motion = match (id, slot, index) {
                        (BattleSequenceId::SummonWater, 0, 1) => {
                            "meshes/figurines/undine-0076/animations/idle.glb"
                        }
                        (BattleSequenceId::SummonWind, 0, 0) => {
                            "meshes/monsters/sephie-0205/animations/part-1-motion-32.glb"
                        }
                        (BattleSequenceId::SummonLightning, 0, 0) => {
                            "meshes/figurines/volt-0082/animations/idle.glb"
                        }
                        (BattleSequenceId::SummonLightning, 0, 1) => {
                            "meshes/monsters/volt-0198/animations/part-1-motion-31.glb"
                        }
                        (BattleSequenceId::SummonBirth, 0, 0) => {
                            "meshes/monsters/maxwell-0203/animations/part-1-motion-0.glb"
                        }
                        (BattleSequenceId::SummonBirth, 0, 1) => {
                            "meshes/monsters/maxwell-0203/animations/part-1-motion-34.glb"
                        }
                        (BattleSequenceId::SummonOrigin, 0, 0) => {
                            "meshes/monsters/origin-0204/animations/part-1-motion-0.glb"
                        }
                        (BattleSequenceId::SummonOrigin, 0, 1) => {
                            "meshes/monsters/origin-0204/animations/part-1-motion-12.glb"
                        }
                        _ => &clip.motion,
                    }
                    .to_owned();
                    Ok(clip)
                })
                .collect::<Result<Vec<_>>>()?;
            world_gpl::outline(&mut secondary, 65536);
            files.push((secondary.mesh.clone(), outline_mesh));
            document.layers.push(battle_effect_media::layer(secondary));
        }
        artwork.insert(slot, document);
    }
    Ok((artwork, files))
}

/// Nurse stores four references to one rig, outline and performance. Publish
/// those media once; the four effect slots still bind to the same editable model.
fn nurse_models(
    package: &[u8],
    owner: &str,
) -> Result<(BTreeMap<u8, Model>, crate::output::AssetFiles)> {
    let body = member(package, 0xc)?.context("Nurse body is absent")?;
    let outline = member(package, 0x34)?.context("Nurse outline is absent")?;
    let motion = member(package, 0x5c)?.context("Nurse motion is absent")?;
    for slot in 1..4 {
        ensure!(
            member(package, 0xc + slot * 4)? == Some(body)
                && member(package, 0x34 + slot * 4)? == Some(outline)
                && member(package, 0x5c + slot * 16)? == Some(motion),
            "Nurse model slots have distinct media"
        );
    }
    ensure!(dol::u32(motion, 0)? == 0x007b_7960, "invalid Nurse motion");
    let tpl = world_texture::model_palette(body)?;
    let stem = format!("{owner}/models/model-0-layer-0");
    let mut files = Vec::new();
    let mut paths = Vec::new();
    let mut alpha = Vec::new();
    for index in 0..dol::u32(tpl, 4)? as usize {
        let (image, transparent) = world_texture::tpl_texture(tpl, index)?;
        let path = format!("{stem}-texture-{index}.ktx2");
        files.push((path.clone(), image));
        paths.push(path);
        alpha.push(transparent);
    }
    let (mesh, mut primary) = world_gpl::static_model(body, paths.clone(), alpha.clone())?;
    primary.mesh = format!("{stem}.glb");
    world_gpl::opaque_untextured(&mut primary);
    primary.prepare_bones(&mesh)?;
    let bindings = world_gpl::animation_bindings(body)?;
    let dynamics = character_models::dynamics("nurse", &mesh, &bindings, &primary.bone_names)?;
    primary.secondary_motion = dynamics.clone();
    let animation = world_motion::encode_bound(motion, &mesh, &bindings)?;
    let motion_path = format!("{stem}-animation-0.glb");
    let clip = SceneClip {
        pose_chains: character_models::pose_chains(
            motion,
            &bindings,
            &primary.bone_names,
            &dynamics,
        )?,
        ..output::clip(motion_path.clone(), 0, None)
    };
    primary.clips.push(clip.clone());
    files.push((primary.mesh.clone(), mesh));
    files.push((motion_path, animation));

    let normalized = world_gpl::with_primary_palette(body, outline)?;
    let (outline_mesh, mut secondary) = world_gpl::static_model(&normalized, paths, alpha)?;
    secondary.mesh = format!("{owner}/models/model-0-layer-1.glb");
    secondary.resource = 1;
    secondary.secondary_motion = dynamics;
    secondary.clips.push(clip);
    world_gpl::outline(&mut secondary, 65536);
    files.push((secondary.mesh.clone(), outline_mesh));
    let document = battle_effect_media::effect_model([primary, secondary]);
    Ok(((0..4).map(|slot| (slot, document.clone())).collect(), files))
}

/// Read scene rules for supported native member layouts.
/// Other owners must publish the referenced effect bank and atlas before the
/// scene is playable.
fn read_simple(
    root: &Path,
    id: BattleSequenceId,
) -> Result<(Scene, Vec<u8>, Option<crate::output::AssetFile>)> {
    let name = id
        .resource_name()
        .context("stored battle scene has no name")?;
    let module = Rel::read(fs::read(root.join("disc1/files/US_r_Top2Btl.rel"))?)?;
    let bytes = package(root, &module, id)?;
    ensure!(
        member(&bytes, 4)?.is_some() && member(&bytes, 8)?.is_some(),
        "stored scene lacks effect bank or atlas"
    );
    let model_slots = (0..10)
        .map(|slot| member(&bytes, 12 + slot * 4))
        .collect::<Result<Vec<_>>>()?;
    let model_count = model_slots
        .iter()
        .take_while(|entry| entry.is_some())
        .count();
    ensure!(
        model_slots[model_count..].iter().all(Option::is_none),
        "scene {id} has sparse model slots"
    );
    let has_projectiles = member(&bytes, 0xfc)?.is_some();
    for field in (12..0x100).step_by(4).chain((0x104..0x114).step_by(4)) {
        if has_projectiles && field == 0xfc
            || matches!(
                id,
                BattleSequenceId::IndignationJudg
                    | BattleSequenceId::HolyJudgment
                    | BattleSequenceId::PowBlade
                    | BattleSequenceId::PowDevastation
                    | BattleSequenceId::PowSpear
            ) && field == 0x104
            || (12..12 + model_count * 4).contains(&field)
            || id == BattleSequenceId::Nurse
                && ((0x34..=0x40).contains(&field) || matches!(field, 0x5c | 0x6c | 0x7c | 0x8c))
            || id == BattleSequenceId::SummonCorrineAndSummonHeart
                && matches!(field, 0x34 | 0x5c | 0x60 | 0x64)
            || id == BattleSequenceId::SummonDarkness && matches!(field, 0x34 | 0x5c | 0x60)
            || matches!(
                id,
                BattleSequenceId::SummonFire
                    | BattleSequenceId::SummonWater
                    | BattleSequenceId::SummonEarth
                    | BattleSequenceId::SummonIce
            ) && matches!(field, 0x34 | 0x5c | 0x60 | 0x64)
            || id == BattleSequenceId::SummonLight && matches!(field, 0x34 | 0x5c | 0x60)
            || matches!(
                id,
                BattleSequenceId::SummonBirth | BattleSequenceId::SummonOrigin
            ) && matches!(field, 0x34 | 0x5c | 0x60)
            || id == BattleSequenceId::SummonWind
                && matches!(field, 0x34 | 0x38 | 0x3c | 0x5c | 0x6c | 0x7c)
            || id == BattleSequenceId::SummonLightning && matches!(field, 0x34 | 0x5c | 0x60 | 0x6c)
        {
            continue;
        }
        ensure!(
            member(&bytes, field)?.is_none(),
            "scene {id} has additional native member {field:#x}"
        );
    }
    let parameters = member(&bytes, 0x100)?.context("scene lacks parameter block")?;
    let duration = dol::u16(parameters, 16)?;
    let unison = (BattleSequenceId::PowBlade..=BattleSequenceId::PlasmaBlade).contains(&id);
    let (stage_color, camera) = match id {
        BattleSequenceId::IceTornado => native_camera(&module, 0x5948, 0x594c)?,
        BattleSequenceId::Spread => fixed_camera([16, 16, 24], 2950.0, 8.0),
        BattleSequenceId::TidalWave => fixed_camera([0, 0, 0], 2700.0, 13.0),
        BattleSequenceId::SparkWave => fixed_camera([16, 16, 24], 2700.0, 13.0),
        BattleSequenceId::Grave => fixed_camera([24, 20, 20], 2450.0, 12.0),
        BattleSequenceId::Indignation => fixed_camera([8, 8, 16], 3450.0, 18.0),
        BattleSequenceId::RagingMist => fixed_camera([32, 24, 24], 2850.0, 14.5),
        BattleSequenceId::GravityWell => fixed_camera([32, 32, 32], 2800.0, 15.5),
        BattleSequenceId::Absolute => fixed_camera([16, 16, 24], 2700.0, 14.0),
        BattleSequenceId::PrismSword => fixed_camera([12, 12, 12], 2950.0, 18.0),
        BattleSequenceId::EarthBite => fixed_camera([24, 16, 24], 2700.0, 13.0),
        BattleSequenceId::Revitalize => fixed_camera([0, 0, 0], 2450.0, 16.0),
        BattleSequenceId::Explosion => fixed_camera([20, 16, 16], 2900.0, 15.5),
        BattleSequenceId::HolyLance => fixed_camera([12, 12, 12], 2700.0, 15.5),
        BattleSequenceId::Revive => fixed_camera([16, 16, 16], 2450.0, 8.0),
        BattleSequenceId::BloodyLance => fixed_camera([48, 48, 48], 2700.0, 15.5),
        BattleSequenceId::AquaLaser => native_camera(&module, 0x5a20, 0x5a24)?,
        BattleSequenceId::Eruption => native_camera(&module, 0x5140, 0x5144)?,
        BattleSequenceId::Stalagmite => native_camera(&module, 0x4730, 0x4734)?,
        BattleSequenceId::GroundDasher => fixed_camera([16, 12, 12], 2600.0, 18.0),
        BattleSequenceId::ThunderBlade => fixed_camera([16, 16, 24], 2650.0, 18.0),
        BattleSequenceId::FreezeLancer => fixed_camera([16, 16, 32], 2700.0, 8.0),
        BattleSequenceId::SpiralFlare => fixed_camera([24, 16, 16], 2400.0, 8.0),
        BattleSequenceId::Atlas => fixed_camera([16, 16, 16], 2950.0, 14.0),
        BattleSequenceId::SacredLight => fixed_camera([0, 0, 0], 2450.0, 8.0),
        BattleSequenceId::Photon => native_camera(&module, 0x6990, 0x6998)?,
        BattleSequenceId::AcidRain => native_camera(&module, 0x54f0, 0x54f4)?,
        BattleSequenceId::TimeStop => (None, None),
        BattleSequenceId::HolySong => fixed_camera([0, 0, 0], 2700.0, 8.0),
        BattleSequenceId::ThunderArrow => fixed_camera([16, 16, 16], 2950.0, 18.0),
        BattleSequenceId::FlameLance => fixed_camera([32, 20, 20], 2650.0, 13.0),
        BattleSequenceId::AirThrust => fixed_camera([16, 24, 24], 2700.0, 13.0),
        BattleSequenceId::AirBlade => fixed_camera([20, 24, 24], 2400.0, 8.0),
        BattleSequenceId::DreadedWave => fixed_camera([16, 16, 16], 2450.0, 14.5),
        BattleSequenceId::HealingStream => fixed_camera([12, 12, 16], 3100.0, 15.5),
        BattleSequenceId::Cyclone => fixed_camera([16, 20, 16], 3400.0, 15.5),
        BattleSequenceId::MeteorStorm => fixed_camera([16, 16, 16], 4200.0, 15.5),
        BattleSequenceId::Ray => native_camera(&module, 0x7da8, 0x7e20)?,
        BattleSequenceId::HealingWind => fixed_camera([12, 16, 12], 3100.0, 15.5),
        BattleSequenceId::AngelFeathers => fixed_camera([0, 0, 0], 2700.0, 8.0),
        BattleSequenceId::Judgment => fixed_camera([0, 0, 0], 3450.0, 12.0),
        BattleSequenceId::Sacrifice => fixed_camera([0, 0, 0], 3400.0, 11.5),
        BattleSequenceId::DarkSphere => fixed_camera([48, 48, 48], 2250.0, 8.0),
        BattleSequenceId::IndignationJudg => fixed_camera([0, 0, 0], 2750.0, 16.0),
        BattleSequenceId::SummonCorrineAndSummonHeart => fixed_camera([64, 64, 64], 1950.0, 8.0),
        BattleSequenceId::SummonLight => native_camera(&module, 0x8668, 0x8750)?,
        BattleSequenceId::SummonBirth => native_camera(&module, 0x9418, 0x94dc)?,
        BattleSequenceId::SummonOrigin => fixed_camera([16, 16, 16], 3150.0, 19.5),
        BattleSequenceId::SummonFire => fixed_camera([24, 16, 16], 3150.0, 15.5),
        BattleSequenceId::SummonWater => fixed_camera([16, 16, 24], 3350.0, 15.5),
        BattleSequenceId::SummonWind => fixed_camera([16, 24, 16], 2950.0, 15.5),
        BattleSequenceId::SummonEarth => fixed_camera([20, 20, 16], 3150.0, 15.5),
        BattleSequenceId::SummonIce => fixed_camera([16, 16, 24], 3150.0, 17.0),
        BattleSequenceId::SummonLightning => fixed_camera([16, 16, 20], 3200.0, 16.5),
        BattleSequenceId::SummonDarkness => fixed_camera([8, 8, 8], 3150.0, 15.5),
        BattleSequenceId::HolyJudgment => fixed_camera([0, 0, 0], 2450.0, 12.0),
        _ if unison => (None, None),
        BattleSequenceId::Purify => fixed_camera([16, 16, 16], 3200.0, 15.5),
        BattleSequenceId::Nurse | BattleSequenceId::Heal | BattleSequenceId::Cure => {
            fixed_camera([16, 16, 16], 1950.0, 8.0)
        }
        BattleSequenceId::Restore => fixed_camera([16, 16, 16], 1950.0, 13.0),
        BattleSequenceId::Nullify => fixed_camera([20, 20, 16], 2950.0, 13.0),
        BattleSequenceId::AntiMagic => fixed_camera([20, 16, 20], 2450.0, 8.0),
        BattleSequenceId::Acuteness => fixed_camera([20, 16, 16], 2950.0, 13.0),
        BattleSequenceId::Keenness => fixed_camera([20, 16, 16], 2450.0, 8.0),
        BattleSequenceId::FieldBarrier => fixed_camera([16, 16, 20], 2950.0, 13.0),
        BattleSequenceId::Permaguard => fixed_camera([20, 20, 32], 2450.0, 10.5),
        BattleSequenceId::HealingCircle => fixed_camera([16, 16, 16], 3050.0, 12.0),
        BattleSequenceId::Resurrection => fixed_camera([12, 12, 20], 2700.0, 13.0),
        _ => anyhow::bail!("scene {id} needs additional scene-setting interpretation"),
    };
    let projectiles = if has_projectiles {
        stationary_projectiles(&bytes, parameters, &module, id)?
    } else {
        Vec::new()
    };
    let owner = format!("battle/scenes/{name}");
    let strike_points = if let Some((offset, count)) = match id {
        BattleSequenceId::Judgment
        | BattleSequenceId::SummonLight
        | BattleSequenceId::HolyJudgment => Some((0x866c, 17)),
        BattleSequenceId::MeteorStorm | BattleSequenceId::SummonBirth => Some((0x941c, 14)),
        _ => None,
    } {
        module
            .slice(4, offset, count * 12)?
            .as_chunks::<12>()
            .0
            .iter()
            .map(|row| {
                let mut point = [0.; 3];
                for (axis, coordinate) in point.iter_mut().enumerate() {
                    *coordinate = f32::from_bits(dol::u32(row, axis * 4)?);
                    ensure!(coordinate.is_finite(), "non-finite strike point");
                }
                Ok(point)
            })
            .collect::<Result<Vec<_>>>()?
    } else {
        Vec::new()
    };
    let (cutin, media) = matches!(
        id,
        BattleSequenceId::IndignationJudg | BattleSequenceId::HolyJudgment
    )
    .then(|| {
        let tpl = member(&bytes, 0x104)?.context("scene cut-in is absent")?;
        cutin(tpl, &owner, "scene")
    })
    .transpose()?
    .unzip();
    let scene: Scene = Scene {
        effects: Some(format!("{owner}/effects.jsonc")),
        unison: None,
        cutin,
        weapon: None,
        projectiles,
        actions: if unison {
            actions::read(parameters)?
        } else {
            Default::default()
        },
        actions_error: None,
        duration,
        stage_color,
        camera,
        strike_points,
        recovery_radius: match id {
            BattleSequenceId::Purify => {
                Some(f32::from_bits(dol::u32(module.slice(4, 0x4d2c, 4)?, 0)?))
            }
            BattleSequenceId::HealingStream => {
                Some(f32::from_bits(dol::u32(module.slice(4, 0x5af4, 4)?, 0)?))
            }
            BattleSequenceId::HealingWind => {
                Some(f32::from_bits(dol::u32(module.slice(4, 0x5b5c, 4)?, 0)?))
            }
            BattleSequenceId::HealingCircle => {
                Some(f32::from_bits(dol::u32(module.slice(4, 0x555c, 4)?, 0)?))
            }
            _ => None,
        },
        spell_recipe: (id == BattleSequenceId::Ray)
            .then(|| ray_recipe(&module))
            .transpose()?,
    };
    Ok((scene, bytes, media))
}

pub fn cook_battle_scene_parameters(root: &Path, library: &Path, id: u16) -> Result<()> {
    let id = BattleSequenceId::try_from(id)?;
    let name = id
        .resource_name()
        .context("stored battle scene has no name")?;
    let (scene, _, _) = read_simple(root, id)?;
    let output = library.join(format!("battle/scenes/{name}/scene.jsonc"));
    output::json(&output, &scene)?;
    Ok(())
}

type SceneAtlas = (
    Vec<EffectTexture>,
    BTreeMap<u8, u8>,
    crate::output::AssetFiles,
);

pub(crate) fn atlas(
    tpl: &[u8],
    owner: &str,
    slot: u8,
    strides: &BTreeSet<u8>,
    requested: &BTreeSet<(u8, u8)>,
) -> Result<SceneAtlas> {
    ensure!(dol::u32(tpl, 0)? == 0x0020_af30, "scene atlas is not a TPL");
    let count = dol::u32(tpl, 4)? as usize;
    let table = dol::u32(tpl, 8)? as usize;
    let mut files = Vec::<(String, Vec<u8>)>::new();
    let mut seen = BTreeMap::<[u8; 32], String>::new();
    let mut entries = Vec::new();
    for index in 0..count {
        let descriptor = dol::u32(tpl, table + index * 8)? as usize;
        let width = u32::from(dol::u16(tpl, descriptor + 2)?);
        let height = u32::from(dol::u16(tpl, descriptor)?);
        let capacity = world_texture::tpl_palette_capacity(tpl, index)?;
        let colors = world_texture::tpl_palette_entries(tpl, index)?;
        let pages = if capacity == 0 {
            1
        } else {
            colors.div_ceil(capacity).max(1)
        };
        let mut images = Vec::<UiTexture>::new();
        let mut offsets = BTreeMap::new();
        let mut extra_page = pages;
        let mut image_at = |offset, page: Option<usize>, explicit| -> Result<usize> {
            let pixels = world_texture::tpl_pixels(tpl, index, offset, explicit, true)?;
            let key = world_texture::texture_key(&pixels);
            let path = output::shared_path(&mut seen, key, |_| {
                let page = page.unwrap_or_else(|| {
                    let page = extra_page;
                    extra_page += 1;
                    page
                });
                let path = format!("{owner}/textures/atlas-{slot}-{index}-palette-{page}.ktx2");
                files.push((path.clone(), resonance_asset_writer::gpu::encode(&pixels)?));
                Ok(path)
            })?;
            Ok(images
                .iter()
                .position(|image| image.path == path)
                .unwrap_or_else(|| {
                    images.push(UiTexture {
                        path,
                        width,
                        height,
                    });
                    images.len() - 1
                }))
        };
        for page in 0..pages {
            let offset = page * capacity;
            offsets.insert(offset, image_at(offset, Some(page), false)?);
        }
        // Extra sliding/tail windows must not become default selector pages.
        let default = AtlasEntry::selectors(&offsets, capacity);
        if capacity != 0 {
            let window = colors.min(capacity);
            for &stride in strides.iter().filter(|&&stride| stride != 0) {
                for selector in 0..=u8::MAX {
                    let offset = usize::from(selector) * usize::from(stride);
                    if offset + window > colors {
                        break;
                    }
                    if let std::collections::btree_map::Entry::Vacant(e) = offsets.entry(offset) {
                        e.insert(image_at(offset, None, false)?);
                    }
                }
            }
        }
        for &(stride, selector) in requested {
            let offset = usize::from(stride) * usize::from(selector);
            if stride != 0 && !offsets.contains_key(&offset) {
                offsets.insert(offset, image_at(offset, None, true)?);
            }
        }
        let entry = AtlasEntry {
            effect: EffectTexture {
                images,
                sampler: world_texture::sampler(tpl, descriptor)?,
                palette_sets: vec![default],
            },
            capacity,
            pages: offsets,
        };
        entries.push(entry);
    }
    ensure!(!entries.is_empty(), "scene atlas has no textures");
    let mut sets = BTreeMap::new();
    for &stride in strides {
        let set = AtlasEntry::register(&mut entries, |capacity| {
            if stride == 0 {
                capacity
            } else {
                usize::from(stride)
            }
        })?;
        sets.insert(stride, set);
    }
    Ok((
        entries.into_iter().map(|entry| entry.effect).collect(),
        sets,
        files,
    ))
}

/// Convert a complete supported spell package: scene rules, effect programs,
/// indexed atlas images, projectiles and static models as present.
pub fn cook(root: &Path, library: &Path, id: u16) -> Result<()> {
    let id = BattleSequenceId::try_from(id)?;
    let name = id
        .resource_name()
        .context("stored battle scene has no name")?;
    let owner = format!("battle/scenes/{name}");
    let (mut scene, package, cutin) = read_simple(root, id)?;
    let weapon = if matches!(
        id,
        BattleSequenceId::PowBlade | BattleSequenceId::PowDevastation | BattleSequenceId::PowSpear
    ) {
        let source = member(&package, 0x104)?.context("combination weapon is absent")?;
        Some(battle_equipment::convert_package(
            source,
            &format!("{owner}/weapon"),
            None,
            (crate::battle_trails::Family::Scene, id.raw()),
        )?)
    } else {
        None
    };
    scene.weapon = weapon.as_ref().map(|(weapon, _)| weapon.clone());
    let effects = member(&package, 4)?.context("scene effect bank is absent")?;
    let native = battle_effect_recipes::NativeBank::read(effects)?;
    let mut programs = (0..native.program_count())
        .map(|index| native.simple_program(index))
        .collect::<Result<Vec<_>>>()?;
    let mut strides = BTreeSet::new();
    let mut requested = BTreeSet::new();
    let mut resident_slots = BTreeSet::new();
    for ((slot, stride), selectors) in native
        .palette_requests(&programs)
        .with_context(|| format!("scene {id} palette requests"))?
    {
        match slot {
            6 => {
                strides.insert(stride);
                requested.extend(selectors.into_iter().map(|selector| (stride, selector)));
            }
            0 | 1 => {
                resident_slots.insert((slot, stride));
            }
            _ => anyhow::bail!("scene {id} uses a non-scene effect atlas {slot}"),
        }
    }
    let resident_sets = if resident_slots.is_empty() {
        BTreeMap::new()
    } else {
        battle_effect_recipes::resident_palette_sets(root)?
    };
    for binding in resident_slots {
        ensure!(
            resident_sets.contains_key(&binding),
            "resident scene palette binding {binding:?} is absent"
        );
    }
    let tpl = member(&package, 8)?.context("scene effect atlas is absent")?;
    let (textures, sets, images) = atlas(tpl, &owner, 6, &strides, &requested)?;
    let (models, model_files) = static_scene_models(&package, &owner, id)?;
    let (template_names, declarations) =
        battle_effect_recipes::name_programs(&native, &mut programs, &[], |actor, declaration| {
            if let Declaration::ModelParticle { binding, .. } = declaration {
                ensure!(
                    models.contains_key(&binding.slot),
                    "scene model binding is absent"
                );
            }
            if let Declaration::Particle { visual, .. } = declaration
                && let ParticleTexture::Atlas {
                    slot, palette_set, ..
                } = &mut visual.texture
            {
                let stride = native.actor(actor)?[6];
                *palette_set = match *slot {
                    6 => *sets
                        .get(&stride)
                        .context("scene effect palette binding is absent")?,
                    slot => *resident_sets
                        .get(&(slot, stride))
                        .context("resident scene palette binding is absent")?,
                };
            }
            Ok(())
        })?;
    let definition = Definition {
        programs,
        template_names,
        templates: declarations,
        artwork: Some(Artwork {
            textures: BTreeMap::from([(6, textures)]),
            models,
        }),
    };
    let mut files = vec![
        (
            format!("{owner}/scene.jsonc"),
            resonance_asset_writer::json::encode(&scene)?,
        ),
        (
            format!("{owner}/effects.jsonc"),
            resonance_asset_writer::json::encode(&definition)?,
        ),
    ];
    files.extend(cutin);
    files.extend(images);
    files.extend(model_files);
    if let Some((_, media)) = weapon {
        files.extend(media);
    }
    publish_package(root, library, &owner, files)
}

/// Complete scene and skill packages own these media directories. Other
/// resources can have nested keys under the same package path.
pub(crate) fn publish_package(
    root: &Path,
    library: &Path,
    owner: &str,
    files: crate::output::AssetFiles,
) -> Result<()> {
    let media = ["cutin", "models", "textures", "weapon"].map(|kind| format!("{owner}/{kind}"));
    output::clear_scopes(
        library,
        &[root],
        &media.each_ref().map(|path| output::Scope::Tree(path)),
    )?;
    output::write_files(library, files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sliding_windows_do_not_overwrite_deduplicated_pages() -> Result<()> {
        let tpl = include_bytes!("battle_scene_package/duplicate-palettes.tpl");
        let strides = BTreeSet::from([8]);
        let (atlases, sets, files) = atlas(tpl, "fixture", 0, &strides, &Default::default())?;
        let names = files.iter().map(|(path, _)| path).collect::<BTreeSet<_>>();
        assert_eq!(names.len(), files.len());
        let image = atlases[0].palette_image(sets[&8], 1)?;
        let (_, bytes) = files
            .iter()
            .find(|(path, _)| *path == atlases[0].images[image].path)
            .unwrap();
        let pixel = resonance_asset_writer::texture::ktx2(bytes)?[0].rgba[..3].to_vec();
        assert!(
            pixel[0] >= 253 && pixel[1] <= 2 && pixel[2] <= 2,
            "sliding palette page must remain red: {pixel:?}"
        );
        Ok(())
    }
}
