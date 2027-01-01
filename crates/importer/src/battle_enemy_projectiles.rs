//! Enemy-local 400-byte shots and authored emission edits.
use crate::{
    battle_enemy_media,
    battle_party_native::{HitRules, damage_kind},
    battle_projectiles::{self, Template},
    prelude::*,
    world_gpl, world_motion,
};
use glam::{EulerRot, Mat4, Quat, Vec3};
use resonance_content::{
    animation::{Motion, Skeleton},
    battle_effect::{
        EffectOperation, ParticleBirth, ParticleGeometry, declaration::Declaration,
        document::Definition,
    },
    battle_enemy::rules::Shot,
    battle_projectile::{Projectile, ProjectileBoneDirection, ProjectileMotion, ProjectileOrigin},
    media::{self, Reader},
};
use std::sync::Arc;

/// All contacts on the same actor share a single effect bank. A focused
/// update opens the published bank only when the first contact needs it.
pub(crate) struct Projectiles<'a> {
    pub package: Option<&'a [u8]>,
    pub read: &'a mut dyn Reader,
    pub name: &'a str,
    pub effects: Option<Definition>,
}

/// GameCube observations use curves from the package. Steam reads the
/// motion already bound to the contact model when importing its artwork.
pub fn inspect_enemy_projectiles(
    data: &[u8],
    original: u8,
    read: impl FnMut(&str) -> Result<Arc<[u8]>>,
) -> Result<Vec<Projectile>> {
    let name = symphonia_constants::MonsterId::try_from(original)?
        .resource_name()
        .context("enemy has no source name")?;
    let mut shots = Projectiles {
        package: Some(data),
        read: &mut media::plain(read),
        name,
        effects: None,
    };
    let rows =
        battle_enemy_media::member(data, 0x1c8)?.context("missing enemy projectile table")?;
    (rows.len() % 400 == 0).require("truncated enemy projectile table")?;
    read_rows(rows.as_chunks::<400>().0.iter().copied(), |mut row| {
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
        shots.record(&row, model_missile(&row)?)
    })
}

/// Bake the same bound animation that the shared model player will draw.
fn contact_points(
    skeleton: &Skeleton,
    motion: &Motion,
    bones: &[u16],
    lifetime: u32,
) -> Result<Vec<Vec<[f32; 3]>>> {
    let end = lifetime.min((motion.duration_frames * 2.).ceil() as u32);
    read_rows(0..=end, |age| {
        read_rows(bones.iter(), |&bone| {
            skeleton.sample_point(
                motion,
                (age as f32 * 0.5).min(motion.duration_frames),
                bone,
                [0.; 3],
            )
        })
    })
}

fn plain_layout(row: &Template) -> bool {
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

fn model_missile(row: &Template) -> Result<bool> {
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
) -> Result<(Template, u8, bool)> {
    (contact.len() >= 32
        && contact[2] == 254
        && contact[3] == 1
        && contact[6..18].iter().all(|&v| v == 0)
        && contact[19..22].iter().all(|&v| v == 0)
        && contact[24..32].iter().all(|&v| v == 0))
    .require("unsupported enemy projectile emission")?;
    let mut row =
        *crate::le::row::<400>(table, contact[4]).context("missing enemy projectile template")?;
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
                let bytes = le::chunk::<12>(source, cursor + 4)
                    .context("truncated enemy projectile vector edit")?;
                le::Floats(bytes, "enemy projectile").vector::<3>(0)?;
                row[target..target + 12].copy_from_slice(bytes);
                cursor += 16;
            }
            (2, 0x13) => {
                recoil = u8::try_from(word(source, cursor + 4)?)
                    .context("projectile recoil exceeds byte")?;
                cursor += 8;
            }
            (4, 0x24 | 0x2c | 0x30 | 0x60 | 0x68) => {
                let value = le::Floats(source, "enemy projectile").get(cursor + 4)?;
                row[target..target + 4].copy_from_slice(&value.to_le_bytes());
                cursor += 8;
            }
            (5, 0x5d) => {
                row[0x5d] = u8::try_from(word(source, cursor + 4)?)
                    .context("projectile effect member exceeds byte")?;
                cursor += 8;
            }
            _ => bail!("unsupported projectile modifier {operation} at {target:#x}"),
        }
    }
    bail!("unterminated enemy projectile modifiers")
}

