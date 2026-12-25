//! Steam battle scenery and local effects use the ordinary GC arena documents.
use crate::{
    animation::Animation, battle_effects, effect_atlas, model, package::Package, pe, source::Source,
};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    animation::Skeleton,
    battle_effect::{
        EffectTexture,
        declaration::Declaration,
        document::{Artwork, Definition as Effects},
        visual::ParticleTexture,
    },
    battle_stage::{
        Fog, TextureAnimation, TextureMotion,
        document::{self, Definition, Layer},
    },
    model_preview::PreviewPart,
    resources::NativeBindings,
};
use resonance_importer::output;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
use symphonia_constants::ArenaId;

fn name(id: u16) -> String {
    ArenaId::try_from(id)
        .ok()
        .and_then(ArenaId::resource_name)
        .map(str::to_owned)
        .unwrap_or_else(|| format!("arena-{id:04}"))
}

fn texture_animations(
    data: &[u8],
    images: &BTreeMap<u8, BTreeSet<usize>>,
) -> Result<Vec<TextureAnimation>> {
    let count = usize::from(data[0xa5]);
    ensure!(count <= 4, "too many arena UV animations");
    let mut animations = Vec::new();
    for row in data[..count * 40].chunks_exact(40) {
        // Steam stores the MXD channel at byte 1 (0x429763). Gaps survive
        // texture compaction, and BG_083's channel 2 has no material at all.
        let Some(targets) = images.get(&row[1]) else {
            continue;
        };
        let motion = match row[0] {
            1 => TextureMotion::Atlas { frames: row[3] },
            2 => TextureMotion::Scroll {
                velocity: [
                    f32::from_bits(pe::word(row, 4)?),
                    f32::from_bits(pe::word(row, 8)?),
                ],
            },
            kind => anyhow::bail!("unsupported arena texture motion {kind}"),
        };
        for &texture in targets {
            animations.push(TextureAnimation {
                texture,
                interval: row[2].max(1),
                motion: motion.clone(),
            });
        }
    }
    Ok(animations)
}

fn paired_sprites(
    source: &Source,
    library: &Path,
    bank: &mut Effects,
    resource: &str,
    atlases: &effect_atlas::Directory,
    owner: &str,
    slot: u8,
) -> Result<Vec<EffectTexture>> {
    let bytes = source.require(resource)?;
    let package = Package::parse(&bytes)?;
    ensure!(
        package.len() == 2,
        "paired arena atlas must have color and opacity images"
    );
    let color_name = package.reference(0)?.context("missing arena color atlas")?;
    let alpha_name = package
        .reference(1)?
        .context("missing arena opacity atlas")?;
    let original_dual =
        bank.templates
            .iter()
            .map(|declaration| {
                declaration.particle_visual().ok().is_some_and(|visual| {
                    visual.texture.slot() == Some(slot) && visual.texture.dual()
                })
            })
            .collect::<Vec<_>>();
    let mut alpha_bank = bank.clone();
    let mut color = effect_atlas::cook(
        source,
        library,
        bank,
        color_name,
        atlases.get(color_name),
        &format!("{owner}/color"),
        slot,
    )?;
    let mut alpha = effect_atlas::cook(
        source,
        library,
        &mut alpha_bank,
        alpha_name,
        atlases.get(alpha_name),
        &format!("{owner}/alpha"),
        slot,
    )?;
    ensure!(
        bank.programs == alpha_bank.programs,
        "paired arena atlases rewrite different program UVs"
    );
    // Image deduplication may merge different color and alpha declarations.
    // Intern their binding pair together so both ordinary texture entries use
    // the same palette-set selector in the shared renderer.
    let mut pairs = vec![(vec![None; 256], vec![None; 256])];
    for (index, declaration) in bank.templates.iter_mut().enumerate() {
        let Declaration::Particle { template, visual } = declaration else {
            continue;
        };
        if visual.texture.slot() != Some(slot) {
            continue;
        }
        let other = &alpha_bank.templates[index];
        ensure!(
            template == other.template()?,
            "paired arena atlas frame layouts differ"
        );
        let pair = (
            color.palette_sets[usize::from(visual.texture.palette_set())].clone(),
            alpha.palette_sets[usize::from(other.particle_visual()?.texture.palette_set())].clone(),
        );
        let set = if let Some(set) = pairs.iter().position(|prior| *prior == pair) {
            set
        } else {
            pairs.push(pair);
            pairs.len() - 1
        };
        visual.texture = ParticleTexture::Atlas {
            slot,
            dual: original_dual[index],
            palette_set: set.try_into()?,
        };
    }
    (color.palette_sets, alpha.palette_sets) = pairs.into_iter().unzip();
    Ok(vec![color, alpha])
}

