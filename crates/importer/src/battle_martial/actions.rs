//! Convert Steam poses, contacts and commands to elapsed martial action events.
use crate::{
    battle_callbacks,
    battle_party_native::{self as native, HitRules, MotionTrack, TrackClock},
    prelude::*,
};
use TechniqueId::*;
use resonance_content::battle_action::Command as Op;
use resonance_content::{
    arte::elemental,
    battle_action::HitElement,
    battle_martial::{
        Attack, BurstProjectile, CallbackProjectile, ChainDelay, ContactBurst, Fire, Hammer,
        HammerPattern, HammerShot, Launch, LuckyAlternate, ProjectileCondition, ProjectileFeedback,
        ProjectileVariant, Salvo, Shockwave, ShotBurst, Steal, StealBonus, StealBonusOdds,
        elapse_events, gameplay_tick,
    },
    battle_normal::{Event, ProjectileRef},
    battle_projectile::{DamageKind, Effect, ProjectileOrigin},
};
use symphonia_constants::TechniqueId;

pub(super) struct Tracks<'a> {
    pub(super) member: u16,
    pub(super) technique: Option<TechniqueId>,
    pub(super) recipes: &'a Recipes<'a>,
    pub(super) streams: native::Streams<'a>,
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
    pub(super) source: &'a Source,
}

impl Recipes<'_> {
    fn projectile(&self, member: u16) -> Result<&[u8; 400]> {
        le::row(self.projectiles, member).context("missing martial projectile")
    }

    // The projectile selector is a byte offset into btlusual's array
    // of 400-byte projectile records.
    fn projectile_member(&self, operand: u32) -> Result<u16> {
        let offset = self.source.image().word(operand)?;
        offset
            .is_multiple_of(400)
            .require("misaligned martial projectile")?;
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
    offset
        .is_multiple_of(28)
        .require("misaligned martial hit")?;
    Ok(offset / 28)
}

