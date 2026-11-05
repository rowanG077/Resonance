//! Convert Steam poses, contacts and commands to elapsed martial action events.
use crate::{
    battle_callbacks,
    pe::{half, word},
};
use crate::{
    battle_party_native::{self as native, HitRules, MotionTrack, PoseClock},
    le::signed,
};
use TechniqueId::*;
use anyhow::{Context, Result, ensure};
use resonance_content::{
    arte::elemental,
    battle_action::{ActionHit, HitElement},
    battle_martial::{
        Attack, BurstProjectile, ChainDelay, ContactBurst, Hammer, HammerPattern, HammerShot,
        Launch, LuckyAlternate, ProjectileCondition, ProjectileFeedback, ProjectileVariant,
        Shockwave, ShotBurst, Shots, Steal, StealBonus, StealBonusOdds, elapse_events,
        gameplay_tick,
    },
    battle_normal::{Event, ProjectileRef},
    battle_projectile::{DamageKind, Effect, ProjectileOrigin},
};
use std::collections::BTreeMap;
use symphonia_constants::TechniqueId;

pub(super) struct Tracks<'a> {
    pub(super) member: u16,
    pub(super) streams: native::Streams<'a>,
}

impl Tracks<'_> {
    // Each action member sets its per-frame callback on the actor.
    // Related members may share the same callback.
    fn callback(&self, image: &crate::pe::Image) -> Result<u32> {
        let entry = crate::techniques::MARTIAL_HANDLERS + u32::from(self.member) * 4;
        let descriptor = image.word(entry)?;
        let init = image.word(descriptor)?;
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
    fn projectile(&self, member: u16) -> Result<&[u8; 400]> {
        crate::le::row(self.projectiles, member).context("missing martial projectile")
    }

    // The projectile selector is a byte offset into btlusual's array
    // of 400-byte projectile records.
    fn projectile_member(&self, operand: u32) -> Result<u16> {
        let offset = self.image.word(operand)?;
        ensure!(offset.is_multiple_of(400), "misaligned martial projectile");
        Ok((offset / 400).try_into()?)
    }

    fn alternate(&self, id: u16) -> Result<&crate::techniques::elemental::Variant> {
        self.elemental
            .iter()
            .find(|v| v.id == id)
            .with_context(|| format!("missing elemental variant {id}"))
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
    let mut action = attack(id, variant, tracks, source, false)?;
    if let Some(id @ (PowHammer | PowPowHammer | HammerRain)) = id
        && (id == PowHammer || variant == 0)
    {
        hammer(&mut action, id, variant.try_into()?, source, tracks)?;
    }
    if let Some(id @ (ItemThief | ItemRover)) = id {
        action.steal = Some(steal(id, source, tracks, &action)?);
    }
    let image = source.image;
    let mut projectile = |index, operand| -> Result<u16> {
        let member = source.projectile_member(operand)?;
        let row = source.projectile(member)?;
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
            tracks
                .streams
                .rules
                .decode(index, native::damage_kind(kind)?, recoil)?,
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
            let lifetime = signed(source.projectile(opening)?, 0xc)?;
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
        _ => None,
    };
    action.landing = super::landing::read(image, id, tracks.member, variant, projectile)?;
    // The initializer looks up the joint by name on the active model
    // and overwrites the opening contact's numeric bone slot.
    let joint = match id {
        Some(BeastLloyd) => Some(0x407a6f),
        Some(HuntingBeast) => Some(0x407aee),
        Some(HeavensCharge) => Some(0x40c1ce),
        _ => None,
    };
    if let Some(operand) = joint {
        let name = image.text(image.word(operand)?)?;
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
        let member = source.projectile_member(operand(&[0x8d, 0x87])?)?;
        let row = source.projectile(member)?;
        let mut bolt = crate::battle_projectiles::scene_record(row, source.reset_scale)?;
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
            hit: tracks.streams.rules.decode(index, kind, recoil)?,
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
    let rules = tracks.streams.rules;
    let poses = tracks.streams.poses;
    let contacts = tracks.streams.contacts;
    let commands = tracks.streams.commands;
    let row = tracks
        .streams
        .variants
        .get(variant)
        .context("missing martial variant")?;
    let clock = match id {
        Some(ParaBall | TorrentialParaBall) => PoseClock::ParaBall,
        Some(
            TripleKick | Wolverine | HeelKick | DragonFang | TripleRageKick | CrescentDarkMoon
            | DragonsTalon | FalconsCrest,
        ) => PoseClock::Model,
        _ => PoseClock::Martial,
    };
    let model_timing = clock != PoseClock::Martial;
    let mut cursor = word(row, 20)? as usize * 12;
    let opening_blend = if steal_success {
        ensure!(
            matches!(id, Some(ItemThief | ItemRover)),
            "unexpected alternate steal track"
        );
        let blend = *poses
            .get(cursor + 3)
            .context("missing steal opening blend")?;
        cursor = following_stream(poses, cursor, 12, -2)?;
        Some(blend)
    } else {
        None
    };
    let MotionTrack {
        mut events,
        mut holds,
        finish_pose,
        pose_sequence,
    } = MotionTrack::read(poses, cursor, clock)?;
    if let Some(blend) = opening_blend {
        // The opening blend already elapsed before this branch is selected.
        holds.insert(0, (0, blend));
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
            let recoil = if steal_success {
                contact[20]
            } else {
                source.projectile(contact[4].into())?[0x13]
            };
            let (hit, feedback) = projectile_hit(rules, contact, recoil)?;
            events.push((
                at,
                Event::Projectile {
                    member: ProjectileRef::Resident(contact[4]),
                    hit: Some(hit),
                    feedback,
                },
            ));
        } else {
            ensure!(contact[2] != 0, "invalid party contact");
            let contact = rules.contact(contact)?;
            events.push((at, Event::Contact(contact)));
        }
        cursor += 32;
    }
    if !steal_success {
        super::CommandSet::Martial(id).append(row, commands, &mut events)?;
    }
    if let Some(alternate) = source.elemental.iter().find(|v| {
        Some(v.base) == id.map(TechniqueId::raw) && v.track.map(usize::from) == Some(variant)
    }) {
        elemental_events(alternate, tracks, source, &mut events)?;
    }
    // Pose clocks consume full blends. Gameplay runs before a new pose is selected.
    let elapsed = |at: u16| -> Result<u16> {
        if model_timing || at == 0 {
            return Ok(at);
        }
        gameplay_tick(at, 0, &holds)
    };
    if !model_timing {
        elapse_events(&mut events, &holds, 0)?;
    }
    let opening_blend = super::opening_blends(&events).next().unwrap_or(0);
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
        source.image.half(0x408ddb)?
    } else {
        half(row, 0)?
    };
    let duration = if model_timing {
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
        let minimum_uses = source.image.word(0x4077a6)?;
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
        // These tracks supply their own ribbons or suppress them entirely.
        manual_trails: matches!(tracks.member, 132 | 134 | 135 | 140 | 148 | 149 | 151),
        rearm_on_blend: true,
        skill_effects: false,
        presentation: None,
        events,
        callback_hits: BTreeMap::new(),
        seal: None,
        shots: None,
        launches: launches(id, variant, tracks, source.image, holds)?,
        blend_timing: model_timing,
        pose_sequence,
        finish_pose,
        landing: None,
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
    elemental_events(source.alternate(id)?, tracks, source, &mut earth.events)?;
    // The effect operand is a byte offset into the bank's table of u16s.
    earth.effect = Some(u16::from(image.byte(0x406eb7)?) / 2);
    let hit = |operand, recoil| {
        tracks
            .streams
            .rules
            .decode(hit_index(image.byte(operand)?)?, DamageKind::Slash, recoil)
    };
    let member = source.projectile_member(0x407023)?;
    let rock = hit(0x40703b, source.projectile(member)?[0x13])?;
    let member = member.try_into()?;
    let mut pulse = hit(0x4070ab, image.byte(0x406f81)?)?;
    let finisher = image.byte(0x406f82)?;
    let lifetime = image.byte(0x4070c9)?.into();
    let size = image.float(0x730444)?;
    for launch in launches {
        if launch.secondary {
            earth.events.push((
                launch.at,
                Event::Projectile {
                    member: ProjectileRef::Resident(member),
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
    rules: HitRules<'_>,
    source: &Recipes<'_>,
) -> Result<Option<ContactBurst>> {
    let image = source.image;
    let (operand, birth, kind, effect) = match id {
        Some(HurricaneThrustLloyd) => {
            return Ok(Some(ContactBurst {
                hit: rules.decode(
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
        source.projectile(member)?[0x13]
    };
    Ok(Some(ContactBurst {
        hit: rules.decode(1, native::damage_kind(image.byte(kind)?)?, recoil)?,
        projectile: BurstProjectile::Resident {
            member,
            birth: image.byte(birth)?,
        },
        effect,
    }))
}

/// Projectile feedback owns the guard flag, sound and effect independently of damage.
fn take_feedback(hit: &mut ActionHit) -> ProjectileFeedback {
    ProjectileFeedback {
        effect: hit.effect.take().unwrap_or_default(),
        sound: hit.sound.take().unwrap_or_default(),
        on_guard: std::mem::take(&mut hit.effect_on_guard),
    }
}

fn projectile_hit(
    rules: HitRules<'_>,
    contact: &[u8],
    recoil: u8,
) -> Result<(ActionHit, Option<ProjectileFeedback>)> {
    let row = rules
        .get(contact[18])
        .context("missing martial projectile hit")?;
    // Party-default and explicit techniques selectors use the same bank.
    ensure!(
        (row[22] == 0 || row[24] <= 1) && row[25..] == [0; 3],
        "martial projectile contact effect bank is not prepared"
    );
    let mut hit = native::decode_hit(&row, native::damage_kind(contact[17])?, recoil)?;
    if hit.effect.is_some() {
        let feedback = take_feedback(&mut hit);
        return Ok((hit, Some(feedback)));
    }
    ensure!(
        hit.sound.is_none() || !hit.effect_on_guard,
        "martial projectile guard sound without an effect is not prepared"
    );
    hit.effect_on_guard = false;
    Ok((hit, None))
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
    variant: u8,
    source: &Recipes<'_>,
    tracks: &Tracks<'_>,
) -> Result<()> {
    let all_rules = tracks.streams.rules;
    let rules = if id == HammerRain {
        HitRules {
            rows: all_rules
                .rows
                .get(1..)
                .context("missing hammer ring hits")?,
            ..all_rules
        }
    } else {
        all_rules
    };
    // Each callback adds the selected hit index to its first birth program.
    // Repeated throws also read a use threshold, luck shift, element and random mask.
    let (projectile, birth, repeat_checks) = match id {
        PowHammer => (0x408588, 0x4085b7, None),
        PowPowHammer => (
            0x40870d,
            0x408748,
            Some([0x408648, 0x408668, 0x40869f, 0x4086a8]),
        ),
        HammerRain => (
            0x408968,
            0x4089ad,
            Some([0x408883, 0x4088bb, 0x4088d8, 0x4088f6]),
        ),
        _ => unreachable!("hammer action ID"),
    };
    let member = source.projectile_member(projectile)?;
    let projectile = source.projectile(member)?;
    let birth = source.image.byte(birth)?;
    ensure!(rules.rows.len() == 3, "invalid hammer hit count");
    let impact = ProjectileFeedback {
        effect: u16::from(rules.rows[0][22]),
        sound: half(&rules.rows[0], 16)?,
        on_guard: true,
    };
    let shot = |index| -> Result<_> {
        let mut hit = rules.decode(index, DamageKind::Slash, projectile[0x13])?;
        ensure!(
            take_feedback(&mut hit) == impact,
            "hammer contact feedback differs between variants"
        );
        Ok(HammerShot {
            birth_effect: birth.wrapping_add(index),
            hit,
        })
    };
    // A right shift converts luck into a percentage. Repeated launches also
    // test the held element and a random bit mask before choosing Ice Hammer.
    let image = source.image;
    let divisor = |at| {
        1u16.checked_shl(image.byte(at)?.into())
            .and_then(std::num::NonZeroU16::new)
            .context("invalid hammer luck shift")
    };
    let Some([minimum, shift, element, mask]) = repeat_checks else {
        // Each single throw has its own track, with one fixed hit and release.
        // The high nibble selects the track for a successful luck check.
        let toss = image.byte(0x40842a)? >> 4;
        let index = match variant {
            // Steam gates both Toss and Ice Hammer with the same use count.
            0 => {
                action.lucky_alternate = Some(LuckyAlternate {
                    minimum_uses: source.alternate(elemental::ICE_HAMMER)?.uses,
                    luck_divisor: divisor(0x408417)?,
                    alternate: toss,
                });
                0
            }
            super::ICE_HAMMER_TRACK => 1,
            _ if variant == toss => 2,
            _ => anyhow::bail!("unexpected Pow Hammer track"),
        };
        let mut definition =
            crate::battle_projectiles::scene_record(projectile, source.reset_scale)?;
        let shot = shot(index)?;
        definition.bindings.birth_effect.member = shot.birth_effect;
        let launch = action.launches.pop().context("missing Pow Hammer launch")?;
        action.events.push((
            launch.at,
            Event::EmitProjectile {
                definition: Box::new(definition),
                hit: shot.hit,
                feedback: Some(impact),
            },
        ));
        action.events.sort_by_key(|(at, _)| *at);
        return Ok(());
    };
    let pattern = if id == PowPowHammer {
        HammerPattern::Volley {
            offset: [0., image.float(0x72f8cc)?, image.float(0x882e10)?],
            forward: image.float(0x882bd0)?,
            jitter: image.float(0x72f418)?,
        }
    } else {
        let opening_member = source.projectile_member(0x408829)?;
        HammerPattern::Ring {
            count: image.byte(0x408ac5)?,
            jitter_range: image.half(0x408a13)?,
            offset: [0., image.float(0x88308c)?, image.float(0x8830b0)?],
            radians: image.double_as_float(0x882fe8)?,
            step: image.double_as_float(0x8830a8)?,
            speed: image.double_as_float(0x882e18)?,
            speed_jitter: image.double_as_float(0x882d18)?,
            lift: image.double_as_float(0x8829c8)?,
            lift_jitter: image.double_as_float(0x882b50)?,
            opening_member,
            opening_hit: all_rules.decode(
                0,
                DamageKind::Slash,
                source.projectile(opening_member)?[0x13],
            )?,
        }
    };
    let minimum_uses = image.half(minimum)?;
    let element = *resonance_content::menu_data::Element::ALL
        .get(usize::from(image.byte(element)?.wrapping_sub(1)))
        .context("invalid hammer element")?;
    action.hammer = Some(Hammer {
        pattern,
        member,
        fallback: shot(0)?,
        // Toss is tried before Ice, despite their reversed order in the hit table.
        variants: vec![
            ProjectileVariant {
                when: ProjectileCondition::Luck {
                    minimum_uses,
                    luck_divisor: divisor(shift)?,
                },
                projectile: shot(2)?,
            },
            ProjectileVariant {
                when: ProjectileCondition::Element {
                    minimum_uses,
                    element,
                    one_in: (u16::from(image.byte(mask)?) + 1).try_into()?,
                },
                projectile: shot(1)?,
            },
        ],
        impact_effect: impact.effect,
        impact_sound: impact.sound,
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
    let opening_blend = super::opening_blends(&primary.events)
        .next()
        .context("missing Item Thief opening pose")?;
    let rules = tracks.streams.rules;
    ensure!(rules.rows.len() == 3, "invalid Item Thief hit count");
    let bonus_member = source.projectile_member(0x408c74)?;
    let projectile = source.projectile(bonus_member)?;
    let image = source.image;
    let jitter = image.float(0x72f418)?;
    ensure!(jitter >= 0., "invalid Item Thief bonus motion");
    let attempt_at = u16::from(image.byte(0x408cf0)?) + opening_blend;
    let armor = image.half(0x408dbe)?;
    success.events.insert(
        success.events.partition_point(|(at, _)| *at < attempt_at),
        (attempt_at, Event::ReactionArmor(armor)),
    );
    let luck_divisor = |multiplier, shift| -> Result<std::num::NonZeroU16> {
        let multiplier = image.word(multiplier)?;
        Ok(battle_callbacks::luck_divisor(multiplier, image.byte(shift)?)?.try_into()?)
    };
    use symphonia_constants::BattleStream;
    Ok(Steal {
        success_voice: Some(BattleStream::ColetteStealSuccess.into()),
        failure_voice: Some(BattleStream::ColetteStealFailure.into()),
        // The steal variants share the acquisition logic. Only the matching
        // arte awards extra gald.
        gald: id.raw() == image.half(0x408d79)?,
        attempt_at,
        luck_divisor: luck_divisor(0x408d2b, 0x408d3b)?,
        success_duration: success.duration,
        success_events: success.events,
        bonus: Some(StealBonus {
            at: u16::from(image.byte(0x408b6b)?) + opening_blend,
            odds: StealBonusOdds {
                minimum_uses: image.half(0x408be7)?,
                base_percent: image.byte(0x408bf7)?,
                luck_divisor: luck_divisor(0x408bbe, 0x408bd2)?,
                max_count: image.byte(0x408c1e)?.try_into()?,
            },
            member: bonus_member,
            effect: image.byte(0x408ca9)?,
            hit: rules.decode(2, DamageKind::Slash, projectile[0x13])?,
            offset: [0., 0., image.float(0x882ea4)?],
            forward_speed: image.float(0x882bd0)?,
            velocity_jitter: [jitter; 3],
        }),
    })
}
