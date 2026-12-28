//! Convert Steam poses, contacts and commands to elapsed martial action events.
use crate::{
    battle_callbacks, battle_normal,
    pe::{half, word},
};
use TechniqueId::*;
use anyhow::{Context, Result, ensure};
use resonance_content::{
    arte::elemental,
    battle_action::{ActionHit, HitElement},
    battle_martial::{
        Attack, BurstProjectile, ChainDelay, ContactBurst, Hammer, HammerOdds, HammerPattern,
        Launch, LuckyAlternate, PoseStart, PoseStep, ProjectileFeedback, Shockwave, ShotBurst,
        Shots, Steal, StealBonus, StealBonusOdds, animation_rate_tick, gameplay_tick, pose_tick,
    },
    battle_normal::Event,
    battle_projectile::{DamageKind, Effect, ProjectileOrigin},
};
use resonance_importer::{
    battle_party_native::{self as native, hit_rule},
    le::{float, signed},
};
use std::{borrow::Cow, collections::BTreeMap};
use symphonia_constants::TechniqueId;

// Each variant specifies offsets into the same streams.
pub(super) struct Tracks<'a> {
    member: u16,
    pub(super) variants: &'a [[u8; 28]],
    pub(super) rules: Cow<'a, [u8]>,
    contacts: &'a [u8],
    poses: &'a [u8],
    commands: &'a [u8],
}

impl<'a> Tracks<'a> {
    pub(super) fn read(member: u16, bytes: &'a [u8]) -> Result<Self> {
        let rules = word(bytes, 0)? as usize;
        let contacts = word(bytes, 4)? as usize;
        let poses = word(bytes, 8)? as usize;
        let commands = word(bytes, 12)? as usize;
        ensure!(
            rules >= 16 && rules <= bytes.len() && (rules - 16).is_multiple_of(28),
            "invalid martial variants"
        );
        ensure!(
            rules <= contacts
                && (contacts - rules).is_multiple_of(28)
                && contacts <= poses
                && poses <= commands
                && commands <= bytes.len(),
            "invalid martial sections"
        );
        // Bank six selects the stored skill. Preserve its effect member
        // while normalizing the bank to the shared decoder's local selector.
        let hits = &bytes[rules..contacts];
        let mut local = Cow::Borrowed(hits);
        for (i, hit) in hits.chunks_exact(28).enumerate() {
            if hit[24] == 6 {
                local.to_mut()[i * 28 + 24] = 0;
            }
        }
        Ok(Self {
            member,
            variants: bytes[16..rules].as_chunks::<28>().0,
            rules: local,
            contacts: &bytes[contacts..poses],
            poses: &bytes[poses..commands],
            commands: &bytes[commands..],
        })
    }

    // Each action member sets its per-frame callback on the actor.
    // Related members may share the same callback.
    fn callback(&self, image: &crate::pe::Image) -> Result<u32> {
        let entry = crate::techniques::MARTIAL_HANDLERS + u32::from(self.member) * 4;
        let descriptor = word(image.slice(entry, 4)?, 0)?;
        let init = word(image.slice(descriptor, 4)?, 0)?;
        let store = image
            .slice(init, 0x121)?
            .windows(7)
            .find(|op| op[0] == 0xc7 && op[1] & 0xf8 == 0x40 && op[2] == 0x18)
            .context("missing martial callback")?;
        word(store, 3)
    }
}

// Release times are compared against the actor's 16-bit action clock.
fn releases(code: &[u8]) -> impl Iterator<Item = u8> + '_ {
    code.windows(8).filter_map(|op| match op {
        [0x66, 0x83, 0xb8 | 0xbe, 0xbe, 1, 0, 0, age] => Some(*age),
        _ => None,
    })
}

pub(super) struct Recipes<'a> {
    pub(super) elemental: &'a [crate::techniques::elemental::Variant],
    pub(super) projectiles: &'a [u8],
    pub(super) reset_scale: f32,
    pub(super) image: &'a crate::pe::Image,
}

impl Recipes<'_> {
    fn projectile(&self, member: usize) -> Result<&[u8; 400]> {
        self.projectiles
            .as_chunks::<400>()
            .0
            .get(member)
            .context("missing martial projectile")
    }

    // The projectile selector is a byte offset into btlusual's array
    // of 400-byte projectile records.
    fn projectile_member(&self, operand: u32) -> Result<u16> {
        let offset = word(self.image.slice(operand, 4)?, 0)?;
        ensure!(offset.is_multiple_of(400), "misaligned martial projectile");
        Ok((offset / 400).try_into()?)
    }

    fn callback_projectile(&self, operand: u32) -> Result<&[u8; 400]> {
        self.projectile(usize::from(self.projectile_member(operand)?))
    }
}

fn hit_index(offset: u8) -> Result<u8> {
    ensure!(offset.is_multiple_of(28), "misaligned martial hit");
    Ok(offset / 28)
}

