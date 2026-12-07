//! Decode a native actor directly into a shared model or sprite declaration.
use super::{ParticleBlend, Row};
use crate::{battle_party_native::columns, prelude::*};
use resonance_content::battle_effect::{
    ModelAttachment, ModelBinding, ParticleGeometry, ParticleState, ParticleTemplate,
    PeriodicEffect, UvAnimation, UvChange, UvFrame,
    declaration::Declaration,
    visual::{ModelVisual, Orientation, ParticleShape, ParticleTexture, ParticleVisual, UvLayout},
};

fn duration(value: i16) -> Result<Option<u32>> {
    ensure!(value >= 0, "negative effect duration");
    Ok((value > 0).then_some(value as u32))
}

fn uv_animation(rows: &[Row<'_>], index: usize) -> Result<UvAnimation> {
    let rows = rows.get(index..).context("effect UV track exceeds pool")?;
    let first = rows.first().context("effect UV track is empty")?;
    if (128..255).contains(&first[0]) {
        let interval = u32::from(first[0] & 127);
        ensure!(interval > 0, "zero effect UV scroll interval");
        let value = first.shorts(2);
        return Ok(UvAnimation::Scroll {
            origin: [value[0], value[1]],
            step: [value[2], value[3]],
            interval,
        });
    }
    let mut frames = Vec::new();
    let mut rows = rows.iter();
    let loop_start = loop {
        let row = rows.next().context("unterminated effect UV track")?;
        let rect = row.shorts(2);
        let last = row[0] == 254 && rect == [0; 4];
        let duration = match row[0] {
            255 => {
                let start = usize::from(row[1]);
                ensure!(start < frames.len(), "effect UV loop exceeds frames");
                break Some(start);
            }
            254 if last => 1,
            ticks @ 1..=127 => u32::from(ticks),
            _ => bail!("unsupported UV frame-to-scroll transition"),
        };
        let change = match rect {
            [-32000, index, ..] => UvChange::Palette {
                index: index.try_into()?,
            },
            _ => UvChange::Rectangle { rect },
        };
        frames.push(UvFrame { duration, change });
        if last {
            break None;
        }
    };
    Ok(UvAnimation::Frames { frames, loop_start })
}

/// The same actor kind selects how geometry is updated and how it is
/// drawn. Keep both choices together. Models use ordinary size integration.
fn geometry(row: &Row<'_>) -> Result<(ParticleGeometry, Option<ParticleShape>)> {
    let flags = row.word(20);
    let kind = row[0];
    let value = row.vector(176);
    let velocity = row.vector(188);
    let acceleration = row.vector(200);
    let mut motion = ParticleGeometry::Size {
        value,
        velocity,
        acceleration,
    };
    let alternate = flags & 0x100000 != 0;
    let segments = if flags & 0x1000000 != 0 { 8 } else { 16 };
    let uv_layout = match kind {
        4 if alternate => UvLayout::HalfWidthCycle,
        12 if alternate => UvLayout::AlternatingHalves { panels_per_half: 4 },
        9 | 10 if flags & 0x10 != 0 => UvLayout::Advance,
        _ if flags & 0x10 != 0 => UvLayout::Cycle,
        _ => UvLayout::Repeat,
    };
    let shape = match kind {
        3 => return Ok((motion, None)),
        4 => ParticleShape::Ring {
            segments: if alternate { 32 } else { segments },
            flared: flags & 0x800 != 0,
            hidden: flags & 0x20 != 0,
            uv_layout,
        },
        5 => ParticleShape::Quad,
        6 => ParticleShape::Hemisphere { columns: 16 },
        7 => ParticleShape::Orbit,
        8 => {
            motion = ParticleGeometry::BillboardTrail {
                size: [value[0], value[1]],
                radius: value[2],
                radius_velocity: velocity[2],
                segment_size_step: acceleration,
                segment_offset: row.vector(112),
                segment_angle_step: row.float(132),
                steps_per_segment: row[19],
            };
            ParticleShape::BillboardTrail
        }
        9 => ParticleShape::RadialQuads {
            flat: flags & 0x20 != 0,
            uv_layout,
        },
        10 => {
            motion = ParticleGeometry::Spiral {
                value,
                velocity,
                acceleration,
                segment_angle_step: row.float(132),
            };
            ParticleShape::Spiral {
                radius_step: row.float(212),
                segment_offset: row.vector(112),
                steps_per_segment: row[19],
                uv_layout,
            }
        }
        11 => ParticleShape::Disc {
            fade_edge: false,
            segments,
        },
        12 => ParticleShape::Shell {
            segments: if alternate { 16 } else { 8 },
            elliptical: flags & 0x20 != 0,
            uv_layout,
        },
        13 => ParticleShape::Sphere { columns: segments },
        14 => ParticleShape::NoDraw,
        15 => {
            motion = ParticleGeometry::Quad {
                vertices: std::array::from_fn(|i| row.vector(176 + i * 12)),
                velocity: std::array::from_fn(|i| row.vector(224 + i * 12)),
            };
            ParticleShape::VertexQuad {
                copy_axis: row[51],
                local_copies: flags & 0x20 != 0,
            }
        }
        18 => {
            motion = ParticleGeometry::Ribbon {
                length: value[0],
                width: value[1],
                jitter: velocity[1],
                phase: row[19],
                phase_period: row[51] as i8,
            };
            ParticleShape::Ribbon {
                depth: flags & 0x20 != 0,
            }
        }
        19 => ParticleShape::TriangleBand,
        20 => ParticleShape::SquareBand,
        _ => bail!("effect actor needs a specialized controller"),
    };
    Ok((motion, Some(shape)))
}

/// A model without a scroll track uses its two index bytes as a texture
/// frame, unless those bytes already name an attachment.
fn coordinates(
    row: &Row<'_>,
    uv: &[Row<'_>],
    model_frame: bool,
) -> Result<([i16; 4], Option<UvAnimation>)> {
    let index = usize::from(row[50]);
    match (row[0], index) {
        (3, 255) if model_frame => {
            let (rows, frame) = (row[140], row[141]);
            ensure!(
                rows == 0 && frame == 0 || frame < rows,
                "invalid model texture frame"
            );
            Ok(([0, i16::from(frame), 0, i16::from(rows)], None))
        }
        (_, 255) => Ok((row.shorts(8), None)),
        (3, _) => {
            native!(track = uv.get(index).context("model effect UV scroll is missing")? =>
                track[0] == 128 && track[1] == 0, "unsupported model effect UV controller");
            let [u, v, width, height] = track.shorts(2);
            requirements!("invalid model effect UV scroll extent" => width > 0, height > 0);
            let scroll = UvAnimation::Scroll {
                origin: [0; 2],
                step: [u, v],
                interval: 1,
            };
            Ok(([0, 0, width, height], Some(scroll)))
        }
        _ => Ok((row.shorts(8), Some(uv_animation(uv, index)?))),
    }
}

fn template(row: &Row<'_>, uv: &[Row<'_>], geometry: ParticleGeometry) -> Result<ParticleTemplate> {
    let kind = row[0];
    let flags = row.word(20);
    let group_quad = kind == 5
        && flags & 0x200 != 0
        && flags & !(0x200 | 0x40 | 0x0400_0000 | 0x400 | 0x20_2000 | 0x80000) == 0;
    let bone_ring = kind == 4
        && flags & 0x4000_0000 != 0
        && flags & !(0x4000_0000 | 0x2000_0000 | 0x0400_0000 | 0x40000 | 0x10 | 8 | 2) == 0
        && row[2] != 10
        && row[142] == 0;
    // Wyvern program 3 uses the same owner joint field as an attached
    // ring. Its billboard has no point-history flag or auxiliary controller.
    let bone_quad =
        kind == 5 && flags == 0x4400_0040 && row[2] == 2 && row.tail(141)[..3] == [0; 3];
    let owner_bone_model = kind == 3
        && row[2] == 2
        && row[142] == 0
        && ((flags == 0x4000_0000 | 0x400 | 0x20 && row[145] == 0)
            || (flags == 0x4000_0000 | 4
                && row.tail(140)[..10] == [10, 0, 0, 0, 0, 2, 0, 0, 0, 0]));
    ensure!(
        flags & (0x4000 | 0x8000) == 0,
        "particle uses an unsupported native controller"
    );
    let follow_bone = flags & 0x2000_0000 != 0 && !bone_ring;
    if follow_bone {
        requirements!("unsupported effect bone follower" =>
            row[142] == 0,
            (matches!(kind, 4 | 5) || (kind == 3 && flags & !(0x2000_0000 | 0x400) == 0))
        );
    }
    requirements! {
        "unsupported effect group controller" => flags & 0x200 == 0 || group_quad || kind == 3;
        "unsupported effect owner-bone controller" =>
            flags & 0x4000_0000 == 0 || bone_ring || owner_bone_model || bone_quad;
    }
    // Playback and child effects share these five controller bytes.
    let (periodic_effect, child_effect) = match (kind, &row.tail(145)[..5]) {
        (_, [0, 0, 0, 0, 0]) | (3, [0..=3, 0, 0, _, 0]) => (None, None),
        (3, [10, member, interval, 0, 0])
            if flags == 0x406 && row[2] == 2 && *member != 0 && *interval != 0 =>
        {
            (
                Some(PeriodicEffect {
                    member: u16::from(*member),
                    interval: *interval,
                }),
                None,
            )
        }
        (5 | 15, [4, 0, 0, 0, member]) => (None, Some(u16::from(*member))),
        _ => bail!("particle needs child controller"),
    };
    let (rectangle, uv_animation) = coordinates(
        row,
        uv,
        flags & 0x20000 == 0 && !follow_bone && !owner_bone_model,
    )?;
    let lifetime = duration(row.short(16))?.map(|last_age| last_age + 1);
    let template = ParticleTemplate {
        during_pause: flags & 0x100 != 0,
        lifetime,
        owner_bone: (bone_ring || owner_bone_model || bone_quad).then_some(row[140]),
        follow_bone: follow_bone.then_some(row[140]),
        follow_origin: flags & 0x400 != 0 && !follow_bone && !owner_bone_model,
        follow_orientation: matches!(kind, 3 | 15) && flags & 0x80 != 0,
        fixed_orientation: kind == 4 && flags & 0x80 != 0,
        origin_motion: false,
        model_elevation: (kind == 3 && flags & 2 != 0).then(|| row.float(324)),
        model_ground_relative: kind == 3 && flags & 0x1000 != 0,
        draw_after_target: flags & 0x20_2000 != 0,
        ground_restitution: (flags & 1 != 0).then_some(0.65),
        ground_clamp: flags & 0x0800_0000 != 0,
        bounce_effect: (flags & 1 != 0).then_some(child_effect).flatten(),
        floor_effect: (flags & 1 == 0).then_some(child_effect).flatten(),
        periodic_effect,
        element_tint: flags & 0x400000 != 0,
        state: columns! { ParticleState {
            select |at| row.vector(at) => {
                offset: 52, velocity: 64, acceleration: 76,
                angles: 88, angular_velocity: 100, orbit: 152,
            };
        } with {
            segment_offset: [None; 3],
            blend: None,
            cull_back: flags & 0x1000_0000 != 0,
            ribbon_depth: false,
            geometry,
            colors: [row.shorts(24), row.shorts(32)],
            brighten: row.tail(40)[..4].try_into()?,
            brighten_until: (row[48] != 0).then_some(u32::from(row[48])),
            uv: rectangle,
            palettes: [row[3], row[4]],
            geometry_count: row[18],
            effect_group: group_quad.then_some(row[140]),
        } },
        jerk: if matches!(kind, 8 | 10) {
            [0.; 3]
        } else {
            row.vector(112)
        },
        orbit_velocity: row.vector(164),
        linear_orbit: kind == 5,
        geometry_acceleration_until: duration(row.short(136))?,
        gradient: flags & 8 != 0,
        // The native color loop skips its secondary endpoint only in the
        // brighten branch; this bit does not allocate point history.
        brighten_primary_only: flags & 0x8000_0000 != 0,
        fade: row.tail(44)[..4].try_into()?,
        fade_from: u32::from(row[49]),
        uv_animation,
    };
    template.validate()?;
    Ok(template)
}

pub(super) fn read(row: &Row<'_>, uv: &[Row<'_>]) -> Result<Declaration> {
    let kind = row[0];
    if kind == 22 {
        return Ok(Declaration::CameraShake {
            duration: u32::try_from(row.short(16)).context("negative effect shake duration")?,
            amplitude: row.word(20),
        });
    }
    if kind == 24 {
        let duration = row.short(16);
        let color = row.shorts(24);
        requirements!("invalid effect stage tint" =>
            duration > 0, row.word(20) == 0, color[3] == 64
        );
        return Ok(Declaration::StageTint {
            color: std::array::from_fn(|i| color[i] as u8),
            duration: duration as u16,
        });
    }
    if kind == 25 {
        let notice = std::ffi::CStr::from_bytes_until_nul(row.tail(176))
            .context("unterminated effect notice")?;
        let (text, invalid) = encoding_rs::SHIFT_JIS.decode_without_bom_handling(notice.to_bytes());
        requirements!("invalid effect notice" =>
            !invalid, !text.is_empty(), !text.chars().any(char::is_control)
        );
        return Ok(Declaration::Notice {
            text: text.into_owned(),
        });
    }
    let (motion, shape) = geometry(row)?;
    let flags = row.word(20);
    if flags & 0x10000 != 0 {
        return Ok(Declaration::Unsupported {
            reason: format!(
                "native point-history particle controller is not yet decoded (kind {kind}, flags {flags:#x})"
            ),
        });
    }
    let template = template(row, uv, motion)?;
    let blend = match row[1] {
        0 => ParticleBlend::Alpha,
        1 => ParticleBlend::Additive,
        2 => ParticleBlend::Subtractive,
        other => bail!("unsupported particle blend {other}"),
    };
    let Some(geometry) = shape else {
        return Ok(Declaration::ModelParticle {
            template,
            binding: ModelBinding {
                slot: row[212],
                animation: (flags & 4 != 0).then_some(u16::from(row[213])),
                repeat: row[145] & 2 != 0,
                reverse_at: (row[145] & 1 != 0).then_some(row[148]),
                program_animation: flags & 0x20 != 0,
                attachment: (flags & 0x20000 != 0).then_some(ModelAttachment {
                    retained: row[141],
                    joint: row[140],
                }),
            },
            visual: ModelVisual {
                blend,
                lit: flags & 0x4000 != 0,
                depth_test: flags & 0x82000 == 0,
                cull_back: blend == ParticleBlend::Alpha || flags & 0x10000000 != 0,
                before_actor: flags & 0x200000 != 0,
            },
        });
    };
    let orientation = match (template.fixed_orientation, template.follow_orientation) {
        (true, _) => Orientation::FixedWorld,
        (_, true) => Orientation::FollowMotion,
        _ if flags & 0x40 != 0 => Orientation::Billboard,
        _ if flags & 0x0200_0000 != 0 => Orientation::Camera,
        _ => Orientation::World,
    };
    let scene_sample = (row[2] == 10).then(|| [row.word(216) as i8, row.word(220) as i8]);
    let texture = match row[2] {
        255 => ParticleTexture::Untextured,
        slot => ParticleTexture::Atlas {
            slot: if scene_sample.is_some() { 0 } else { slot },
            dual: scene_sample.is_some() || flags & 0x0400_0000 != 0,
            palette_set: u8::from(slot == 1 && row[6] == 32),
        },
    };
    Ok(Declaration::Particle {
        template,
        visual: columns! { ParticleVisual {
            bits flags => {
                depth_write: 0x800000, ground_relative: 0x1000, anchored: 2, after_actor: 0x2000,
            };
            bytes row => { copies: 142, copy_rotation: 143 };
        } with {
            geometry, orientation, texture, scene_sample, blend,
            depth_test: flags & 0x80000 == 0,
        } },
    })
}
