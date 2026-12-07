//! Decode Steam’s 512-byte actor records into editable battle profiles.
use crate::{battle_party_native::columns, prelude::*};
use resonance_content::{
    battle_conditions::{Condition, ConditionSet},
    battle_profile::{
        Casting, Expression, ExpressionTexture, FacialTexture, HeadAnchor, HostedBody, Profile,
        ProfileBody, ProfileTraits, RecurringEffect, Shadow, TargetAnchor, TargetOrigin,
        WeaponStyle,
    },
    battle_voice::Voices,
};

/// Steam's profile flags and hit selectors refer to the same status bits.
/// Two physical affliction selectors alias. Leave reserved gaps unassigned.
fn native_conditions() -> impl Iterator<Item = (u64, Condition)> {
    use Condition::*;
    const RUNS: &[(u32, &[Condition])] = &[
        (
            0,
            &[PoisonMild, PoisonSevere, Stun, Paralysis, Weak, Petrified],
        ),
        (7, &[Curse, ReduceItemEffect, Heavy]),
        (10, &[PhysicalAffliction, PhysicalAffliction]),
        (12, &[AttackUp, DefenseUp, AccuracyUp]),
        (15, &[MagicAttackUp, MagicDefenseUp]),
        (17, &[AttackDown, DefenseDown, AccuracyDown]),
        (20, &[MagicAttackDown, MagicDefenseDown, EvasionDown]),
        (23, &[PhysicalProtection, MagicalProtection, Revive]),
        (26, &[DefenseHalved, RegenerateHp, RegenerateTp]),
        (29, &[Acuity, Flare, Guard, Quartz]),
        (33, &[PhysicalBarrier, MagicalBarrier, HolySong]),
        (36, &[RecoveryDown, Enchanted]),
        (40, &[ShortStun, AilmentResistance]),
        (42, &[KillHpRecovery, KillTpRecovery]),
        (44, &[TpThird, TpHalf]),
        (47, &[CastingSpeed]),
        (56, &[MovementBoost]),
    ];
    RUNS.iter().flat_map(|&(first, conditions)| {
        (first..)
            .zip(conditions)
            .map(|(bit, &condition)| (1u64 << bit, condition))
    })
}

pub(crate) fn hit_condition(bits: u32) -> Result<Condition> {
    if matches!(
        bits,
        1 | 2 | 8 | 16 | 32 | 128 | 256 | 512 | 0x20000 | 0x40000 | 0x80000 | 0x400000
    ) && let Some((_, condition)) =
        native_conditions().find(|&(mask, _)| mask == u64::from(bits))
    {
        return Ok(condition);
    }
    bail!("enemy hit condition {bits:#x} needs a decoder")
}

fn conditions(mut flags: u64, immunity: bool) -> Result<ConditionSet> {
    let mut result = ConditionSet::EMPTY;
    for (mask, condition) in native_conditions() {
        if flags & mask != 0 {
            requirements!("{condition:?} is only supported as immunity" =>
                immunity || !matches!(condition, Condition::Stun | Condition::ShortStun)
            );
            result = result.union(condition.into());
            flags &= !mask;
        }
    }
    ensure!(flags == 0, "unsupported profile condition flags {flags:#x}");
    Ok(result)
}

pub fn traits(flags: u32, body: u16) -> ProfileTraits {
    columns! { ProfileTraits {
        bits flags => {
            flying: 1, hover_bobbing: 2, initial_weakness_known: 0x20, turning_disabled: 0x80,
            inactive_item_target: 0x100, knockdown_immune: 0x200, clear_pending_on_hit: 0x400,
            show_body_attachments: 0x1000, auto_guard_disabled: 0x4000,
            initial_resistance_known: 0x10000, retain_defeated_body: 0x40000,
            hit_shake_disabled: 0x80000, recover_in_air: 0x100000,
            wait_for_defeat_animation: 0x200000, launch_immune: 0x2000000,
            immune_to_unison: 0x4000000, body_motion_disabled: 0x8000000,
            push_immovable: 0x10000000, unrestricted_arena: 0x40000000,
            enemy_contact_recovery: 0x80000000,
        };
        bits body => {
            hosts_participants: 1, passes_allied_obstacles: 1, suppress_victory_motion: 4,
            passable_for_allies: 0x20, suppress_hurt_motion: 0x20,
            push_obstacle_disabled: 0x100, item_target_excluded: 0x200,
            secondary_body_entry: 0x400, fixed_height: 0x4000,
        };
    } with {
        one_damage_per_hit: Some(flags & 4 != 0),
        blend_from_current_pose: false,
    } }
}