pub(super) fn prepare(
    id: Option<TechniqueId>,
    variant: usize,
    tracks: &Tracks<'_>,
    source: &Recipes<'_>,
) -> Result<Attack> {
    let mut action = attack(id, variant, tracks, source, false)
        .with_context(|| format!("martial action {id:?}, variant {variant}"))?;
    for (_, event) in &mut action.events {
        if let Event::Projectile {
            member,
            hit: Some(hit),
            ..
        } = event
        {
            hit.recoil = source.projectile(usize::from(*member))?[0x13];
        }
    }
    if let Some(id @ (PowHammer | PowPowHammer | HammerRain)) = id
        && (id == PowHammer || variant == 0)
    {
        hammer(&mut action, id, variant, source, tracks)?;
    }
    if let Some(id @ (ItemThief | ItemRover)) = id {
        action.steal = Some(steal(id, source, tracks, &action)?);
    }
    let image = source.image;
    let mut projectile = |index, operand| -> Result<u16> {
        let member = source.projectile_member(operand)?;
        let row = source.projectile(usize::from(member))?;
        // Some handlers override the projectile's damage kind or recoil
        // immediately after spawning it.
        let (kind, recoil) = match (id, index) {
            (Some(GrandChariot), 1) => (image.byte(0x40928d)?, row[0x13]),
            (Some(ParaBall | TorrentialParaBall), 1) => (image.byte(0x40c542)?, row[0x13]),
            (Some(FieryDestruction), _) => (row[0x11], image.byte(0x40b544)?),
            _ => (row[0x11], row[0x13]),
        };
        action.callback_hits.insert(
            index,
            hit_rule(&tracks.rules, index, native::damage_kind(kind)?, recoil)?,
        );
        Ok(member)
    };
    let mut sweep = |operand| -> Result<Shots> {
        Ok(Shots::Sweep {
            member: projectile(0, operand)?,
            forward: image.double_as_float(0x882dd0)?,
            ground: id == Some(InfiniteDestruction),
        })
    };
    action.shots = match id {
        Some(TripleRayThrust | TripleRaySatellite) => Some(Shots::Volley {
            member: projectile(
                0,
                if id == Some(TripleRayThrust) {
                    0x40821e
                } else {
                    0x40830e
                },
            )?,
            burst: None,
        }),
        Some(GrandChariot) => Some(Shots::Volley {
            member: projectile(0, 0x409103)?,
            burst: Some(ShotBurst {
                member: projectile(1, 0x40925a)?,
                effect: image.byte(0x409289)?,
                rebound: false,
            }),
        }),
        // Both Para Ball variants install the same rebound callback.
        Some(ParaBall | TorrentialParaBall) => Some(Shots::Volley {
            member: projectile(
                0,
                if id == Some(ParaBall) {
                    0x40c2f9
                } else {
                    0x40c44b
                },
            )?,
            burst: Some(ShotBurst {
                member: projectile(1, 0x40c517)?,
                effect: image.byte(0x40c53c)?,
                rebound: true,
            }),
        }),
        Some(StardustCross) => {
            let opening = projectile(0, 0x409417)?;
            let lifetime = signed(source.projectile(usize::from(opening))?, 0xc)?;
            let adjustment = image.byte(0x409443)? as i8;
            Some(Shots::Rain {
                opening,
                opening_lifetime: u32::try_from(i32::from(lifetime) + i32::from(adjustment))?,
                member: projectile(1, 0x409535)?,
                position_range: u16::from(image.byte(0x4094ab)?) + 1,
                position_step: image.double_as_float(0x883098)?,
            })
        }
        Some(Destruction) => Some(sweep(0x40afee)?),
        Some(DeadlyDestruction) => Some(sweep(0x40b10c)?),
        Some(InfiniteDestruction) => Some(sweep(0x40b2d0)?),
        Some(FieryDestruction) => Some(sweep(0x40b50e)?),
        Some(FieryInfliction) => Some(sweep(0x40bafe)?),
        Some(EternalDamnation) => Some(sweep(0x40bc0e)?),
        Some(EagleFall) => {
            projectile(1, 0x40c142)?;
            None
        }
        _ => None,
    };
    // The initializer looks up the joint by name on the active model
    // and overwrites the opening contact's numeric bone slot.
    let joint = match id {
        Some(BeastLloyd) => Some(0x407a6f),
        Some(HuntingBeast) => Some(0x407aee),
        Some(HeavensCharge) => Some(0x40c1ce),
        _ => None,
    };
    if let Some(operand) = joint {
        let name = image.text(word(image.slice(operand, 4)?, 0)?)?;
        let contact = action
            .events
            .iter_mut()
            .find_map(|(_, event)| match event {
                Event::Contact(contact) => Some(contact),
                _ => None,
            })
            .context("missing opening joint contact")?;
        contact.attachments = resonance_content::battle_action::ContactAttachments::BodyJoint(
            crate::model::canonical_joint_name(name),
        );
    }
    Ok(action)
}

