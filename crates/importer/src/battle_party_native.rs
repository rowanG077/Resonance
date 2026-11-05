//! Hit rules and contact records shared by Steam party and enemy actions.
use crate::le::{float, half, signed, word};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    battle_action::*,
    battle_martial::{PoseStart, PoseStep, animation_rate_tick, pose_tick},
    battle_normal::Event,
    battle_projectile::{DamageKind, HitShape},
};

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
pub enum PoseClock {
    Martial,
    Model,
    ParaBall,
    Combination,
}

impl MotionTrack {
    pub fn read(poses: &[u8], mut cursor: usize, clock: PoseClock) -> Result<Self> {
        let mut track = Self::default();
        let combination = clock == PoseClock::Combination;
        let owner = if combination {
            "combination"
        } else {
            "martial"
        };
        loop {
            let source = crate::le::chunk::<12>(poses, cursor);
            ensure!(
                !combination || source.is_some(),
                "unterminated combination poses"
            );
            let at = signed(poses, cursor)?;
            if at == -2 {
                return Ok(track);
            }
            let row = source.context("truncated martial pose")?;
            cursor += 12;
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
                let rate = float(row, 8)?;
                ensure!(
                    !combination || rate.is_finite(),
                    "non-finite combination value"
                );
                track.events.push((tick, Event::AnimationRate(rate)));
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
            let pose = action_pose(row)?;
            ensure!(
                !combination || pose.rate.is_finite(),
                "non-finite combination value"
            );
            let start = || u16::try_from(at).context("martial pose control is not prepared");
            if matches!(clock, PoseClock::Model | PoseClock::ParaBall) {
                // Para Ball's releases have fixed starts despite model playback.
                if clock == PoseClock::ParaBall {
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
    }
}

pub fn damage_kind(value: u8) -> Result<DamageKind> {
    Ok(match value {
        0 => DamageKind::Slash,
        1 => DamageKind::Thrust,
        2 => DamageKind::Magic,
        other => anyhow::bail!("enemy damage kind {other} needs a decoder"),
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
        let header = bytes.first_chunk::<16>().context("truncated Steam word")?;
        let fields: &[[u8; 4]; 4] = header.as_chunks::<4>().0.try_into()?;
        let [rules, contacts, poses, commands] = fields.map(|raw| u32::from_le_bytes(raw) as usize);
        let ordered =
            rules <= contacts && contacts <= poses && poses <= commands && commands <= bytes.len();
        if martial {
            ensure!(
                (16..=bytes.len()).contains(&rules) && (rules - 16).is_multiple_of(28),
                "invalid martial variants"
            );
            ensure!(
                ordered && (contacts - rules).is_multiple_of(28),
                "invalid martial sections"
            );
        } else {
            ensure!(
                rules == 16 + 4 * 28 && ordered,
                "invalid Steam participant table"
            );
            ensure!(
                (contacts - rules).is_multiple_of(28)
                    && (poses - contacts).is_multiple_of(32)
                    && (commands - poses).is_multiple_of(12),
                "misaligned participant sections"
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
        let hit = self.get(index).context("missing enemy hit rule")?;
        ensure!(
            hit[24..] == [0; 4],
            "special enemy hit rule {index}: {hit:02x?} needs a decoder"
        );
        decode_hit(&hit, kind, recoil)
    }
}

pub fn hit_condition(bits: u32) -> Result<Condition> {
    Ok(match bits {
        1 => Condition::PoisonMild,
        2 => Condition::PoisonSevere,
        8 => Condition::Paralysis,
        16 => Condition::Weak,
        32 => Condition::Petrified,
        128 => Condition::Curse,
        256 => Condition::ReduceItemEffect,
        512 => Condition::Heavy,
        0x20000 => Condition::AttackDown,
        0x40000 => Condition::DefenseDown,
        0x80000 => Condition::AccuracyDown,
        0x400000 => Condition::EvasionDown,
        other => anyhow::bail!("enemy hit condition {other:#x} needs a decoder"),
    })
}

/// The first 24 bytes are common to melee and spell hits. The caller
/// interprets the remaining effect-bank selector for its own package.
pub fn decode_hit(hit: &[u8], kind: DamageKind, recoil: u8) -> Result<ActionHit> {
    ensure!(hit.len() >= 24, "truncated hit rule");
    let flags = half(hit, 0)?;
    let element = match hit[2] {
        0 => HitElement::Inherited,
        10 => HitElement::Neutral,
        index @ 1..=8 => {
            HitElement::Element(resonance_content::menu_data::Element::ALL[usize::from(index - 1)])
        }
        other => anyhow::bail!("enemy hit element {other} needs a decoder"),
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
        other => anyhow::bail!("enemy hit condition {other:#x} needs a decoder"),
    };
    let sound = half(hit, 16)?;
    Ok(ActionHit {
        kind,
        effect: (hit[22] != 0).then_some(u16::from(hit[22])),
        effect_on_guard: flags & 0x800 != 0,
        suppress_guard_sound: flags & 0x8000 != 0,
        capture: flags & 0x10 != 0,
        sound: (sound != 0).then_some(sound),
        power,
        element,
        arte: flags & 0x20 != 0,
        prevents_defeat: flags & 1 != 0,
        finisher_grade: flags & 0x200 != 0,
        hp_drain: flags & 0x400 != 0,
        suppress_reaction: flags & 0x4000 != 0,
        force_reaction: flags & 0x2000 != 0,
        alternate_motion: flags & 2 != 0,
        knock_down: flags & 4 != 0,
        launch: flags & 8 != 0,
        hits_down: flags & 0x40 != 0,
        breaks_guard: flags & 0x80 != 0,
        unbreakable_guard: flags & 0x1000 != 0,
        lift_guard: flags & 0x100 != 0,
        guard_pressure: hit[7],
        bypass_guard: false,
        hitstun: hit[3],
        cooldown: hit[4],
        stun_chance: hit[5],
        stagger: hit[6],
        armor_damage: hit[20],
        recoil,
        recoil_delay: hit[21],
        condition,
    })
}

impl HitRules<'_> {
    pub fn hit(self, row: &[u8]) -> Result<ActionHit> {
        ensure!(row.len() >= 21, "truncated hit selector");
        self.decode(row[18], damage_kind(row[17])?, row[20])
    }

    pub fn contact(self, row: &[u8]) -> Result<MeleeContact> {
        let row = row.get(..32).context("truncated melee contact")?;
        let duration = u16::try_from(row[2] as i8).context("negative contact duration")?;
        let count = usize::from(row[3]);
        ensure!(
            (1..=4).contains(&count) && half(row, 22)? == 0 && row[19] <= 1,
            "invalid melee contact"
        );
        let attachments = match row[4] {
            255 => {
                ensure!(count == 1, "invalid center contact");
                ContactAttachments::BodyCenter {}
            }
            254 => {
                ensure!(count == 1, "invalid joint contact");
                ContactAttachments::BodyBone(u16::from(row[5]))
            }
            _ => ContactAttachments::Groups(row[4..4 + count].to_vec()),
        };
        let dimension = |at| -> Result<f32> {
            let value = float(row, at)?;
            ensure!(value.is_finite(), "non-finite contact dimension");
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
            n => anyhow::bail!("unknown contact shape {n}"),
        };
        Ok(MeleeContact {
            duration: duration + 1,
            attachments,
            shape,
            radius: dimension(8)?,
            height: dimension(12)?,
            hit: ActionHit {
                bypass_guard: row[19] == 0,
                ..self.hit(row)?
            },
        })
    }
}
