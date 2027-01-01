//! Bind native persistent ailments and queued buffs to live battle condition layers.
use crate::prelude::*;
use resonance_battle::conditions::{
    Condition::*, ConditionSet, Conditions, GearRegeneration, Layers,
};
use resonance_battle::{Ex, ExSet};
use resonance_content::battle_conditions::MAGIC_ATTACK_UP_PERCENT;
use resonance_content::battle_profile::ProfileBody;
use resonance_content::menu_data::{EquipmentProperties, TpDiscount};
use resonance_events::party::{Ailments, Poison, StatBuff};

/// One catalogue projection, shared by combat conditions, movement, damage and rewards.
#[derive(Default)]
pub(super) struct GearEffects {
    layers: Layers,
    regeneration: GearRegeneration,
    pub movement_bonus: i32,
    pub free_arte_chance: u8,
    pub combo_damage: Vec<resonance_content::menu_data::ComboDamage>,
    pub damage: resonance_battle::DamageTraits,
    pub experience_percent: u8,
    pub gald_one_and_a_half: bool,
    pub gald_double: bool,
}

impl GearEffects {
    #[cfg(test)]
    pub fn from_properties(properties: &EquipmentProperties) -> Self {
        let mut gear = Self::default();
        gear.contribute(properties);
        gear
    }

    pub fn equipped(menus: &MenuData, member: &Member) -> Result<Self> {
        let mut gear = Self::default();
        for key in member.equipment.iter().flatten() {
            let item = menus
                .items
                .get(key)
                .with_context(|| format!("missing equipped item {key}"))?;
            (!item.properties.unsupported_modifier)
                .require_with(|| format!("equipment item {key} has unavailable modifier"))?;
            gear.contribute(&item.properties);
        }
        Ok(gear)
    }

    fn contribute(&mut self, properties: &EquipmentProperties) {
        let layers = &mut self.layers;
        layers.immunity.insert(properties.immunities);
        layers.equipment_overlay.insert(properties.ailments);
        let intrinsic = &mut layers.intrinsic;
        intrinsic.insert(properties.intrinsic);
        if properties.hp_regeneration != 0 {
            intrinsic.insert(RegenerateHp);
        }
        if properties.tp_regeneration != 0 {
            intrinsic.insert(RegenerateTp);
        }
        match properties.tp_discount {
            TpDiscount::None => (),
            TpDiscount::Third => intrinsic.insert(TpThird),
            TpDiscount::Half => intrinsic.insert(TpHalf),
        }
        let regen = &mut self.regeneration;
        regen.hp_percent = regen.hp_percent.saturating_add(properties.hp_regeneration);
        regen.tp_percent = regen.tp_percent.saturating_add(properties.tp_regeneration);
        self.movement_bonus += i32::from(properties.movement_bonus);
        self.free_arte_chance = self.free_arte_chance.max(properties.free_arte_chance);
        if properties.combo_damage.limit > 0 {
            self.combo_damage.push(properties.combo_damage);
        }
        self.experience_percent = self.experience_percent.max(properties.experience_percent);
        // Duplicate damage-boosting rings do not stack.
        self.damage.physical_damage_boost |= properties.physical_damage_boost;
        self.damage.physical_damage_reduction |= properties.physical_damage_reduction;
        self.damage.magic_damage_boost |= properties.magic_damage_boost;
        self.gald_one_and_a_half |= properties.gald_one_and_a_half;
        self.gald_double |= properties.gald_double;
    }

    pub fn refresh(&self, mut conditions: Conditions) -> Conditions {
        conditions.reload_gear_regeneration(self.regeneration);
        conditions.reload_layers(
            Layers {
                base: conditions.base(),
                equipment_overlay: self.layers.equipment_overlay.without(self.layers.immunity),
                ..self.layers
            },
            ExSet::default(),
        );
        conditions
    }
}

