//! Hit rules and contact records shared by Steam party and enemy actions.
use crate::prelude::*;
use resonance_content::battle_action::Command as Op;
use resonance_content::{
    battle_action::*,
    battle_martial::{PoseStart, PoseStep, ProjectileFeedback, animation_rate_tick, pose_tick},
    battle_normal::Event,
    battle_projectile::{DamageKind, HitShape},
};

/// Project named document fields directly from a native record. Each column
/// group shares its source, indexing convention and reader. Groups and fields
/// run in declaration order, so the first invalid reference stays observable.
macro_rules! columns {
    ($record:ident { $($kind:ident $source:expr => { $($name:ident : $at:expr),+ $(,)? };)+ }
        with { $($rest:tt)* }) => {
        $record { $($( $name: $crate::battle_party_native::columns!(@$kind $source, $at), )+)+
            $($rest)* }
    };
    (@bits $source:expr, $mask:expr) => { $source & $mask != 0 };
    (@bytes $source:expr, $offset:expr) => { $source[$offset] };
    (@select $source:expr, $index:expr) => { ($source)($index) };
    (@read $source:expr, $index:expr) => { ($source)($index)? };
}
pub(crate) use columns;

/// Commands consume halfwords except for voice priorities and sound selectors.
/// Reading a typed operand advances by exactly its stored width.
pub(crate) struct CommandReader<'a>(pub &'a [u8], pub usize);

impl CommandReader<'_> {
    pub fn half(&mut self) -> Result<u16> {
        let value = half(self.0, self.1)?;
        self.1 += 2;
        Ok(value)
    }

    pub fn word(&mut self) -> Result<u32> {
        let value = word(self.0, self.1)?;
        self.1 += 4;
        Ok(value)
    }

    pub fn header(&mut self) -> Result<Option<(i16, i16)>> {
        let tick = self.half()? as i16;
        (tick != -1)
            .then(|| Ok((tick, self.half()? as i16)))
            .transpose()
    }

    pub fn pair(&mut self) -> Result<[u16; 2]> {
        Ok([self.half()?, self.half()?])
    }

    /// Party and enemy action streams share the operand layout. Some enemy
    /// commands have durations that the corresponding party form forbids.
    pub fn control(&mut self, opcode: i16, enemy: bool) -> Result<Op> {
        Ok(match opcode {
            0 => Op::forward(self.speed()?),
            1 => Op::vertical(self.speed()?),
            2 => Op::Acceleration(self.speed()?),
            3 => Op::Gravity(self.speed()?),
            5 | 12 | 23 => {
                let [enabled, duration] = self.pair()?;
                let signed = duration <= i16::MAX as u16;
                let active = enabled == 1;
                // The first halfword is the switch. Different control
                // families interpret zero duration separately.
                let (valid, error) = match (opcode, enemy) {
                    (5, true) => (true, "enemy body collision mode needs a decoder"),
                    (5, false) => (duration == 0, "unsupported action collision mode"),
                    (12, true) => (
                        signed && active == (duration != 0),
                        "enemy reaction armor mode needs a decoder",
                    ),
                    (12, false) => (signed, "invalid martial reaction armor"),
                    (23, true) => (signed, "invalid enemy secondary wind"),
                    _ => (true, "invalid martial secondary wind mode"),
                };
                ensure!(enabled <= 1 && valid, "{error}");
                match opcode {
                    5 => Op::PassThrough {
                        enabled: active,
                        duration: duration.try_into()?,
                    },
                    12 => Op::ReactionArmor(if active { duration } else { 0 }),
                    _ => Op::SecondaryWind {
                        enabled: active,
                        duration,
                    },
                }
            }
            7 => {
                let [slot, visible] = self.half()?.to_le_bytes();
                if enemy {
                    requirements!("invalid enemy weapon visibility" => slot < 8, visible <= 1);
                } else {
                    ensure!(visible <= 1, "invalid weapon visibility");
                }
                Op::WeaponVisibility(vec![(Some(WeaponSlot(slot)), visible != 0)])
            }
            9 => {
                native!(braking = self.speed()? => enemy || braking >= 0., "negative action braking");
                Op::Braking(braking)
            }
            _ => unreachable!("unknown movement control"),
        })
    }

    pub fn speed(&mut self) -> Result<f32> {
        Ok(f32::from(self.half()? as i16) / 10.)
    }
}

