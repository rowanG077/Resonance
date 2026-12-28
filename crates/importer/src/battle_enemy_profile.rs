//! Decode Steam’s 512-byte actor records into editable battle profiles.
use anyhow::{Context, Result, ensure};
use resonance_content::{
    battle_conditions::{Condition, ConditionSet},
    battle_profile::{
        Casting, Expression, ExpressionTexture, FacialTexture, HeadAnchor, HostedBody, Profile,
        ProfileBody, ProfileTraits, RecurringEffect, Shadow, TargetAnchor, TargetOrigin,
        WeaponStyle,
    },
    battle_voice::{Sound, Voices},
};

fn float(b: &[u8], at: usize) -> Result<f32> {
    let value = f32::from_le_bytes(b[at..at + 4].try_into()?);
    ensure!(
        value.is_finite(),
        "non-finite native actor profile at {at:#x}"
    );
    Ok(value)
}
fn vector(b: &[u8], at: usize) -> Result<[f32; 3]> {
    Ok([float(b, at)?, float(b, at + 4)?, float(b, at + 8)?])
}

fn conditions(mut flags: u64, immunity: bool) -> Result<ConditionSet> {
    use Condition::*;
    let mut result = ConditionSet::EMPTY;
    for (mask, condition) in [
        (1, PoisonMild),
        (1 << 1, PoisonSevere),
        (1 << 2, Stun),
        (1 << 3, Paralysis),
        (1 << 4, Weak),
        (1 << 5, Petrified),
        (1 << 7, Curse),
        (1 << 8, ReduceItemEffect),
        (1 << 9, Heavy),
        ((1 << 10) | (1 << 11), PhysicalAffliction),
        (1 << 12, AttackUp),
        (1 << 13, DefenseUp),
        (1 << 14, AccuracyUp),
        (1 << 15, MagicAttackUp),
        (1 << 16, MagicDefenseUp),
        (1 << 17, AttackDown),
        (1 << 18, DefenseDown),
        (1 << 19, AccuracyDown),
        (1 << 20, MagicAttackDown),
        (1 << 21, MagicDefenseDown),
        (1 << 22, EvasionDown),
        (1 << 23, PhysicalProtection),
        (1 << 24, MagicalProtection),
        (1 << 25, Revive),
        (1 << 26, DefenseHalved),
        (1 << 27, RegenerateHp),
        (1 << 28, RegenerateTp),
        (1 << 29, Acuity),
        (1 << 30, Flare),
        (1 << 31, Guard),
        (1 << 32, Quartz),
        (1 << 33, PhysicalBarrier),
        (1 << 34, MagicalBarrier),
        (1 << 35, HolySong),
        (1 << 36, RecoveryDown),
        (1 << 37, Enchanted),
        (1 << 40, ShortStun),
        (1 << 41, AilmentResistance),
        (1 << 42, KillHpRecovery),
        (1 << 43, KillTpRecovery),
        (1 << 44, TpThird),
        (1 << 45, TpHalf),
        (1 << 47, CastingSpeed),
        (1 << 56, MovementBoost),
    ] {
        if flags & mask == 0 {
            continue;
        }
        ensure!(
            immunity || !matches!(condition, Stun | ShortStun),
            "{condition:?} is only supported as immunity"
        );
        result = result.union(condition.into());
        flags &= !mask;
    }
    ensure!(flags == 0, "unsupported profile condition flags {flags:#x}");
    Ok(result)
}