/// Apply persistent ailments and queued buffs when entering battle or completing a meal.
pub(super) fn prepare_reload(
    mut conditions: Conditions,
    ailments: Ailments,
    buffs: &BTreeSet<StatBuff>,
    gear: &GearEffects,
    ex: ExSet,
) -> Conditions {
    const BUFF_STRENGTH: i16 = 10;
    const BUFF_TICKS: u32 = 900;
    let base = [
        (ailments.poison.has_mild(), PoisonMild),
        (ailments.poison.has_severe(), PoisonSevere),
        (ailments.paralysis, Paralysis),
        (ailments.petrified, Petrified),
        (ailments.curse, Curse),
    ]
    .into_iter()
    .filter_map(|(enabled, condition)| enabled.then_some(condition))
    .collect();
    conditions.reload_layers(
        Layers {
            base,
            immunity: ConditionSet::EMPTY,
            ..conditions.layers()
        },
        ex,
    );
    for buff in buffs {
        let condition = match buff {
            StatBuff::AttackUp => AttackUp,
            StatBuff::DefenseUp => DefenseUp,
            StatBuff::MagicAttackUp => MagicAttackUp,
            StatBuff::MagicDefenseUp => continue,
            StatBuff::AccuracyUp => AccuracyUp,
            StatBuff::AttackDown => AttackDown,
            StatBuff::DefenseDown => DefenseDown,
            StatBuff::AccuracyDown => AccuracyDown,
            StatBuff::MagicAttackDown => MagicAttackDown,
        };
        // A meal grants Steam's fixed magic multiplier even with Strength Boost.
        let (strength, boost) = if condition == MagicAttackUp {
            (i16::from(MAGIC_ATTACK_UP_PERCENT), false)
        } else {
            (BUFF_STRENGTH, ex.has(Ex::Boost))
        };
        conditions.apply_stat_condition(condition, strength, BUFF_TICKS, boost, ex);
    }
    gear.refresh(conditions)
}

pub(super) fn apply_profile(
    profile: &ProfileBody,
    actor: &mut resonance_battle::Actor,
) -> Result<()> {
    // Petrification is an actor ailment, not a static profile trait.
    (!profile
        .initial_conditions
        .union(profile.intrinsic_conditions)
        .contains(Petrified))
    .require("battle profile petrification is not prepared")?;
    actor.conditions.initialize_profile(
        profile.initial_conditions,
        profile.intrinsic_conditions,
        profile.immunities,
        actor.equipment.ex,
    );
    Ok(())
}