/// Fixed-width attack rows have a signed tick followed by the payload.
/// A short terminator is legal in martial, normal and monster packages.
/// Combination poses and contacts require the complete terminal record.
pub struct Timeline<'a, const W: usize>(pub &'a [u8], pub usize);

impl<'a, const W: usize> Timeline<'a, W> {
    pub fn next(&mut self, clock: TrackClock) -> Result<Option<(i16, &'a [u8; W])>> {
        const {
            assert!(W == 12 || W == 32);
        }
        let terminal = if W == 12 { -2 } else { -1 };
        let owner = clock.owner();
        let kind = if W == 12 { "pose" } else { "contact" };
        let row = le::row::<W>(self.0, self.1);
        let offset = self.1 * W;
        match clock {
            TrackClock::Combination => ensure!(row.is_some(), "unterminated combination {kind}s"),
            TrackClock::Normal => ensure!(offset < self.0.len(), "unterminated normal stream"),
            _ => {}
        }
        let at = signed(self.0, offset)?;
        self.1 += 1;
        if at == terminal {
            return Ok(None);
        }
        let row = if clock == TrackClock::Normal {
            ensure!(at >= 0, "unsupported normal stream loop");
            row.context("truncated normal stream")?
        } else {
            row.with_context(|| format!("truncated {owner} {kind}"))?
        };
        Ok(Some((at, row)))
    }
}

pub fn whole_clip(clip: u8, rate: f32, blend: u8, repeat: bool) -> ActionPose {
    ActionPose {
        clip: clip.into(),
        start: 0.,
        end: None,
        rate,
        blend,
        repeat,
    }
}

pub fn action_pose(row: &[u8]) -> Result<ActionPose> {
    let rate = float(row, 8)?;
    Ok(ActionPose {
        clip: u16::from(row[2]),
        start: f32::from(row[4]) * rate.abs(),
        end: (row[5] != 0).then_some(f32::from(row[5]) * rate.abs()),
        rate,
        blend: row[3],
        repeat: row[6] & 0x40 != 0,
    })
}

/// Martial poses remain on their authored clock until all holds are known.
/// Combination callbacks resolve against just the earlier poses in the stream.
#[derive(Default)]
pub struct MotionTrack {
    pub events: Vec<(u16, Event)>,
    pub holds: Vec<(u16, u8)>,
    pub finish_pose: Option<ActionPose>,
    pub pose_sequence: Vec<PoseStep>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum TrackClock {
    Normal,
    Enemy,
    Martial,
    Model,
    ParaBall,
    Combination,
}

impl TrackClock {
    fn owner(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Enemy => "enemy",
            Self::Combination => "combination",
            _ => "martial",
        }
    }
}