fn effects(
    source: &Source,
    library: &Path,
    package: &Package<'_>,
    atlases: &effect_atlas::Directory,
    residents: &BTreeMap<u8, String>,
    owner: &str,
) -> Result<Option<String>> {
    let Some(resource) = package.reference(9)? else {
        return Ok(None);
    };
    let bytes = source.require(resource)?;
    let mut bank = battle_effects::decode(&bytes, &[], battle_effects::bind_stride)?;
    let slots = bank
        .templates
        .iter()
        .filter_map(|declaration| declaration.particle_visual().ok()?.texture.slot())
        .collect::<BTreeSet<_>>();
    let mut textures = BTreeMap::new();
    for slot in slots {
        let resource = if slot == 9 {
            package
                .reference(10)?
                .context("missing local arena atlas")?
        } else {
            residents
                .get(&slot)
                .map(String::as_str)
                .with_context(|| format!("unbound arena atlas {slot}"))?
        };
        let texture = if slot == 9 && resource.to_ascii_lowercase().ends_with(".pac") {
            paired_sprites(
                source,
                library,
                &mut bank,
                resource,
                atlases,
                &format!("{owner}/effects"),
                slot,
            )?
        } else {
            vec![effect_atlas::cook(
                source,
                library,
                &mut bank,
                resource,
                atlases.get(resource),
                &format!("{owner}/effects"),
                slot,
            )?]
        };
        textures.insert(slot, texture);
    }
    bank.artwork = Some(Artwork {
        textures,
        models: BTreeMap::new(),
    });
    battle_effects::bind_scene_opacity(&mut bank)?;
    let path = format!("{owner}/effects.jsonc");
    output::json(&library.join(&path), &bank)?;
    Ok(Some(path))
}

/// ModelSymphonia 175/176 and 191/192 add the baked vertex light to
/// the animated stage tint. 209/210 multiply them. Both use raw vertex RGB.
fn scenery_materials(
    scene: &mut resonance_content::ScenePart,
    model: &crate::model::Model,
) -> Result<()> {
    model.order_by_group(scene);
    for (mesh, material) in model
        .meshes
        .iter()
        .filter(|mesh| !mesh.indices.is_empty())
        .zip(&mut scene.materials)
    {
        let native = &model.materials.records[usize::from(mesh.material)];
        material.additive_light = native.additive_light;
        material.alpha_cutoff = native.alpha_cutoff()?;
    }
    Ok(())
}

