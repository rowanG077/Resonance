//! Decode a native actor directly into a shared model or sprite declaration.
use super::Row;
use anyhow::{Context, Result, ensure};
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

fn uv_animation(rows: &[u8], index: usize) -> Result<UvAnimation> {
    let rows = rows
        .get(index * 10..)
        .context("effect UV track exceeds pool")?;
    let first = rows.get(..10).context("effect UV track is empty")?;
    if (128..255).contains(&first[0]) {
        let interval = u32::from(first[0] & 127);
        ensure!(interval > 0, "zero effect UV scroll interval");
        let value = Row(first).shorts(2);
        return Ok(UvAnimation::Scroll {
            origin: [value[0], value[1]],
            step: [value[2], value[3]],
            interval,
        });
    }
    let mut frames = Vec::new();
    let mut rows = rows.as_chunks::<10>().0.iter();
    let loop_start = loop {
        let row = rows.next().context("unterminated effect UV track")?;
        let rect = Row(row).shorts(2);
        let last = row[0] == 254 && rect == [0; 4];
        let duration = match row[0] {
            255 => {
                let start = usize::from(row[1]);
                ensure!(start < frames.len(), "effect UV loop exceeds frames");
                break Some(start);
            }
            254 if last => 1,
            ticks @ 1..=127 => u32::from(ticks),
            _ => anyhow::bail!("unsupported UV frame-to-scroll transition"),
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
    let bytes = row.0;
    let flags = row.word(20);
    let kind = bytes[0];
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
        10 if flags & 0x10 != 0 => UvLayout::Advance,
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
                steps_per_segment: bytes[19],
            };
            ParticleShape::BillboardTrail
        }
        9 => ParticleShape::RadialQuads {
            flat: flags & 0x20 != 0,
            advance_u: flags & 0x10 != 0,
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
                steps_per_segment: bytes[19],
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
                copy_axis: bytes[51],
                local_copies: flags & 0x20 != 0,
            }
        }
        18 => {
            motion = ParticleGeometry::Ribbon {
                length: value[0],
                width: value[1],
                jitter: velocity[1],
                phase: bytes[19],
                phase_period: bytes[51] as i8,
            };
            ParticleShape::Ribbon {
                depth: flags & 0x20 != 0,
            }
        }
        19 => ParticleShape::TriangleBand,
        20 => ParticleShape::SquareBand,
        _ => anyhow::bail!("effect actor needs a specialized controller"),
    };
    Ok((motion, Some(shape)))
}

