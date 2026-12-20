//! Read both encodings of the native `ef1` battle-effect bank in place.
//! Unsupported commands never become a partial program. The cross-source API
//! can retain a whole unavailable program until its controller is implemented.
use crate::audio_effects;
use crate::prelude::*;
use edits::EditState;
use resonance_content::battle_effect::{
    EffectOperation, ModelParent, ParticleBirth, ParticleBlend, ScheduledEvent,
    declaration::Declaration,
    document::{Definition, STUN_BIRD},
    visual::{Orientation, ParticleShape, ParticleTexture},
};

mod edits;
mod particle;

/// Keep source records borrowed. Only render flags differ between declaration
/// variants. Both editions store the per-update RGBA increments and decrements
/// once. Doubling them makes sword arcs disappear halfway through their lifetime.
#[derive(Clone, Copy)]
pub(crate) enum Row<'a> {
    Disc(&'a [u8]),
    Steam(&'a [u8]),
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
            Self::Disc(row) | Self::Steam(row) => &row[at..],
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

/// The six pools need not be stored in directory order. A shared start
/// marks an empty actor pool or an empty data pool before the program roots.
fn pools<'a>(
    bytes: &'a [u8],
    offsets: [usize; 6],
    header: usize,
    invalid: &'static str,
) -> Result<[&'a [u8]; 6]> {
    offsets
        .iter()
        .all(|at| (header..=bytes.len()).contains(at))
        .require(invalid)?;
    Ok(std::array::from_fn(|i| {
        let start = offsets[i];
        if (i == 0 && offsets[1..].contains(&start)) || ((1..4).contains(&i) && start == offsets[4])
        {
            return &bytes[start..start];
        }
        let end = offsets
            .into_iter()
            .filter(|&at| at > start)
            .min()
            .unwrap_or(bytes.len());
        &bytes[start..end]
    }))
}

pub(super) fn steam_pools(bytes: &[u8]) -> Result<[&[u8]; 6]> {
    (bytes.len() >= 40 && bytes.starts_with(b"ef1\0")).require("invalid Steam effect bank")?;
    let offsets = read_array(|i| Ok(word(bytes, 8 + i * 4)? as usize))?;
    let pools = pools(bytes, offsets, 40, "effect section outside bank")?;
    pools[0]
        .len()
        .is_multiple_of(360)
        .require("misaligned Steam effect actor pool")?;
    Ok(pools)
}

/// Both sources use the same timeline. Sound commands keep their full
/// identifier in the operand and their priority in the argument.
#[derive(Clone, Copy)]
struct Command {
    age: i16,
    opcode: u8,
    argument: u8,
    operand: usize,
}

/// Only the disc overlay reassigns the local palette and texture slots.
pub(crate) struct DiscAtlas<'a> {
    pub tpl: &'a [u8],
    pub owner: &'a str,
    pub source: u8,
    pub target: u8,
}

/// Commands share one timeline while declarations and UV records borrow the source.
pub(crate) struct NativeBank<'a> {
    modifiers: Row<'a>,
    actors: Vec<Row<'a>>,
    uv: Vec<Row<'a>>,
    commands: Vec<Command>,
    /// Command indices, in native program order.
    roots: Vec<usize>,
}