pub(super) fn export_ailments(base: ConditionSet) -> Ailments {
    Ailments {
        poison: match (base.contains(PoisonMild), base.contains(PoisonSevere)) {
            (true, true) => Poison::Both,
            (true, false) => Poison::Mild,
            (false, true) => Poison::Severe,
            (false, false) => Poison::None,
        },
        paralysis: base.contains(Paralysis),
        petrified: base.contains(Petrified),
        curse: base.contains(Curse),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use resonance_battle::conditions::{PHYSICAL_AILMENTS, POISON};

    fn persisted(poison: Poison) -> Ailments {
        Ailments {
            poison,
            paralysis: true,
            petrified: true,
            curse: true,
        }
    }

    fn reload(ailments: Ailments, properties: EquipmentProperties) -> Conditions {
        prepare_reload(
            Conditions::default(),
            ailments,
            &BTreeSet::new(),
            &GearEffects::from_properties(&properties),
            ExSet::default(),
        )
    }

    #[test]
    fn queued_buffs_apply_named_signed_effects_without_becoming_persistent_ailments() {
        let requests = [
            (StatBuff::AttackUp, AttackUp, 10),
            (StatBuff::DefenseUp, DefenseUp, 10),
            (StatBuff::MagicAttackUp, MagicAttackUp, 20),
            (StatBuff::AccuracyUp, AccuracyUp, 10),
            (StatBuff::AttackDown, AttackDown, -10),
            (StatBuff::DefenseDown, DefenseDown, -10),
            (StatBuff::AccuracyDown, AccuracyDown, -10),
            (StatBuff::MagicAttackDown, MagicAttackDown, -10),
        ];
        let apply = |queued: &BTreeSet<StatBuff>| {
            prepare_reload(
                Conditions::default(),
                Ailments::default(),
                queued,
                &GearEffects::default(),
                ExSet::default(),
            )
        };
        for (request, condition, magnitude) in requests {
            let queued = [request].into();
            let live = apply(&queued);
            observe!(format_args!("{request:?}");
                live.base() => condition.into(); live.remaining(condition) => Some(900);
                live.magnitude(condition) => magnitude; queued => [request].into();
                export_ailments(live.base()) => Ailments::default();
            );
        }
        let queued = requests
            .into_iter()
            .map(|(request, _, _)| request)
            .chain([StatBuff::MagicDefenseUp])
            .collect();
        let live = apply(&queued);
        assert_eq!(
            live.base(),
            ConditionSet::of(&[MagicAttackUp, MagicAttackDown, AccuracyUp, AccuracyDown])
        );
        assert!(queued.contains(&StatBuff::MagicDefenseUp));
    }

    resonance_content::scenarios! {
        persistent_ailments_roundtrip_without_transient_or_equipment_effects(
            @owned ailments = persisted(poison); (poison, expected) in [
                (Poison::None, ConditionSet::EMPTY), (Poison::Mild, PoisonMild.into()),
                (Poison::Severe, PoisonSevere.into()), (Poison::Both, POISON),
            ]
        ) {
            {
                let live = reload(ailments, EquipmentProperties {
                    ailments: Heavy.into(), tp_discount: TpDiscount::Half, ..Default::default()
                });
                let ticking = live.periodic_effects().iter().map(|e| e.condition);
                let transient = ConditionSet::of(&[Weak, AttackUp, RegenerateHp, TpHalf]);
            } => [
                export_ailments(live.base()) => ailments, export_ailments(transient) => Ailments::default(),
                live.layers().equipment_overlay => Heavy.into(), live.layers().intrinsic => TpHalf.into(),
                live.remaining(Paralysis) => Some(600), live.remaining(Curse) => None,
                ticking.collect::<ConditionSet>() => expected,
            ];
        }
        recipient_traits_apply_to_entry_buffs_and_ailments_without_gear_curing_them(
            @owned ex = ExSet::from([Ex::MagicalAilmentGuard, Ex::ExtendedConditions, Ex::Boost])
        ) {
            {
                let ailments = Ailments { paralysis: true, ..Default::default() };
                let buffs = [StatBuff::AttackUp, StatBuff::DefenseDown].into();
                let gear = GearEffects::from_properties(&EquipmentProperties {
                    immunities: Paralysis.into(), ..Default::default()
                });
                let mut live = prepare_reload(Conditions::default(), ailments, &buffs, &gear, ex);
            } => [
                live.base() => ConditionSet::of(&[Paralysis, AttackUp]), live.immunity() => Paralysis.into(),
                live.remaining(Paralysis) => Some(750), live.remaining(AttackUp) => Some(1125),
                live.magnitude(AttackUp) => 12, !live.apply_stat_condition(DefenseDown, 10, 1, false, ex),
            ];
            {
                let existing = live.active_effects().to_vec();
                let refreshed = GearEffects::default().refresh(live);
            } => [refreshed.active_effects() => existing];
        }
        equipment_immunity_preserves_persistent_ailments_and_masks_only_forced_effects(
            @owned ailments = persisted(Poison::Both)
        ) {
            {
                for immunities in [
                    POISON, Stun.into(), Paralysis.into(), Weak.into(),
                    Petrified.into(), Curse.into(), Heavy.into(), PHYSICAL_AILMENTS,
                ] {
                    let live = reload(ailments, EquipmentProperties { immunities, ..Default::default() });
                    assert_eq!(export_ailments(live.base()), ailments);
                    assert_eq!(live.immunity(), immunities);
                }
                let forced = ConditionSet::of(&[Curse, PhysicalAffliction, Heavy, DefenseHalved]);
                let live = reload(ailments, EquipmentProperties {
                    ailments: POISON.union(forced),
                    immunities: PHYSICAL_AILMENTS.union(ShortStun.into()),
                    intrinsic: ConditionSet::of(&[AilmentResistance, CastingSpeed]),
                    tp_discount: TpDiscount::Half,
                    ..Default::default()
                });
            } => [
                live.layers().equipment_overlay => ConditionSet::of(&[DefenseHalved, Heavy]),
                live.layers().intrinsic => ConditionSet::of(&[AilmentResistance, CastingSpeed, TpHalf]),
                live.immunity() => PHYSICAL_AILMENTS.union(ShortStun.into()),
            ];
            { let removed = GearEffects::default().refresh(live.clone()); } => [
                removed.layers() => Layers { base: live.base(), ..Default::default() },
                removed.active_effects() => live.active_effects(),
                removed.periodic_effects() => live.periodic_effects(),
            ];
        }
        equipment_refresh_retains_live_clocks_and_entry_replaces_transient_buffs(
            current = Conditions::default()
        ) {
            {
                current.initialize_profile(ConditionSet::EMPTY, CastingSpeed.into(), Paralysis.into(), ExSet::default());
                assert!(current.apply_stat_condition(DefenseDown, 10, 17, false, ExSet::default()));
                let forced = ConditionSet::of(&[Curse, PhysicalAffliction, DefenseHalved]);
                let gear = GearEffects::from_properties(&EquipmentProperties {
                    ailments: POISON.union(forced), ..Default::default()
                });
                let warm = gear.refresh(current.clone());
                let expected = [DefenseHalved, Curse, PoisonMild, PoisonSevere, PhysicalAffliction];
            } => [
                warm.base() => DefenseDown.into(), warm.active_effects() => current.active_effects(),
                warm.layers().equipment_overlay => ConditionSet::of(&expected),
                export_ailments(warm.base()) => Ailments::default(), !warm.arte_queue_allowed(),
            ];
            {
                let buffs = [StatBuff::MagicAttackUp].into();
                let cold = prepare_reload(warm, Ailments::default(), &buffs, &GearEffects::default(), [Ex::Boost].into());
            } => [
                cold.base() => MagicAttackUp.into(), cold.magnitude(DefenseDown) => 0,
                cold.magnitude(MagicAttackUp) => 20, cold.effective().contains(CastingSpeed),
                cold.immunity() => Paralysis.into(), cold.arte_queue_allowed(),
            ];
        }
        equipment_regeneration_and_kill_recovery_rebuild_without_stacking(gear = GearEffects::default()) {
            {
                gear.contribute(&EquipmentProperties {
                    hp_regeneration: 2, tp_regeneration: 1,
                    intrinsic: ConditionSet::of(&[KillHpRecovery, KillTpRecovery]), ..Default::default()
                });
                gear.contribute(&EquipmentProperties {
                    hp_regeneration: 3, tp_regeneration: 3, ..Default::default()
                });
                let ailments = Ailments { paralysis: true, ..Default::default() };
                let current = reload(ailments, EquipmentProperties::default());
                let live = gear.refresh(current.clone());
                let expected = [RegenerateHp, RegenerateTp, KillHpRecovery, KillTpRecovery];
            } => [
                live.gear_regeneration() => GearRegeneration { hp_percent: 5, tp_percent: 4 },
                live.layers().intrinsic => ConditionSet::of(&expected),
                live.active_effects() => current.active_effects(), live.periodic_effects().len() => 2,
                live.periodic_effects().iter().all(|e| e.period > 0 && e.remaining == e.period),
                gear.refresh(live.clone()) => live,
            ];
            {
                let remaining = GearEffects::from_properties(&EquipmentProperties {
                    intrinsic: KillTpRecovery.into(), ..Default::default()
                });
                let removed = remaining.refresh(live.clone());
            } => [
                removed.gear_regeneration() => GearRegeneration::default(),
                removed.layers().intrinsic => KillTpRecovery.into(),
                removed.active_effects() => live.active_effects(), removed.periodic_effects().is_empty(),
            ];
        }
    }
}