pub fn traits(flags: u32, body: u16) -> ProfileTraits {
    ProfileTraits {
        one_damage_per_hit: Some(flags & 4 != 0),
        initial_weakness_known: flags & 0x20 != 0,
        initial_resistance_known: flags & 0x10000 != 0,
        hosts_participants: body & 1 != 0,
        flying: flags & 0x1 != 0,
        hover_bobbing: flags & 0x2 != 0,
        turning_disabled: flags & 0x80 != 0,
        inactive_item_target: flags & 0x100 != 0,
        knockdown_immune: flags & 0x200 != 0,
        clear_pending_on_hit: flags & 0x400 != 0,
        show_body_attachments: flags & 0x1000 != 0,
        auto_guard_disabled: flags & 0x4000 != 0,
        retain_defeated_body: flags & 0x40000 != 0,
        wait_for_defeat_animation: flags & 0x200000 != 0,
        hit_shake_disabled: flags & 0x80000 != 0,
        recover_in_air: flags & 0x100000 != 0,
        launch_immune: flags & 0x2000000 != 0,
        immune_to_unison: flags & 0x4000000 != 0,
        body_motion_disabled: flags & 0x8000000 != 0,
        blend_from_current_pose: false,
        push_immovable: flags & 0x10000000 != 0,
        unrestricted_arena: flags & 0x40000000 != 0,
        enemy_contact_recovery: flags & 0x80000000 != 0,
        passes_allied_obstacles: body & 1 != 0,
        passable_for_allies: body & 0x20 != 0,
        suppress_hurt_motion: body & 0x20 != 0,
        suppress_victory_motion: body & 4 != 0,
        push_obstacle_disabled: body & 0x100 != 0,
        item_target_excluded: body & 0x200 != 0,
        secondary_body_entry: body & 0x400 != 0,
        fixed_height: body & 0x4000 != 0,
    }
}

pub fn voices_from_lines(lines: &[Sound]) -> Voices {
    let line = |index: usize| lines.get(index).copied();
    Voices {
        hurt: [line(3), line(4)],
        defeat: line(6),
        critical: line(8),
        guard: line(9),
        ally_defeated: [line(10), line(11)],
        unison_start: line(12),
        technique_command: line(13),
        item_use: line(14),
        acquisition: line(15),
        entry: [line(16), line(17), line(18)],
        major_enemy: line(19),
        outnumbered: line(20),
        weaker_enemies: line(21),
        stronger_enemies: line(22),
        repeated_encounter: line(23),
        victory: (28..38)
            .step_by(2)
            .filter_map(|i| line(i).zip(line(i + 1)).map(|(a, b)| [a, b]))
            .collect(),
        arte_guard_break: line(39),
        fifth_hit: line(40),
        attack_nullified: line(46),
        weakness_exploited: line(47),
        interrupted_cast: line(49),
        enemy_defeated: line(50),
        escape_request: line(51),
        escape_success: line(52),
        escape_cancel: line(53),
        taunt: line(56),
        contact_recovery: line(57),
        ..Voices::default()
    }
}

fn category<T: Copy>(items: &[T], index: usize, label: &str) -> Result<T> {
    items
        .get(index)
        .copied()
        .with_context(|| format!("unknown enemy {label} {index}"))
}

/// Party profiles use named joints from the shared party skeleton.
pub fn party_profile_with_voices(data: &[u8], voices: Option<Voices>) -> Result<Profile> {
    let mut profile = read_profile(data, None, voices)?;
    let anchors = crate::world_gpl::animation_target_bindings(vec![
        (0, profile.body.head_anchor.bone.clone()),
        (1, profile.body.overlimit_bone.clone()),
    ]);
    profile.head_anchor.bone = anchors[0].1.clone();
    profile.overlimit_bone = anchors[1].1.clone();
    Ok(profile)
}

pub fn enemy_profile_with_voices(
    data: &[u8],
    nodes: &[String],
    voices: Option<Voices>,
) -> Result<Profile> {
    read_profile(data, Some(nodes), voices)
}