/// A model without a scroll track uses its two index bytes as a texture
/// frame, unless those bytes already name an attachment.
fn coordinates(
    row: &Row<'_>,
    uv: &[u8],
    model_frame: bool,
) -> Result<([i16; 4], Option<UvAnimation>)> {
    let bytes = row.0;
    let index = usize::from(bytes[50]);
    match (bytes[0], index) {
        (3, 255) if model_frame => {
            let (rows, frame) = (bytes[140], bytes[141]);
            ensure!(
                rows == 0 && frame == 0 || frame < rows,
                "invalid model texture frame"
            );
            Ok(([0, i16::from(frame), 0, i16::from(rows)], None))
        }
        (_, 255) => Ok((row.shorts(8), None)),
        (3, _) => {
            let track = uv
                .as_chunks::<10>()
                .0
                .get(index)
                .context("model effect UV scroll is missing")?;
            ensure!(
                track[0] == 128 && track[1] == 0,
                "unsupported model effect UV controller"
            );
            let [u, v, width, height] = Row(track).shorts(2);
            ensure!(
                width > 0 && height > 0,
                "invalid model effect UV scroll extent"
            );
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

fn template(row: &Row<'_>, uv: &[u8], geometry: ParticleGeometry) -> Result<ParticleTemplate> {
    let bytes = row.0;
    let kind = bytes[0];
    let flags = row.word(20);
    let group_quad = kind == 5
        && flags & 0x200 != 0
        && flags & !(0x200 | 0x40 | 0x0400_0000 | 0x400 | 0x20_2000 | 0x80000) == 0;
    let bone_ring = kind == 4
        && flags & 0x4000_0000 != 0
        && flags & !(0x4000_0000 | 0x2000_0000 | 0x0400_0000 | 0x40000 | 0x10 | 8 | 2) == 0
        && bytes[2] != 10
        && bytes[142] == 0;
    // Wyvern program 3 uses the same owner joint field as an attached
    // ring. Its billboard has no point-history flag or auxiliary controller.
    let bone_quad = kind == 5 && flags == 0x4400_0040 && bytes[2] == 2 && bytes[141..144] == [0; 3];
    let owner_bone_model = kind == 3
        && bytes[2] == 2
        && bytes[142] == 0
        && ((flags == 0x4000_0000 | 0x400 | 0x20 && bytes[145] == 0)
            || (flags == 0x4000_0000 | 4 && bytes[140..150] == [10, 0, 0, 0, 0, 2, 0, 0, 0, 0]));
    ensure!(
        flags & (0x4000 | 0x8000) == 0,
        "particle uses an unsupported native controller"
    );
    let follow_bone = flags & 0x2000_0000 != 0 && !bone_ring;
    if follow_bone {
        ensure!(
            bytes[142] == 0
                && (matches!(kind, 4 | 5) || (kind == 3 && flags & !(0x2000_0000 | 0x400) == 0)),
            "unsupported effect bone follower"
        );
    }
    ensure!(
        flags & 0x200 == 0 || group_quad || kind == 3,
        "unsupported effect group controller"
    );
    ensure!(
        flags & 0x4000_0000 == 0 || bone_ring || owner_bone_model || bone_quad,
        "unsupported effect owner-bone controller"
    );
    // Playback and child effects share these five controller bytes.
    let (periodic_effect, child_effect) = match (kind, &bytes[145..150]) {
        (_, [0, 0, 0, 0, 0]) | (3, [0..=3, 0, 0, _, 0]) => (None, None),
        (3, [10, member, interval, 0, 0])
            if flags == 0x406 && bytes[2] == 2 && *member != 0 && *interval != 0 =>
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
        _ => anyhow::bail!("particle needs child controller"),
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
        owner_bone: (bone_ring || owner_bone_model || bone_quad).then_some(bytes[140]),
        follow_bone: follow_bone.then_some(bytes[140]),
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
        state: ParticleState {
            segment_offset: [None; 3],
            blend: None,
            cull_back: flags & 0x1000_0000 != 0,
            ribbon_depth: false,
            offset: row.vector(52),
            velocity: row.vector(64),
            acceleration: row.vector(76),
            angles: row.vector(88),
            angular_velocity: row.vector(100),
            orbit: row.vector(152),
            geometry,
            colors: [row.shorts(24), row.shorts(32)],
            brighten: bytes[40..44].try_into()?,
            brighten_until: (bytes[48] != 0).then_some(u32::from(bytes[48])),
            uv: rectangle,
            palettes: [bytes[3], bytes[4]],
            geometry_count: bytes[18],
            effect_group: group_quad.then_some(bytes[140]),
        },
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
        fade: bytes[44..48].try_into()?,
        fade_from: u32::from(bytes[49]),
        uv_animation,
    };
    template.validate()?;
    Ok(template)
}

pub(super) fn read(bytes: &[u8], uv: &[u8]) -> Result<Declaration> {
    let row = Row(bytes);
    let kind = bytes[0];
    if kind == 22 {
        return Ok(Declaration::CameraShake {
            duration: u32::try_from(row.short(16)).context("negative effect shake duration")?,
            amplitude: row.word(20),
        });
    }
    if kind == 24 {
        let duration = row.short(16);
        let color = row.shorts(24);
        ensure!(
            duration > 0 && row.word(20) == 0 && color[3] == 64,
            "invalid effect stage tint"
        );
        return Ok(Declaration::StageTint {
            color: std::array::from_fn(|i| color[i] as u8),
            duration: duration as u16,
        });
    }
    if kind == 25 {
        let notice = std::ffi::CStr::from_bytes_until_nul(&bytes[176..])
            .context("unterminated effect notice")?;
        let (text, invalid) = encoding_rs::SHIFT_JIS.decode_without_bom_handling(notice.to_bytes());
        ensure!(
            !invalid && !text.is_empty() && !text.chars().any(char::is_control),
            "invalid effect notice"
        );
        return Ok(Declaration::Notice {
            text: text.into_owned(),
        });
    }
    let (motion, shape) = geometry(&row)?;
    let flags = row.word(20);
    if flags & 0x10000 != 0 {
        return Ok(Declaration::Unsupported {
            reason: format!(
                "native point-history particle controller is not yet decoded (kind {kind}, flags {flags:#x})"
            ),
        });
    }
    let template = template(&row, uv, motion)?;
    let Some(geometry) = shape else {
        return Ok(Declaration::ModelParticle {
            template,
            binding: ModelBinding {
                slot: bytes[212],
                animation: (flags & 4 != 0).then_some(u16::from(bytes[213])),
                repeat: bytes[145] & 2 != 0,
                reverse_at: (bytes[145] & 1 != 0).then_some(bytes[148]),
                program_animation: flags & 0x20 != 0,
                attachment: (flags & 0x20000 != 0).then_some(ModelAttachment {
                    retained: bytes[141],
                    joint: bytes[140],
                }),
            },
            visual: ModelVisual {
                blend: bytes[1],
                lit: flags & 0x4000 != 0,
                depth_test: flags & 0x82000 == 0,
                cull_back: bytes[1] == 0 || flags & 0x10000000 != 0,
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
    let scene_sample = (bytes[2] == 10).then(|| [row.word(216) as i8, row.word(220) as i8]);
    let texture = match bytes[2] {
        255 => ParticleTexture::Untextured,
        slot => ParticleTexture::Atlas {
            slot: if scene_sample.is_some() { 0 } else { slot },
            dual: scene_sample.is_some() || flags & 0x0400_0000 != 0,
            palette_set: u8::from(slot == 1 && bytes[6] == 32),
        },
    };
    Ok(Declaration::Particle {
        template,
        visual: ParticleVisual {
            geometry,
            orientation,
            texture,
            scene_sample,
            blend: bytes[1],
            depth_test: flags & 0x80000 == 0,
            depth_write: flags & 0x800000 != 0,
            ground_relative: flags & 0x1000 != 0,
            anchored: flags & 2 != 0,
            copies: bytes[142],
            copy_rotation: bytes[143],
            after_actor: flags & 0x2000 != 0,
        },
    })
}