impl<'a> NativeBank<'a> {
    pub(super) fn steam(bytes: &'a [u8]) -> Result<Self> {
        let [actors, commands, mods, uv, roots, uv_roots] = steam_pools(bytes)?;
        let mut actors = read_rows(actors.as_chunks::<360>().0, |bytes| {
            (word(bytes, 28)? == 0).require("expanded particle flags are not converted")?;
            Ok(Row::Actor(bytes, word(bytes, 24)?))
        })?;
        let rows = aligned::<8>(commands, "misaligned Steam effect commands")?;
        let tracks = aligned::<12>(uv, "misaligned Steam effect UV pool")?;
        // Modifiers are addressed from the bank header. Keep that offset in
        // errors, including when programs share a suffix.
        let start = word(bytes, 16)? as usize;
        let end = start + mods.len();
        let modifiers = Row::Steam(&bytes[..end]);
        let mut render_flags = BTreeMap::new();
        let mut variants = BTreeMap::new();
        let commands = read_rows(rows, |row| {
            let mut opcode = row[2];
            let value = word(row, 4)?;
            let operand = match opcode {
                252 => usize::from(audio_effects::id(value as u16)?),
                253 | 0..=251 if value != 0 => {
                    let flags = *intern(&mut render_flags, value as usize, |&pointer| {
                        (start..end)
                            .contains(&pointer)
                            .require("effect modifier outside pool")?;
                        modifiers.render_flags(pointer)
                    })?;
                    if flags != 0 {
                        (opcode < 252)
                            .require("static render flags cannot change a retained particle")?;
                        opcode = *intern(&mut variants, (opcode, flags), |&(id, flags)| {
                            (actors.len() < 252).require("too many effect declaration variants")?;
                            let slot = usize::from(id);
                            let actor = lookup!(actors[slot] => "modifier actor exceeds pool")?;
                            let Row::Actor(bytes, original) = *actor else {
                                unreachable!()
                            };
                            let variant = actors.len() as u8;
                            actors.push(Row::Actor(bytes, original | flags));
                            Ok(variant)
                        })?;
                    }
                    value as usize
                }
                _ if (value as i32) < 0 => i16::try_from(value as i32)
                    .context("expanded negative effect operand")?
                    as u16 as usize,
                _ => usize::from(u16::try_from(value).context("expanded effect command operand")?),
            };
            Ok(Command {
                age: signed(row, 0)?,
                opcode,
                argument: row[3],
                operand,
            })
        })?;
        let uv = map_rows(tracks, Row::Uv);
        let roots = read_rows(0..usize::from(bytes[4]), |index| {
            let root = signed(roots, index * 2)?;
            let root = usize::try_from(root).context("negative effect program root")?;
            (root.is_multiple_of(8) && root / 8 < commands.len())
                .require("effect root outside commands")?;
            Ok(root / 8)
        })?;
        for index in 0..usize::from(bytes[5]) {
            native!(root = usize::from(half(uv_roots, index * 2)?) =>
            root.is_multiple_of(12) && root / 12 < uv.len(), "effect UV root outside pool");
        }
        Ok(Self {
            actors,
            modifiers,
            uv,
            commands,
            roots,
        })
    }