/// Steam checks these action ages before pose blending. The extra attack uses
/// its own hit row, independent of the last melee contact.
fn elemental_events(
    variant: &crate::techniques::elemental::Variant,
    tracks: &Tracks<'_>,
    source: &Recipes<'_>,
    events: &mut Vec<(u16, Event)>,
) -> Result<()> {
    for (_, event) in &mut *events {
        if let Event::Contact(contact) = event {
            contact.hit.element = HitElement::Element(variant.element);
        }
    }
    if !matches!(
        variant.id,
        elemental::PUNISHING_GALE
            | elemental::LIGHTNING_TIGER
            | elemental::LIGHTNING_THRUST
            | elemental::DECIMATING_STORM
            | elemental::STORM_DANCE
    ) {
        return Ok(());
    }

    let image = source.image;
    let callback = tracks.callback(image)?;
    let code = image.slice(callback, 0xe5)?;
    let at = releases(code).next().context("missing elemental release")?;
    let (index, kind, recoil, definition) = if variant.id == elemental::PUNISHING_GALE {
        // Gale calls the stationary pulse constructor with the same
        // constant for radius and height above the contact floor.
        let radius = image.float(word(code, 0x51)?)?;
        let height = image.float(word(code, 0x72)?)?;
        let mut pulse =
            battle_callbacks::stationary_pulse(code[0x97].into(), radius, height, radius);
        pulse.motion.origin = ProjectileOrigin::ContactFloor;
        pulse.bindings.birth_effect = Effect {
            bank: code[0xe4],
            member: code[0xdf],
        };
        (hit_index(code[0xad])?, DamageKind::Slash, code[0x6f], pulse)
    } else {
        // The four lightning variants supply the same values in different
        // orders. Find the hit and projectile template separately, then
        // read the packed birth effect and contact flags.
        let operand = |prefix: &[u8]| -> Result<u32> {
            let pos = code
                .windows(prefix.len())
                .position(|op| op == prefix)
                .context("missing lightning projectile operand")?;
            Ok(callback + (pos + prefix.len()) as u32)
        };
        let index = hit_index(image.byte(operand(&[0x83, 0xc6])?)?)?;
        let row = source.callback_projectile(operand(&[0x8d, 0x87])?)?;
        let mut bolt =
            resonance_importer::battle_projectiles::scene_record(row, source.reset_scale)?;
        // Actor-relative bolts add a double to the forward coordinate.
        // Thrust instead spawns directly at the preceding contact.
        if let Some(pos) = code.windows(2).position(|op| op == [0xdc, 0x05]) {
            bolt.motion.origin = ProjectileOrigin::ActorFloor;
            bolt.bindings.spawn_offset[2] += image.double_as_float(word(code, pos + 2)?)?;
        } else {
            bolt.motion.origin = ProjectileOrigin::ContactFloor;
        }
        let effect = operand(&[0x66, 0xc7, 0x80, 0x85, 0, 0, 0])?;
        bolt.bindings.birth_effect = Effect {
            bank: image.byte(effect + 1)?,
            member: image.byte(effect)?,
        };
        let flags = operand(&[0x66, 0xc7, 0x40, 0x39])?;
        bolt.contact.bypass_guard = image.byte(flags + 1)? == 0;
        (
            index,
            native::damage_kind(image.byte(flags)?)?,
            row[0x13],
            bolt,
        )
    };
    events.push((
        u16::from(at),
        Event::EmitProjectile {
            definition: Box::new(definition),
            hit: hit_rule(&tracks.rules, index, kind, recoil)?,
            feedback: None,
        },
    ));
    Ok(())
}

