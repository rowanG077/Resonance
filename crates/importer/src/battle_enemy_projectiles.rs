//! Enemy-local 400-byte shots and authored emission edits.
use crate::{
    battle_enemy_media,
    battle_party_native::{damage_kind, hit_rule},
    battle_projectiles,
    le::{half, word},
    world_gpl, world_motion,
};
use anyhow::{Context, Result, ensure};
use glam::{EulerRot, Mat4, Quat, Vec3};
use resonance_content::{
    animation::{Motion, NamedMotion, Skeleton},
    battle_effect::{
        EffectOperation, ParticleBirth, ParticleGeometry, declaration::Declaration,
        document::Definition,
    },
    battle_enemy::rules::Shot,
    battle_martial::ProjectileFeedback,
    battle_projectile::{Projectile, ProjectileBoneDirection, ProjectileMotion, ProjectileOrigin},
};
use std::{path::Path, sync::Arc};
type Reader<'a> = dyn FnMut(&str) -> Result<Arc<[u8]>> + 'a;

/// GameCube observations use curves from the package. Steam reads the
/// motion already bound to the contact model when importing its artwork.
pub fn inspect_enemy_projectiles(
    data: &[u8],
    original: u8,
    mut read: impl FnMut(&str) -> Result<Arc<[u8]>>,
) -> Result<Vec<Projectile>> {
    let name = symphonia_constants::MonsterId::try_from(original)?
        .resource_name()
        .context("enemy has no source name")?;
    let rows =
        battle_enemy_media::member(data, 0x1c8)?.context("missing enemy projectile table")?;
    ensure!(rows.len() % 400 == 0, "truncated enemy projectile table");
    rows.as_chunks::<400>()
        .0
        .iter()
        .copied()
        .map(|mut row| {
            // Diagnostics may still inspect original big-endian disc fixtures.
            for at in [0xc, 0x84, 0x86, 0x90] {
                row[at..at + 2].reverse();
            }
            for at in [8, 0x94]
                .into_iter()
                .chain((0x24..0x58).step_by(4))
                .chain((0x60..0x84).step_by(4))
            {
                row[at..at + 4].reverse();
            }
            record(&row, model_missile(&row)?, Some(data), &mut read, name)
        })
        .collect()
}

fn finite(row: &[u8], at: usize) -> Result<f32> {
    let value = f32::from_bits(word(row, at)?);
    ensure!(value.is_finite(), "non-finite enemy projectile at {at:#x}");
    Ok(value)
}

/// Bake the same bound animation that the shared model player will draw.
fn contact_points(
    skeleton: &Skeleton,
    motion: &Motion,
    bones: &[u16],
    lifetime: u32,
) -> Result<Vec<Vec<[f32; 3]>>> {
    let end = lifetime.min((motion.duration_frames * 2.).ceil() as u32);
    (0..=end)
        .map(|age| {
            bones
                .iter()
                .map(|&bone| {
                    skeleton.sample_point(
                        motion,
                        (age as f32 * 0.5).min(motion.duration_frames),
                        bone,
                        [0.; 3],
                    )
                })
                .collect()
        })
        .collect()
}

fn plain_layout(row: &[u8; 400]) -> bool {
    [
        0..8,
        0x10..0x11,
        0x18..0x24,
        0x58..0x5c,
        0x93..0x94,
        0x9d..400,
    ]
    .into_iter()
    .all(|range| row[range].iter().all(|&byte| byte == 0))
}

fn model_missile(row: &[u8; 400]) -> Result<bool> {
    let flags = word(row, 8)? & !0x10;
    Ok(plain_layout(row)
        && row[0x4c..0x5c] == [0; 16]
        && row[0x6c..0x88] == [0; 28]
        && row[0x90..0x94] == [0; 4]
        && row[0x9a..0x9c] == [0; 2]
        && match (flags, row[0x9c]) {
            (0x4201, 2) => {
                row[0x14..0x18] == [0; 4] && row[0x60..0x6c] == [0; 12] && row[0x94..0x9a] == [0; 6]
            }
            (0x16005, 6) => row[0x14..0x18] == [0, 0, 1, 0] && row[0x30..0x3c] == [0; 12],
            _ => false,
        })
}