impl Tracks<'_> {
    /// Steam checks these action ages before pose blending. The extra attack uses
    /// its own hit row, independent of the last melee contact.
    fn elemental_events(
        &self,
        variant: &crate::techniques::elemental::Variant,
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

        let image = self.recipes.source.image();
        let callback = image.martial_callback(self.member, false)?.2;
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
            let member = self.recipes.projectile_member(operand(&[0x8d, 0x87])?)?;
            let row = self.recipes.projectile(member)?;
            let mut bolt = crate::battle_projectiles::scene_record(row, self.recipes.reset_scale)?;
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
                hit: self.streams.rules.decode(index, kind, recoil)?,
                feedback: None,
            },
        ));
        Ok(())
    }

    /// A native variant can supply an ordinary and an elemental execution.
    /// Both branches start from exactly the same motion and contact track.
    pub(super) fn prepare(&self, variant: usize) -> Result<(Attack, Option<Attack>)> {
        let (mut attack, mut holds) = self.track(variant, false)?;
        let input = self.recipes;
        battle_callbacks::attach(
            input.source,
            self.member,
            self.streams.rules,
            input.projectiles,
            &mut attack,
            &holds,
        )
        .with_context(|| format!("martial callbacks {} variant {variant}", self.member))?;
        // Steam visits the callback at even ages. An odd-age pose begins after
        // the next visit, so it cannot delay that visit's shots.
        for (start, _) in &mut holds {
            *start = start.next_multiple_of(2);
        }
        let alternate =
            if self.member == symphonia_constants::MartialActionId::FierceDemonFang.raw() {
                Some(self.grave_blade(&mut attack, variant, &holds)?)
            } else {
                if let Some(id) = self.technique {
                    self.configure(&mut attack, id, variant, &holds)?;
                }
                None
            };
        Ok((attack, alternate))
    }
    fn track(&self, variant: usize, steal_success: bool) -> Result<(Attack, Vec<(u16, u8)>)> {
        let image = self.recipes.source.image();
        let id = self.technique;
        let rules = self.streams.rules;
        let row = lookup!(self.streams.variants[variant] => "missing martial variant")?;
        let clock = match id {
            Some(ParaBall | TorrentialParaBall) => TrackClock::ParaBall,
            Some(
                TripleKick | Wolverine | HeelKick | DragonFang | TripleRageKick | CrescentDarkMoon
                | DragonsTalon | FalconsCrest,
            ) => TrackClock::Model,
            _ => TrackClock::Martial,
        };
        let model_timing = clock != TrackClock::Martial;
        (!steal_success || matches!(id, Some(ItemThief | ItemRover)))
            .require("unexpected alternate steal track")?;
        let commands = (!steal_success).then_some(super::CommandSet::Martial(id));
        let MotionTrack {
            mut events,
            holds,
            finish_pose,
            pose_sequence,
        } = self.streams.track(row, clock, commands, |contact| {
            if contact[2] as i8 != -2 {
                (contact[2] != 0).require("invalid party contact")?;
                return Ok(Event::Contact(
                    rules.contact(contact, native::ContactKind::Action)?,
                ));
            }
            (contact[3] == 1 && half(contact, 22)? == 0)
                .require("martial projectile count or modifier is not prepared")?;
            let recoil = if steal_success {
                contact[20]
            } else {
                self.recipes.projectile(contact[4].into())?[0x13]
            };
            let (hit, feedback) = rules.projectile(
                contact[18],
                native::damage_kind(contact[17])?,
                recoil,
                false,
            )?;
            Ok(Event::Projectile {
                member: ProjectileRef::Resident(contact[4]),
                hit: Some(hit),
                feedback,
            })
        })?;
        if let Some(alternate) = self.recipes.elemental.iter().find(|v| {
            Some(v.base) == id.map(TechniqueId::raw) && v.track.map(usize::from) == Some(variant)
        }) {
            self.elemental_events(alternate, &mut events)?;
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
            Event::Command(Op::Trail { .. }) if *at == 0 => opening_blend,
            _ => *at,
        };
        // Opening ribbons precede other commands due on the blend's last update.
        events.sort_by_key(|row| (ribbon_age(row), row.0));
        for row in &mut events {
            row.0 = ribbon_age(row);
        }
        let duration = if steal_success {
            image.half(0x408ddb)?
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
            let minimum_uses = image.word(0x4077a6)?;
            let extra = u16::from(image.byte(0x4077b6)?);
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
        let attack = Attack {
            duration,
            chain_at: (!steal_success && chain_at <= duration).then_some(chain_at),
            recovery: half(row, 2)?,
            callbacks: resonance_content::battle_martial::Callbacks {
                effect: native::startup_effect(row)?,
                ..Default::default()
            },
            chain_delay,
            // These tracks supply their own ribbons or suppress them entirely.
            manual_trails: matches!(self.member, 132 | 134 | 135 | 140 | 148 | 149 | 151),
            rearm_on_blend: true,
            presentation: None,
            events,
            shots: Vec::new(),
            hammer: None,
            blend_timing: model_timing,
            pose_sequence,
            finish_pose,
            lucky_alternate: None,
            steal: None,
        };
        Ok((attack, holds))
    }

    /// Emit pulses and rocks directly on their respective tracks. Both use
    /// the even-age callback clock and ignore intervening melee contacts.
    fn grave_blade(
        &self,
        base: &mut Attack,
        variant: usize,
        holds: &[(u16, u8)],
    ) -> Result<Attack> {
        let image = self.recipes.source.image();
        let mut earth = base.clone();
        let id = if variant == 0 {
            elemental::GRAVE_BLADE
        } else {
            elemental::KNIGHT_GRAVE_BLADE
        };
        self.elemental_events(self.recipes.alternate(id)?, &mut earth.events)?;
        // The effect operand is a byte offset into the bank's table of u16s.
        earth.callbacks.effect = Some(image.small(0x406eb7)? / 2);
        let hit = |operand, recoil| {
            self.streams
                .rules
                .decode(hit_index(image.byte(operand)?)?, DamageKind::Slash, recoil)
        };
        let member = self.recipes.projectile_member(0x407023)?;
        let rock = hit(0x40703b, self.recipes.projectile(member)?[0x13])?;
        let member = member.try_into()?;
        let mut pulse = hit(0x4070ab, image.byte(0x406f81)?)?;
        let finisher = image.byte(0x406f82)?;
        let lifetime = image.byte(0x4070c9)?.into();
        let size = image.float(0x730444)?;
        let delay = if variant == 0 {
            0
        } else {
            image.byte(0x406f8a)?
        };
        let at = |age: u8| gameplay_tick(u16::from(age + delay), 0, holds);
        let start = image.byte(0x407057)?.wrapping_neg();
        let step = usize::from(image.pulse(0x40706a)?);
        let forward = image.double_as_float(0x882e90)?;
        let spacing = image.double_as_float(0x882b30)?;
        let height = image.float(0x882e10)?;
        for (i, age) in (0..=image.byte(0x40705b)?).step_by(step).enumerate() {
            // The callback indexes the packed recoil pair by pulse / 2.
            if i == 2 {
                pulse.recoil.0 = finisher;
            }
            base.callbacks.shockwaves.push(Shockwave {
                at: at(start + age)?,
                offset: [0., height, forward + i as f32 * spacing],
                hit: pulse,
                lifetime,
                size,
            });
        }
        let start = image.byte(0x406fcc)?;
        let step = usize::from(image.pulse(0x406fce)?);
        for age in (0..=image.byte(0x406fc2)?).step_by(step) {
            earth.events.push((
                at(start + age)?,
                Event::Projectile {
                    member: ProjectileRef::Resident(member),
                    hit: Some(rock),
                    feedback: None,
                },
            ));
        }
        earth.events.sort_by_key(|(at, _)| *at);
        Ok(earth)
    }

    /// A callback owns both its timed releases and the projectiles those
    /// releases select. Keep the two operands together when adding a member.
    fn configure(
        &self,
        action: &mut Attack,
        id: TechniqueId,
        variant: usize,
        holds: &[(u16, u8)],
    ) -> Result<()> {
        let rules = self.streams.rules;
        let image = self.recipes.source.image();
        let projectile = |index, operand| -> Result<CallbackProjectile> {
            let member = self.recipes.projectile_member(operand)?;
            let row = self.recipes.projectile(member)?;
            // Some handlers override the projectile's damage kind or recoil
            // immediately after spawning it.
            let (kind, recoil) = match (id, index) {
                (GrandChariot, 1) => (image.byte(0x40928d)?, row[0x13]),
                (ParaBall | TorrentialParaBall, 1) => (image.byte(0x40c542)?, row[0x13]),
                (FieryDestruction, _) => (row[0x11], image.byte(0x40b544)?),
                _ => (row[0x11], row[0x13]),
            };
            let hit = rules.decode(index, native::damage_kind(kind)?, recoil)?;
            Ok(CallbackProjectile { member, hit })
        };
        let elapsed = |raw: u8| gameplay_tick(u16::from(raw), 0, holds);
        let mut launches = Vec::new();
        let launch = |raw, offset, heading| -> Result<_> {
            Ok(Launch {
                at: elapsed(raw)?,
                origin: Default::default(),
                offset,
                heading,
            })
        };
        let straight = |age| launch(age, [0.; 3], 0.);
        let mut fire = |projectile, fire, launches| {
            action.shots.push(Salvo {
                projectile,
                fire,
                launches,
            })
        };
        match id {
            HurricaneThrustLloyd => {
                let at = elapsed(image.byte(0x40765a)?)?;
                let hit = hit_index(image.byte(0x4076e0)?)?;
                action.callbacks.contact_burst = Some(ContactBurst {
                    at,
                    hit: rules.decode(hit, DamageKind::Slash, image.byte(0x40769c)?)?,
                    projectile: BurstProjectile::Cylinder {
                        lifetime: image.byte(0x4076ca)?.into(),
                        radius: image.float(0x8ad124)?,
                        height: image.float(0x882e10)?,
                    },
                    effect: Some(image.small(0x407712)?),
                });
            }
            TripleRayThrust | TripleRaySatellite => {
                let (window, angle, shot) = if id == TripleRayThrust {
                    (0x4081a0, 0x8830c0, 0x40821e)
                } else {
                    (0x408290, 0x8830b8, 0x40830e)
                };
                native! { pe image;
                    u8 { start: window + 3, end: window + 13 };
                    step: size @ window + 26 => step > 0, "missing Triple Ray interval";
                    spread: double @ angle;
                }
                for (i, at) in (start..end).step_by(step).enumerate() {
                    launches.push(launch(at, [0.; 3], (i as f32 - 1.) * spread)?);
                }
                fire(projectile(0, shot)?, Fire::Volley, launches);
            }
            GrandChariot => {
                let offset = [0., 0., image.float(0x8830a0)?];
                let angle = image.double_as_float(0x883008)?;
                let at = image.byte(0x409021)?;
                fire(
                    projectile(0, 0x409103)?,
                    Fire::Volley,
                    vec![launch(at, offset, angle)?, launch(at, offset, -angle)?],
                );
                fire(
                    projectile(1, 0x40925a)?,
                    Fire::Burst {
                        effect: image.byte(0x409289)?,
                    },
                    vec![launch(image.byte(0x40919b)?, offset, 0.)?],
                );
            }
            ParaBall | TorrentialParaBall => {
                let (first, count, shot) = if id == ParaBall {
                    (0x40c266, 2, 0x40c2f9)
                } else {
                    (0x40c3a6, 4, 0x40c44b)
                };
                for i in 0..count {
                    let age = image.byte(first + 6 * i)?;
                    let side = image.float(0x883080 + 4 * (i % 2))?;
                    launches.push(launch(
                        age,
                        [side, image.float(0x883088)?, image.float(0x882c90)?],
                        0.,
                    )?);
                }
                let rebound = ShotBurst {
                    projectile: projectile(1, 0x40c517)?,
                    effect: image.byte(0x40c53c)?,
                };
                fire(projectile(0, shot)?, Fire::Rebound(rebound), launches);
            }
            PowHammer | PowPowHammer | HammerRain => {
                if id == PowHammer || variant == 0 {
                    self.hammer(action, id, variant.try_into()?, elapsed)?;
                }
            }
            StardustCross => {
                let offset = [0., image.float(0x88308c)?, image.float(0x883090)?];
                let step = usize::from(image.pulse(0x409464)?);
                for age in (image.byte(0x40944e)?..image.byte(0x409458)?).step_by(step) {
                    launches.extend([launch(age, offset, 0.)?; 2]);
                }
                let opening = projectile(0, 0x409417)?;
                let lifetime = signed(self.recipes.projectile(opening.member)?, 0xc)?;
                let adjustment = image.byte(0x409443)? as i8;
                let lifetime = u32::try_from(i32::from(lifetime) + i32::from(adjustment))?;
                fire(
                    opening,
                    Fire::Opening { lifetime },
                    vec![straight(image.byte(0x4093cf)?)?],
                );
                fire(
                    projectile(1, 0x409535)?,
                    Fire::Scatter {
                        position_range: (image.small(0x4094ab)? + 1).try_into()?,
                        position_step: image.double_as_float(0x883098)?,
                    },
                    launches,
                );
            }
            LightningBlade | SLightningBlade => {
                let mut ages =
                    releases(image.slice(image.martial_callback(self.member, false)?.2, 0x140)?);
                let age = ages.next().context("missing attack release")?;
                let at = elapsed(age)?;
                // Both blades overwrite the projectile's birth and damage kind.
                let alternate = id == SLightningBlade;
                let [operand, birth, kind] = if alternate {
                    [0x40ae94, 0x40aed7, 0x40aedd]
                } else {
                    [0x40ad6e, 0x40ad99, 0x40ad9f]
                };
                let member = self.recipes.projectile_member(operand)?;
                let recoil = if alternate {
                    image.byte(0x40aee2)?
                } else {
                    self.recipes.projectile(member)?[0x13]
                };
                action.callbacks.contact_burst = Some(ContactBurst {
                    at,
                    hit: rules.decode(1, native::damage_kind(image.byte(kind)?)?, recoil)?,
                    projectile: BurstProjectile::Resident {
                        member,
                        birth: image.byte(birth)?,
                    },
                    effect: alternate.then(|| image.small(0x40aef1)).transpose()?,
                });
            }
            BeastLloyd | HuntingBeast | HeavensCharge => {
                // Resolve the opening contact on the active rig by name.
                let joint = match id {
                    BeastLloyd => 0x407a6f,
                    HuntingBeast => 0x407aee,
                    _ => 0x40c1ce,
                };
                let name = crate::model::canonical_joint_name(image.pointer(joint)?);
                let contact = action
                    .events
                    .iter_mut()
                    .find_map(|(_, event)| match event {
                        Event::Contact(contact) => Some(contact),
                        _ => None,
                    })
                    .context("missing opening joint contact")?;
                contact.attachments =
                    resonance_content::battle_action::ContactAttachments::BodyJoint(name);
            }
            ItemThief | ItemRover => action.steal = Some(self.steal(id, &action.events)?),
            _ => {
                let (operand, windows): (_, &[[u32; 3]]) = match id {
                    Destruction => (0x40afee, &[[0x40af8c, 0x40af90, 0x40af9f]]),
                    DeadlyDestruction => (
                        0x40b10c,
                        &[
                            [0x40b09b, 0x40b0b1, 0x40b0c0],
                            [0x40b14a, 0x40b14e, 0x40b15a],
                        ],
                    ),
                    InfiniteDestruction => (
                        0x40b2d0,
                        &[
                            [0x40b265, 0x40b279, 0x40b288],
                            [0x40b30e, 0x40b312, 0x40b321],
                            [0x40b3a7, 0x40b3ab, 0x40b3b7],
                        ],
                    ),
                    FieryDestruction => (0x40b50e, &[[0x40b4ac, 0x40b4b0, 0x40b4bf]]),
                    FieryInfliction => (0x40bafe, &[[0x40ba9c, 0x40baa0, 0x40baaf]]),
                    EternalDamnation => (0x40bc0e, &[[0x40bbac, 0x40bbb0, 0x40bbbf]]),
                    _ => {
                        action.callbacks.landing =
                            super::landing::read(image, id, self.member, variant, projectile)?;
                        return Ok(());
                    }
                };
                // Each sweep checks (age - start) against an inclusive bound and
                // emits when the low bits of the difference are zero.
                for &[displacement, bound, mask] in windows {
                    let start = image.byte(displacement)?.wrapping_neg();
                    let step = usize::from(image.pulse(mask)?);
                    for age in (0..=image.byte(bound)?).step_by(step) {
                        launches.push(straight(start + age)?);
                    }
                }
                fire(
                    projectile(0, operand)?,
                    Fire::Sweep {
                        forward: image.double_as_float(0x882dd0)?,
                        ground: id == InfiniteDestruction,
                    },
                    launches,
                );
            }
        }
        Ok(())
    }

    fn hammer(
        &self,
        action: &mut Attack,
        id: TechniqueId,
        variant: u8,
        elapsed: impl Fn(u8) -> Result<u16>,
    ) -> Result<()> {
        let all_rules = self.streams.rules;
        let rules = if id == HammerRain {
            HitRules {
                rows: lookup!(all_rules.rows[1..] => "missing hammer ring hits")?,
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
        let member = self.recipes.projectile_member(projectile)?;
        let projectile = self.recipes.projectile(member)?;
        let birth = self.recipes.source.image().byte(birth)?;
        (rules.rows.len() == 3).require("invalid hammer hit count")?;
        let impact = crate::audio_effects::projectile_feedback(ProjectileFeedback {
            effect: u16::from(rules.rows[0][22]),
            sound: half(&rules.rows[0], 16)?,
            on_guard: true,
        })?;
        let shot = |index| -> Result<_> {
            let mut hit = rules.decode(index, DamageKind::Slash, projectile[0x13])?;
            (native::take_feedback(&mut hit) == impact)
                .require("hammer contact feedback differs between variants")?;
            Ok(HammerShot {
                birth_effect: birth.wrapping_add(index),
                hit,
            })
        };
        // A right shift converts luck into a percentage. Repeated launches also
        // test the held element and a random bit mask before choosing Ice Hammer.
        let image = self.recipes.source.image();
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
                        minimum_uses: self.recipes.alternate(elemental::ICE_HAMMER)?.uses,
                        luck_divisor: divisor(0x408417)?,
                        alternate: toss,
                    });
                    0
                }
                super::ICE_HAMMER_TRACK => 1,
                _ if variant == toss => 2,
                _ => bail!("unexpected Pow Hammer track"),
            };
            let mut definition =
                crate::battle_projectiles::scene_record(projectile, self.recipes.reset_scale)?;
            let shot = shot(index)?;
            definition.bindings.birth_effect.member = shot.birth_effect;
            action.events.push((
                elapsed(image.byte(0x40851f)?)?,
                Event::EmitProjectile {
                    definition: Box::new(definition),
                    hit: shot.hit,
                    feedback: Some(impact),
                },
            ));
            action.events.sort_by_key(|(at, _)| *at);
            return Ok(());
        };
        let times;
        let pattern = if id == PowPowHammer {
            let step = usize::from(image.pulse(0x40862a)?);
            times = (image.byte(0x408614)?..image.byte(0x40861e)?)
                .step_by(step)
                .map(elapsed)
                .collect::<Result<_>>()?;
            HammerPattern::Volley {
                offset: [0., image.float(0x72f8cc)?, image.float(0x882e10)?],
                forward: image.float(0x882bd0)?,
                jitter: image.float(0x72f418)?,
            }
        } else {
            let opening_member = self.recipes.projectile_member(0x408829)?;
            native! { pe image; count: u8 @ 0x408ac5; jitter_range: u16 @ 0x408a13; }
            let offset = [0., image.float(0x88308c)?, image.float(0x8830b0)?];
            times = vec![
                elapsed(image.byte(0x4087d9)?)?,
                elapsed(image.byte(0x40885b)?)?,
            ];
            columns! { HammerPattern::Ring from pe image {
                radians: double @ 0x882fe8, step: double @ 0x8830a8,
                speed: double @ 0x882e18, speed_jitter: double @ 0x882d18,
                lift: double @ 0x8829c8, lift_jitter: double @ 0x882b50,
            } with {
                count, jitter_range: jitter_range.try_into()?, offset, opening_member,
                opening_hit: all_rules.decode(
                    0, DamageKind::Slash, self.recipes.projectile(opening_member)?[0x13],
                )?,
            } }
        };
        let minimum_uses = image.half(minimum)?;
        let element = *resonance_content::menu_data::Element::ALL
            .get(usize::from(image.byte(element)?.wrapping_sub(1)))
            .context("invalid hammer element")?;
        action.hammer = Some(Hammer {
            times,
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
                        one_in: (image.small(mask)? + 1).try_into()?,
                    },
                    projectile: shot(1)?,
                },
            ],
            impact_effect: impact.effect,
            // The repeating throw explicitly plays its cue, even for SYS zero.
            impact_sound: crate::audio_effects::id(half(&rules.rows[0], 16)?)?,
        });
        Ok(())
    }

    fn steal(&self, id: TechniqueId, primary: &[(u16, Event)]) -> Result<Steal> {
        let (mut success, _) = self.track(0, true)?;
        let opening_blend = super::opening_blends(primary)
            .next()
            .context("missing Item Thief opening pose")?;
        let rules = self.streams.rules;
        (rules.rows.len() == 3).require("invalid Item Thief hit count")?;
        let bonus_member = self.recipes.projectile_member(0x408c74)?;
        let projectile = self.recipes.projectile(bonus_member)?;
        let image = self.recipes.source.image();
        let jitter = image.float(0x72f418)?;
        (jitter >= 0.).require("invalid Item Thief bonus motion")?;
        let attempt_at = image.small(0x408cf0)? + opening_blend;
        let armor = image.half(0x408dbe)?;
        success.events.insert(
            success.events.partition_point(|(at, _)| *at < attempt_at),
            (attempt_at, Event::Command(Op::ReactionArmor(armor))),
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
                at: image.small(0x408b6b)? + opening_blend,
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
}