fn attack(
    id: Option<TechniqueId>,
    variant: usize,
    tracks: &Tracks<'_>,
    source: &Recipes<'_>,
    steal_success: bool,
) -> Result<Attack> {
    let rules = tracks.rules.as_ref();
    let poses = tracks.poses;
    let contacts = tracks.contacts;
    let commands = tracks.commands;
    let row = tracks
        .variants
        .get(variant)
        .context("missing martial variant")?;
    let mut events = Vec::new();
    let mut pose_sequence = matches!(
        id,
        Some(
            TripleKick
                | Wolverine
                | HeelKick
                | DragonFang
                | TripleRageKick
                | CrescentDarkMoon
                | DragonsTalon
                | ParaBall
                | TorrentialParaBall
                | FalconsCrest
        )
    )
    .then(Vec::new);
    let mut holds = Vec::new();
    let mut finish_pose = None;
    let mut cursor = word(row, 20)? as usize * 12;
    if steal_success {
        ensure!(
            matches!(id, Some(ItemThief | ItemRover)),
            "unexpected alternate steal track"
        );
        // The opening blend already elapsed before this branch is selected.
        holds.push((
            0,
            *poses
                .get(cursor + 3)
                .context("missing steal opening blend")?,
        ));
        cursor = following_stream(poses, cursor, 12, -2)?;
    }
    loop {
        let at = signed(poses, cursor)?;
        if at == -2 {
            break;
        }
        let pose = poses
            .get(cursor..cursor + 12)
            .context("truncated martial pose")?;
        if pose[2] == 254 {
            ensure!(
                pose[3..8].iter().all(|&value| value == 0),
                "secondary martial animation rate is not prepared"
            );
            events.push((
                at.try_into()
                    .context("martial animation rate control is not prepared")?,
                Event::AnimationRate(float(pose, 8)?),
            ));
            cursor += 12;
            continue;
        }
        ensure!(
            pose[7] == 255 && pose[6] & !0x40 == 8,
            "unsupported martial pose binding"
        );
        let blend = pose[3];
        let pose = native::action_pose(pose)?;
        if let Some(sequence) = &mut pose_sequence {
            // Para Ball has fixed pose starts, so its release clock can be
            // resolved here even though animation playback uses the model.
            if matches!(id, Some(ParaBall | TorrentialParaBall)) {
                holds.push((
                    at.try_into().context("expected fixed Para Ball pose")?,
                    blend,
                ));
            }
            sequence.push(PoseStep {
                start: if at == -3 {
                    PoseStart::AfterPrevious
                } else {
                    PoseStart::At(
                        at.try_into()
                            .context("martial pose control is not prepared")?,
                    )
                },
                pose,
            });
            cursor += 12;
            continue;
        }
        if at == -3 {
            ensure!(finish_pose.is_none(), "duplicate martial finish pose");
            finish_pose = Some(pose);
            cursor += 12;
            continue;
        }
        let at = u16::try_from(at).context("martial pose control is not prepared")?;
        holds.push((at, blend));
        events.push((at, Event::Pose(pose)));
        cursor += 12;
    }
    let mut cursor = word(row, 16)? as usize * 32;
    if steal_success {
        cursor = following_stream(contacts, cursor, 32, -1)?;
    }
    loop {
        let at = signed(contacts, cursor)?;
        if at == -1 {
            break;
        }
        let at = u16::try_from(at).context("martial contact control is not prepared")?;
        let contact = contacts
            .get(cursor..cursor + 32)
            .context("truncated martial contact")?;
        if contact[2] as i8 == -2 {
            ensure!(
                contact[3] == 1 && half(contact, 22)? == 0,
                "martial projectile count or modifier is not prepared"
            );
            let (hit, feedback) = projectile_hit(rules, contact)?;
            events.push((
                at,
                Event::Projectile {
                    member: contact[4],
                    hit: Some(hit),
                    feedback,
                },
            ));
        } else {
            ensure!(contact[2] != 0, "invalid party contact");
            let contact = native::contact(rules, contact)?;
            events.push((at, Event::Contact(contact)));
        }
        cursor += 32;
    }
    let mut cursor = word(row, 24)? as usize * 2;
    if !steal_success {
        let mut command_at = 0;
        loop {
            let at = signed(commands, cursor)?;
            if at == -1 {
                break;
            }
            let at = u16::try_from(at).context("martial command control is not prepared")?;
            // An overdue command still waits for earlier commands in its stream.
            command_at = command_at.max(at);
            let at = command_at;
            let operand = |offset| half(commands, cursor + offset);
            let (event, width) = match operand(2)? {
                0 => (Event::Forward(f32::from(operand(4)? as i16) / 10.), 6),
                1 => (Event::Vertical(f32::from(operand(4)? as i16) / 10.), 6),
                3 => (Event::Gravity(f32::from(operand(4)? as i16) / 10.), 6),
                5 => {
                    ensure!(
                        operand(4)? <= 1 && operand(6)? == 0,
                        "unsupported martial collision mode"
                    );
                    (Event::PassThrough(operand(4)? != 0), 8)
                }
                7 => (battle_normal::weapon_visibility(operand(4)?)?, 6),
                9 => {
                    let braking = f32::from(operand(4)? as i16) / 10.;
                    ensure!(braking >= 0., "negative martial braking");
                    (Event::Braking(braking), 6)
                }
                12 => {
                    let enabled = operand(4)?;
                    let duration = operand(6)? as i16;
                    ensure!(
                        enabled <= 1 && duration >= 0,
                        "invalid martial reaction armor"
                    );
                    (
                        Event::ReactionArmor(if enabled == 0 { 0 } else { duration as u16 }),
                        8,
                    )
                }
                13 => (
                    Event::Trail {
                        slot: operand(4)?
                            .try_into()
                            .context("martial trail slot exceeds limit")?,
                        duration: operand(6)?,
                    },
                    8,
                ),
                23 => {
                    let enabled = operand(4)?;
                    ensure!(enabled <= 1, "invalid martial secondary wind mode");
                    (
                        Event::SecondaryWind {
                            enabled: enabled != 0,
                            duration: operand(6)?,
                        },
                        8,
                    )
                }
                27 | 42 => battle_normal::voice(&commands[cursor..])?,
                28 => {
                    ensure!(operand(6)? == 0, "unsupported martial sound mode");
                    (Event::sound(operand(4)?), 8)
                }
                37 => {
                    let duration = operand(4)?;
                    let distance = operand(6)?;
                    ensure!(
                        distance == operand(8)?,
                        "martial camera distance range is not prepared"
                    );
                    ensure!(
                        duration != 0 && distance != 0,
                        "martial camera distance and duration must be positive"
                    );
                    (
                        Event::CameraDistance {
                            distance: f32::from(distance),
                            duration,
                            focus_offset: None,
                        },
                        10,
                    )
                }
                40 if id == Some(Mirage) => (Event::Turn(f32::from(operand(4)? as i16) / 10.), 6),
                opcode => anyhow::bail!("martial command {opcode} is not prepared"),
            };
            events.push((at, event));
            cursor += width;
        }
    }
    if let Some(alternate) = source.elemental.iter().find(|v| {
        Some(v.base) == id.map(TechniqueId::raw) && v.track.map(usize::from) == Some(variant)
    }) {
        elemental_events(alternate, tracks, source, &mut events)?;
    }
    // Pose clocks consume full blends. Gameplay runs before a new pose is selected.
    let model_timing = pose_sequence.is_some();
    let elapsed = |at: u16| -> Result<u16> {
        if model_timing || at == 0 {
            return Ok(at);
        }
        gameplay_tick(at, 0, &holds)
    };
    let mut preceding_contacts = 0;
    for (at, event) in &mut events {
        if !model_timing && matches!(event, Event::Contact(_) | Event::Projectile { .. }) {
            *at = gameplay_tick(*at, preceding_contacts, &holds)?;
            if matches!(event, Event::Contact(_)) {
                preceding_contacts = preceding_contacts
                    .checked_add(1)
                    .context("too many martial contacts")?;
            }
            continue;
        }
        *at = if *at == 0
            && matches!(
                event,
                Event::Forward(_) | Event::Vertical(_) | Event::Gravity(_)
            ) {
            holds.first().map_or(0, |(_, ticks)| u16::from(*ticks))
        } else if !model_timing && matches!(event, Event::Pose(_)) {
            pose_tick(*at, &holds)?
        } else if !model_timing && matches!(event, Event::AnimationRate(_)) {
            animation_rate_tick(*at, &holds)?
        } else {
            elapsed(*at)?
        };
    }
    let opening_blend = events
        .iter()
        .find_map(|(at, event)| match event {
            Event::Pose(pose) if *at == 0 => Some(u16::from(pose.blend)),
            _ => None,
        })
        .unwrap_or(0);
    let ribbon_age = |(at, event): &(u16, Event)| match event {
        Event::Trail { .. } if *at == 0 => opening_blend,
        _ => *at,
    };
    // Opening ribbons precede other commands due on the blend's last update.
    events.sort_by_key(|row| (ribbon_age(row), row.0));
    for row in &mut events {
        row.0 = ribbon_age(row);
    }
    let duration = if steal_success {
        half(source.image.slice(0x408ddb, 2)?, 0)?
    } else {
        half(row, 0)?
    };
    let duration = if pose_sequence.is_some() {
        duration
    } else {
        elapsed(duration)?
            .checked_sub(1)
            .context("empty martial action")?
    };
    let raw_chain = half(row, 6)?;
    let chain_at = elapsed(raw_chain)?;
    // Sword Rain: Alpha adds to the raw chain age before pose blends.
    // Convert both ages separately, as the delay can cross another pose.
    let chain_delay = if id == Some(SwordRainAlpha) {
        let minimum_uses = word(source.image.slice(0x4077a6, 4)?, 0)?;
        let extra = u16::from(source.image.byte(0x4077b6)?);
        Some(ChainDelay {
            minimum_proficiency: (minimum_uses / 50).try_into()?,
            ticks: elapsed(raw_chain + extra)? - chain_at,
        })
    } else {
        None
    };
    // Both steal tracks can schedule idle after control has returned.
    // Recovery already blends to idle at the end of the active track.
    if matches!(id, Some(ItemThief | ItemRover)) {
        events.retain(|(at, _)| *at <= duration);
    }
    Ok(Attack {
        duration,
        chain_at: (!steal_success && chain_at <= duration).then_some(chain_at),
        recovery: half(row, 2)?,
        // Only the low half of the 32-bit startup selector names the effect.
        effect: match half(row, 8)? {
            u16::MAX => None,
            effect => Some(effect),
        },
        chain_delay,
        manual_trails: false,
        skill_effects: false,
        presentation: None,
        events,
        callback_hits: BTreeMap::new(),
        seal: None,
        shots: None,
        launches: launches(id, variant, tracks, source.image, holds)?,
        pose_sequence,
        finish_pose,
        landing: super::landing::read(source.image, id, tracks.member, variant)?,
        lucky_alternate: None,
        hammer: None,
        steal: None,
        shockwaves: Vec::new(),
        contact_burst: contact_burst(id, rules, source)?,
    })
}