impl Projectiles<'_> {
    fn record(&mut self, row: &Template, missile: bool) -> Result<Projectile> {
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
            (matches!(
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
                || ballistic_weapon)
                .require_with(|| {
                    format!("unsupported projectile point-history controller {flags:#x}")
                })?;
            // The ordinary 0x7209/0 flight allocates a colored history buffer
            // but submits only its authored birth and trail effects.
            (missile
                || ballistic_weapon
                || (flags == 0x7209 && row[0x9c] == 0)
                || row[0x8c..0x90] == [0; 4]
                || row[0x8c..0x90] == [48, 48, 96, 255])
            .require("projectile point-history drawing is not prepared")?;
        }
        (!model_contact || matches!(flags, 0x809 | 0x849))
            .require_with(|| format!("unsupported model-contact controller {flags:#x}"))?;
        (matches!(row[0x9c], 0 | 2 | 4)
            || matches!(
                (flags, row[0x9c]),
                (1, 5) | (0x16005 | 0x16015, 6) | (0x409, 10)
            ))
        .require("unsupported enemy projectile update mode")?;
        let normalized = flags
            & !(0x4000
                | 0x800
                | if bone_launch { 0x20000 } else { 0 }
                | if target_floor { 0x80 } else { 0 }
                | if ground_ricochet { 0x8000 } else { 0 });
        let mode = match row[0x9c] {
            5 | 6 | 10 => 4,
            mode => mode,
        };
        let mut shot =
            battle_projectiles::decode(row, 1., normalized, mode, bone_launch || ballistic_weapon)?;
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
            shot.motion.contact_path = self.model_contact_path(row, &shot)?;
        }
        Ok(shot)
    }

    fn model_contact_path(
        &mut self,
        row: &Template,
        shot: &Projectile,
    ) -> Result<Vec<Vec<[f32; 3]>>> {
        let flags = word(row, 8)?;
        let grounded = flags == 0x849 && row[0x16] == 1 && shot.clamp_ground;
        let early = grounded && shot.active == Some([0, 50]);
        let tentacle = grounded && shot.active == Some([10, 24]) && shot.lifetime == Some(46);
        (flags == 0x809 || early || tentacle)
            .require_with(|| format!("unsupported model-contact selection {flags:#x}"))?;
        (shot.velocity == [0.; 3]
            && shot.acceleration == [0.; 3]
            && shot.motion == ProjectileMotion::default()
            && shot.contact.offset == [0.; 3]
            && shot.bindings.birth_effect.bank == 2)
            .require("moving model contact is not prepared")?;
        let lifetime = shot.lifetime.context("model contact needs a lifetime")?;
        let read = &mut *self.read;
        if self.effects.is_none() {
            let path = format!("battle/enemies/{}/effects/effects.jsonc", self.name);
            self.effects = Some(
                resonance_content::library::decode(&read.read(&path)?)
                    .with_context(|| format!("missing native-cooked {path}"))?,
            );
        }
        let effect = self.effects.as_ref().unwrap();
        let index = usize::from(shot.bindings.birth_effect.member);
        let program = lookup!(effect.programs[index] => "missing projectile effect program")?;
        let mut selected = None;
        for event in program {
            (!matches!(event.operation, EffectOperation::SetMotion { .. }))
                .require("scheduled model motion is not prepared")?;
            let EffectOperation::Spawn {
                particle, birth, ..
            } = &event.operation
            else {
                continue;
            };
            let Some(Declaration::ModelParticle {
                template, binding, ..
            }) = effect.actors.get(usize::from(*particle))
            else {
                continue;
            };
            (selected.is_none() && event.at == 0 && **birth == ParticleBirth::default())
                .require("model contact needs one immediate unmodified model")?;
            selected = Some((template, binding));
        }
        let (template, binding) = selected.context("missing projectile contact model")?;
        (binding.slot < 6 && binding.animation == Some(0) && !binding.repeat)
            .require("unsupported model-contact animation binding")?;
        (!tentacle || matches!(binding.slot, 4 | 5))
            .require("tentacle contact needs its projectile-owned model")?;
        let state = &template.state;
        let ParticleGeometry::Size {
            value,
            velocity,
            acceleration,
        } = &state.geometry
        else {
            bail!("model contact needs a fixed size")
        };
        (template.follow_origin
            && !template.follow_orientation
            && template.lifetime.is_none()
            && template.model_elevation.is_none()
            && template.ground_restitution.is_none()
            && [
                state.offset,
                state.velocity,
                state.acceleration,
                state.angular_velocity,
                state.orbit,
                template.jerk,
                template.orbit_velocity,
                *velocity,
                *acceleration,
            ]
            .into_iter()
            .all(|v| v == [0.; 3]))
        .require("animated particle transforms in model contact")?;
        let art = effect.art.as_ref().context("effect bank has no artwork")?;
        let model = lookup!(art.models[&binding.slot] => "missing contact model slot")?;
        let scene = &lookup!(model.layers[0] => "contact model has no layers")?.scene;
        resonance_content::validate_asset_path(&scene.mesh)?;
        let glb = read.read(&scene.mesh)?;
        let skeleton = Skeleton::from_glb(&glb)?;
        let joints = skeleton.bones.iter().enumerate().filter(|(_, bone)| {
            bone.name
                .get(..5)
                .is_some_and(|s| s.eq_ignore_ascii_case("at00_"))
        });
        let bones = map_rows(joints, |(index, _)| index as u16);
        native! {
            check !bones.is_empty(), "contact model has no at00_ attachment joints";
            check !tentacle || bones.len() == 1, "tentacle contact needs one attachment";
            check row[0x16] == 1 || bones.len() == 1, "ambiguous model-contact joint selection";
        }
        shot.active
            .map_or(bones.len() == 1, |[start, _]| {
                start >= 2 || (early && bones.len() == 1)
            })
            .require("early model contact is not prepared")?;
        let mut clips = scene.clips.iter().filter(|clip| clip.resource_slot == 0);
        let clip = clips
            .next()
            .context("contact model has no animation slot 0")?;
        clips
            .next()
            .is_none()
            .require("ambiguous model-contact animation")?;
        resonance_content::animation::validate_reference(&clip.motion)?;
        let mut positions = if let Some(data) = self.package {
            let field =
                |base| battle_enemy_media::member(data, base + usize::from(binding.slot) * 4);
            let source_model = field(0x180)?.context("missing fixture contact model")?;
            let source_motion = field(0x1b0)?.context("missing fixture contact motion")?;
            let bindings = world_gpl::animation_bindings(source_model)?;
            world_motion::sample_bound_points(
                source_motion,
                &skeleton,
                &bindings,
                &bones,
                lifetime,
            )?
        } else {
            let motion = clip.read_for_skeleton(read, &skeleton)?;
            contact_points(&skeleton, &motion, &bones, lifetime)?
        };
        let [x, y, z] = state.angles.map(f32::to_radians);
        let transform = Mat4::from_scale_rotation_translation(
            Vec3::from_array(*value),
            Quat::from_euler(EulerRot::ZYX, z, y, x),
            Vec3::ZERO,
        );
        for point in positions.iter_mut().flatten() {
            *point = transform
                .transform_point3(Vec3::from_array(*point))
                .to_array();
        }
        Ok(positions)
    }

    /// A policy may select a second local effect program for the same stationary
    /// model contact (Plantix's paired ground eruptions).
    pub fn with_model_effect(&mut self, template: &Template, member_id: u8) -> Result<Projectile> {
        let mut row = *template;
        (word(&row, 8)? & 0x800 != 0).require("model effect variant needs a model contact")?;
        row[0x5d] = member_id;
        self.record(&row, model_missile(&row)?)
    }

    /// Convert one emitted shot for the owning action.
    pub fn projectile(
        &mut self,
        table: &[u8],
        modifiers: Option<&[u8]>,
        contact: &[u8],
        hits: HitRules<'_>,
    ) -> Result<Shot> {
        let (row, recoil, missile) = modified(table, modifiers, contact)?;
        let mut definition = self.record(&row, missile)?;
        if definition.motion.origin != ProjectileOrigin::TargetFloor {
            definition.motion.origin = if contact[5] == 0 {
                ProjectileOrigin::Actor
            } else {
                ProjectileOrigin::Bone(contact[5])
            };
        }
        let kind = damage_kind(row[0x11])?;
        let (hit, feedback) = hits.projectile(contact[18], kind, recoil, true)?;
        Ok(Shot {
            definition,
            hit,
            feedback,
        })
    }
}
