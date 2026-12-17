//! Direct reader for the native `ef1` battle-effect program bank.
//! Unsupported commands never become a partial program. The cross-source API
//! can retain a whole unavailable program until its controller is implemented.
use crate::dol;
use anyhow::{Context, Result, ensure};
use resonance_content::battle_effect::{
    BirthField, BirthSum, EffectOperation, ModelAnimation, ModelAttachment, ModelBinding,
    ModelParent, MotionChange, ParticleBirth, PeriodicEffect, PolarSpread, ScheduledEvent,
    UvAnimation, UvChange, UvFrame, ValueRange,
};
use resonance_content::battle_effect::{
    ParticleGeometry, ParticleState, ParticleTemplate,
    declaration::Declaration,
    document::{Definition, STUN_BIRD},
    visual::{ModelVisual, Orientation, ParticleShape, ParticleTexture, ParticleVisual, UvLayout},
};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashSet};

struct Row<'a>(&'a [u8]);

impl Row<'_> {
    fn short(&self, at: usize) -> i16 {
        i16::from_be_bytes(self.0[at..at + 2].try_into().unwrap())
    }

    fn word(&self, at: usize) -> u32 {
        u32::from_be_bytes(self.0[at..at + 4].try_into().unwrap())
    }

    fn float(&self, at: usize) -> f32 {
        f32::from_bits(self.word(at))
    }

    fn vector(&self, at: usize) -> [f32; 3] {
        std::array::from_fn(|axis| self.float(at + axis * 4))
    }

    fn shorts(&self, at: usize) -> [i16; 4] {
        std::array::from_fn(|axis| self.short(at + axis * 2))
    }
}

/// Collect native spawn selectors before each owner's declaration policy runs.
fn palette_selectors(programs: &[Vec<ScheduledEvent>]) -> BTreeMap<u8, BTreeSet<u8>> {
    let mut used = BTreeMap::<u8, BTreeSet<u8>>::new();
    for event in programs.iter().flatten() {
        if let EffectOperation::Spawn {
            particle,
            palette,
            birth,
            ..
        } = &event.operation
        {
            let selectors = used.entry(*particle).or_default();
            selectors.extend(palette);
            for range in [birth.palette, birth.alpha_palette].into_iter().flatten() {
                selectors.extend(
                    range.min.round().clamp(0., 255.) as u8
                        ..=range.max.round().clamp(0., 255.) as u8,
                );
            }
        }
    }
    used
}

fn duration(value: i16) -> Result<Option<u32>> {
    ensure!(value >= 0, "negative effect duration");
    Ok((value > 0).then_some(value as u32))
}

/// Independent draws cannot be collapsed into a single range. Once a field
/// needs an explicit sum, append subsequent terms in the native order.
fn accumulate(
    sums: &mut Vec<BirthSum>,
    field: BirthField,
    before: ValueRange,
    mut value: ValueRange,
    subtract: bool,
) -> bool {
    let existing = sums.iter_mut().find(|sum| sum.field == field);
    if existing.is_none()
        && (before.min == before.max || value.min == value.max || before.draw == value.draw)
    {
        return false;
    }
    if subtract {
        (value.min, value.max) = (-value.max, -value.min);
        value.reverse = !value.reverse;
    }
    if let Some(sum) = existing {
        sum.terms.push(value);
    } else {
        sums.push(BirthSum {
            field,
            terms: vec![before, value],
        });
    }
    true
}

fn scaled(mut range: ValueRange, factor: f32) -> ValueRange {
    let a = range.min * factor;
    let b = range.max * factor;
    range.min = a.min(b);
    range.max = a.max(b);
    range.step *= factor.abs();
    range.reverse ^= factor.is_sign_negative();
    range
}

/// Two contiguous runs of xyz vectors in a native actor record. Both
/// constructor and delayed commands address individual floats by byte offset.
fn vector_field(target: u16) -> Option<(u16, usize)> {
    let start = match target {
        0x34..=0x78 => 0x34,
        0x98..=0x10c => 0x98,
        _ => return None,
    };
    let offset = (target - start) % 12;
    offset
        .is_multiple_of(4)
        .then_some((target - offset, usize::from(offset / 4)))
}

struct EditState {
    scratch: [Option<ValueRange>; 4],
    integers: [Option<ValueRange>; 4],
    draws: i64,
}

impl EditState {
    fn draw(&self, birth: &mut ParticleBirth) -> i64 {
        let draw = self.draws + i64::from(birth.random_draws);
        birth.random_draws += 1;
        draw
    }
}

impl Default for EditState {
    fn default() -> Self {
        Self {
            scratch: [Some(ValueRange::fixed(0.)); 4],
            integers: [Some(ValueRange::fixed(0.)); 4],
            draws: 0,
        }
    }
}

/// Ordinary procedural declarations are shared by resident and scene banks.
/// More specialized native controllers are deliberately rejected here.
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
    for row in rows.as_chunks::<10>().0 {
        let value = Row(row).shorts(2);
        if row[0] == 255 {
            let loop_start = usize::from(row[1]);
            ensure!(loop_start < frames.len(), "effect UV loop exceeds frames");
            return Ok(UvAnimation::Frames {
                frames,
                loop_start: Some(loop_start),
            });
        }
        if row[0] == 254 && value == [0; 4] {
            frames.push(UvFrame {
                duration: 1,
                change: UvChange::Rectangle { rect: [0; 4] },
            });
            return Ok(UvAnimation::Frames {
                frames,
                loop_start: None,
            });
        }
        ensure!(
            (1..128).contains(&row[0]),
            "unsupported UV frame-to-scroll transition"
        );
        frames.push(UvFrame {
            duration: u32::from(row[0]),
            change: if value[0] == -32000 {
                UvChange::Palette {
                    index: value[1].try_into()?,
                }
            } else {
                UvChange::Rectangle { rect: value }
            },
        });
    }
    anyhow::bail!("unterminated effect UV track")
}