/// The emission's modifier stream changes a private copy of its template. No
/// authored template or another shot is rewritten in the cooked library.
fn modified(
    table: &[u8],
    modifiers: Option<&[u8]>,
    contact: &[u8],
) -> Result<([u8; 400], u8, bool)> {
    ensure!(
        contact.len() >= 32
            && contact[2] == 254
            && contact[3] == 1
            && contact[6..18].iter().all(|&v| v == 0)
            && contact[19..22].iter().all(|&v| v == 0)
            && contact[24..32].iter().all(|&v| v == 0),
        "unsupported enemy projectile emission"
    );
    let at = usize::from(contact[4]) * 400;
    let mut row: [u8; 400] = table
        .get(at..at + 400)
        .context("missing enemy projectile template")?
        .try_into()?;
    let missile = model_missile(&row)?;
    let mut recoil = row[0x13];
    let offset = usize::from(half(contact, 22)?);
    if offset == 0 {
        return Ok((row, recoil, missile));
    }
    let source = modifiers.context("missing enemy projectile modifiers")?;
    let mut cursor = offset;
    for _ in 0..64 {
        let operation = half(source, cursor)?;
        if operation == 0 {
            return Ok((row, recoil, missile));
        }
        let target = usize::from(half(source, cursor + 2)?);
        match (operation, target) {
            (1, 0x24 | 0x30 | 0x60 | 0x6c) => {
                let bytes = source
                    .get(cursor + 4..cursor + 16)
                    .context("truncated enemy projectile vector edit")?;
                for component in (0..12).step_by(4) {
                    finite(bytes, component)?;
                }
                row[target..target + 12].copy_from_slice(bytes);
                cursor += 16;
            }
            (2, 0x13) => {
                recoil = u8::try_from(word(source, cursor + 4)?)
                    .context("projectile recoil exceeds byte")?;
                cursor += 8;
            }
            (4, 0x24 | 0x2c | 0x30 | 0x60 | 0x68) => {
                finite(source, cursor + 4)?;
                row[target..target + 4].copy_from_slice(
                    source
                        .get(cursor + 4..cursor + 8)
                        .context("truncated enemy projectile scalar edit")?,
                );
                cursor += 8;
            }
            (5, 0x5d) => {
                row[0x5d] = u8::try_from(word(source, cursor + 4)?)
                    .context("projectile effect member exceeds byte")?;
                cursor += 8;
            }
            _ => anyhow::bail!("unsupported projectile modifier {operation} at {target:#x}"),
        }
    }
    anyhow::bail!("unterminated enemy projectile modifiers")
}

