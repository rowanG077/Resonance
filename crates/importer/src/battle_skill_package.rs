//! The two stored battle skill packages, directly from the native archive.
//! Grand Fall has a model and projectile contacts; Falcon's Crest additionally
//! has a cut-in, a weapon and a larger effect bank.
use crate::{
    battle_effect_media, battle_effect_recipes, battle_equipment, battle_projectiles,
    battle_scene_package, dol, rel::Rel,
};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    battle_effect::{
        EffectOperation, ScheduledEvent,
        declaration::Declaration,
        document::{Artwork, Definition},
        visual::ParticleTexture,
    },
    battle_model::document::{Model, WeaponDefinition},
    battle_projectile::DamageKind,
    battle_scene::{Scene, SceneProjectile, Texture},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};
use symphonia_constants::BattleSkillId;

fn package(root: &Path, id: u16) -> Result<(Vec<u8>, Rel)> {
    // The technique table selects physical slots 1 and 2 for these two skills.
    // The REL contains the final native archive boundaries, including slot 0.
    let slot = match id {
        228 => 1,
        51 => 2,
        _ => anyhow::bail!("battle skill {id} has no stored package"),
    };
    let module = Rel::read(fs::read(root.join("disc1/files/US_r_Top2Btl.rel"))?)?;
    let directory = module.slice(5, 0x11c4, 16)?;
    let start = dol::u32(directory, slot * 4)? as usize;
    let archive = fs::read(root.join("disc1/files/BTL/BTLskill.dat"))?;
    let end = dol::u32(directory, (slot + 1) * 4)? as usize;
    ensure!(
        start < end && end <= archive.len(),
        "skill package exceeds archive"
    );
    Ok((archive[start..end].to_vec(), module))
}

fn models(
    package: &[u8],
    owner: &str,
    files: &mut Vec<(String, Vec<u8>)>,
) -> Result<BTreeMap<u8, Model>> {
    let mut models = BTreeMap::new();
    for slot in 0..10 {
        let field = 12 + slot * 4;
        let Some(source) = battle_scene_package::member(package, field)? else {
            continue;
        };
        // Motion and outline members need a separate rigged-model converter.
        for extra in [
            52 + slot * 4,
            92 + slot * 16,
            96 + slot * 16,
            100 + slot * 16,
            104 + slot * 16,
        ] {
            ensure!(
                battle_scene_package::member(package, extra)?.is_none(),
                "skill model {slot} has motion or outline artwork"
            );
        }
        let stem = format!("{owner}/models/model-{slot}-layer-0");
        let (glb, scene) = battle_effect_media::static_model(source, &stem, |path, pixels| {
            files.push((path.clone(), resonance_asset_writer::gpu::encode(&pixels)?));
            Ok(path)
        })?;
        files.push((scene.mesh.clone(), glb));
        models.insert(slot as u8, battle_effect_media::effect_model([scene]));
    }
    Ok(models)
}

fn projectiles(package: &[u8], module: &Rel) -> Result<Vec<SceneProjectile>> {
    let Some(rows) = battle_scene_package::member(package, 0xfc)? else {
        return Ok(Vec::new());
    };
    let length = rows.len() / 400 * 400;
    let start = dol::u32(package, 0xfc)? as usize;
    ensure!(
        length != 0
            && (length == rows.len()
                || start + rows.len() == (start + length).next_multiple_of(32)),
        "misaligned skill projectiles"
    );
    let parameters = battle_scene_package::member(package, 0x100)?
        .context("skill projectiles lack contact parameters")?;
    let start = dol::u32(parameters, 0)? as usize;
    let end = dol::u32(parameters, 4)? as usize;
    let rules = parameters
        .get(start..end)
        .context("skill contact rules exceed parameters")?;
    ensure!(
        rules.len().is_multiple_of(28),
        "misaligned skill contact rules"
    );
    let reset_scale = f32::from_bits(dol::u32(module.slice(4, 0xce8, 4)?, 0)?);
    ensure!(reset_scale.is_finite(), "invalid projectile reset scale");
    rows[..length]
        .as_chunks::<400>()
        .0
        .iter()
        .map(|row| -> Result<_> {
            let kind = match row[17] {
                0 => DamageKind::Slash,
                1 => DamageKind::Thrust,
                2 => DamageKind::Magic,
                value => anyhow::bail!("unknown skill projectile damage kind {value}"),
            };
            let mut projectile = battle_projectiles::scene_record(row, reset_scale)?;
            // Native response state can call into unprepared per-instance state.
            if projectile.motion.response.is_some() && row[0x14] != 0 {
                projectile.bindings.unsupported_reason =
                    Some("projectile response requires unsupported instance state".into());
            }
            let mut hit_errors = BTreeMap::new();
            let hits = rules
                .as_chunks::<28>()
                .0
                .iter()
                .enumerate()
                .map(
                    |(index, rule)| match battle_projectiles::scene_hit(rule, row[19]) {
                        Ok(mut hit) => {
                            hit.kind = kind;
                            Some(hit)
                        }
                        Err(error) => {
                            hit_errors.insert(index, format!("{error:#}"));
                            None
                        }
                    },
                )
                .collect::<Vec<_>>();
            let selected = usize::from(row[18]);
            let hit = hits.get(selected).copied().flatten();
            let unsupported_reason = hit.is_none().then(|| {
                format!(
                    "contact rule {selected}: {}",
                    hit_errors
                        .get(&selected)
                        .map(String::as_str)
                        .unwrap_or("missing contact rule")
                )
            });
            Ok(SceneProjectile {
                projectile,
                hit,
                hits,
                hit_errors,
                unsupported_reason,
            })
        })
        .collect()
}