/// Split the two callback branches after converting their releases to elapsed
/// ticks. Neither the pulses nor the rocks wait for previous melee contacts.
pub(super) fn grave_blade(
    base: &mut Attack,
    variant: usize,
    tracks: &Tracks<'_>,
    source: &Recipes<'_>,
) -> Result<Attack> {
    let image = source.image;
    let launches = std::mem::take(&mut base.launches);
    let mut earth = base.clone();
    let id = if variant == 0 {
        elemental::GRAVE_BLADE
    } else {
        elemental::KNIGHT_GRAVE_BLADE
    };
    let alternate = source
        .elemental
        .iter()
        .find(|v| v.id == id)
        .context("missing Grave Blade variant")?;
    elemental_events(alternate, tracks, source, &mut earth.events)?;
    // The effect operand is a byte offset into the bank's table of u16s.
    earth.effect = Some(u16::from(image.byte(0x406eb7)?) / 2);
    let hit = |operand, recoil| {
        hit_rule(
            &tracks.rules,
            hit_index(image.byte(operand)?)?,
            DamageKind::Slash,
            recoil,
        )
    };
    let member = source.projectile_member(0x407023)?.try_into()?;
    let rock = hit(0x40703b, source.callback_projectile(0x407023)?[0x13])?;
    let mut pulse = hit(0x4070ab, image.byte(0x406f81)?)?;
    let finisher = image.byte(0x406f82)?;
    let lifetime = image.byte(0x4070c9)?.into();
    let size = image.float(0x730444)?;
    for launch in launches {
        if launch.secondary {
            earth.events.push((
                launch.at,
                Event::Projectile {
                    member,
                    hit: Some(rock),
                    feedback: None,
                },
            ));
        } else {
            // The callback indexes the packed recoil pair by pulse / 2.
            if base.shockwaves.len() == 2 {
                pulse.recoil = finisher;
            }
            base.shockwaves.push(Shockwave {
                at: launch.at,
                offset: launch.offset,
                hit: pulse,
                lifetime,
                size,
            });
        }
    }
    earth.events.sort_by_key(|(at, _)| *at);
    Ok(earth)
}

/// All three callbacks release a blockable burst on contact. The two
/// blade handlers overwrite the resident projectile's birth and damage kind.
fn contact_burst(
    id: Option<TechniqueId>,
    rules: &[u8],
    source: &Recipes<'_>,
) -> Result<Option<ContactBurst>> {
    let image = source.image;
    let (operand, birth, kind, effect) = match id {
        Some(HurricaneThrustLloyd) => {
            return Ok(Some(ContactBurst {
                hit: hit_rule(
                    rules,
                    hit_index(image.byte(0x4076e0)?)?,
                    DamageKind::Slash,
                    image.byte(0x40769c)?,
                )?,
                projectile: BurstProjectile::Cylinder {
                    lifetime: image.byte(0x4076ca)?.into(),
                    radius: image.float(0x8ad124)?,
                    height: image.float(0x882e10)?,
                },
                effect: Some(image.byte(0x407712)?.into()),
            }));
        }
        Some(LightningBlade) => (0x40ad6e, 0x40ad99, 0x40ad9f, None),
        Some(SLightningBlade) => (
            0x40ae94,
            0x40aed7,
            0x40aedd,
            Some(image.byte(0x40aef1)?.into()),
        ),
        _ => return Ok(None),
    };
    let member = source.projectile_member(operand)?;
    let recoil = if id == Some(SLightningBlade) {
        image.byte(0x40aee2)?
    } else {
        source.projectile(usize::from(member))?[0x13]
    };
    Ok(Some(ContactBurst {
        hit: hit_rule(rules, 1, native::damage_kind(image.byte(kind)?)?, recoil)?,
        projectile: BurstProjectile::Resident {
            member,
            birth: image.byte(birth)?,
        },
        effect,
    }))
}

