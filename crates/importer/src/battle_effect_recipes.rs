//! Direct reader for the native `ef1` battle-effect program bank.
//! Unsupported commands never become a partial program. The cross-source API
//! can retain a whole unavailable program until its controller is implemented.
use crate::prelude::*;
use edits::EditState;
use resonance_content::battle_effect::{
    EffectOperation, ModelParent, ParticleBirth, ScheduledEvent, UvAnimation, UvChange,
    declaration::Declaration,
    document::{Definition, STUN_BIRD},
    visual::{Orientation, ParticleShape, ParticleTexture},
};
use std::borrow::Cow;

mod edits;
mod particle;

/// Command size in bytes and count of leading 32-bit operands. The remaining
/// operands are 16-bit. Both source encodings use this layout.
pub(crate) fn modifier_layout(opcode: u16) -> Result<(usize, usize)> {
    Ok(match opcode {
        0 | 2..=6 | 10..=12 | 23..=25 => (8, 0),
        21 => (8, 1),
        1 => (16, 3),
        22 => (16, 0),
        7 | 8 | 13..=15 | 26 | 27 | 30 => (12, 1),
        18 => (12, 0),
        9 => (24, 4),
        _ => bail!("Steam particle modifier {opcode} is not converted"),
    })
}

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

/// Positive native durations store the final age, including age zero.
fn shift_lifetime(birth: &mut ParticleBirth, delta: f32) {
    if let Some(range) = &mut birth.lifetime
        && range.min > 0.
    {
        range.min += delta;
        range.max += delta;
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
        particle::read(self.actor(index)?, &self.uv)
    }

    /// Exact atlas requests shared by stored scene and skill programs.
    pub(crate) fn palette_requests(
        &self,
        programs: &[Vec<ScheduledEvent>],
    ) -> Result<BTreeMap<(u8, u8), BTreeSet<u8>>> {
        let mut requested = BTreeMap::<(u8, u8), BTreeSet<u8>>::new();
        for (actor, mut selectors) in palette_selectors(programs) {
            let row = self.actor(actor)?;
            let declaration = particle::read(row, &self.uv)?;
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
                    .entry((slot, row[6]))
                    .or_default()
                    .extend(selectors);
            }
        }
        Ok(requested)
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
        let mut expanded = Vec::with_capacity(events.len());
        for (tick, repeated, mut row) in events {
            if row.opcode >= 252 || !(250..=253).contains(&row.argument) {
                expanded.push((tick, row, false));
                continue;
            }
            ensure!(!repeated, "repeated effect origin groups are unsupported");
            let bones = bones.context("effect origin group has no owner bones")?;
            let prefix = format!("ef{:02}", row.argument - 250);
            let mut inherited = false;
            for (bone, name) in bones.iter().enumerate() {
                if name
                    .get(..prefix.len())
                    .is_some_and(|s| s.eq_ignore_ascii_case(&prefix))
                {
                    ensure!(
                        (1..128).contains(&bone),
                        "effect origin group bone is out of range"
                    );
                    row.argument = bone as u8;
                    expanded.push((tick, row, inherited));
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
                    if actor[50] == 255 && actor[..50].iter().chain(&actor[51..]).all(|&b| b == 0) {
                        continue;
                    }
                    if actor[0] == 22 {
                        EffectOperation::Shake {
                            duration: u32::try_from(Row(actor).short(16))?,
                            amplitude: Row(actor).word(20),
                        }
                    } else if matches!(actor[0], 24 | 25) {
                        match particle::read(actor, &self.uv)? {
                            Declaration::StageTint { color, duration } => {
                                EffectOperation::StageTint { color, duration }
                            }
                            Declaration::Notice { text } => EffectOperation::Notice { text },
                            _ => unreachable!(),
                        }
                    } else {
                        ensure!(
                            argument < 128,
                            "unsupported effect origin selector {argument} for actor {command}"
                        );
                        ensure!(actor[0] != 0, "effect spawn refers to an empty actor");
                        // Each member of a bone group replays the same edits on the
                        // preceding birth. Unwritten scalar fields start and remain
                        // absent. An explicit write matching the template still counts.
                        let mut birth = if inherited {
                            let Some(ScheduledEvent {
                                operation: EffectOperation::Spawn { birth, .. },
                                ..
                            }) = events.last()
                            else {
                                bail!("grouped effect has no predecessor");
                            };
                            let mut previous = ParticleBirth::clone(birth);
                            shift_lifetime(&mut previous, -1.);
                            previous.random_draws = 0;
                            previous
                        } else {
                            ParticleBirth::default()
                        };
                        birth.origin_bone = (argument != 0).then_some(argument);
                        let (blend, palette) =
                            self.birth_edits(actor, operand, &mut birth, &mut state, inherited)?;
                        shift_lifetime(&mut birth, 1.);
                        if actor[0] == 3
                            && matches!(blend.unwrap_or(actor[1]), 1 | 2)
                            && let Some(animation) = &mut birth.animation
                        {
                            animation.frame += animation.rate;
                        }
                        let flags = Row(actor).word(20);
                        if flags & 0x20000 != 0 {
                            birth.model_parent = Some(ModelParent {
                                spawn: *retained_spawns.get(usize::from(actor[141])).context(
                                    "effect model attachment has no earlier retained birth",
                                )?,
                                joint: actor[140],
                            });
                        }
                        if flags & 0x40000 != 0 {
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
                _ => bail!("effect program requires retained edit"),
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
    // Walk the sorted source IDs once, replacing each placeholder with its
    // interned index. Duplicate declarations still retain all source aliases.
    let mut remap = BTreeMap::new();
    remap.extend(include.iter().map(|&id| (id, 0)));
    for event in programs.iter().flatten() {
        if let EffectOperation::Spawn { particle, .. } = event.operation {
            remap.insert(particle, 0);
        }
    }
    let mut templates = Vec::new();
    let mut names = Vec::new();
    let mut counts = BTreeMap::<String, usize>::new();
    let stun_bird = include.contains(&19);
    for (&actor, target) in &mut remap {
        let row = bank
            .actor(actor)
            .with_context(|| format!("effect actor {actor}, kind 255"))?;
        let mut declaration = particle::read(row, &bank.uv)
            .with_context(|| format!("effect actor {actor}, kind {}", row[0]))?;
        bind(actor, &mut declaration)?;
        let special = stun_bird && actor == 19;
        if !special && let Some(index) = templates.iter().position(|old| old == &declaration) {
            *target = u8::try_from(index)?;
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
        *target = u8::try_from(templates.len())?;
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