fn category<T: Copy>(items: &[T], index: usize, label: &str) -> Result<T> {
    items
        .get(index)
        .copied()
        .with_context(|| format!("unknown enemy {label} {index}"))
}

pub(crate) fn read_profile(
    data: &[u8],
    nodes: Option<&[String]>,
    voices: Option<Voices>,
) -> Result<Profile> {
    use resonance_content::battle_profile::{RecoilWeight::*, Size, Species::*};
    let b = data
        .first_chunk::<512>()
        .context("truncated Steam actor profile")?;
    let values = le::Floats(b, "native actor profile");
    let mask = |offset: usize| u64::from_le_bytes(b[offset..offset + 8].try_into().unwrap());
    let party = nodes.is_none();
    let nodes = nodes.unwrap_or(&[]);
    let node = |index: u8| {
        nodes
            .get(usize::from(index))
            .or_else(|| nodes.first())
            .cloned()
            .context("enemy profile has no body joints")
    };
    // Party profiles use named joints from the shared party skeleton.
    let anchors = party.then(|| {
        crate::world_gpl::animation_target_bindings(vec![
            (0, "Bone_atama".into()),
            (1, "Bone_sebone01".into()),
        ])
    });
    let head = HeadAnchor {
        bone: match &anchors {
            Some(pair) => pair[0].1.clone(),
            None => node(b[0x9f])?,
        },
        offset: values.vector(0x6c)?,
    };
    ensure!(!party || b[0x51] == 0, "unsupported party target anchor");
    let target = if b[0x51] == 0 {
        TargetAnchor::Reference(TargetOrigin::Center)
    } else {
        let joint = HeadAnchor {
            bone: node(b[0x51])?,
            offset: values.vector(0x78)?,
        };
        if joint == head {
            TargetAnchor::Reference(TargetOrigin::Head)
        } else {
            TargetAnchor::Joint(joint)
        }
    };
    // Unlike the two anchors, this index must exist: its burst is attached to
    // the selected rig joint at runtime.
    let overlimit_bone = match anchors {
        Some(pair) => pair[1].1.clone(),
        None => {
            lookup!(nodes[usize::from(b[0xb0])] => "enemy Over Limit joint is missing")?.clone()
        }
    };
    native! { le b;
        channels: u8 @ 0xd2 => channels <= 4, "too many enemy expression channels";
        check b[0x1f0] <= 8, "too many enemy weapon slots";
        check b[0xef] == 0 || b[0xee] != 0, "invalid movement effect interval";
        flags: u32 @ 0x5c;
        body: u16 @ 0xb8;
    }
    // Steam sets bit 6 on every enemy. No known attack applies this ailment.
    let immunities = mask(0x18) & if party { u64::MAX } else { !0x40 };
    let expressions = map_rows(0..usize::from(channels), |index| Expression {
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
    });
    let color: [u8; 4] = b[0x114..0x118].try_into()?;
    let shadow = (color[3] != 0 && (party || flags & 8 == 0))
        .then(|| values.get(0x88).map(|scale| Shadow { scale, color }))
        .transpose()?;
    let rate = values.get(0xa0)?;
    let scaled_frame = |at: usize| -> Result<f32> {
        native!(frame = f32::from(b[at]) * rate =>
            frame.is_finite(), "native casting frame overflows at {at:#x}");
        Ok(frame)
    };
    let effect = |interval, program: u8| RecurringEffect {
        interval,
        program: program.into(),
    };
    let recurring = |at: usize| effect(b[at].into(), b[at + 1]);
    let profile = Profile {
        body: columns! { ProfileBody {
            bytes b => {
                turn_ticks: 0x2c, stun_resistance: 0x2d, stagger_threshold: 0x2e,
                guard_reduction: 0x2f, stagger_ticks: 0x55, idle_ticks: 0x94,
                idle_variation: 0x95, initial_motion: 0x97, body_alpha: 0x9b,
                death_motion: 0x9c, overlimit_gain: 0xb1, initial_motion_override: 0xc5, armor: 0x127,
            };
        } with {
            marker_radii: Default::default(),
            sole_points: Default::default(),
            walk_speed: values.get(0x20)?,
            run_speed: values.get(0x24)?,
            expressions,
            weapon_styles: std::array::from_fn(|slot| {
                let flags = b[0x130 + slot * 24];
                WeaponStyle {
                    before_body: flags & 1 != 0,
                    toon: flags & 2 != 0,
                    additive: flags & 0x10 != 0,
                }
            }),
            initial_conditions: conditions(mask(0x10), false)?,
            intrinsic_conditions: conditions(mask(0x38), false)?,
            immunities: conditions(immunities, true)?,
            recoil_weight: category(
                &[Normal, Light, Heavy, Grounded],
                usize::from(b[0x28]),
                "recoil weight",
            )?,
            species: category(
                &[
                    Unknown, Plant, Undead, Beast, Magical, Machine, Human, Bird, Insect, Aquatic,
                    Immaterial, Dragon, Angel,
                ],
                usize::from(half(b, 0x2a)?),
                "species",
            )?,
            guard_pressure_limit: signed(b, 0x58)?.max(0) as u32,
            traits: traits(flags, body),
            hosted_body: (body & 0x20 != 0).then_some(HostedBody {
                release_on_hurt: body & 0x40 != 0,
                release_below_half_health: body & 0x2000 != 0,
                release_on_defeat: body & 0x1000 != 0,
                launch_on_release: body & 0x80 != 0,
            }),
            center_offset: values.vector(0x60)?,
            target_anchor: target,
            head_anchor: head,
            model_scale: values.get(0x84)?,
            shadow,
            effect_scale: values.get(0x8c)?,
            passive_effects: std::iter::once(effect(half(b, 0xc2)?, b[0xc4]))
                .chain((0..6).map(|i| effect(b[0xc6 + i].into(), b[0xcc + i])))
                .filter(|e| e.interval != 0)
                .collect(),
            idle_effect: (b[0xec] != 0).then(|| recurring(0xec)),
            movement_effect: (b[0xef] != 0).then(|| recurring(0xee)),
            size: category(
                &[Size::Small, Size::Medium, Size::Large, Size::Huge],
                usize::from(b[0xeb]),
                "size",
            )?,
            aerial_guard_motion: None,
            overlimit_bone,
            overlimit_scale: values.get(0xb4)?,
            initial_overlimit: signed(b, 0xb2)?,
            ground_offset: values.get(0x90)?,
            casting: Casting {
                base_ticks: signed(b, 0x56)?,
                chant_once: b[0x30] & 4 != 0,
                chant_loop_start: scaled_frame(0x9d)?.abs(),
                recovery_motion: (b[0xa6] != 0).then_some(b[0xa6]),
                opening: resonance_content::battle_action::ActionPose {
                    repeat: b[0x30] & 1 != 0,
                    ..Casting::default().opening
                },
                release: resonance_content::battle_action::ActionPose {
                    start: scaled_frame(0xa4)?,
                    rate,
                    blend: b[0xa5],
                    repeat: b[0x30] & 2 != 0,
                    ..Casting::default().release
                },
                release_loop_start: scaled_frame(0xa8)?,
            },
        } },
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
        let decode = |row: &[u8]| read_profile(row, Some(&["root".to_owned()]), None);
        for rate in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            native_row!(mut source; 0xa0 => rate);
            assert!(decode(&source).is_err());
        }
        native_row!(mut source; 0xa0 => f32::MAX);
        for offset in [0x9d, 0xa4, 0xa8] {
            source[offset] = 2;
            assert!(decode(&source).is_err(), "frame {offset:#x}");
            source[offset] = 0;
        }
        native_row!(mut source; 0xa0 => -0.5f32, 0x9d => 2u8, 0xa4 => 4u8, 0xa8 => 6u8);
        let prepared = decode(&source)?;
        assert_eq!(prepared.casting.chant_loop_start, 1.);
        assert_eq!(prepared.casting.release.start, -2.);
        assert_eq!(prepared.casting.release_loop_start, -3.);
        Ok(())
    }
}