fn projectile_hit(rules: &[u8], contact: &[u8]) -> Result<(ActionHit, Option<ProjectileFeedback>)> {
    let offset = usize::from(contact[18]) * 28;
    let mut row: [u8; 28] = rules
        .get(offset..offset + 28)
        .context("missing martial projectile hit")?
        .try_into()?;
    const EFFECT_ON_GUARD: u16 = 0x0800;
    let flags = half(&row, 0)?;
    // Party-default and explicit techniques selectors use the same bank.
    ensure!(
        row[22] == 0 || row[24] <= 1,
        "martial projectile contact effect bank is not prepared"
    );
    let sound = half(&row, 16)?;
    let on_guard = flags & EFFECT_ON_GUARD != 0;
    ensure!(
        row[22] != 0 || sound == 0 || !on_guard,
        "martial projectile guard sound without an effect is not prepared"
    );
    let feedback = (row[22] != 0).then_some(ProjectileFeedback {
        effect: u16::from(row[22]),
        sound,
        on_guard,
    });
    // Feedback owns the guard flag, sound and bank selector. The strict shared
    // decoder still checks every remaining damage and reaction field.
    row[..2].copy_from_slice(&(flags & !EFFECT_ON_GUARD).to_le_bytes());
    row[16..18].fill(0);
    row[22] = 0;
    row[24] = 0;
    let mut hit = hit_rule(&row, 0, native::damage_kind(contact[17])?, contact[20])?;
    if feedback.is_none() && sound != 0 {
        hit.sound = Some(sound);
    }
    Ok((hit, feedback))
}

// The native callback checks action age before selecting a new pose. Convert
// those ages once, including the fixed pose starts on both Para Ball tracks.
fn launches(
    id: Option<TechniqueId>,
    variant: usize,
    tracks: &Tracks<'_>,
    image: &crate::pe::Image,
    mut holds: Vec<(u16, u8)>,
) -> Result<Vec<Launch>> {
    // Steam visits the callback at even ages. An odd-age pose begins after
    // the next visit, so it cannot delay that visit's shots.
    for (start, _) in &mut holds {
        *start = start.next_multiple_of(2);
    }
    let mut shots = Vec::new();
    let mut add = |raw, offset, heading, secondary| -> Result<()> {
        shots.push(Launch {
            at: gameplay_tick(u16::from(raw), 0, &holds)?,
            offset,
            heading,
            secondary,
        });
        Ok(())
    };
    // Each sweep checks (age - start) against an inclusive upper
    // bound and emits when the low bits of the difference are zero.
    let mut sweep = |displacement, bound, mask| -> Result<()> {
        let start = image.byte(displacement)?.wrapping_neg();
        let step = usize::from(image.byte(mask)?) + 1;
        for age in (0..=image.byte(bound)?).step_by(step) {
            add(start + age, [0.; 3], 0., false)?;
        }
        Ok(())
    };
    match id {
        Some(FierceDemonFangLloyd) => {
            let delay = if variant == 0 {
                0
            } else {
                image.byte(0x406f8a)?
            };
            let start = image.byte(0x407057)?.wrapping_neg() + delay;
            let step = usize::from(image.byte(0x40706a)?) + 1;
            let forward = image.double_as_float(0x882e90)?;
            let spacing = image.double_as_float(0x882b30)?;
            let height = image.float(0x882e10)?;
            for (i, age) in (0..=image.byte(0x40705b)?).step_by(step).enumerate() {
                add(
                    start + age,
                    [0., height, forward + i as f32 * spacing],
                    0.,
                    false,
                )?;
            }
            // Grave Blade replaces the ordinary pulses with a volley of rocks.
            let start = image.byte(0x406fcc)? + delay;
            let step = usize::from(image.byte(0x406fce)?) + 1;
            for age in (0..=image.byte(0x406fc2)?).step_by(step) {
                add(start + age, [0.; 3], 0., true)?;
            }
        }
        Some(HurricaneThrustLloyd) => add(image.byte(0x40765a)?, [0.; 3], 0., false)?,
        Some(TripleRayThrust | TripleRaySatellite) => {
            let (window, angle) = if id == Some(TripleRayThrust) {
                (0x4081a0, 0x8830c0)
            } else {
                (0x408290, 0x8830b8)
            };
            let start = image.byte(window + 3)?;
            let end = image.byte(window + 13)?;
            let step = usize::from(image.byte(window + 26)?);
            ensure!(step > 0, "missing Triple Ray interval");
            let spread = image.double_as_float(angle)?;
            for (i, at) in (start..end).step_by(step).enumerate() {
                add(at, [0.; 3], (i as f32 - 1.) * spread, false)?;
            }
        }
        Some(GrandChariot) => {
            let offset = [0., 0., image.float(0x8830a0)?];
            let angle = image.double_as_float(0x883008)?;
            let at = image.byte(0x409021)?;
            add(at, offset, angle, false)?;
            add(at, offset, -angle, false)?;
            add(image.byte(0x40919b)?, offset, 0., true)?;
        }
        Some(ParaBall | TorrentialParaBall) => {
            let (first, count) = if id == Some(ParaBall) {
                (0x40c266, 2)
            } else {
                (0x40c3a6, 4)
            };
            for i in 0..count {
                let age = image.byte(first + 6 * i)?;
                let side = image.float(0x883080 + 4 * (i % 2))?;
                add(
                    age,
                    [side, image.float(0x883088)?, image.float(0x882c90)?],
                    0.,
                    false,
                )?;
            }
        }
        Some(PowHammer) => add(image.byte(0x40851f)?, [0.; 3], 0., false)?,
        Some(PowPowHammer) => {
            let step = usize::from(image.byte(0x40862a)?) + 1;
            for age in (image.byte(0x408614)?..image.byte(0x40861e)?).step_by(step) {
                add(age, [0.; 3], 0., false)?;
            }
        }
        Some(HammerRain) => {
            add(image.byte(0x4087d9)?, [0.; 3], 0., false)?;
            add(image.byte(0x40885b)?, [0.; 3], 0., false)?;
        }
        Some(StardustCross) => {
            add(image.byte(0x4093cf)?, [0.; 3], 0., false)?;
            let offset = [0., image.float(0x88308c)?, image.float(0x883090)?];
            let step = usize::from(image.byte(0x409464)?) + 1;
            for age in (image.byte(0x40944e)?..image.byte(0x409458)?).step_by(step) {
                add(age, offset, 0., true)?;
                add(age, offset, 0., true)?;
            }
        }
        Some(LightningBlade | SLightningBlade) => {
            let mut ages = releases(image.slice(tracks.callback(image)?, 0x140)?);
            add(
                ages.next().context("missing attack release")?,
                [0.; 3],
                0.,
                false,
            )?;
        }
        Some(Destruction) => sweep(0x40af8c, 0x40af90, 0x40af9f)?,
        Some(DeadlyDestruction) => {
            sweep(0x40b09b, 0x40b0b1, 0x40b0c0)?;
            sweep(0x40b14a, 0x40b14e, 0x40b15a)?;
        }
        Some(InfiniteDestruction) => {
            sweep(0x40b265, 0x40b279, 0x40b288)?;
            sweep(0x40b30e, 0x40b312, 0x40b321)?;
            sweep(0x40b3a7, 0x40b3ab, 0x40b3b7)?;
        }
        Some(FieryDestruction) => sweep(0x40b4ac, 0x40b4b0, 0x40b4bf)?,
        Some(FieryInfliction) => sweep(0x40ba9c, 0x40baa0, 0x40baaf)?,
        Some(EternalDamnation) => sweep(0x40bbac, 0x40bbb0, 0x40bbbf)?,
        _ => {}
    }
    Ok(shots)
}