impl MotionTrack {
    fn poses(mut rows: Timeline<12>, clock: TrackClock) -> Result<Self> {
        let mut track = Self::default();
        let combination = clock == TrackClock::Combination;
        let owner = clock.owner();
        while let Some((at, row)) = rows.next(clock)? {
            if row[2] == 254 {
                ensure!(
                    row[3..8] == [0; 5],
                    "secondary {owner} animation rate is not prepared"
                );
                let mut tick = u16::try_from(at)
                    .with_context(|| format!("{owner} animation rate control is not prepared"))?;
                if combination {
                    tick = animation_rate_tick(tick, &track.holds)?;
                }
                native!(rate = float(row, 8)? =>
                    !combination || rate.is_finite(), "non-finite combination value");
                track
                    .events
                    .push((tick, Event::Command(Op::AnimationRate(rate))));
                continue;
            }

            let tick = if combination && at != -3 {
                ensure!(at >= 0, "unsupported combination pose control");
                pose_tick(at as u16, &track.holds)?
            } else {
                at as u16
            };
            ensure!(
                row[7] == 255 && row[6] & !0x40 == 8,
                "unsupported {owner} pose binding"
            );
            native!(pose = action_pose(row)? =>
                !combination || pose.rate.is_finite(), "non-finite combination value");
            let start = || u16::try_from(at).context("martial pose control is not prepared");
            if matches!(clock, TrackClock::Model | TrackClock::ParaBall) {
                // Para Ball's releases have fixed starts despite model playback.
                if clock == TrackClock::ParaBall {
                    track.holds.push((
                        at.try_into().context("expected fixed Para Ball pose")?,
                        pose.blend,
                    ));
                }
                track.pose_sequence.push(PoseStep {
                    start: if at == -3 {
                        PoseStart::AfterPrevious
                    } else {
                        PoseStart::At(start()?)
                    },
                    pose,
                });
            } else if at == -3 {
                ensure!(
                    track.finish_pose.replace(pose).is_none(),
                    "duplicate {owner} finish pose"
                );
            } else {
                track.holds.push((start()?, pose.blend));
                track.events.push((tick, Event::Pose(pose)));
            }
        }
        Ok(track)
    }
}

pub fn damage_kind(value: u8) -> Result<DamageKind> {
    Ok(match value {
        0 => DamageKind::Slash,
        1 => DamageKind::Thrust,
        2 => DamageKind::Magic,
        other => bail!("enemy damage kind {other} needs a decoder"),
    })
}

/// Martial and stored participant members share a four-pointer directory.
/// Only martial tracks allow a final, short terminator in either event stream.
pub struct Streams<'a> {
    pub variants: &'a [[u8; 28]],
    pub rules: HitRules<'a>,
    pub contacts: &'a [u8],
    pub poses: &'a [u8],
    pub commands: &'a [u8],
}

impl<'a> Streams<'a> {
    pub fn read(bytes: &'a [u8], martial: bool) -> Result<Self> {
        native! { le bytes; offset { rules: 0, contacts: 4, poses: 8, commands: 12 } }
        let ordered =
            rules <= contacts && contacts <= poses && poses <= commands && commands <= bytes.len();
        if martial {
            requirements!("invalid martial variants" =>
                (16..=bytes.len()).contains(&rules), (rules - 16).is_multiple_of(28)
            );
            requirements!("invalid martial sections" => ordered, (contacts - rules).is_multiple_of(28));
        } else {
            requirements!("invalid Steam participant table" => rules == 16 + 4 * 28, ordered);
            requirements!("misaligned participant sections" =>
                (contacts - rules).is_multiple_of(28),
                (poses - contacts).is_multiple_of(32),
                (commands - poses).is_multiple_of(12)
            );
        }
        Ok(Self {
            variants: bytes[16..rules].as_chunks().0,
            rules: HitRules {
                rows: bytes[rules..contacts].as_chunks().0,
                martial,
            },
            contacts: &bytes[contacts..poses],
            poses: &bytes[poses..commands],
            commands: &bytes[commands..],
        })
    }