fn effects(
    package: &[u8],
    owner: &str,
    models: BTreeMap<u8, Model>,
    files: &mut Vec<(String, Vec<u8>)>,
) -> Result<Definition> {
    let source =
        battle_scene_package::member(package, 4)?.context("skill effect bank is absent")?;
    let native = battle_effect_recipes::NativeBank::read(source)?;
    let mut programs = (0..native.program_count())
        .map(|index| {
            native.simple_program(index).or_else(|error| {
                // The authored file keeps a visible unsupported operation;
                // a failed native effect is never silently discarded.
                Ok(vec![ScheduledEvent {
                    at: 0,
                    operation: EffectOperation::Unsupported {
                        reason: format!("effect program {index}: {error:#}"),
                    },
                }])
            })
        })
        .collect::<Result<Vec<_>>>()?;
    for (index, program) in programs.iter_mut().enumerate() {
        let unsupported = program.iter().find_map(|event| {
            let EffectOperation::Spawn { particle, .. } = &event.operation else {
                return None;
            };
            match native.simple_particle(*particle) {
                Ok(Declaration::Particle { .. } | Declaration::ModelParticle { .. }) => None,
                Ok(_) => Some(format!(
                    "effect declaration {particle}: unsupported declaration"
                )),
                Err(error) => Some(format!("effect declaration {particle}: {error:#}")),
            }
        });
        if let Some(reason) = unsupported {
            *program = vec![ScheduledEvent {
                at: 0,
                operation: EffectOperation::Unsupported {
                    reason: format!("effect program {index}: {reason}"),
                },
            }];
        }
    }
    let mut strides = BTreeSet::new();
    let mut requested = BTreeSet::new();
    for ((slot, stride), selectors) in native.palette_requests(&programs)? {
        ensure!(slot == 6, "skill effect uses a non-scene texture atlas");
        strides.insert(stride);
        requested.extend(selectors.into_iter().map(|selector| (stride, selector)));
    }
    let tpl = battle_scene_package::member(package, 8)?.context("skill atlas is absent")?;
    let (textures, sets, images) =
        battle_scene_package::atlas(tpl, owner, 6, &strides, &requested)?;
    let (template_names, declarations) =
        battle_effect_recipes::name_programs(&native, &mut programs, &[], |actor, declaration| {
            if let Declaration::Particle { visual, .. } = declaration
                && let ParticleTexture::Atlas { palette_set, .. } = &mut visual.texture
            {
                *palette_set = *sets
                    .get(&native.actor(actor)?[6])
                    .context("skill effect palette binding is absent")?;
            }
            Ok(())
        })?;
    files.extend(images);
    Ok(Definition {
        programs,
        template_names,
        templates: declarations,
        artwork: Some(Artwork::from_models(
            BTreeMap::from([(6, textures)]),
            models,
        )?),
    })
}

fn cutin(
    package: &[u8],
    owner: &str,
    files: &mut Vec<(String, Vec<u8>)>,
) -> Result<Option<Texture>> {
    let Some(tpl) = battle_scene_package::member(package, 0x104)? else {
        return Ok(None);
    };
    let (texture, image) = battle_scene_package::cutin(tpl, owner, "skill")?;
    files.push(image);
    Ok(Some(texture))
}

fn weapon(
    package: &[u8],
    id: u16,
    owner: &str,
    files: &mut Vec<(String, Vec<u8>)>,
) -> Result<Option<WeaponDefinition>> {
    let Some(source) = battle_scene_package::member(package, 0x108)? else {
        return Ok(None);
    };
    let (weapon, media) = battle_equipment::convert_package(
        source,
        &format!("{owner}/weapon"),
        None,
        (crate::battle_trails::Family::Skill, id),
    )?;
    files.extend(media);
    Ok(Some(weapon))
}

/// Cook one selected native stored skill package to its editable scene and media.
pub fn cook(root: &Path, library: &Path, id: u16) -> Result<()> {
    let name = BattleSkillId::try_from(id)?
        .resource_name()
        .context("battle skill has no readable name")?;
    let owner = format!("battle/skills/{name}");
    let (package, module) = package(root, id)?;
    let mut files = Vec::new();
    let models = models(&package, &owner, &mut files)?;
    let effects = effects(&package, &owner, models, &mut files)?;
    let parameters = battle_scene_package::member(&package, 0x100)?
        .context("skill parameter block is absent")?;
    let scene: Scene<WeaponDefinition> = Scene {
        effects: Some(format!("{owner}/effects.jsonc")),
        unison: None,
        cutin: cutin(&package, &owner, &mut files)?,
        weapon: weapon(&package, id, &owner, &mut files)?,
        projectiles: projectiles(&package, &module)?,
        actions: Default::default(),
        actions_error: None,
        duration: dol::u16(parameters, 16)?,
        stage_color: None,
        camera: None,
        strike_points: Vec::new(),
        recovery_radius: None,
        spell_recipe: None,
    };
    for field in [0x10c, 0x110] {
        ensure!(
            battle_scene_package::member(&package, field)?.is_none(),
            "skill {id} has unsupported auxiliary member {field:#x}"
        );
    }
    files.push((
        format!("{owner}/scene.jsonc"),
        resonance_asset_writer::json::encode(&scene)?,
    ));
    files.push((
        format!("{owner}/effects.jsonc"),
        resonance_asset_writer::json::encode(&effects)?,
    ));
    battle_scene_package::publish_package(root, library, &owner, files)
}