fn record(
    row: &[u8; 400],
    missile: bool,
    package: Option<&[u8]>,
    read: &mut Reader<'_>,
    name: &str,
) -> Result<Projectile> {
    let flags = word(row, 8)? & !0x10;
    let model_contact = flags & 0x800 != 0;
    let point_history = flags & 0x4000 != 0;
    let bone_launch = flags & 0x20000 != 0 && row[0x9a] != row[0x9b];
    let plain_layout = plain_layout(row);
    let ballistic_weapon =
        flags == 0x7209 && row[0x9c] == 4 && row[0x9a] != 0 && row[0x9b] != 0 && plain_layout;
    let target_floor = flags == 0x489
        && matches!(row[0x9c], 0 | 2)
        && row[0x24..0x3c].iter().all(|&v| v == 0)
        && row[0x6c..0x78].iter().all(|&v| v == 0);
    let ground_ricochet = flags == 0xf209 && row[0x9c] == 2 && row[0x8c..0x90] == [0; 4];
    // Point-history is an allocated draw buffer, not a submitted emitter. It
    // is safe to discard only for the native ordinary-flight recipes.
    if point_history {
        ensure!(
            matches!(
                (flags, row[0x9c]),
                (0x4209 | 0x7209, 0 | 2)
                    | (0x6209 | 0x7229, 2)
                    | (0x620a, 2)
                    | (0x214209, 4)
                    | (0x4211, 2)
                    | (0x16015, 6)
            ) || bone_launch
                || ground_ricochet
                || missile
                || ballistic_weapon,
            "unsupported projectile point-history controller {flags:#x}"
        );
        // The ordinary 0x7209/0 flight allocates a colored history buffer
        // but submits only its authored birth and trail effects.
        ensure!(
            missile
                || ballistic_weapon
                || (flags == 0x7209 && row[0x9c] == 0)
                || row[0x8c..0x90] == [0; 4]
                || row[0x8c..0x90] == [48, 48, 96, 255],
            "projectile point-history drawing is not prepared"
        );
    }
    ensure!(
        !model_contact || matches!(flags, 0x809 | 0x849),
        "unsupported model-contact controller {flags:#x}"
    );
    ensure!(
        matches!(row[0x9c], 0 | 2 | 4)
            || matches!(
                (flags, row[0x9c]),
                (1, 5) | (0x16005 | 0x16015, 6) | (0x409, 10)
            ),
        "unsupported enemy projectile update mode"
    );
    let mut plain = *row;
    let normalized = flags
        & !(0x4000
            | 0x800
            | if bone_launch { 0x20000 } else { 0 }
            | if target_floor { 0x80 } else { 0 }
            | if ground_ricochet { 0x8000 } else { 0 });
    plain[8..12].copy_from_slice(&normalized.to_le_bytes());
    if bone_launch || ballistic_weapon {
        plain[0x9a..0x9c].fill(0);
    }
    if matches!(row[0x9c], 5 | 6 | 10) {
        plain[0x9c] = 4;
    }
    let mut shot = battle_projectiles::scene_record(&plain, 1.)?;
    if target_floor {
        shot.motion.origin = ProjectileOrigin::TargetFloor;
    }
    if bone_launch {
        shot.motion.bone_direction = Some(ProjectileBoneDirection {
            from: row[0x9b],
            to: row[0x9a],
        });
    }
    if ground_ricochet {
        shot.motion
            .response
            .as_mut()
            .context("ground ricochet has no response")?
            .ground_ricochet = true;
    }
    if model_contact {
        shot.motion.contact_path = model_contact_path(row, &shot, package, read, name)?;
    }
    Ok(shot)
}