fn simple_particle(bytes: &[u8], uv: &[u8]) -> Result<Declaration> {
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
    ensure!(
        matches!(kind, 3..=15 | 18..=20),
        "effect actor needs a specialized controller"
    );
    let flags = row.word(20);
    if flags & 0x10000 != 0 {
        return Ok(Declaration::Unsupported {
            reason: format!(
                "native point-history particle controller is not yet decoded (kind {kind}, flags {flags:#x})"
            ),
        });
    }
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
    let periodic = kind == 3
        && flags == 0x406
        && bytes[2] == 2
        && bytes[145] == 10
        && bytes[146] != 0
        && bytes[147] > 0
        && bytes[148..150] == [0; 2];
    // Model playback shares the child controller bytes with repeat/reverse.
    let playback =
        kind == 3 && bytes[145] & !3 == 0 && bytes[146..148] == [0; 2] && bytes[149] == 0;
    let child_effect = if bytes[145..150] == [0; 5] || periodic || playback {
        None
    } else if matches!(kind, 5 | 15) && bytes[145..149] == [4, 0, 0, 0] {
        Some(u16::from(bytes[149]))
    } else {
        anyhow::bail!("particle needs child controller")
    };
    let mut rectangle = row.shorts(8);
    let uv_animation = if kind == 3 && bytes[50] != 255 {
        let track = uv
            .get(usize::from(bytes[50]) * 10..usize::from(bytes[50]) * 10 + 10)
            .context("model effect UV scroll is missing")?;
        ensure!(
            track[0] == 128 && track[1] == 0,
            "unsupported model effect UV controller"
        );
        let values = Row(track).shorts(2);
        ensure!(
            values[2] > 0 && values[3] > 0,
            "invalid model effect UV scroll extent"
        );
        rectangle = [0, 0, values[2], values[3]];
        Some(UvAnimation::Scroll {
            origin: [0; 2],
            step: [values[0], values[1]],
            interval: 1,
        })
    } else {
        (bytes[50] != 255)
            .then(|| uv_animation(uv, usize::from(bytes[50])))
            .transpose()?
    };
    if kind == 3
        && flags & 0x20000 == 0
        && !follow_bone
        && !owner_bone_model
        && uv_animation.is_none()
    {
        let (rows, frame) = (bytes[140], bytes[141]);
        ensure!(
            rows == 0 && frame == 0 || frame < rows,
            "invalid model texture frame"
        );
        rectangle = [0, i16::from(frame), 0, i16::from(rows)];
    }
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
        periodic_effect: periodic.then_some(PeriodicEffect {
            member: u16::from(bytes[146]),
            interval: bytes[147],
        }),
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
            geometry: if kind == 15 {
                ParticleGeometry::Quad {
                    vertices: std::array::from_fn(|i| row.vector(176 + i * 12)),
                    velocity: std::array::from_fn(|i| row.vector(224 + i * 12)),
                }
            } else if kind == 8 {
                let value = row.vector(176);
                ParticleGeometry::BillboardTrail {
                    size: [value[0], value[1]],
                    radius: value[2],
                    radius_velocity: row.float(196),
                    segment_size_step: row.vector(200),
                    segment_offset: row.vector(112),
                    segment_angle_step: row.float(132),
                    steps_per_segment: bytes[19],
                }
            } else if kind == 10 {
                ParticleGeometry::Spiral {
                    value: row.vector(176),
                    velocity: row.vector(188),
                    acceleration: row.vector(200),
                    segment_angle_step: row.float(132),
                }
            } else if kind == 18 {
                let value = row.vector(176);
                let velocity = row.vector(188);
                ParticleGeometry::Ribbon {
                    length: value[0],
                    width: value[1],
                    jitter: velocity[1],
                    phase: bytes[19],
                    phase_period: bytes[51] as i8,
                }
            } else {
                ParticleGeometry::Size {
                    value: row.vector(176),
                    velocity: row.vector(188),
                    acceleration: row.vector(200),
                }
            },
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
    if kind == 3 {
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
    }
    let segments = if flags & 0x1000000 != 0 { 8 } else { 16 };
    let uv_layout = if flags & 0x10 != 0 {
        UvLayout::Cycle
    } else {
        UvLayout::Repeat
    };
    Ok(Declaration::Particle {
        template,
        visual: ParticleVisual {
            geometry: match kind {
                4 => ParticleShape::Ring {
                    segments: if flags & 0x100000 != 0 { 32 } else { segments },
                    flared: flags & 0x800 != 0,
                    hidden: flags & 0x20 != 0,
                    uv_layout: if flags & 0x100000 != 0 {
                        UvLayout::HalfWidthCycle
                    } else {
                        uv_layout
                    },
                },
                5 => ParticleShape::Quad,
                14 => ParticleShape::NoDraw,
                6 => ParticleShape::Hemisphere { columns: 16 },
                7 => ParticleShape::Orbit,
                8 => ParticleShape::BillboardTrail,
                9 => ParticleShape::RadialQuads {
                    flat: flags & 0x20 != 0,
                    advance_u: flags & 0x10 != 0,
                },
                10 => ParticleShape::Spiral {
                    radius_step: row.float(212),
                    segment_offset: row.vector(112),
                    steps_per_segment: bytes[19],
                    uv_layout: if flags & 0x10 != 0 {
                        UvLayout::Advance
                    } else {
                        UvLayout::Repeat
                    },
                },
                11 => ParticleShape::Disc {
                    fade_edge: false,
                    segments,
                },
                12 => ParticleShape::Shell {
                    segments: if flags & 0x100000 != 0 { 16 } else { 8 },
                    elliptical: flags & 0x20 != 0,
                    uv_layout: if flags & 0x100000 != 0 {
                        UvLayout::AlternatingHalves { panels_per_half: 4 }
                    } else {
                        uv_layout
                    },
                },
                13 => ParticleShape::Sphere { columns: segments },
                15 => ParticleShape::VertexQuad {
                    copy_axis: bytes[51],
                    local_copies: flags & 0x20 != 0,
                },
                18 => ParticleShape::Ribbon {
                    depth: flags & 0x20 != 0,
                },
                19 => ParticleShape::TriangleBand,
                20 => ParticleShape::SquareBand,
                _ => unreachable!(),
            },
            orientation: if kind == 4 && flags & 0x80 != 0 {
                Orientation::FixedWorld
            } else if kind == 15 && flags & 0x80 != 0 {
                Orientation::FollowMotion
            } else if flags & 0x40 != 0 {
                Orientation::Billboard
            } else if flags & 0x0200_0000 != 0 {
                Orientation::Camera
            } else {
                Orientation::World
            },
            texture: match bytes[2] {
                255 => ParticleTexture::Untextured,
                10 => ParticleTexture::Atlas {
                    slot: 0,
                    dual: true,
                    palette_set: 0,
                },
                slot => ParticleTexture::Atlas {
                    slot,
                    dual: flags & 0x0400_0000 != 0,
                    palette_set: u8::from(slot == 1 && bytes[6] == 32),
                },
            },
            scene_sample: (bytes[2] == 10).then(|| [row.word(216) as i8, row.word(220) as i8]),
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

/// The six pools need not be stored in directory order. A shared start
/// marks an empty actor pool or an empty data pool before the program roots.
pub struct Pools<'a> {
    pub actors: &'a [u8],
    pub commands: &'a [u8],
    pub modifiers: &'a [u8],
    pub modifier_offset: usize,
    pub uv: &'a [u8],
    pub roots: &'a [u8],
    pub uv_roots: &'a [u8],
}

impl<'a> Pools<'a> {
    pub fn split(bytes: &'a [u8], offsets: [usize; 6], header: usize) -> Option<Self> {
        if offsets
            .iter()
            .any(|offset| !(header..=bytes.len()).contains(offset))
        {
            return None;
        }
        let pool = |index: usize| {
            let start = offsets[index];
            let end = offsets
                .iter()
                .copied()
                .filter(|&at| at > start)
                .min()
                .unwrap_or(bytes.len());
            &bytes[start..end]
        };
        let data = |index| {
            if offsets[index] == offsets[4] {
                &[][..]
            } else {
                pool(index)
            }
        };
        let actors = if offsets[1..].contains(&offsets[0]) {
            &[][..]
        } else {
            pool(0)
        };
        Some(Self {
            actors,
            commands: data(1),
            modifiers: data(2),
            modifier_offset: offsets[2],
            uv: data(3),
            roots: pool(4),
            uv_roots: pool(5),
        })
    }
}

/// Both sources use the same timeline. Sound commands keep their full
/// identifier in the operand and their priority in the argument.
#[derive(Clone, Copy)]
pub struct Command {
    pub age: i16,
    pub opcode: u8,
    pub argument: u8,
    pub operand: u16,
}

/// Disc banks borrow their big-endian records. The Steam reader supplies
/// converted records directly, without fabricating a disc file and offsets.
pub struct NativeBank<'a> {
    pub modifiers: Cow<'a, [u8]>,
    pub actors: Cow<'a, [u8]>,
    pub uv: Cow<'a, [u8]>,
    pub commands: Vec<Command>,
    /// Command indices, in native program order.
    pub roots: Vec<usize>,
}

impl<'a> NativeBank<'a> {
    pub(crate) fn read(bytes: &'a [u8]) -> Result<Self> {
        ensure!(
            bytes.starts_with(b"ef1\0") && bytes.len() >= 20,
            "invalid effect bank"
        );
        let offsets: &[[u8; 2]; 6] = bytes[8..20].as_chunks::<2>().0.try_into()?;
        let pools = Pools::split(
            bytes,
            offsets.map(|raw| usize::from(u16::from_be_bytes(raw))),
            20,
        )
        .context("effect section exceeds bank")?;
        let actors = pools.actors;
        let remainder = actors.len() % 352;
        let tail = &actors[actors.len() - remainder..];
        ensure!(
            remainder <= 4 && (tail.iter().all(|&byte| byte == 0) || tail == [255, 255, 0, 0]),
            "misaligned effect actor pool"
        );
        let actors = &actors[..actors.len() - remainder];
        let uv = pools.uv;
        ensure!(uv.len().is_multiple_of(10), "misaligned effect UV pool");
        let count = usize::from(bytes[4]);
        let roots = pools
            .roots
            .get(..count * 2)
            .context("effect program table is truncated")?;
        let commands = pools
            .commands
            .as_chunks::<6>()
            .0
            .iter()
            .map(|row| {
                let opcode = row[2];
                let mut argument = row[3];
                let mut operand = Row(row).short(4) as u16;
                if opcode == 252 {
                    (argument, operand) = (operand as u8, u16::from(argument));
                }
                Command {
                    age: Row(row).short(0),
                    opcode,
                    argument,
                    operand,
                }
            })
            .collect();
        let roots = roots
            .as_chunks::<2>()
            .0
            .iter()
            .map(|row| usize::from(u16::from_be_bytes(*row)) / 6)
            .collect();
        Ok(Self {
            modifiers: bytes.into(),
            actors: actors.into(),
            uv: uv.into(),
            commands,
            roots,
        })
    }

    pub(crate) fn actor(&self, index: u8) -> Result<&[u8]> {
        self.actors
            .get(usize::from(index) * 352..(usize::from(index) + 1) * 352)
            .context("effect actor is absent")
    }

    pub(crate) fn simple_particle(&self, index: u8) -> Result<Declaration> {
        simple_particle(self.actor(index)?, &self.uv)
    }

    /// Exact atlas requests shared by stored scene and skill programs.
    pub(crate) fn palette_requests(
        &self,
        programs: &[Vec<ScheduledEvent>],
    ) -> Result<BTreeMap<(u8, u8), BTreeSet<u8>>> {
        let mut requested = BTreeMap::<(u8, u8), BTreeSet<u8>>::new();
        for (actor, mut selectors) in palette_selectors(programs) {
            let declaration = self.simple_particle(actor)?;
            let Declaration::Particle { visual, template } = declaration else {
                ensure!(
                    matches!(declaration, Declaration::ModelParticle { .. }),
                    "effect declaration {actor}: unsupported declaration"
                );
                continue;
            };
            if let ParticleTexture::Atlas { slot, .. } = visual.texture {
                selectors.extend(template.state.palettes);
                if let Some(UvAnimation::Frames { frames, .. }) = &template.uv_animation {
                    for frame in frames {
                        if let UvChange::Palette { index } = frame.change {
                            selectors.insert(index);
                        }
                    }
                }
                requested
                    .entry((slot, self.actor(actor)?[6]))
                    .or_default()
                    .extend(selectors);
            }
        }
        Ok(requested)
    }

    fn scalar_slot(
        birth: &mut ParticleBirth,
        target: u16,
        kind: u8,
    ) -> Result<&mut Option<ValueRange>> {
        if target == 0x84 {
            return Ok(&mut birth.segment_angle_step);
        }
        let invalid = || anyhow::anyhow!("unsupported effect scalar destination {target:#x}");
        let (base, axis) = vector_field(target).ok_or_else(invalid)?;
        let vector = match base {
            0x34 => &mut birth.offset,
            0x40 => &mut birth.velocity,
            0x4c => &mut birth.acceleration,
            0x58 => &mut birth.angles,
            0x64 => &mut birth.angular_velocity,
            0x70 => &mut birth.segment_offset,
            0x98 => &mut birth.orbit,
            0xa4 => &mut birth.orbit_velocity,
            0xb0..0xe0 if kind == 15 => &mut birth.vertices[usize::from((base - 0xb0) / 12)],
            0xe0.. if kind == 15 => &mut birth.vertex_velocity[usize::from((base - 0xe0) / 12)],
            0xb0 => &mut birth.size,
            0xbc => &mut birth.size_velocity,
            0xc8 => &mut birth.size_acceleration,
            _ => return Err(invalid()),
        };
        Ok(&mut vector[axis])
    }

    fn model_animation(&self, at: usize) -> Result<ModelAnimation> {
        ensure!(
            dol::u16(&self.modifiers, at + 2)? == 0x5c,
            "unsupported effect animation destination"
        );
        let model = u8::try_from(dol::u16(&self.modifiers, at + 4)?)?;
        let clip = dol::u16(&self.modifiers, at + 6)?;
        let blend_ticks = u8::try_from(dol::u16(&self.modifiers, at + 8)?)?;
        let speed = dol::u16(&self.modifiers, at + 10)?;
        let repeat = dol::u16(&self.modifiers, at + 12)?;
        ensure!(
            matches!(repeat, 0 | 8) && dol::u16(&self.modifiers, at + 14)? == 0,
            "unsupported effect animation control"
        );
        let animation = ModelAnimation {
            model,
            clip,
            frame: 0.,
            blend_ticks,
            rate: if speed == 0 {
                0.5
            } else {
                f32::from(speed) * 0.01
            },
            repeat: repeat == 0,
        };
        animation.validate()?;
        Ok(animation)
    }

    fn scalar_edits(
        &self,
        actor: &[u8],
        pointer: u16,
        birth: &mut ParticleBirth,
        state: &mut EditState,
        inherited: bool,
    ) -> Result<()> {
        let row = Row(actor);
        let mut at = usize::from(pointer);
        let mut explicit_set = HashSet::new();
        loop {
            let opcode = dol::u16(&self.modifiers, at)?;
            if opcode == 65535 {
                if let Some(animation) = birth.animation {
                    let model = birth
                        .model
                        .get_or_insert(ValueRange::fixed(f32::from(actor[212])));
                    ensure!(
                        model.min == f32::from(animation.model) && model.max == model.min,
                        "effect animation selects a different model"
                    );
                }
                // Preserve explicit overrides even when equal to the actor's default.
                let targets = (0x34..=0x78)
                    .step_by(4)
                    .chain([0x84])
                    .chain((0x98..=0xd0).step_by(4));
                for target in targets {
                    let slot = Self::scalar_slot(birth, target, actor[0])?;
                    if !explicit_set.contains(&target)
                        && *slot == Some(ValueRange::fixed(row.float(usize::from(target))))
                    {
                        *slot = None;
                    }
                }
                return Ok(());
            }
            if opcode == 9 {
                let target = dol::u16(&self.modifiers, at + 2)?;
                let polar = Row(self
                    .modifiers
                    .get(at..at + 24)
                    .context("truncated effect polar modifier")?);
                let angles = polar.vector(4);
                let radius = polar.float(16);
                ensure!(
                    angles.into_iter().all(f32::is_finite) && radius.is_finite(),
                    "invalid effect polar modifier"
                );
                let radius_jitter = polar.short(20);
                let angle_jitter = polar.short(22);
                let spread = PolarSpread {
                    angles,
                    radius,
                    radius_jitter: f32::from(radius_jitter).abs() * 0.1,
                    angle_jitter: f32::from(angle_jitter).abs() * 0.1,
                    radius_draw: (radius_jitter != 0).then(|| state.draw(birth)),
                    angle_draw: (angle_jitter != 0).then(|| state.draw(birth)),
                };
                match target {
                    0x34 => {
                        birth.offset_spread = Some(spread);
                        birth.offset = [None; 3];
                    }
                    0x40 => {
                        birth.velocity_spread = Some(spread);
                        birth.velocity = [None; 3];
                    }
                    _ => anyhow::bail!("unsupported effect polar destination {target:#x}"),
                }
                at += 24;
                continue;
            }
            if opcode == 22 {
                ensure!(
                    actor[0] == 3 && row.word(20) & 0x20 != 0,
                    "effect animation requires program-owned model playback"
                );
                let animation = self.model_animation(at)?;
                ensure!(
                    birth.animation.replace(animation).is_none(),
                    "duplicate effect animation start"
                );
                at += 16;
                continue;
            }
            if opcode == 1 {
                let target = dol::u16(&self.modifiers, at + 2)?;
                for axis in 0..3 {
                    let offset = target + axis * 4;
                    let value =
                        f32::from_bits(dol::u32(&self.modifiers, at + 4 + usize::from(axis) * 4)?);
                    ensure!(value.is_finite(), "non-finite effect vector modifier");
                    *Self::scalar_slot(birth, offset, actor[0])? = Some(ValueRange::fixed(value));
                    explicit_set.insert(offset);
                }
                at += 16;
                continue;
            }
            if opcode == 18 {
                let target = dol::u16(&self.modifiers, at + 2)?;
                let channels = match target {
                    0x18 => &mut birth.color,
                    0x20 => &mut birth.end_color,
                    _ => anyhow::bail!("unsupported packed effect color destination"),
                };
                for (channel, value) in channels.iter_mut().enumerate() {
                    let raw = dol::u16(&self.modifiers, at + 4 + channel * 2)?;
                    ensure!(raw < 0x7ff8, "dynamic packed effect color is unsupported");
                    *value = Some(ValueRange::fixed(f32::from(raw as i16)));
                }
                at += 12;
                continue;
            }
            if opcode == 26 {
                let words = (0..12)
                    .map(|i| dol::u16(&self.modifiers, at + i * 2))
                    .collect::<Result<Vec<_>>>()?;
                ensure!(
                    words[0..4] == [26, 0x40, 0, 0]
                        && (0x7ff8..=0x7ffb).contains(&words[4])
                        && words[5..] == [0, 27, 0x40, 0, 0, 0, 0]
                        && actor[0] == 3
                        && row.word(20) & 0x4000_0000 != 0
                        && row.word(20) & 4 != 0
                        && actor[145] & 2 != 0,
                    "unsupported held model frame"
                );
                let frame = state.scratch[usize::from(words[4] - 0x7ff8)]
                    .context("held model frame scratch is empty")?;
                ensure!(frame.min == frame.max, "held model frame is variable");
                birth.animation = Some(ModelAnimation {
                    model: actor[212],
                    clip: u16::from(actor[213]),
                    frame: frame.min,
                    blend_ticks: 0,
                    rate: 0.,
                    repeat: true,
                });
                at += 24;
                continue;
            }
            if matches!(opcode, 0 | 2 | 3 | 4 | 5 | 10 | 12 | 23 | 25) {
                let target = dol::u16(&self.modifiers, at + 2)?;
                if opcode == 25 {
                    ensure!(
                        (0x2c..=0x2f).contains(&target),
                        "unsupported effect integer division destination"
                    );
                }
                let operand = dol::u16(&self.modifiers, at + 4)?;
                let value = if opcode == 2 {
                    ensure!(
                        (1..0x7ff8).contains(&operand),
                        "invalid effect integer random range"
                    );
                    ValueRange {
                        min: 0.,
                        max: f32::from(operand - 1),
                        step: 1.,
                        draw: Some(state.draw(birth)),
                        reverse: false,
                    }
                } else if (0x7ffc..=0x7fff).contains(&operand) {
                    state.integers[usize::from(operand - 0x7ffc)]
                        .context("effect integer scratch is empty")?
                } else {
                    ValueRange::fixed(f32::from(operand as i16))
                };
                if (0x7ff8..=0x7ffb).contains(&target) {
                    ensure!(
                        matches!(opcode, 0 | 2 | 3 | 5),
                        "unsupported effect scalar high-half edit"
                    );
                    // A halfword write invalidates the float scratch value. The
                    // operand's random draw above still advances draw order.
                    state.scratch[usize::from(target - 0x7ff8)] = None;
                    at += 8;
                    continue;
                }
                if target == 0x60 && opcode == 3 {
                    let before = birth.angles[2].unwrap_or(ValueRange::fixed(row.float(0x60)));
                    ensure!(
                        before.min == before.max && value.min == value.max && value.draw.is_none(),
                        "variable effect roll halfword"
                    );
                    let bits = before.min.to_bits();
                    let high = i32::try_from(bits >> 16)? + value.min as i32;
                    let high = u16::try_from(high).context("effect roll halfword overflows")?;
                    birth.angles[2] = Some(ValueRange::fixed(f32::from_bits(
                        u32::from(high) << 16 | bits & 0xffff,
                    )));
                    explicit_set.insert(target);
                    at += 8;
                    continue;
                }
                if target == 0x8c && opcode == 10 {
                    ensure!(
                        value.min == value.max && (0. ..=255.).contains(&value.min),
                        "variable effect attachment index"
                    );
                    if row.word(20) & (0x4000_0000 | 0x2000_0000) != 0 {
                        birth.attachment_bone = Some(value.min as u8);
                    } else {
                        ensure!(
                            row.word(20) & 0x200 != 0 && value.min < 16.,
                            "effect group is absent"
                        );
                        birth.effect_group = Some(value.min as u8);
                    }
                    at += 8;
                    continue;
                }
                if inherited
                    && matches!(opcode, 3 | 4)
                    && (8..=14).contains(&target)
                    && target.is_multiple_of(2)
                {
                    let axis = usize::from((target - 8) / 2);
                    let field = BirthField::Uv(axis as u8);
                    let before = birth.uv[axis]
                        .unwrap_or(ValueRange::fixed(f32::from(row.short(usize::from(target)))));
                    if accumulate(&mut birth.sums, field, before, value, opcode == 4) {
                        birth.uv[axis] = None;
                        at += 8;
                        continue;
                    }
                }
                let index = usize::from(target);
                let (slot, default) = match target {
                    0x7ffc..=0x7fff => (&mut state.integers[index - 0x7ffc], 0),
                    8..=14 if index.is_multiple_of(2) => {
                        (&mut birth.uv[(index - 8) / 2], row.short(index))
                    }
                    0x18..=0x1e if index.is_multiple_of(2) => {
                        (&mut birth.color[(index - 0x18) / 2], row.short(index))
                    }
                    0x20..=0x26 if index.is_multiple_of(2) => {
                        (&mut birth.end_color[(index - 0x20) / 2], row.short(index))
                    }
                    3 if opcode == 3 => (&mut birth.alpha_palette, i16::from(actor[4])),
                    3 => (&mut birth.palette, i16::from(actor[3])),
                    0x10 => (&mut birth.lifetime, row.short(index)),
                    0x12 => (&mut birth.geometry_count, i16::from(actor[index])),
                    0x13 => (&mut birth.phase, i16::from(actor[index])),
                    0x28..=0x2b => (&mut birth.brighten[index - 0x28], i16::from(actor[index])),
                    0x2c..=0x2f => (&mut birth.fade[index - 0x2c], i16::from(actor[index])),
                    0x30 => (&mut birth.brighten_until, 0),
                    0x31 => (&mut birth.fade_from, i16::from(actor[index])),
                    0x8d => (&mut birth.uv[1], 0),
                    0xd4 => (&mut birth.model, i16::from(actor[index])),
                    _ => anyhow::bail!("unsupported effect integer destination {target:#x}"),
                };
                let initial = slot.unwrap_or_else(|| ValueRange::fixed(f32::from(default)));
                let result = match opcode {
                    3 | 12 | 4 | 23 => {
                        let sign = if matches!(opcode, 4 | 23) { -1. } else { 1. };
                        ValueRange {
                            min: initial.min + sign * value.min,
                            max: initial.max + sign * value.max,
                            step: if value.step != 0. {
                                value.step
                            } else {
                                initial.step
                            },
                            draw: value.draw.or(initial.draw),
                            reverse: value.reverse ^ initial.reverse,
                        }
                    }
                    5 => {
                        ensure!(
                            value.min == value.max || initial.min == initial.max,
                            "nonlinear integer variation needs decoding"
                        );
                        let (a, b) = if value.min == value.max {
                            (initial.min * value.min, initial.max * value.min)
                        } else {
                            (initial.min * value.min, initial.min * value.max)
                        };
                        ValueRange {
                            min: a.min(b),
                            max: a.max(b),
                            step: if value.min == value.max {
                                initial.step * value.min.abs()
                            } else {
                                value.step * initial.min.abs()
                            },
                            draw: value.draw.or(initial.draw),
                            reverse: initial.reverse ^ value.reverse ^ (a > b),
                        }
                    }
                    25 => {
                        ensure!(
                            initial.min == initial.max && value.min == value.max && value.min != 0.,
                            "varying effect integer division is unsupported"
                        );
                        ValueRange::fixed((initial.min / value.min).trunc())
                    }
                    _ => value,
                };
                result.validate()?;
                if opcode == 3 && target == 3 {
                    ensure!(
                        result.min >= 0. && result.max <= 255.,
                        "effect alpha palette edit crosses native byte range"
                    );
                }
                *slot = Some(result);
                at += 8;
                continue;
            }
            if opcode == 21 {
                let flags = dol::u32(&self.modifiers, at + 4)?;
                ensure!(
                    flags & !0x10400020 == 0,
                    "unsupported effect modifier flags"
                );
                if flags & 0x20 != 0 {
                    ensure!(actor[0] == 18, "effect depth modifier requires a ribbon");
                    birth.ribbon_depth = true;
                }
                birth.cull_back |= flags & 0x10000000 != 0;
                birth.element_tint |= flags & 0x400000 != 0;
                at += 8;
                continue;
            }
            ensure!(
                matches!(opcode, 7 | 8 | 11 | 13 | 14 | 15),
                "unsupported effect modifier opcode {opcode}"
            );
            let target = dol::u16(&self.modifiers, at + 2)?;
            if opcode == 7 && target == 0x80 {
                ensure!(
                    actor[0] == 4
                        && row.word(20) & 0x4000_0000 != 0
                        && dol::u32(&self.modifiers, at + 8)? == 0
                        && f32::from_bits(dol::u32(&self.modifiers, at + 4)?).is_finite(),
                    "unsupported owner-bone auxiliary scalar"
                );
                at += 12;
                continue;
            }
            let value = if opcode == 11 {
                let range = dol::signed(&self.modifiers, at + 4)?;
                let extent = (f32::from(range).abs() - 1.) * 0.1;
                ValueRange {
                    min: if range == 0 {
                        f32::from(i16::MIN) * 0.1
                    } else {
                        -extent
                    },
                    max: if range == 0 {
                        f32::from(i16::MAX) * 0.1
                    } else {
                        extent
                    },
                    step: if range == 1 || range == -1 { 0. } else { 0.1 },
                    draw: Some(state.draw(birth)),
                    reverse: false,
                }
            } else {
                let source = dol::u16(&self.modifiers, at + 8)?;
                if (0x7ff8..=0x7ffb).contains(&source) {
                    state.scratch[usize::from(source - 0x7ff8)]
                        .context("effect modifier reads empty scalar scratch")?
                } else {
                    ensure!(
                        dol::u32(&self.modifiers, at + 8)? == 0,
                        "dynamic effect modifier needs decoding"
                    );
                    let value = f32::from_bits(dol::u32(&self.modifiers, at + 4)?);
                    ensure!(value.is_finite(), "non-finite effect modifier");
                    ValueRange::fixed(value)
                }
            };
            let initial = if (0x7ff8..=0x7ffb).contains(&target) {
                state.scratch[usize::from(target - 0x7ff8)]
            } else {
                *Self::scalar_slot(birth, target, actor[0])?
            };
            let initial = initial.or_else(|| {
                (opcode != 7 && opcode != 11 && target < 0x7ff8)
                    .then(|| ValueRange::fixed(row.float(usize::from(target))))
            });
            let sum_field = vector_field(target).and_then(|(base, axis)| {
                let axis = axis as u8;
                match base {
                    0x34 => Some(BirthField::Offset(axis)),
                    0x40 => Some(BirthField::Velocity(axis)),
                    0xb0..0xe0 if actor[0] == 15 => Some(BirthField::QuadVertex {
                        corner: ((base - 0xb0) / 12) as u8,
                        axis,
                    }),
                    0xe0.. if actor[0] == 15 => Some(BirthField::QuadVertexVelocity {
                        corner: ((base - 0xe0) / 12) as u8,
                        axis,
                    }),
                    0xb0 => Some(BirthField::Size(axis)),
                    _ => None,
                }
            });
            if matches!(opcode, 8 | 13)
                && let Some(field) = sum_field
            {
                let before = initial.context("effect has no initial scalar")?;
                if accumulate(&mut birth.sums, field, before, value, opcode == 13) {
                    *Self::scalar_slot(birth, target, actor[0])? = None;
                    explicit_set.insert(target);
                    at += 12;
                    continue;
                }
            }
            let mut result = if opcode == 7 || opcode == 11 {
                value
            } else if opcode == 8 || opcode == 13 {
                let initial = initial.context("effect scratch arithmetic before initialization")?;
                let correlated = initial.draw.is_some() && initial.draw == value.draw;
                ensure!(
                    initial.min == initial.max || value.min == value.max || correlated,
                    "independent effect variations need decoding at {at:#x}, target {target:#x}"
                );
                let sign = if opcode == 13 { -1. } else { 1. };
                let endpoints = |v: ValueRange| {
                    if v.reverse {
                        (v.max, v.min)
                    } else {
                        (v.min, v.max)
                    }
                };
                let (value_start, value_end) = endpoints(value);
                let (start, end) = endpoints(initial);
                let a = start + sign * value_start;
                let b = end + sign * value_end;
                ValueRange {
                    min: a.min(b),
                    max: a.max(b),
                    step: if initial.min != initial.max && value.min != value.max && correlated {
                        let initial_step = initial.step * if initial.reverse { -1. } else { 1. };
                        let value_step = value.step * if value.reverse { -1. } else { 1. };
                        (initial_step + sign * value_step).abs()
                    } else if initial.min == initial.max {
                        value.step
                    } else {
                        initial.step
                    },
                    draw: value.draw.or(initial.draw),
                    reverse: a > b,
                }
            } else {
                let initial = initial.context("effect scratch multiply before initialization")?;
                ensure!(
                    value.min == value.max && (opcode != 15 || value.min != 0.),
                    "nonlinear effect variation needs decoding"
                );
                let factor = if opcode == 15 {
                    1. / value.min
                } else {
                    value.min
                };
                scaled(initial, factor)
            };
            // The native draw still advances `random_draws`, but a collapsed
            // range carries no randomness into the authored birth value.
            if result.min == result.max && result.draw.is_some() && !result.reverse {
                result = ValueRange::fixed(result.min);
            }
            result.validate()?;
            if actor[0] == 3 && target == 0x5c {
                let heading = if birth.angles[1].is_some() {
                    birth.yaw_heading
                } else {
                    1.
                };
                birth.yaw_heading = match opcode {
                    7 | 11 => 0.,
                    14 => heading * value.min,
                    15 => heading / value.min,
                    _ => heading,
                };
                ensure!(
                    birth.yaw_heading.is_finite(),
                    "non-finite effect model yaw heading"
                );
            }
            if (0x7ff8..=0x7ffb).contains(&target) {
                state.scratch[usize::from(target - 0x7ff8)] = Some(result);
            } else {
                explicit_set.insert(target);
                *Self::scalar_slot(birth, target, actor[0])? = Some(result);
            }
            at += if opcode == 11 { 8 } else { 12 };
        }
    }

    fn delayed_motion(&self, pointer: u16, state: &mut EditState) -> Result<MotionChange> {
        let mut at = usize::from(pointer);
        let mut motion = MotionChange::default();
        loop {
            let opcode = dol::u16(&self.modifiers, at)?;
            if opcode == 65535 {
                return Ok(motion);
            }
            if opcode == 22 {
                let animation = self.model_animation(at)?;
                ensure!(
                    motion.animation.replace(animation).is_none(),
                    "duplicate delayed effect animation"
                );
                at += 16;
                continue;
            }
            ensure!(
                matches!(opcode, 7 | 8 | 14 | 30) && dol::u32(&self.modifiers, at + 8)? == 0,
                "unsupported delayed effect motion edit"
            );
            let target = dol::u16(&self.modifiers, at + 2)?;
            let value = f32::from_bits(dol::u32(&self.modifiers, at + 4)?);
            ensure!(value.is_finite(), "non-finite delayed effect motion");
            if (0x7ff8..=0x7ffb).contains(&target) {
                ensure!(
                    matches!(opcode, 7 | 8 | 14),
                    "unsupported delayed scratch edit"
                );
                let slot = &mut state.scratch[usize::from(target - 0x7ff8)];
                let result = if opcode == 7 {
                    ValueRange::fixed(value)
                } else {
                    let mut range = slot.context("delayed effect scratch is empty")?;
                    if opcode == 8 {
                        range.min += value;
                        range.max += value;
                    } else {
                        range = scaled(range, value);
                    }
                    range
                };
                result.validate()?;
                *slot = Some(result);
                at += 12;
                continue;
            }
            if opcode == 30 {
                let forward = motion.forward_motion.get_or_insert_default();
                match target {
                    0x40 => forward.velocity = Some(value),
                    0x4c => forward.acceleration = Some(value),
                    _ => anyhow::bail!("unsupported delayed forward target {target:#x}"),
                }
                at += 12;
                continue;
            }
            let invalid = || {
                if opcode == 7 {
                    anyhow::anyhow!("unsupported delayed effect motion target {target:#x}")
                } else {
                    anyhow::anyhow!(
                        "unsupported delayed effect velocity arithmetic target {target:#x}"
                    )
                }
            };
            let (base, axis) = vector_field(target).ok_or_else(invalid)?;
            let add = match base {
                0x40 => Some(&mut motion.velocity_add),
                0x58 => Some(&mut motion.angles_add),
                0x64 => Some(&mut motion.angular_velocity_add),
                _ => None,
            };
            match opcode {
                8 => add.ok_or_else(invalid)?.get_or_insert([0.; 3])[axis] += value,
                14 if base == 0x40 => {
                    motion.velocity_scale.get_or_insert([1.; 3])[axis] *= value;
                    if let Some(add) = &mut motion.velocity_add {
                        add[axis] *= value;
                    }
                }
                7 => {
                    let vector = match base {
                        0x34 => &mut motion.offset,
                        0x40 => &mut motion.velocity,
                        0x4c => &mut motion.acceleration,
                        0x58 => &mut motion.angles,
                        0x64 => &mut motion.angular_velocity,
                        0xb0 => &mut motion.size,
                        0xbc => &mut motion.size_velocity,
                        0xc8 => &mut motion.size_acceleration,
                        _ => return Err(invalid()),
                    };
                    vector[axis] = Some(value);
                    if let Some(Some(add)) = add {
                        add[axis] = 0.;
                    }
                    if base == 0x40
                        && let Some(scale) = &mut motion.velocity_scale
                    {
                        scale[axis] = 1.;
                    }
                }
                _ => return Err(invalid()),
            }
            at += 12;
        }
    }

    pub(crate) fn simple_program(&self, index: usize) -> Result<Vec<ScheduledEvent>> {
        self.program(index, None)
    }

    fn schedule(
        &self,
        index: usize,
        bones: Option<&[String]>,
    ) -> Result<Vec<(u32, Command, bool)>> {
        let start = *self.roots.get(index).context("effect program is absent")?;
        let mut rows = self
            .commands
            .get(start..)
            .context("effect command root exceeds bank")?
            .iter();
        let mut at = 0;
        let mut events = Vec::new();
        loop {
            let &row = rows.next().context("unterminated effect program")?;
            at = at.max(row.age.max(0) as u32);
            match row.opcode {
                254 => break,
                255 => {
                    let &payload = rows.next().context("effect repeat has no payload")?;
                    let interval = (row.operand as i16).max(0) as u32;
                    for emission in 0..row.argument.max(1) {
                        events.push((at + u32::from(emission) * interval, true, payload));
                    }
                }
                _ => events.push((at, false, row)),
            }
        }
        // Ties preserve source order, with ordinary events before repeats.
        events.retain(|(tick, repeated, _)| !repeated || *tick < at);
        events.sort_by_key(|&(tick, repeated, _)| (tick, repeated));
        let mut expanded = Vec::new();
        for (tick, repeated, row) in events {
            if row.opcode >= 252 || !(250..=253).contains(&row.argument) {
                expanded.push((tick, row, false));
                continue;
            }
            ensure!(!repeated, "repeated effect origin groups are unsupported");
            let bones = bones.context("effect origin group has no owner bones")?;
            let prefix = format!("ef{:02}", row.argument - 250);
            let mut inherited = false;
            for (bone, name) in bones.iter().enumerate() {
                if name.to_ascii_lowercase().starts_with(&prefix) {
                    ensure!(
                        (1..128).contains(&bone),
                        "effect origin group bone is out of range"
                    );
                    expanded.push((
                        tick,
                        Command {
                            argument: bone as u8,
                            ..row
                        },
                        inherited,
                    ));
                    inherited = true;
                }
            }
            ensure!(inherited, "effect origin group {prefix} is empty");
        }
        Ok(expanded)
    }

    fn program(&self, index: usize, bones: Option<&[String]>) -> Result<Vec<ScheduledEvent>> {
        let mut state = EditState::default();
        let mut retained_spawns = Vec::new();
        let mut spawns = 0;
        let mut events = Vec::new();
        for (at, row, inherited) in self.schedule(index, bones)? {
            let Command {
                opcode: command,
                argument,
                operand,
                ..
            } = row;
            let operation = match command {
                252 => EffectOperation::Sound {
                    id: operand,
                    priority: argument,
                },
                253 => EffectOperation::SetMotion {
                    spawn: *retained_spawns
                        .get(usize::from(argument))
                        .context("delayed effect refers to missing retained spawn")?,
                    motion: Box::new(self.delayed_motion(operand, &mut state)?),
                },
                0..=251 => {
                    let actor = self.actor(command)?;
                    if actor[0] == 0
                        && actor
                            .iter()
                            .enumerate()
                            .all(|(index, &byte)| byte == if index == 50 { 255 } else { 0 })
                    {
                        continue;
                    }
                    if actor[0] == 22 {
                        EffectOperation::Shake {
                            duration: u32::try_from(Row(actor).short(16))?,
                            amplitude: Row(actor).word(20),
                        }
                    } else if actor[0] == 24 {
                        let Declaration::StageTint { color, duration } =
                            self.simple_particle(command)?
                        else {
                            unreachable!()
                        };
                        EffectOperation::StageTint { color, duration }
                    } else if actor[0] == 25 {
                        let Declaration::Notice { text } = self.simple_particle(command)? else {
                            unreachable!()
                        };
                        EffectOperation::Notice { text }
                    } else {
                        ensure!(
                            argument < 128,
                            "unsupported effect origin selector {argument} for actor {command}"
                        );
                        ensure!(actor[0] != 0, "effect spawn refers to an empty actor");
                        let mut birth = if inherited {
                            let Some(ScheduledEvent {
                                operation: EffectOperation::Spawn { birth, .. },
                                ..
                            }) = events.last()
                            else {
                                anyhow::bail!("grouped effect has no predecessor");
                            };
                            let mut previous = ParticleBirth::clone(birth);
                            if let Some(lifetime) = &mut previous.lifetime
                                && lifetime.min > 0.
                            {
                                lifetime.min -= 1.;
                                lifetime.max -= 1.;
                            }
                            previous.random_draws = 0;
                            previous
                        } else {
                            ParticleBirth::default()
                        };
                        birth.origin_bone = (argument != 0).then_some(argument);
                        let (mut blend, mut palette) = (None, None);
                        let mut edits = usize::from(operand);
                        if edits != 0 {
                            while dol::u16(&self.modifiers, edits)? == 10
                                && matches!(dol::u16(&self.modifiers, edits + 2)?, 1 | 3)
                            {
                                let target = dol::u16(&self.modifiers, edits + 2)?;
                                let value = u8::try_from(dol::u16(&self.modifiers, edits + 4)?)?;
                                if target == 1 {
                                    ensure!(value <= 1, "unsupported effect blend");
                                    blend = Some(value);
                                } else {
                                    palette = Some(value);
                                }
                                edits += 8;
                            }
                            self.scalar_edits(
                                actor,
                                u16::try_from(edits)?,
                                &mut birth,
                                &mut state,
                                inherited,
                            )?;
                        }
                        if let Some(lifetime) = &mut birth.lifetime
                            && lifetime.min > 0.
                        {
                            lifetime.min += 1.;
                            lifetime.max += 1.;
                        }
                        if actor[0] == 3
                            && matches!(blend.unwrap_or(actor[1]), 1 | 2)
                            && let Some(animation) = &mut birth.animation
                        {
                            animation.frame += animation.rate;
                        }
                        if Row(actor).word(20) & 0x20000 != 0 {
                            birth.model_parent = Some(ModelParent {
                                spawn: *retained_spawns.get(usize::from(actor[141])).context(
                                    "effect model attachment has no earlier retained birth",
                                )?,
                                joint: actor[140],
                            });
                        }
                        state.draws += i64::from(birth.random_draws);
                        if Row(actor).word(20) & 0x40000 != 0 {
                            retained_spawns.push(spawns);
                        }
                        spawns += 1;
                        EffectOperation::Spawn {
                            particle: command,
                            blend,
                            palette,
                            birth: Box::new(birth),
                        }
                    }
                }
                _ => anyhow::bail!("effect program requires retained edit"),
            };
            events.push(ScheduledEvent { at, operation });
        }
        Ok(events)
    }
}

fn label(declaration: &Declaration) -> String {
    let blend = |mode| match mode {
        0 => "alpha",
        1 => "additive",
        2 => "subtractive",
        _ => "effect",
    };
    let visual = match declaration {
        Declaration::ModelParticle { visual, .. } => {
            return format!("{}-model", blend(visual.blend));
        }
        Declaration::Particle { visual, .. } => visual,
        _ => return "effect".into(),
    };
    let facing = match visual.orientation {
        Orientation::Billboard => "billboard-",
        Orientation::Camera => "camera-",
        Orientation::FollowMotion => "motion-",
        _ => "",
    };
    let shape = match visual.geometry {
        ParticleShape::Ring { .. } => "ring",
        ParticleShape::Quad => "quad",
        ParticleShape::Hemisphere { .. } => "hemisphere",
        ParticleShape::Orbit => "orbit",
        ParticleShape::BillboardTrail => "billboard-trail",
        ParticleShape::RadialQuads { .. } => "radial-quads",
        ParticleShape::Spiral { .. } => "spiral",
        ParticleShape::Disc { .. } => "disc",
        ParticleShape::Shell { .. } => "shell",
        ParticleShape::Sphere { .. } => "sphere",
        ParticleShape::Ribbon { .. } => "ribbon",
        ParticleShape::VertexQuad { .. } => "vertex-quad",
        ParticleShape::TriangleBand => "triangle-band",
        ParticleShape::SquareBand => "square-band",
        ParticleShape::Unsupported { .. } => "unsupported-geometry",
        _ => "effect",
    };
    format!("{}-{facing}{shape}", blend(visual.blend))
}

pub(crate) fn name_programs(
    bank: &NativeBank<'_>,
    programs: &mut [Vec<ScheduledEvent>],
    include: &[u8],
    mut bind: impl FnMut(u8, &mut Declaration) -> Result<()>,
) -> Result<(Vec<String>, Vec<Declaration>)> {
    let mut used = BTreeSet::from_iter(include.iter().copied());
    for event in programs.iter().flatten() {
        if let EffectOperation::Spawn { particle, .. } = event.operation {
            used.insert(particle);
        }
    }
    let mut templates = Vec::new();
    let mut names = Vec::new();
    let mut remap = BTreeMap::new();
    let mut counts = BTreeMap::<String, usize>::new();
    for actor in used {
        let mut declaration = bank.simple_particle(actor).with_context(|| {
            format!(
                "effect actor {actor}, kind {}",
                bank.actor(actor).map(|row| row[0]).unwrap_or(255)
            )
        })?;
        bind(actor, &mut declaration)?;
        let special = include.contains(&actor) && actor == 19;
        if !special && let Some(index) = templates.iter().position(|old| old == &declaration) {
            remap.insert(actor, u8::try_from(index)?);
            continue;
        }
        let base = if special {
            STUN_BIRD.to_string()
        } else {
            label(&declaration)
        };
        let number = counts.entry(base.clone()).or_default();
        *number += 1;
        names.push(if *number == 1 {
            base
        } else {
            format!("{base}-{number}")
        });
        remap.insert(actor, u8::try_from(templates.len())?);
        templates.push(declaration);
    }
    for event in programs.iter_mut().flatten() {
        if let EffectOperation::Spawn { particle, .. } = &mut event.operation {
            *particle = remap[particle];
        }
    }
    Ok((names, templates))
}

/// Bind palette strides before interning declarations. A controller we cannot
/// decode leaves an explicit whole-program marker instead of a partial effect.
pub fn decode_effect_bank(
    bank: &NativeBank<'_>,
    bones: &[String],
    include: &[u8],
    mut bind: impl FnMut(u8, &mut Declaration) -> Result<()>,
) -> Result<Definition> {
    let mut programs = (0..bank.roots.len())
        .map(|index| match bank.program(index, Some(bones)) {
            Ok(program) => program,
            Err(error) => vec![ScheduledEvent {
                at: 0,
                operation: EffectOperation::Unsupported {
                    reason: format!("effect program {index}: {error:#}"),
                },
            }],
        })
        .collect::<Vec<_>>();
    let (template_names, templates) =
        name_programs(bank, &mut programs, include, |actor, declaration| {
            bind(bank.actor(actor)?[6], declaration)
        })?;
    Ok(Definition {
        programs,
        template_names,
        templates,
        artwork: None,
    })
}