fn read_profile(data: &[u8], nodes: Option<&[String]>, voices: Option<Voices>) -> Result<Profile> {
    use resonance_content::battle_profile::{RecoilWeight, Size, Species::*};
    let b = data
        .first_chunk::<512>()
        .context("truncated Steam actor profile")?;
    let half = |at: usize| u16::from_le_bytes([b[at], b[at + 1]]);
    let signed = |at| half(at) as i16;
    let party = nodes.is_none();
    let nodes = nodes.unwrap_or(&[]);
    let node = |index: u8| {
        nodes
            .get(usize::from(index))
            .or_else(|| nodes.first())
            .cloned()
            .context("enemy profile has no body joints")
    };
    let head = HeadAnchor {
        bone: if party {
            "Bone_atama".into()
        } else {
            node(b[0x9f])?
        },
        offset: vector(b, 0x6c)?,
    };
    ensure!(!party || b[0x51] == 0, "unsupported party target anchor");
    let target = if b[0x51] == 0 {
        TargetAnchor::Reference(TargetOrigin::Center)
    } else {
        let joint = HeadAnchor {
            bone: node(b[0x51])?,
            offset: vector(b, 0x78)?,
        };
        if joint == head {
            TargetAnchor::Reference(TargetOrigin::Head)
        } else {
            TargetAnchor::Joint(joint)
        }
    };
    // Unlike the two anchors, this index must exist: its burst is attached to
    // the selected rig joint at runtime.
    let overlimit_bone = if party {
        "Bone_sebone01".into()
    } else {
        nodes
            .get(usize::from(b[0xb0]))
            .context("enemy Over Limit joint is missing")?
            .clone()
    };
    let channels = usize::from(b[0xd2]);
    ensure!(channels <= 4, "too many enemy expression channels");
    ensure!(b[0x1f0] <= 8, "too many enemy weapon slots");
    ensure!(
        b[0xef] == 0 || b[0xee] != 0,
        "invalid movement effect interval"
    );
    let flags = u32::from_le_bytes(b[0x5c..0x60].try_into()?);
    // Steam sets bit 6 on every enemy. No known attack applies this ailment.
    let mut immunities = u64::from_le_bytes(b[0x18..0x20].try_into()?);
    if !party {
        immunities &= !0x40;
    }
    let expressions = (0..channels)
        .map(|index| Expression {
            texture: match (party, index) {
                (true, 0) => ExpressionTexture::Role(FacialTexture::Eyes),
                (true, 1) => ExpressionTexture::Role(FacialTexture::Mouth),
                _ => ExpressionTexture::Slot(usize::from(b[0xd7 + index])),
            },
            frames: b[0xd3 + index],
            idle: b[0xdb + index],
            active: b[0xdf + index],
            rescue: b[0xe3 + index],
            blink: (index == 0 && flags & 0x8000 != 0).then_some([1, 2]),
            blink_exclude: vec![2, 3, 10],
        })
        .collect();
    let body = half(0xb8);
    let color: [u8; 4] = b[0x114..0x118].try_into()?;
    let shadow = (color[3] != 0 && (party || flags & 8 == 0))
        .then(|| float(b, 0x88).map(|scale| Shadow { scale, color }))
        .transpose()?;
    let rate = float(b, 0xa0)?;
    let scaled_frame = |at: usize| -> Result<f32> {
        let frame = f32::from(b[at]) * rate;
        ensure!(
            frame.is_finite(),
            "native casting frame overflows at {at:#x}"
        );
        Ok(frame)
    };
    let profile = Profile {
        body: ProfileBody {
            marker_radii: Default::default(),
            sole_points: Default::default(),
            walk_speed: float(b, 0x20)?,
            run_speed: float(b, 0x24)?,
            turn_ticks: b[0x2c],
            idle_ticks: b[0x94],
            idle_variation: b[0x95],
            initial_motion: b[0x97],
            initial_motion_override: b[0xc5],
            body_alpha: b[0x9b],
            expressions,
            weapon_styles: std::array::from_fn(|slot| {
                let flags = b[0x130 + slot * 24];
                WeaponStyle {
                    before_body: flags & 1 != 0,
                    toon: flags & 2 != 0,
                    additive: flags & 0x10 != 0,
                }
            }),
            initial_conditions: conditions(u64::from_le_bytes(b[0x10..0x18].try_into()?), false)?,
            intrinsic_conditions: conditions(u64::from_le_bytes(b[0x38..0x40].try_into()?), false)?,
            immunities: conditions(immunities, true)?,
            recoil_weight: category(
                &[
                    RecoilWeight::Normal,
                    RecoilWeight::Light,
                    RecoilWeight::Heavy,
                    RecoilWeight::Grounded,
                ],
                usize::from(b[0x28]),
                "recoil weight",
            )?,
            species: category(
                &[
                    Unknown, Plant, Undead, Beast, Magical, Machine, Human, Bird, Insect, Aquatic,
                    Immaterial, Dragon, Angel,
                ],
                usize::from(half(0x2a)),
                "species",
            )?,
            stun_resistance: b[0x2d],
            stagger_threshold: b[0x2e],
            guard_reduction: b[0x2f],
            stagger_ticks: b[0x55],
            guard_pressure_limit: signed(0x58).max(0) as u32,
            traits: traits(flags, body),
            hosted_body: (body & 0x20 != 0).then_some(HostedBody {
                release_on_hurt: body & 0x40 != 0,
                release_below_half_health: body & 0x2000 != 0,
                release_on_defeat: body & 0x1000 != 0,
                launch_on_release: body & 0x80 != 0,
            }),
            armor: b[0x127],
            center_offset: vector(b, 0x60)?,
            target_anchor: target,
            head_anchor: head,
            model_scale: float(b, 0x84)?,
            shadow,
            effect_scale: float(b, 0x8c)?,
            passive_effects: std::iter::once((half(0xc2), b[0xc4]))
                .chain((0..6).map(|slot| (u16::from(b[0xc6 + slot]), b[0xcc + slot])))
                .filter(|(interval, _)| *interval != 0)
                .map(|(interval, program)| RecurringEffect {
                    program: u16::from(program),
                    interval,
                })
                .collect(),
            idle_effect: (b[0xec] != 0).then_some(RecurringEffect {
                program: u16::from(b[0xed]),
                interval: u16::from(b[0xec]),
            }),
            movement_effect: (b[0xef] != 0).then_some(RecurringEffect {
                program: u16::from(b[0xef]),
                interval: u16::from(b[0xee]),
            }),
            size: category(
                &[Size::Small, Size::Medium, Size::Large, Size::Huge],
                usize::from(b[0xeb]),
                "size",
            )?,
            aerial_guard_motion: None,
            death_motion: b[0x9c],
            overlimit_bone,
            overlimit_scale: float(b, 0xb4)?,
            overlimit_gain: b[0xb1],
            initial_overlimit: signed(0xb2),
            ground_offset: float(b, 0x90)?,
            casting: Casting {
                base_ticks: signed(0x56),
                chant_once: b[0x30] & 4 != 0,
                chant_loop_start: scaled_frame(0x9d)?.abs(),
                recovery_motion: (b[0xa6] != 0).then_some(b[0xa6]),
                opening_clip: 13,
                opening_start: 0.,
                opening_end: None,
                opening_rate: 0.5,
                opening_blend: 4,
                opening_repeat: b[0x30] & 1 != 0,
                release_clip: 12,
                release_start: scaled_frame(0xa4)?,
                release_end: None,
                release_rate: rate,
                release_blend: b[0xa5],
                release_repeat: b[0x30] & 2 != 0,
                release_loop_start: scaled_frame(0xa8)?,
            },
        },
        voices,
    };
    profile.blinks()?;
    Ok(profile)
}