fn model_contact_path(
    row: &[u8; 400],
    shot: &Projectile,
    package: Option<&[u8]>,
    read: &mut Reader<'_>,
    name: &str,
) -> Result<Vec<Vec<[f32; 3]>>> {
    let flags = word(row, 8)?;
    let grounded = flags == 0x849 && row[0x16] == 1 && shot.clamp_ground;
    let early = grounded && shot.active == Some([0, 50]);
    let tentacle = grounded && shot.active == Some([10, 24]) && shot.lifetime == Some(46);
    ensure!(
        flags == 0x809 || early || tentacle,
        "unsupported model-contact selection {flags:#x}"
    );
    ensure!(
        shot.velocity == [0.; 3]
            && shot.acceleration == [0.; 3]
            && shot.motion == ProjectileMotion::default()
            && shot.contact.offset == [0.; 3]
            && shot.bindings.birth_effect.bank == 2,
        "moving model contact is not prepared"
    );
    let lifetime = shot.lifetime.context("model contact needs a lifetime")?;
    let effect_path = format!("battle/enemies/{name}/effects/effects.jsonc");
    let effect: Definition = resonance_content::library::decode(&read(&effect_path)?)
        .with_context(|| format!("missing native-cooked {effect_path}"))?;
    let program = effect
        .programs
        .get(usize::from(shot.bindings.birth_effect.member))
        .context("missing projectile effect program")?;
    let mut selected = None;
    for event in program {
        ensure!(
            !matches!(event.operation, EffectOperation::SetMotion { .. }),
            "scheduled model motion is not prepared"
        );
        let EffectOperation::Spawn {
            particle, birth, ..
        } = &event.operation
        else {
            continue;
        };
        let Some(Declaration::ModelParticle {
            template, binding, ..
        }) = effect.templates.get(usize::from(*particle))
        else {
            continue;
        };
        ensure!(
            selected.is_none() && event.at == 0 && **birth == ParticleBirth::default(),
            "model contact needs one immediate unmodified model"
        );
        selected = Some((template, binding));
    }
    let (template, binding) = selected.context("missing projectile contact model")?;
    ensure!(
        binding.slot < 6 && binding.animation == Some(0) && !binding.repeat,
        "unsupported model-contact animation binding"
    );
    ensure!(
        !tentacle || matches!(binding.slot, 4 | 5),
        "tentacle contact needs its projectile-owned model"
    );
    let ParticleGeometry::Size {
        value,
        velocity,
        acceleration,
    } = &template.state.geometry
    else {
        anyhow::bail!("model contact needs a fixed size")
    };
    ensure!(
        template.follow_origin
            && !template.follow_orientation
            && template.lifetime.is_none()
            && template.model_elevation.is_none()
            && template.ground_restitution.is_none()
            && [
                template.state.offset,
                template.state.velocity,
                template.state.acceleration,
                template.state.angular_velocity,
                template.state.orbit,
                template.jerk,
                template.orbit_velocity,
                *velocity,
                *acceleration
            ]
            .into_iter()
            .all(|v| v == [0.; 3]),
        "animated particle transforms in model contact"
    );
    let model = effect
        .artwork
        .as_ref()
        .context("effect bank has no artwork")?
        .models
        .get(&binding.slot)
        .context("missing contact model slot")?;
    let scene = &model
        .layers
        .first()
        .context("contact model has no layers")?
        .scene;
    resonance_content::validate_asset_path(&scene.mesh)?;
    let glb = read(&scene.mesh)?;
    let skeleton = Skeleton::from_glb(&glb)?;
    let bones = skeleton
        .bones
        .iter()
        .enumerate()
        .filter(|(_, bone)| bone.name.to_ascii_lowercase().starts_with("at00_"))
        .map(|(index, _)| index as u16)
        .collect::<Vec<_>>();
    ensure!(
        !bones.is_empty(),
        "contact model has no at00_ attachment joints"
    );
    ensure!(
        !tentacle || bones.len() == 1,
        "tentacle contact needs one attachment"
    );
    ensure!(
        row[0x16] == 1 || bones.len() == 1,
        "ambiguous model-contact joint selection"
    );
    ensure!(
        shot.active.map_or(bones.len() == 1, |[start, _]| {
            start >= 2 || (early && bones.len() == 1)
        }),
        "early model contact is not prepared"
    );
    let clip = scene
        .clips
        .iter()
        .find(|clip| clip.resource_slot == 0)
        .context("contact model has no animation slot 0")?;
    ensure!(
        scene
            .clips
            .iter()
            .filter(|other| other.resource_slot == 0)
            .count()
            == 1,
        "ambiguous model-contact animation"
    );
    resonance_content::validate_asset_path(&clip.motion)?;
    let bytes = read(&clip.motion)?;
    let positions = if let Some(data) = package {
        let source_model = battle_enemy_media::member(data, 0x180 + usize::from(binding.slot) * 4)?
            .context("missing fixture contact model")?;
        let source_motion =
            battle_enemy_media::member(data, 0x1b0 + usize::from(binding.slot) * 4)?
                .context("missing fixture contact motion")?;
        let bindings = world_gpl::animation_bindings(source_model)?;
        world_motion::sample_bound_points(source_motion, &skeleton, &bindings, &bones, lifetime)?
    } else {
        let names = skeleton
            .bones
            .iter()
            .map(|bone| bone.name.clone())
            .collect::<Vec<_>>();
        let motion = NamedMotion::decode(&bytes)?.bind(&names, &clip.joints)?;
        contact_points(&skeleton, &motion, &bones, lifetime)?
    };
    let [x, y, z] = template.state.angles.map(f32::to_radians);
    let transform = Mat4::from_scale_rotation_translation(
        Vec3::from_array(*value),
        Quat::from_euler(EulerRot::ZYX, z, y, x),
        Vec3::ZERO,
    );
    Ok(positions
        .into_iter()
        .map(|points| {
            points
                .into_iter()
                .map(|point| {
                    transform
                        .transform_point3(Vec3::from_array(point))
                        .to_array()
                })
                .collect()
        })
        .collect::<Vec<_>>())
}

