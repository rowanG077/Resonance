//! The resident battle projectile table directly into one editable document.
use crate::le::{signed, word};
use anyhow::{Result, ensure};
use resonance_content::battle_projectile::{
    Contact, Effect, HitShape, Projectile, ProjectileDeparture, ProjectileMotion,
    ProjectileResponse, ProjectileShadow, ProjectileSteering, ProjectileVelocityReset,
    RecoilDirection,
};

fn float(data: &[u8], at: usize) -> Result<f32> {
    let value = f32::from_bits(word(data, at)?);
    ensure!(value.is_finite(), "non-finite projectile value at {at:#x}");
    Ok(value)
}

fn vector<const N: usize>(data: &[u8], at: usize) -> Result<[f32; N]> {
    let mut values = [0.; N];
    for (index, value) in values.iter_mut().enumerate() {
        *value = float(data, at + index * 4)?;
    }
    Ok(values)
}

fn effect(row: &[u8], at: usize) -> Effect {
    Effect {
        bank: row[at],
        member: row[at + 1],
    }
}

/// Decode one native 400-byte projectile row shared by resident spells and
/// stored battle scenes. The caller supplies the acceleration reset scale.
pub fn scene_record(row: &[u8], reset_scale: f32) -> Result<Projectile> {
    ensure!(row.len() == 400, "invalid projectile record size");
    ensure!(
        [0..8, 0x10..0x11, 0x18..0x24, 0x58..0x5c, 0x9e..400]
            .into_iter()
            .all(|range| row[range].iter().all(|&byte| byte == 0)),
        "projectile has unsupported instance state"
    );
    let flags = word(row, 8)? & !0x10; // Native standard declaration bit.
    let ground_lance = flags == 0xd0609 && row[0x9c] == 4 && row[0x14..0x18] == [1, 0, 1, 0];
    let departure = flags == 0x0200_1049 && row[0x9c] == 0 && row[0x14..0x18] == [1, 0, 0, 0];
    let clashing_flight = flags == 0x620a && row[0x9c] == 2 && row[0x14] == 1;
    ensure!(
        // 0x4000 allocates native point history; authored birth/trail effects
        // already carry the editable visual and the history is never submitted.
        // Enemy-local records use the same clash, steering and ricochet bits
        // that the direct fields below already represent.
        flags & !(0x1f9_367f | 0x4000) == 0 || ground_lance || departure || clashing_flight,
        "unsupported projectile controller {flags:#x}"
    );
    ensure!(
        matches!(row[0x9c], 0 | 2 | 4) && row[0x9a..0x9c] == [0; 2],
        "unsupported projectile motion mode"
    );
    let active_start = signed(row, 0x84)?;
    let active_duration = signed(row, 0x86)?;
    ensure!(
        active_start >= 0 && active_duration >= 0,
        "invalid projectile active interval"
    );
    let trail = effect(row, 0x5e);
    let trail_interval = if trail.member != 0 {
        ensure!(row[0x92] == 4, "unsupported periodic effect mode");
        let interval = signed(row, 0x90)?;
        ensure!(interval > 0, "invalid periodic effect interval");
        Some(interval as u32)
    } else {
        None
    };
    let lifetime = signed(row, 0xc)?;
    ensure!(lifetime >= 0, "invalid projectile lifetime");
    let radius = float(row, 0x44)?;
    let shape = match row[0x15] {
        0 => HitShape::Box,
        1 => HitShape::Cylinder,
        3 => HitShape::Ring {
            width: float(row, 0x4c)?,
        },
        4 => HitShape::Sphere,
        kind => anyhow::bail!("unsupported projectile contact shape {kind}"),
    };
    let response = (flags & 0x101020 != 0 && !departure)
        .then(|| -> Result<_> {
            Ok(ProjectileResponse {
                bounce: flags & 0x20 != 0,
                ricochet: flags & 0x1000 != 0,
                ricochet_on_deflect: flags & 0x100000 != 0,
                ground_ricochet: false,
                restitution: float(row, 0x40)?,
            })
        })
        .transpose()?;
    let steering = (flags & 0x400004 != 0)
        .then(|| -> Result<_> {
            Ok(ProjectileSteering {
                blend: float(row, 0x94)?,
                start: u32::from(row[0x99]),
                end: (row[0x98] != 0).then_some(u32::from(row[0x98])),
                planar: flags & 0x400000 != 0,
            })
        })
        .transpose()?;
    let velocity_reset = (row[0x9d] != 0).then_some(ProjectileVelocityReset {
        age: u32::from(row[0x9d]),
        acceleration_scale: reset_scale,
    });
    let recoil_direction = match row[0x16] {
        0 => RecoilDirection::Travel,
        1 => RecoilDirection::AwayFromOwner,
        2 => RecoilDirection::AwayFromContact,
        3 => RecoilDirection::TowardContact,
        4 => RecoilDirection::None,
        kind => anyhow::bail!("unsupported projectile recoil direction {kind}"),
    };
    Ok(Projectile {
        lifetime: (lifetime > 0).then_some(lifetime as u32),
        velocity: vector(row, 0x24)?,
        acceleration: vector(row, 0x30)?,
        clamp_ground: flags & 0x40 != 0,
        active: (active_duration > 0)
            .then_some([active_start as u32, (active_start + active_duration) as u32]),
        motion: ProjectileMotion {
            departure: departure.then_some(ProjectileDeparture {
                return_speed: 4.,
                jump_speed: 10.,
                ground_speed: 12.,
                ground_reference: [1., 0.],
            }),
            velocity_jitter: vector(row, 0x6c)?,
            speed: (flags & 0x10000 != 0)
                .then(|| float(row, 0x3c))
                .transpose()?,
            steering,
            response,
            velocity_reset,
            aim_at_target: ground_lance,
            face_velocity: flags & 0x200 != 0,
            world_direction: flags & 0x200000 != 0,
            stop_on_ground: flags & 0x80000 != 0,
            unlimited_range: flags & 0x1000000 != 0,
            ..ProjectileMotion::default()
        },
        contact: Contact {
            bypass_guard: row[0x12] == 0,
            repeat_limit: row[0x17],
            shape,
            recoil_direction,
            radius,
            height: float(row, 0x48)?,
            growth: vector(row, 0x50)?,
            offset: vector(row, 0x78)?,
            survives_contact: flags & 8 != 0,
            clashes: flags & 0x2000 != 0,
        },
        shadow: (flags & 0x400 == 0).then_some(ProjectileShadow {
            color: row[0x88..0x8c].try_into()?,
            additive: flags & 0x800000 != 0,
            radius,
        }),
        bindings: resonance_content::battle_projectile::NativeBindings {
            spawn_offset: vector(row, 0x60)?,
            birth_effect: effect(row, 0x5c),
            ground_effect: effect(row, 0xe),
            trail_effect: trail,
            trail_interval,
            unsupported_reason: None,
        },
    })
}