    /// Each variant indexes the same three streams. Only the steal branch
    /// advances to the following pose/contact pair and has no commands.
    pub fn track(
        &self,
        row: &[u8; 28],
        clock: TrackClock,
        commands: Option<crate::battle_martial::CommandSet>,
        mut emit: impl FnMut(&[u8; 32]) -> Result<Event>,
    ) -> Result<MotionTrack> {
        let combination = clock == TrackClock::Combination;
        let mut poses = Timeline::<12>(self.poses, word(row, 20)? as usize);
        let mut contacts = Timeline::<32>(self.contacts, word(row, 16)? as usize);
        let mut opening_blend = None;
        if commands.is_none() {
            opening_blend =
                Some(*lookup!(self.poses[poses.1*12+3]=>"missing steal opening blend")?);
            while poses.next(clock)?.is_some() {}
            while contacts.next(clock)?.is_some() {}
        }
        let mut track = MotionTrack::poses(poses, clock)?;
        if let Some(blend) = opening_blend {
            // The opening blend already elapsed before this branch is selected.
            track.holds.insert(0, (0, blend));
        }
        let pose_count = track.events.len();
        while let Some((at, contact)) = contacts.next(clock)? {
            ensure!(
                !combination || at >= 0,
                "unsupported combination contact control"
            );
            let tick = u16::try_from(at).context("martial contact control is not prepared")?;
            track.events.push((tick, emit(contact)?));
        }
        if let Some(set) = commands {
            set.append(row, self.commands, &mut track.events)?;
        }
        if combination {
            resonance_content::battle_martial::elapse_events(
                &mut track.events[pose_count..],
                &track.holds,
                0,
            )?;
        }
        Ok(track)
    }
}

/// Only the low half of the 32-bit startup selector names the effect.
pub fn startup_effect(row: &[u8; 28]) -> Result<Option<u16>> {
    let effect = half(row, 8)?;
    Ok((effect != u16::MAX).then_some(effect))
}

/// Keep rules borrowed even when an action aliases its stored skill's bank.
/// Only a selected rule needs its bank selector localized.
#[derive(Clone, Copy)]
pub struct HitRules<'a> {
    pub rows: &'a [[u8; 28]],
    pub martial: bool,
}

impl<'a> HitRules<'a> {
    pub fn local(bytes: &'a [u8]) -> Self {
        Self {
            rows: bytes.as_chunks().0,
            martial: false,
        }
    }

    pub fn get(self, index: u8) -> Option<[u8; 28]> {
        let mut row = *self.rows.get(usize::from(index))?;
        if self.martial && row[24] == 6 {
            row[24] = 0;
        }
        Some(row)
    }

    pub fn decode(self, index: u8, kind: DamageKind, recoil: u8) -> Result<ActionHit> {
        bind_hit(self.record(index, kind, recoil)?)
    }

    /// Party techniques own their contact effects. Enemy shots can instead
    /// address the owner's ordinary hit bank (zero or an explicit two).
    /// Resolve that choice on the typed hit without rewriting native bytes.
    pub fn projectile(
        self,
        index: u8,
        kind: DamageKind,
        recoil: u8,
        enemy: bool,
    ) -> Result<(ActionHit, Option<ProjectileFeedback>)> {
        let row = if enemy {
            let row = self.get(index).context("missing enemy projectile hit")?;
            requirements!("special enemy hit rule 0: {row:02x?} needs a decoder" =>
                (row[24] <= 1 || row[24] == 2 && row[22] != 0), row[25..] == [0; 3]
            );
            row
        } else {
            let row = self.get(index).context("missing martial projectile hit")?;
            requirements!("martial projectile contact effect bank is not prepared" =>
                (row[22] == 0 || row[24] <= 1), row[25..] == [0; 3]
            );
            row
        };
        let mut hit = decode_hit(&row, kind, recoil)?;
        ensure!(
            !enemy || !hit.capture,
            "projectile cannot capture a melee body"
        );
        let mut feedback = None;
        if !enemy || row[24] == 1 {
            if hit.effect.is_some() {
                feedback = Some(take_feedback(&mut hit));
            } else {
                ensure!(
                    hit.sound.is_none() || !hit.effect_on_guard,
                    "martial projectile guard sound without an effect is not prepared"
                );
                hit.effect_on_guard = false;
            }
        }
        Ok((hit, feedback))
    }