fn hammer(
    action: &mut Attack,
    id: TechniqueId,
    variant: usize,
    source: &Recipes<'_>,
    tracks: &Tracks<'_>,
) -> Result<()> {
    let all_rules = tracks.rules.as_ref();
    let rules = if id == HammerRain {
        all_rules.get(28..).context("missing hammer ring hits")?
    } else {
        all_rules
    };
    // Each callback adds the selected hit index to its first birth program.
    let (projectile, birth) = match id {
        PowHammer => (0x408588, 0x4085b7),
        PowPowHammer => (0x40870d, 0x408748),
        HammerRain => (0x408968, 0x4089ad),
        _ => unreachable!("hammer action ID"),
    };
    let member = source.projectile_member(projectile)?;
    let projectile = source.projectile(usize::from(member))?;
    let birth = source.image.byte(birth)?;
    ensure!(rules.len() == 3 * 28, "invalid hammer hit count");
    let impact_effect = u16::from(rules[22]);
    let impact_sound = half(rules, 16)?;
    let hammer_hit = |index| -> Result<_> {
        let mut hit = hit_rule(rules, index, DamageKind::Slash, projectile[0x13])?;
        ensure!(
            hit.effect_on_guard
                && hit.effect.unwrap_or_default() == impact_effect
                && hit.sound.unwrap_or_default() == impact_sound,
            "hammer contact feedback differs between variants"
        );
        // All three variants use the hammer's shared impact feedback.
        hit.effect_on_guard = false;
        hit.sound = None;
        hit.effect = None;
        Ok(hit)
    };
    // A right shift converts luck into a percentage. Repeated launches also
    // test the held element and a random bit mask before choosing Ice Hammer.
    let image = source.image;
    let divisor = |at| -> Result<u16> {
        1u16.checked_shl(image.byte(at)?.into())
            .context("invalid hammer luck shift")
    };
    let odds = |minimum, shift, element, mask| -> Result<HammerOdds> {
        Ok(HammerOdds {
            minimum_uses: half(image.slice(minimum, 2)?, 0)?,
            toss_luck_divisor: divisor(shift)?,
            ice_element: *resonance_content::menu_data::Element::ALL
                .get(usize::from(image.byte(element)?.wrapping_sub(1)))
                .context("invalid hammer element")?,
            ice_one_in: u16::from(image.byte(mask)?) + 1,
        })
    };
    if id == PowHammer {
        // Each single throw has its own track, with one fixed hit and release.
        // The high nibble selects the track for a successful luck check.
        let toss = image.byte(0x40842a)? >> 4;
        let index = if variant == 0 {
            // Steam gates both Toss and Ice Hammer with the same use count.
            let ice = source
                .elemental
                .iter()
                .find(|v| v.id == elemental::ICE_HAMMER)
                .context("missing Ice Hammer variant")?;
            action.lucky_alternate = Some(LuckyAlternate {
                minimum_uses: ice.uses,
                luck_divisor: divisor(0x408417)?.try_into()?,
                alternate: toss,
            });
            0
        } else if variant == usize::from(super::ICE_HAMMER_TRACK) {
            1
        } else {
            ensure!(variant == usize::from(toss), "unexpected Pow Hammer track");
            2
        };
        let mut definition =
            resonance_importer::battle_projectiles::scene_record(projectile, source.reset_scale)?;
        definition.bindings.birth_effect.member = birth.wrapping_add(index);
        let launch = action.launches.pop().context("missing Pow Hammer launch")?;
        action.events.push((
            launch.at,
            Event::EmitProjectile {
                definition: Box::new(definition),
                hit: hammer_hit(index)?,
                feedback: Some(ProjectileFeedback {
                    effect: impact_effect,
                    sound: impact_sound,
                    on_guard: true,
                }),
            },
        ));
        action.events.sort_by_key(|(at, _)| *at);
        return Ok(());
    }
    let pattern = match id {
        PowPowHammer => HammerPattern::Volley {
            odds: odds(0x408648, 0x408668, 0x40869f, 0x4086a8)?,
            offset: [
                0.,
                source.image.float(0x72f8cc)?,
                source.image.float(0x882e10)?,
            ],
            forward: source.image.float(0x882bd0)?,
            jitter: source.image.float(0x72f418)?,
        },
        HammerRain => {
            let opening_member = source.projectile_member(0x408829)?;
            HammerPattern::Ring {
                odds: odds(0x408883, 0x4088bb, 0x4088d8, 0x4088f6)?,
                count: image.byte(0x408ac5)?,
                jitter_range: half(image.slice(0x408a13, 2)?, 0)?,
                offset: [0., image.float(0x88308c)?, image.float(0x8830b0)?],
                radians: image.double_as_float(0x882fe8)?,
                step: image.double_as_float(0x8830a8)?,
                speed: image.double_as_float(0x882e18)?,
                speed_jitter: image.double_as_float(0x882d18)?,
                lift: image.double_as_float(0x8829c8)?,
                lift_jitter: image.double_as_float(0x882b50)?,
                opening_member,
                opening_hit: hit_rule(
                    all_rules,
                    0,
                    DamageKind::Slash,
                    source.projectile(usize::from(opening_member))?[0x13],
                )?,
            }
        }
        _ => unreachable!("hammer action ID"),
    };
    action.hammer = Some(Hammer {
        pattern,
        member,
        birth_effects: [birth, birth.wrapping_add(1), birth.wrapping_add(2)],
        hits: [hammer_hit(0)?, hammer_hit(1)?, hammer_hit(2)?],
        impact_effect,
        impact_sound,
    });
    Ok(())
}