#[cfg(test)]
mod information_tests {
    use super::*;

    #[test]
    fn authored_traits_survive_named_profile_round_trip() {
        let known = traits(0x10024, 0);
        let value = serde_json::to_value(known).unwrap();
        assert_eq!(value["initial_weakness_known"], true);
        assert_eq!(value["initial_resistance_known"], true);
        let decoded: ProfileTraits = serde_json::from_value(value).unwrap();
        assert!(decoded.initial_weakness_known && decoded.initial_resistance_known);
        assert_eq!(decoded.one_damage_per_hit, Some(true));
        assert_eq!(traits(0, 0).one_damage_per_hit, Some(false));
        let empty: ProfileTraits = serde_json::from_str("{}").unwrap();
        assert!(!empty.initial_weakness_known && !empty.initial_resistance_known);
        assert_eq!(empty.one_damage_per_hit, None);
    }

    #[test]
    fn native_profile_rejects_nonfinite_rates_and_casting_frame_overflow() -> Result<()> {
        let mut source = [0; 512];
        let nodes = ["root".to_owned()];
        for rate in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            source[0xa0..0xa4].copy_from_slice(&rate.to_le_bytes());
            assert!(enemy_profile_with_voices(&source, &nodes, None).is_err());
        }
        source[0xa0..0xa4].copy_from_slice(&f32::MAX.to_le_bytes());
        for offset in [0x9d, 0xa4, 0xa8] {
            source[offset] = 2;
            assert!(
                enemy_profile_with_voices(&source, &nodes, None).is_err(),
                "frame {offset:#x}"
            );
            source[offset] = 0;
        }
        source[0xa0..0xa4].copy_from_slice(&(-0.5_f32).to_le_bytes());
        source[0x9d] = 2;
        source[0xa4] = 4;
        source[0xa8] = 6;
        let prepared = enemy_profile_with_voices(&source, &nodes, None)?;
        assert_eq!(prepared.casting.chant_loop_start, 1.);
        assert_eq!(prepared.casting.release_start, -2.);
        assert_eq!(prepared.casting.release_loop_start, -3.);
        Ok(())
    }
}