    /// The extra Grand Fall scene row is stored in native sound space.
    pub fn record(self, index: u8, kind: DamageKind, recoil: u8) -> Result<ActionHit> {
        let hit = self.get(index).context("missing enemy hit rule")?;
        ensure!(
            hit[24..] == [0; 4],
            "special enemy hit rule {index}: {hit:02x?} needs a decoder"
        );
        hit_record(&hit, kind, recoil)
    }
}

/// Projectile feedback owns the guard flag, sound and effect independently of damage.
pub fn take_feedback(hit: &mut ActionHit) -> ProjectileFeedback {
    ProjectileFeedback {
        effect: hit.effect.take().unwrap_or_default(),
        sound: hit.sound.take().unwrap_or_default(),
        on_guard: std::mem::take(&mut hit.effect_on_guard),
    }
}

pub(crate) use crate::battle_enemy_profile::hit_condition;

/// Resolve contact sound selectors at the native boundary. A zero hit cue
/// means silence, whereas a zero playback command selects SYS row zero.
pub fn bind_hit(mut hit: ActionHit) -> Result<ActionHit> {
    hit.sound = hit.sound.map(crate::audio_effects::id).transpose()?;
    Ok(hit)
}

pub fn decode_hit(hit: &[u8], kind: DamageKind, recoil: u8) -> Result<ActionHit> {
    bind_hit(hit_record(hit, kind, recoil)?)
}

/// The first 24 bytes are common to melee and spell hits. The caller
/// interprets the remaining effect-bank selector for its own package.
fn hit_record(hit: &[u8], kind: DamageKind, recoil: u8) -> Result<ActionHit> {
    ensure!(hit.len() >= 24, "truncated hit rule");
    let flags = half(hit, 0)?;
    let element = match hit[2] {
        0 => HitElement::Inherited,
        10 => HitElement::Neutral,
        index @ 1..=8 => {
            HitElement::Element(resonance_content::menu_data::Element::ALL[usize::from(index - 1)])
        }
        other => bail!("enemy hit element {other} needs a decoder"),
    };
    let condition = match word(hit, 8)? {
        0 => None,
        bits => Some(hit_condition(bits)?),
    }
    .map(|condition| HitCondition {
        condition,
        chance: hit[12],
        value: hit[23] as i8,
    });
    let power = match hit[13] {
        0 | 2 => Power::Normal,
        1 => Power::Percent(half(hit, 14)?),
        3 => Power::Fixed(half(hit, 14)?),
        4 => Power::AdjustAfterContact(signed(hit, 14)?),
        other => bail!("enemy hit condition {other:#x} needs a decoder"),
    };
    let sound = half(hit, 16)?;
    Ok(columns! { ActionHit {
        bits flags => {
            prevents_defeat: 1, alternate_motion: 2, knock_down: 4, launch: 8,
            capture: 0x10, arte: 0x20, hits_down: 0x40, breaks_guard: 0x80,
            lift_guard: 0x100, finisher_grade: 0x200, hp_drain: 0x400, effect_on_guard: 0x800,
            unbreakable_guard: 0x1000, force_reaction: 0x2000, suppress_reaction: 0x4000,
            suppress_guard_sound: 0x8000,
        };
        bytes hit => {
            hitstun: 3, cooldown: 4, stun_chance: 5, stagger: 6, guard_pressure: 7,
            armor_damage: 20, recoil_delay: 21,
        };
    } with {
        kind, power, element, condition,
        recoil: RecoilRequest(recoil),
        recoil_direction: Default::default(),
        overlimit_pause: true,
        effect: (hit[22] != 0).then_some(u16::from(hit[22])),
        sound: (sound != 0).then_some(sound),
        bypass_guard: false,
    } })
}

/// Action contacts use signed duration and carry shape codes. Unison
/// openers and participants have their own admissions but share the same
/// geometry, attachments and bypass flag in the 32-byte physical record.
#[derive(Clone, Copy, PartialEq)]
pub enum ContactKind {
    Action,
    Opener,
    Participant,
}