fn following_stream(
    bytes: &[u8],
    mut cursor: usize,
    stride: usize,
    sentinel: i16,
) -> Result<usize> {
    while signed(bytes, cursor)? != sentinel {
        cursor += stride;
    }
    Ok(cursor + stride)
}

fn steal(
    id: TechniqueId,
    source: &Recipes<'_>,
    tracks: &Tracks<'_>,
    primary: &Attack,
) -> Result<Steal> {
    let mut success = attack(Some(id), 0, tracks, source, true)?;
    let opening_blend = primary
        .events
        .iter()
        .find_map(|(at, event)| match event {
            Event::Pose(pose) if *at == 0 => Some(u16::from(pose.blend)),
            _ => None,
        })
        .context("missing Item Thief opening pose")?;
    let rules = tracks.rules.as_ref();
    ensure!(rules.len() == 3 * 28, "invalid Item Thief hit count");
    let bonus_member = source.projectile_member(0x408c74)?;
    let projectile = source.projectile(usize::from(bonus_member))?;
    let image = source.image;
    let jitter = image.float(0x72f418)?;
    ensure!(jitter >= 0., "invalid Item Thief bonus motion");
    let attempt_at = u16::from(image.byte(0x408cf0)?) + opening_blend;
    let armor = half(image.slice(0x408dbe, 2)?, 0)?;
    success.events.insert(
        success.events.partition_point(|(at, _)| *at < attempt_at),
        (attempt_at, Event::ReactionArmor(armor)),
    );
    let luck_divisor = |multiplier, shift| -> Result<std::num::NonZeroU16> {
        let multiplier = word(image.slice(multiplier, 4)?, 0)?;
        Ok(battle_callbacks::luck_divisor(multiplier, image.byte(shift)?)?.try_into()?)
    };
    use symphonia_constants::BattleStream;
    Ok(Steal {
        success_voice: Some(BattleStream::ColetteStealSuccess.into()),
        failure_voice: Some(BattleStream::ColetteStealFailure.into()),
        // The steal variants share the acquisition logic. Only the matching
        // arte awards extra gald.
        gald: id.raw() == half(image.slice(0x408d79, 2)?, 0)?,
        attempt_at,
        luck_divisor: luck_divisor(0x408d2b, 0x408d3b)?,
        success_duration: success.duration,
        success_events: success.events,
        bonus: Some(StealBonus {
            at: u16::from(image.byte(0x408b6b)?) + opening_blend,
            odds: StealBonusOdds {
                minimum_uses: half(image.slice(0x408be7, 2)?, 0)?,
                base_percent: image.byte(0x408bf7)?,
                luck_divisor: luck_divisor(0x408bbe, 0x408bd2)?,
                max_count: image.byte(0x408c1e)?.try_into()?,
            },
            member: bonus_member,
            effect: image.byte(0x408ca9)?,
            hit: hit_rule(rules, 2, DamageKind::Slash, projectile[0x13])?,
            offset: [0., 0., image.float(0x882ea4)?],
            forward_speed: image.float(0x882bd0)?,
            velocity_jitter: [jitter; 3],
        }),
    })
}