/// A policy may select a second local effect program for the same stationary
/// model contact (Plantix's paired ground eruptions).
pub fn with_model_effect(
    template: &[u8; 400],
    member_id: u8,
    library: &Path,
    name: &str,
) -> Result<Projectile> {
    let mut row = *template;
    ensure!(
        word(&row, 8)? & 0x800 != 0,
        "model effect variant needs a model contact"
    );
    row[0x5d] = member_id;
    record(
        &row,
        model_missile(&row)?,
        None,
        &mut |path| Ok(crate::authoring::read_document(library, path)?.into()),
        name,
    )
}

/// Convert one emitted shot for the owning action.
pub fn projectile(
    table: &[u8],
    modifiers: Option<&[u8]>,
    contact: &[u8],
    hits: &[u8],
    library: &Path,
    name: &str,
) -> Result<Shot> {
    let (row, recoil, missile) = modified(table, modifiers, contact)?;
    let mut definition = record(
        &row,
        missile,
        None,
        &mut |path| Ok(crate::authoring::read_document(library, path)?.into()),
        name,
    )?;
    if definition.motion.origin != ProjectileOrigin::TargetFloor {
        definition.motion.origin = if contact[5] == 0 {
            ProjectileOrigin::Actor
        } else {
            ProjectileOrigin::Bone(contact[5])
        };
    }
    let kind = damage_kind(row[0x11])?;
    let at = usize::from(contact[18]) * 28;
    let mut hit: [u8; 28] = hits
        .get(at..at + 28)
        .context("missing enemy projectile hit")?
        .try_into()?;
    // Bank two explicitly names this enemy's own effect bank, which is the
    // ordinary owner-relative bank in the cooked hit definition.
    if hit[22] != 0 && hit[24] == 2 {
        hit[24] = 0;
    }
    let flags = half(&hit, 0)?;
    let sound = half(&hit, 16)?;
    let feedback = if hit[24] == 1 {
        ensure!(
            hit[22] != 0 || sound == 0 || flags & 0x800 == 0,
            "martial projectile guard sound without effect"
        );
        let feedback = (hit[22] != 0).then_some(ProjectileFeedback {
            effect: u16::from(hit[22]),
            sound,
            on_guard: flags & 0x800 != 0,
        });
        hit[..2].copy_from_slice(&(flags & !0x800).to_le_bytes());
        hit[16..18].fill(0);
        hit[22] = 0;
        hit[24] = 0;
        feedback
    } else {
        None
    };
    let mut hit = hit_rule(&hit, 0, kind, recoil)?;
    ensure!(!hit.capture, "projectile cannot capture a melee body");
    if feedback.is_none() && sound != 0 {
        hit.sound = Some(sound);
    }
    Ok(Shot {
        definition,
        hit,
        feedback,
    })
}