    pub(crate) fn disc(bytes: &'a [u8]) -> Result<Self> {
        (bytes.starts_with(b"ef1\0") && bytes.len() >= 20).require("invalid effect bank")?;
        let offsets = read_array(|i| Ok(dol::u16(bytes, 8 + i * 2)? as usize))?;
        let [actors, commands, _, uv, roots, _] =
            pools(bytes, offsets, 20, "effect section exceeds bank")?;
        let (actors, tail) = actors.as_chunks::<352>();
        (tail.len() <= 4 && (tail.iter().all(|&b| b == 0) || tail == [255, 255, 0, 0]))
            .require("misaligned effect actor pool")?;
        let uv = aligned::<10>(uv, "misaligned effect UV pool")?;
        let count = usize::from(bytes[4]);
        let roots = lookup!(roots[..count * 2] => "effect program table is truncated")?;
        let commands = map_rows(commands.as_chunks::<6>().0, |row| {
            let opcode = row[2];
            let value = Row::Disc(row).short(4) as u16;
            let (argument, operand) = if opcode == 252 {
                (value as u8, usize::from(row[3]))
            } else {
                (row[3], usize::from(value))
            };
            Command {
                age: Row::Disc(row).short(0),
                opcode,
                argument,
                operand,
            }
        });
        Ok(Self {
            modifiers: Row::Disc(bytes),
            actors: map_rows(actors, |row| Row::Disc(row)),
            uv: map_rows(uv, |row| Row::Disc(row)),
            commands,
            roots: map_rows(roots.as_chunks::<2>().0, |&row| {
                usize::from(u16::from_be_bytes(row)) / 6
            }),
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
        self.emit(&mut bank, programs, include, None)?;
        Ok(bank)
    }

    /// Bind source selectors before interning, since distinct native strides
    /// can select identical pages. A disc overlay appends only its local names
    /// without disturbing any resident declaration or event index.
    pub(crate) fn emit(
        &self,
        bank: &mut Definition,
        mut programs: Vec<Vec<ScheduledEvent>>,
        include: &[u8],
        disc: Option<DiscAtlas<'_>>,
    ) -> Result<output::AssetFiles> {
        // Keep references to the sites using each declaration. They supply
        // its palette requests and receive the final interned index together.
        let mut used = BTreeMap::<u8, Vec<_>>::new();
        for &actor in include {
            used.entry(actor).or_default();
        }
        for event in programs.iter_mut().flatten() {
            if let EffectOperation::Spawn {
                particle,
                palette,
                birth,
                ..
            } = &mut event.operation
            {
                used.entry(*particle)
                    .or_default()
                    .push((particle, *palette, birth));
            }
        }
        let mut requests = BTreeMap::<u8, BTreeSet<u8>>::new();
        let actors = read_rows(used, |(actor, sites)| {
            let row = self
                .actor(actor)
                .with_context(|| format!("effect actor {actor}, kind 255"))?;
            let declaration = particle::read(row, &self.uv)
                .with_context(|| format!("effect actor {actor}, kind {}", row[0]))?;
            if let Some(DiscAtlas { source, .. }) = disc {
                match &declaration {
                    Declaration::Particle { visual, template } => {
                        if let ParticleTexture::Atlas { slot, .. } = visual.texture {
                            (slot == source).require("nonlocal effect atlas")?;
                            let pages = requests.entry(row[6]).or_default();
                            pages.extend(template.palettes().flatten());
                            for (_, palette, birth) in &sites {
                                pages.extend(palette);
                                for range in
                                    [birth.palette, birth.alpha_palette].into_iter().flatten()
                                {
                                    pages.extend(range.selectors());
                                }
                            }
                        }
                    }
                    Declaration::ModelParticle { .. } => (),
                    _ => bail!("effect declaration {actor}: unsupported declaration"),
                }
            }
            Ok((actor, sites, row[6], declaration))
        })?;
        let mut files = Vec::new();
        let palettes = if let Some(DiscAtlas {
            tpl, owner, target, ..
        }) = disc
        {
            let (textures, sets, generated) =
                crate::battle_scene_package::atlas(tpl, owner, target, &requests)?;
            bank.art
                .as_mut()
                .context("missing effect artwork")?
                .textures
                .insert(target, textures);
            files = generated;
            Some((target, sets))
        } else {
            None
        };
        let first = bank.actors.len();
        let mut counts = BTreeMap::<String, usize>::new();
        for (actor, sites, stride, mut declaration) in actors {
            if let Declaration::Particle { visual, .. } = &mut declaration
                && let ParticleTexture::Atlas {
                    slot, palette_set, ..
                } = &mut visual.texture
            {
                *palette_set = stride;
                if let Some((target, sets)) = &palettes {
                    *slot = *target;
                    *palette_set = sets[&stride];
                }
            }
            let special = actor == 19 && include.contains(&19);
            let existing = bank.actors[first..]
                .iter()
                .position(|old| old == &declaration)
                .filter(|_| !special);
            let target = u8::try_from(existing.map_or(bank.actors.len(), |i| first + i))?;
            for (particle, _, _) in sites {
                *particle = target;
            }
            if existing.is_some() {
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
            bank.template_names.push(name);
            bank.actors.push(declaration);
        }
        for (index, program) in programs.into_iter().enumerate() {
            if let Some(steam) = bank.programs.get_mut(index) {
                steam.extend(program);
                steam.sort_by_key(|event| event.at);
            } else {
                bank.programs.push(program);
            }
        }
        Ok(files)
    }

    pub(crate) fn program(
        &self,
        index: usize,
        bones: Option<&[String]>,
    ) -> Result<Vec<ScheduledEvent>> {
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
        // Resolve each distinct group once. Every command in it replays
        // against the previous member's birth in native draw order.
        let mut groups = BTreeMap::new();
        for &(_, repeated, row) in &events {
            if row.opcode < 252 && (250..=253).contains(&row.argument) {
                (!repeated).require("repeated effect origin groups are unsupported")?;
                intern(&mut groups, row.argument, |&arg| {
                    let bones = bones.context("effect origin group has no owner bones")?;
                    let prefix = format!("ef{:02}", arg - 250);
                    let mut group = Vec::new();
                    for (bone, name) in bones.iter().enumerate() {
                        if name
                            .get(..4)
                            .is_some_and(|s| s.eq_ignore_ascii_case(&prefix))
                        {
                            (1..128)
                                .contains(&bone)
                                .require("effect origin group bone is out of range")?;
                            group.push(bone as u8);
                        }
                    }
                    (!group.is_empty())
                        .require_with(|| format!("effect origin group {prefix} is empty"))?;
                    Ok(group)
                })?;
            }
        }

        let mut state = EditState::default();
        let mut retained = Vec::new();
        let mut spawns = 0usize;
        let mut program = Vec::with_capacity(events.len());
        use EffectOperation::*;
        for (at, _, row) in events {
            let Command {
                opcode: particle,
                argument,
                operand,
                ..
            } = row;
            let mut add = |operation| program.push(ScheduledEvent { at, operation });
            match particle {
                252 => {
                    add(Sound {
                        id: operand.try_into()?,
                        priority: argument,
                    });
                    continue;
                }
                253 => {
                    add(SetMotion {
                        previous_spawn: spawns
                            - *lookup!(retained[usize::from(argument)] => "delayed effect refers to missing retained spawn")?,
                        motion: Box::new(self.delayed_motion(operand, &mut state)?),
                    });
                    continue;
                }
                254 | 255 => bail!("effect program requires retained edit"),
                _ => {}
            }
            let actor = self.actor(particle)?;
            if actor.empty() {
                continue;
            }
            let origins = groups
                .get(&argument)
                .map_or(std::slice::from_ref(&argument), Vec::as_slice);
            let mut birth = ParticleBirth::default();
            let flags = actor.word(20);
            for (index, &bone) in origins.iter().enumerate() {
                if matches!(actor[0], 22 | 24 | 25) {
                    add(match particle::read(actor, &self.uv)? {
                        Declaration::CameraShake {
                            duration,
                            amplitude,
                        } => Shake {
                            duration,
                            amplitude,
                        },
                        Declaration::StageTint { color, duration } => StageTint { color, duration },
                        Declaration::Notice { text } => Notice { text },
                        _ => unreachable!(),
                    });
                    continue;
                }
                (bone < 128).require_with(|| {
                    format!("unsupported effect origin selector {bone} for actor {particle}")
                })?;
                (actor[0] != 0).require("effect spawn refers to an empty actor")?;
                // A grouped spawn inherits the preceding birth before the
                // authored lifetime adjustment. Absent fields stay absent.
                birth.origin_bone = (bone != 0).then_some(bone);
                birth.random_draws = 0;
                let (blend, palette) =
                    self.birth_edits(actor, operand, &mut birth, &mut state, index != 0)?;
                if actor[0] == 3
                    && matches!(blend.map_or(actor[1], |m| m as u8), 1 | 2)
                    && let Some(animation) = &mut birth.animation
                {
                    animation.frame += animation.rate;
                }
                if flags & 0x20000 != 0 {
                    birth.model_parent = Some(ModelParent {
                        previous_spawn: spawns
                            - *lookup!(retained[usize::from(actor[141])] =>
                            "effect model attachment has no earlier retained birth")?,
                        joint: actor[140],
                    });
                }
                if flags & 0x40000 != 0 {
                    retained.push(spawns);
                }
                spawns += 1;
                let mut published = if index + 1 == origins.len() {
                    std::mem::take(&mut birth)
                } else {
                    birth.clone()
                };
                // Scratch registers and grouped edits retain absolute native draw slots.
                let first = state.draws - i64::from(published.random_draws);
                published.map_draws(|draw| Ok(draw - first))?;
                if let Some(range) = &mut published.lifetime
                    && range.min > 0.
                {
                    range.min += 1.;
                    range.max += 1.;
                }
                add(Spawn {
                    particle,
                    blend,
                    palette,
                    birth: published.into(),
                });
            }
        }
        Ok(program)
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
