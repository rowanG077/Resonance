//! Hit rules and contact records shared by Steam party and enemy actions.
use crate::le::{float, half, signed, word};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    battle_action::*,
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

pub fn damage_kind(value: u8) -> Result<DamageKind> {
    Ok(match value {
        0 => DamageKind::Slash,
        1 => DamageKind::Thrust,
        2 => DamageKind::Magic,
        other => anyhow::bail!("enemy damage kind {other} needs a decoder"),
    })
}

pub fn hit_rule(source: &[u8], index: u8, kind: DamageKind, recoil: u8) -> Result<ActionHit> {
    let at = usize::from(index) * 28;
    let hit = source.get(at..at + 28).context("missing enemy hit rule")?;
    ensure!(
        hit[24..].iter().all(|&byte| byte == 0),
        "special enemy hit rule {index}: {hit:02x?} needs a decoder"
    );
    decode_hit(hit, kind, recoil)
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

pub fn hit(rules: &[u8], row: &[u8]) -> Result<ActionHit> {
    ensure!(row.len() >= 21, "truncated hit selector");
    hit_rule(rules, row[18], damage_kind(row[17])?, row[20])
}

pub fn contact(rules: &[u8], row: &[u8]) -> Result<MeleeContact> {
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
            ..hit(rules, row)?
        },
    })
}
