//! Direct reader for the native `ef1` battle-effect program bank.
//! Unsupported commands never become a partial program. The cross-source API
//! can retain a whole unavailable program until its controller is implemented.
use crate::prelude::*;
use edits::EditState;
use resonance_content::battle_effect::{
    EffectOperation, ModelParent, ParticleBirth, ParticleBlend, ScheduledEvent,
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

/// Keep source records borrowed. Only render flags differ between declaration
/// variants. Both editions store the per-update RGBA increments and decrements
/// once. Doubling them makes sword arcs disappear halfway through their lifetime.
#[derive(Clone, Copy)]
pub(crate) enum Row<'a> {
    Disc(&'a [u8]),
    Actor(&'a [u8; 360], u32),
    Uv(&'a [u8; 12]),
}

impl std::ops::Index<usize> for Row<'_> {
    type Output = u8;
    fn index(&self, at: usize) -> &u8 {
        &self.tail(at)[0]
    }
}

impl<'a> Row<'a> {
    // All layout coordinates in the compiler are relative to the compact
    // actor. Steam expands flags at 20 and aligns UV coordinates at 4.
    fn tail(&self, at: usize) -> &'a [u8] {
        match self {
            Self::Disc(row) => &row[at..],
            Self::Actor(row, _) => &row[at + if at >= 24 { 8 } else { 0 }..],
            Self::Uv(row) => &row[at + if at >= 2 { 2 } else { 0 }..],
        }
    }

    fn short(&self, at: usize) -> i16 {
        let bytes = self.tail(at)[..2].try_into().unwrap();
        match self {
            Self::Disc(_) => i16::from_be_bytes(bytes),
            _ => i16::from_le_bytes(bytes),
        }
    }

    fn word(&self, at: usize) -> u32 {
        if let Self::Actor(_, flags) = self
            && at == 20
        {
            return *flags;
        }
        let bytes = self.tail(at)[..4].try_into().unwrap();
        match self {
            Self::Disc(_) => u32::from_be_bytes(bytes),
            _ => u32::from_le_bytes(bytes),
        }
    }

    fn empty(&self) -> bool {
        self[50] == 255
            && self.word(20) == 0
            && self.tail(0)[..20] == [0; 20]
            && self.tail(24)[..26] == [0; 26]
            && self.tail(51).iter().all(|&b| b == 0)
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

/// Commands share one timeline while declarations and UV records borrow the source.
pub struct NativeBank<'a> {
    pub modifiers: Cow<'a, [u8]>,
    pub actors: Vec<Row<'a>>,
    pub uv: Vec<Row<'a>>,
    pub commands: Vec<Command>,
    /// Command indices, in native program order.
    pub roots: Vec<usize>,
}

impl<'a> NativeBank<'a> {
    pub(crate) fn read(bytes: &'a [u8]) -> Result<Self> {
        requirements!("invalid effect bank" => bytes.starts_with(b"ef1\0"), bytes.len() >= 20);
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
        requirements!("misaligned effect actor pool" =>
            remainder <= 4, (tail.iter().all(|&byte| byte == 0) || tail == [255, 255, 0, 0])
        );
        let actors = &actors[..actors.len() - remainder];
        let uv = pools.uv;
        ensure!(uv.len().is_multiple_of(10), "misaligned effect UV pool");
        let count = usize::from(bytes[4]);
        let roots = lookup!(pools.roots[..count * 2] => "effect program table is truncated")?;
        let commands = pools
            .commands
            .as_chunks::<6>()
            .0
            .iter()
            .map(|row| {
                let opcode = row[2];
                let mut argument = row[3];
                let mut operand = Row::Disc(row).short(4) as u16;
                if opcode == 252 {
                    (argument, operand) = (operand as u8, u16::from(argument));
                }
                Command {
                    age: Row::Disc(row).short(0),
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
            actors: actors.chunks_exact(352).map(Row::Disc).collect(),
            uv: uv.chunks_exact(10).map(Row::Disc).collect(),
            commands,
            roots,
        })
    }

    pub(crate) fn actor_count(&self) -> usize {
        self.actors.len()
    }

    pub(crate) fn actor(&self, index: u8) -> Result<&Row<'a>> {
        self.actors
            .get(usize::from(index))
            .context("effect actor is absent")
    }

    pub(crate) fn simple_particle(&self, index: u8) -> Result<Declaration> {
        particle::read(self.actor(index)?, &self.uv)
    }

    /// Keep a controller we cannot decode as a whole-program marker.
    pub(crate) fn decode(&self, bones: &[String], include: &[u8]) -> Result<Definition> {
        let programs = (0..self.roots.len())
            .map(|index| {
                self.program(index, Some(bones)).unwrap_or_else(|error| {
                    vec![ScheduledEvent {
                        at: 0,
                        operation: EffectOperation::Unsupported {
                            reason: format!("effect program {index}: {error:#}"),
                        },
                    }]
                })
            })
            .collect();
        let mut bank: Definition = Default::default();
        self.recipes(programs, include)?.publish(&mut bank, None)?;
        Ok(bank)
    }

    /// Resolve each selected actor once. Preserve source order for naming and
    /// aliases, and hold the original strides until the atlas writer binds them.
    pub(crate) fn recipes(
        &self,
        programs: Vec<Vec<ScheduledEvent>>,
        include: &[u8],
    ) -> Result<Recipes> {
        let used = programs
            .iter()
            .flatten()
            .filter_map(|event| match event.operation {
                EffectOperation::Spawn { particle, .. } => Some(particle),
                _ => None,
            })
            .chain(include.iter().copied())
            .collect::<BTreeSet<_>>();
        let actors = read_rows(used, |actor| {
            let row = self
                .actor(actor)
                .with_context(|| format!("effect actor {actor}, kind 255"))?;
            let declaration = particle::read(row, &self.uv)
                .with_context(|| format!("effect actor {actor}, kind {}", row[0]))?;
            Ok((actor, row[6], declaration))
        })?;
        Ok(Recipes {
            programs,
            actors,
            stun_bird: include.contains(&19),
        })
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
        let mut rows =
            lookup!(self.commands[start..] => "effect command root exceeds bank")?.iter();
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
                    if actor.empty() {
                        continue;
                    }
                    if actor[0] == 22 {
                        EffectOperation::Shake {
                            duration: u32::try_from(actor.short(16))?,
                            amplitude: actor.word(20),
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
                        requirements! {
                            "unsupported effect origin selector {argument} for actor {command}" =>
                                argument < 128;
                            "effect spawn refers to an empty actor" => actor[0] != 0;
                        }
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
                            && matches!(blend.map_or(actor[1], |m| m as u8), 1 | 2)
                            && let Some(animation) = &mut birth.animation
                        {
                            animation.frame += animation.rate;
                        }
                        let flags = actor.word(20);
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
        ParticleBlend::Alpha => "alpha",
        ParticleBlend::Additive => "additive",
        ParticleBlend::Subtractive => "subtractive",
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

pub(crate) struct Recipes {
    programs: Vec<Vec<ScheduledEvent>>,
    actors: Vec<(u8, u8, Declaration)>,
    stun_bird: bool,
}
impl Recipes {
    /// Disc atlas pages are keyed by palette stride and selector. Preserve
    /// strides with no explicit selectors to request default sliding windows.
    pub(crate) fn requests(&self, source_slot: u8) -> Result<BTreeMap<u8, BTreeSet<u8>>> {
        let mut requested = BTreeMap::<u8, BTreeSet<u8>>::new();
        let mut strides = [None; 256];
        for (actor, stride, declaration) in &self.actors {
            let Declaration::Particle { visual, template } = declaration else {
                ensure!(
                    matches!(declaration, Declaration::ModelParticle { .. }),
                    "effect declaration {actor}: unsupported declaration"
                );
                continue;
            };
            if let ParticleTexture::Atlas { slot, .. } = visual.texture {
                ensure!(source_slot == slot, "nonlocal effect atlas");
                strides[usize::from(*actor)] = Some(*stride);
                requested
                    .entry(*stride)
                    .or_default()
                    .extend(template.palettes().flatten());
            }
        }
        for event in self.programs.iter().flatten() {
            if let EffectOperation::Spawn {
                particle,
                palette,
                birth,
                ..
            } = &event.operation
                && let Some(stride) = strides[usize::from(*particle)]
            {
                let selectors = requested.entry(stride).or_default();
                selectors.extend(palette);
                for range in [birth.palette, birth.alpha_palette].into_iter().flatten() {
                    selectors.extend(range.selectors());
                }
            }
        }
        Ok(requested)
    }

    /// Bind palette strides before interning declarations. A disc overlay
    /// appends local names and events without disturbing resident indices.
    pub(crate) fn publish(
        self,
        bank: &mut Definition,
        disc: Option<(u8, &BTreeMap<u8, u8>)>,
    ) -> Result<()> {
        let first = bank.actors.len();
        let mut remap = [0; 256];
        let mut counts = BTreeMap::<String, usize>::new();
        for (actor, stride, mut declaration) in self.actors {
            if let Declaration::Particle { visual, .. } = &mut declaration
                && let ParticleTexture::Atlas {
                    slot, palette_set, ..
                } = &mut visual.texture
            {
                if let Some((target, sets)) = disc {
                    *slot = target;
                    *palette_set = sets[&stride];
                } else {
                    *palette_set = stride;
                }
            }
            let target = &mut remap[usize::from(actor)];
            let special = self.stun_bird && actor == 19;
            if !special
                && let Some(index) = bank.actors[first..]
                    .iter()
                    .position(|old| old == &declaration)
            {
                *target = u8::try_from(first + index)?;
                continue;
            }
            let mut name = if special {
                STUN_BIRD.to_string()
            } else {
                label(&declaration)
            };
            let number = counts.entry(name.clone()).or_default();
            *number += 1;
            if *number > 1 {
                name = format!("{name}-{number}");
            }
            if first != 0 {
                name = format!("disc-{name}");
            }
            *target = u8::try_from(bank.actors.len())?;
            bank.template_names.push(name);
            bank.actors.push(declaration);
        }
        for (index, mut program) in self.programs.into_iter().enumerate() {
            for event in &mut program {
                if let EffectOperation::Spawn { particle, .. } = &mut event.operation {
                    *particle = remap[usize::from(*particle)];
                }
            }
            if let Some(steam) = bank.programs.get_mut(index) {
                steam.extend(program);
                steam.sort_by_key(|event| event.at);
            } else {
                bank.programs.push(program);
            }
        }
        Ok(())
    }
}