impl HitRules<'_> {
    pub fn hit(self, row: &[u8]) -> Result<ActionHit> {
        ensure!(row.len() >= 21, "truncated hit selector");
        self.decode(row[18], damage_kind(row[17])?, row[20])
    }

    pub fn contact(self, row: &[u8; 32], kind: ContactKind) -> Result<MeleeContact> {
        use ContactKind::*;
        let count = usize::from(row[3]);
        let (duration, invalid, prepared) = match kind {
            Action => {
                let duration = u16::try_from(row[2] as i8).context("negative contact duration")?;
                requirements!("invalid melee contact" =>
                    (1..=4).contains(&count), half(row, 22)? == 0, row[19] <= 1
                );
                (duration, "non-finite contact dimension", None)
            }
            Opener => {
                let rules = self.rows.first().context("truncated Unison opening hit")?;
                requirements! {
                    "unsupported Unison opening contact" =>
                        (1..=4).contains(&count), row[16] == 0, row[19] <= 1;
                    "unsupported Unison opening hit" =>
                        row[18] == 0, row[17] == 0, word(rules, 8)? == 0;
                    "unsupported Unison opening hit flags" => half(rules, 0)? & !0x83ff == 0;
                    "unsupported opening power mode {}", rules[13] => rules[13] <= 2;
                    "unsupported Unison opening element {}", rules[2] => matches!(rules[2], 0 | 10);
                    "unsupported opening condition/effect" =>
                        rules[12] == 0, rules[22..28] == [0; 6];
                }
                (u16::from(row[2]), "non-finite Unison value", None)
            }
            Participant => {
                ensure!(
                    row[2] > 0
                        && (1..=4).contains(&count)
                        && (row[4] < 254 || count == 1)
                        && (row[4] >= 254 || row[4 + count..8].iter().all(|&value| value == 0))
                        && row[16] == 0
                        && row[17] <= 2
                        && row[19] <= 1
                        && half(row, 22)? == 0,
                    "unsupported combination contact {row:02x?}"
                );
                // Resolve the participant's resident spell damage before the shape.
                let rule = self
                    .rows
                    .get(usize::from(row[18]))
                    .context("combination contact selects a missing rule")?;
                let mut hit = crate::battle_projectiles::scene_hit(rule, row[20], false)?;
                hit.kind = damage_kind(row[17])?;
                (u16::from(row[2]), "non-finite combination value", Some(hit))
            }
        };
        let attachments = match row[4] {
            255 if kind != Opener => {
                ensure!(count == 1, "invalid center contact");
                ContactAttachments::BodyCenter {}
            }
            254 if kind != Opener => {
                ensure!(count == 1, "invalid joint contact");
                ContactAttachments::BodyBone(u16::from(row[5]))
            }
            _ => ContactAttachments::Groups(row[4..4 + count].to_vec()),
        };
        let dimension = |at| -> Result<f32> {
            let value = float(row, at)?;
            ensure!(value.is_finite(), invalid);
            Ok(value)
        };
        let shape = match row[16] {
            0 => HitShape::Box,
            1 => HitShape::Cylinder,
            2 => HitShape::GroundCircle,
            3 => HitShape::Ring {
                width: dimension(28)?,
            },
            4 => HitShape::Sphere,
            n => bail!("unknown contact shape {n}"),
        };
        let radius = dimension(8)?;
        let height = dimension(12)?;
        let mut hit = match prepared {
            Some(hit) => hit,
            None => self.hit(row)?,
        };
        // Openers always allow the guard sound, even with flag 0x8000.
        if kind == Opener {
            hit.suppress_guard_sound = false;
        }
        hit.bypass_guard = row[19] == 0;
        Ok(MeleeContact {
            duration: duration + 1,
            attachments,
            trail: None,
            shape,
            radius,
            height,
            hit,
        })
    }
}