pub(crate) fn cook(source: &Source, library: &Path) -> Result<()> {
    let image = source.executable.as_ref();
    let atlases = effect_atlas::Directory::read(image)?;
    let residents = effect_atlas::residents(source, image)?;
    let directory = image.slice(0x8e6ee8, 97 * 4)?;
    let mut mappings = BTreeMap::new();
    let mut absent = Vec::new();
    let mut failures = Vec::new();
    let mut layers_count = 0;
    let mut cooked_count = 0;
    for (id, pointer) in directory.chunks_exact(4).enumerate() {
        let resource = image.text(pe::word(pointer, 0)?)?;
        ensure!(
            resource == format!("BG_{id:03}.PAC"),
            "Steam arena directory changed"
        );
        if !source.contains(resource)? {
            absent.push(id);
            continue;
        }
        let result = (|| -> Result<()> {
            let bytes = source.require(resource)?;
            let package = Package::parse(&bytes)?;
            ensure!(package.len() >= 11, "truncated arena member table");
            let data = source.require(package.reference(0)?.context("missing arena metadata")?)?;
            ensure!(data.len() >= 0x318, "truncated arena metadata");
            let animation_start = usize::from(data[0x304]);
            let scenery_end = if animation_start == 0 {
                package.len()
            } else {
                animation_start
            };
            ensure!(
                (11..=package.len()).contains(&scenery_end)
                    && scenery_end - 11 <= 32
                    && (animation_start == 0 || scenery_end - 11 <= 15),
                "invalid arena scenery directory"
            );
            let owner = document::Key::new(format!("battle/arenas/{}", name(id as u16)))?;
            let mut layers = Vec::new();
            let mut primary_joints = Vec::<String>::new();
            let mut background = None;
            for section in (1..5).chain(11..scenery_end) {
                let Some(resource) = package.reference(section)? else {
                    continue;
                };
                let slot = if section < 5 {
                    section - 1
                } else {
                    section - 7
                };
                let label = match slot {
                    0 => "background".into(),
                    1..=3 => format!("foreground-{slot}"),
                    _ => format!("scenery-{:02}", slot - 3),
                };
                let motion = if section < 5 {
                    package.reference(section + 4)?
                } else if animation_start != 0 && data[0x305 + section - 11] != u8::MAX {
                    package.reference(animation_start + usize::from(data[0x305 + section - 11]))?
                } else {
                    None
                };
                let (mut scene, model) =
                    model::cook(source, library, resource, owner.as_str(), &label)
                        .with_context(|| format!("arena {id} layer {label}"))?;
                scenery_materials(&mut scene, &model)?;
                if let Some(name) = motion {
                    let animation = Animation::read(&source.require(name)?)?;
                    // Secondary clips usually encode deltas against the background,
                    // even when a local ID coincides (Mithos). Arena 92's lights
                    // instead name their own rig. Require a single complete match.
                    let rig = background
                        .iter()
                        .chain([&model.rig])
                        .find(|rig| {
                            animation
                                .targets
                                .iter()
                                .all(|t| rig.animation_bindings.contains(&(t.kind, t.binding)))
                        })
                        .with_context(|| format!("arena {id} layer {label} cannot bind {name}"))?;
                    let skeleton = Skeleton::from_glb(&output::read(&library.join(&scene.mesh))?)?;
                    let clip = animation
                        .bind_from(rig, &model.rig, &skeleton)
                        .with_context(|| format!("arena {id} layer {label} motion {name}"))?;
                    let path = format!("{owner}/animations/{label}-0.glb");
                    output::write(&library.join(&path), &clip.encode(&skeleton)?)?;
                    scene.clips.push(output::clip(path, 0, None));
                }
                if slot == 0 {
                    primary_joints = model.rig.joint_names();
                    background = Some(model.rig);
                }
                scene.resource = slot.try_into()?;
                scene.autoplay = motion.is_some();
                for material in &mut scene.materials {
                    material.depth_write = slot == 0 || slot >= 3;
                    material.blend = true;
                }
                let settings = 0x2c + slot * 0xa8;
                let (flags, texture_animations) = if section < 5 {
                    (
                        data[settings + 0xa4],
                        texture_animations(&data[settings..], &model.materials.uv_images())?,
                    )
                } else {
                    (0, Vec::new())
                };
                ensure!(flags & !3 == 0, "unsupported arena layer flags {flags:#x}");
                let joint = if section >= 11 {
                    let expected = format!("kk{:02x}", section - 11);
                    Some(
                        primary_joints
                            .iter()
                            .find(|joint| joint.eq_ignore_ascii_case(&expected))
                            .with_context(|| {
                                format!("arena {id} has no scenery anchor {expected}")
                            })?
                            .clone(),
                    )
                } else {
                    None
                };
                layers.push(Layer {
                    name: label,
                    model: PreviewPart {
                        scene,
                        animation: motion.map(|_| 0),
                        attached_to: None,
                        additive: flags & 2 != 0,
                        uv_offsets: Vec::new(),
                    },
                    foreground: (1..=3).contains(&slot),
                    joint,
                    minimum_alpha: (slot >= 4 && data[0x2d6] != 0).then(|| data[0x2d8 + slot - 4]),
                    animation_rate: if motion.is_some() && section < 5 {
                        Some(f32::from_bits(pe::word(&data, settings + 0xa0)?))
                    } else {
                        None
                    },
                    texture_animations,
                });
            }
            ensure!(
                layers
                    .first()
                    .is_some_and(|layer| layer.name == "background"),
                "arena has no background"
            );
            let number = |at| -> Result<f32> { Ok(f32::from_bits(pe::word(&data, at)?)) };
            let vector =
                |at| -> Result<[f32; 3]> { Ok([number(at)?, number(at + 4)?, number(at + 8)?]) };
            let color = |at| -> Result<[u8; 4]> { Ok(data[at..at + 4].try_into()?) };
            let recurring = pe::half(&data, 0x2d4)?;
            let effects = effects(
                source,
                library,
                &package,
                &atlases,
                &residents,
                owner.as_str(),
            )?;
            ensure!(
                recurring == 0 || effects.is_some(),
                "recurring arena has no effect bank"
            );
            let fog_end = pe::half(&data, 0x302)?;
            let fog = if fog_end == 0 {
                None
            } else {
                Some(Fog {
                    color: color(0x2fc)?,
                    start: f32::from(pe::half(&data, 0x300)?),
                    end: f32::from(fog_end),
                })
            };
            let definition = Definition {
                unsupported_reason: None,
                light_position: vector(0)?,
                chain_acceleration: vector(12)?,
                actor_color: color(24)?,
                translation: vector(28)?,
                yaw_degrees: number(40)?,
                color: color(0x2f8)?,
                camera_pitch_offset: number(0x314)?,
                fixed_result_view: id == ArenaId::ToizeValleyMine2 as usize,
                layers,
                fade_step: if data[0x2d6] == 0 { 24 } else { data[0x2d6] },
                fog,
                effects,
                recurring_interval: (recurring != 0).then_some(recurring),
            };
            layers_count += definition.layers.len();
            output::resource(library, &owner, &definition)?;
            mappings.insert(id as u32, owner);
            cooked_count += 1;
            Ok(())
        })();
        if let Err(error) = result {
            eprintln!("  Arena {id}: {error:#}");
            failures.push(id);
        }
    }
    output::json(
        &library.join(document::MAPPINGS),
        &NativeBindings::new(mappings)?,
    )?;
    eprintln!(
        "  Battle arenas: {cooked_count} owners, {layers_count} layers; absent source packages: {absent:?}",
    );
    ensure!(
        failures.is_empty(),
        "arenas remain unconverted: {failures:?}"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arena_texture_motion_resolves_channels_and_keeps_the_native_clock() -> Result<()> {
        let mut data = [0; 0xa8];
        data[0xa5] = 2;
        data[..4].copy_from_slice(&[2, 4, 0, 0]);
        data[4..8].copy_from_slice(&0.125f32.to_le_bytes());
        data[8..12].copy_from_slice(&(-0.25f32).to_le_bytes());
        data[40..44].copy_from_slice(&[1, 2, 8, 8]);
        let images = BTreeMap::from([(4, BTreeSet::from([3]))]);
        let animations = texture_animations(&data, &images)?;
        assert_eq!(animations.len(), 1);
        let animation = &animations[0];
        assert_eq!(animation.texture, 3);
        assert_eq!(animation.interval, 1);
        assert_eq!(animation.offset(8), [1., -2.]);
        Ok(())
    }
}
