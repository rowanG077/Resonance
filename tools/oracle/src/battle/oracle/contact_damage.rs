//! Serialize native contact-time inputs for the shared independent Python envelope.
use super::Observation;
use anyhow::{Context as ContextExt, Result};
use resonance_battle::{
    Activity, Affinity, DamageKind, GuardResult, HitElement, HitResult, Power, ProtectionMode,
    Side, conditions::Condition, contact_observation::ContactObservation,
};
use resonance_content::Required;
use resonance_content::menu_data::ExEffect as Ex;
use serde_json::{Value, json};

/// Keep the independently recorded total envelope and both branches. Ordinary
/// trace comparisons allow fractional limits. Projectile witnesses require
/// nonnegative integer limits and permit a missing critical branch.
#[derive(Clone, Copy)]
pub(super) struct Bounds<T> {
    total: [T; 2],
    ordinary: [T; 2],
    critical: Option<[T; 2]>,
}

impl<T: serde::de::DeserializeOwned + Copy + Default + PartialOrd + std::fmt::Debug> Bounds<T> {
    fn parse(hit: &Value, valid: impl Fn(T) -> bool) -> Result<Self> {
        let range = |value: &Value| -> Result<[T; 2]> {
            let [lo, hi] = <[T; 2] as serde::Deserialize>::deserialize(value)?;
            (valid(lo) && valid(hi) && lo <= hi)
                .require_with(|| format!("invalid damage bounds {lo:?}..={hi:?}"))?;
            Ok([lo, hi])
        };
        let branches = &hit["damage_branches"];
        let critical = &branches["critical"];
        Ok(Self {
            total: range(&hit["damage_range"])?,
            ordinary: range(&branches["ordinary"])?,
            critical: (!critical.is_null()).then(|| range(critical)).transpose()?,
        })
    }

    /// An overlapping pair does not identify which branch the source took.
    pub fn infer(self, amount: T, protected: bool) -> Result<Option<bool>> {
        let zero = T::default();
        if protected {
            (self.total == [zero; 2] && self.ordinary == [zero; 2] && self.critical.is_none())
                .require("protected contact lacks exact zero damage bounds")?;
        }
        let contains = |[lo, hi]: [T; 2]| (lo..=hi).contains(&amount);
        (contains(self.total) && (amount > zero || protected && amount == zero))
            .require_with(|| format!("contact damage {amount:?} outside {:?}", self.total))?;
        let ordinary = contains(self.ordinary);
        let critical = self.critical.is_some_and(contains);
        (ordinary || critical)
            .require_with(|| format!("damage {amount:?} matches neither branch"))?;
        Ok((ordinary != critical).then_some(critical))
    }
}

impl Bounds<f64> {
    pub fn observe(hit: &Value) -> Result<Self> {
        hit["damage_branches"].required("critical")?;
        Self::parse(hit, f64::is_finite)
    }
}

pub(super) fn validate_projectile(hit: &Value) -> Result<()> {
    let damage = hit
        .signed("hp_change")?
        .checked_neg()
        .context("invalid contact HP change")?;
    let protected = matches!(
        hit["protection"].as_str(),
        Some("recovery" | "down_window_closed")
    );
    let inferred = Bounds::parse(hit, |value| value >= 0)?.infer(damage, protected)?;
    let observed = &hit["critical"];
    (match inferred {
        Some(critical) => observed == critical,
        None => observed.is_null() || observed.is_boolean(),
    })
    .require("projectile damage disagrees with its independent branch")
}

fn forced_reaction_keeps_damage(
    forced: bool,
    kind: DamageKind,
    guarding: bool,
    protection: ProtectionMode,
    hp_change: i32,
    guard: GuardResult,
) -> bool {
    // Magic cannot attempt automatic guard. With no pre-existing guard and an
    // actual HP loss, force only changes the subsequent reaction. Avoided
    // zero-loss contacts and hidden physical guard outcomes need other proof.
    !forced
        || kind == DamageKind::Magic
            && !guarding
            && matches!(protection, ProtectionMode::None | ProtectionMode::Armor)
            && hp_change < 0
            && guard == GuardResult::None
}

pub(super) fn observe(input: &ContactObservation, result: HitResult) -> Result<Value> {
    use Condition::*;
    let owner = &input.owner;
    let target = &input.target;
    (!target.one_damage_per_hit).require("forced one-damage target")?;
    let physical = input.rule.kind != DamageKind::Magic;
    let attack = &owner.equipment.damage;
    let defense = &target.equipment.damage;
    (input.ordinary_mode && !input.all_divide && !target.overlimit.is_active())
        .require("unsupported contact mode or global modifier")?;
    forced_reaction_keeps_damage(
        input.rule.force_reaction,
        input.rule.kind,
        target.guard.active,
        target.reaction.protection.mode,
        result.hp_change,
        result.guard,
    )
    .require("forced contact has unobserved guard or avoided-damage semantics")?;
    (!owner.has_ex(Ex::VariableAttack)
        && !owner.has_ex(Ex::Alone)
        && !target.has_ex(Ex::Alone)
        && !target.has_ex(Ex::DamageReduction)
        && !target.has_ex(Ex::ElementalDamageReduction)
        && !target.has_ex(Ex::SuppressSmallHits)
        && !target.has_ex(Ex::NullifyDamage)
        && !target.has_ex(Ex::LowHpSpecialGuard)
        && !target.has_ex(Ex::SpecialGuardSurvival)
        && (!physical
            || !attack.physical_damage_boost
                && !owner.has_ex(Ex::PhysicalArteBoost)
                && !owner.has_ex(Ex::ElementalPhysicalBoost)
                && !defense.physical_damage_reduction
                && !owner.control_ex_state.charge.charged()
                && !(owner.side == Side::Party && owner.equipment.technique_balance >= 100))
        && (physical || !attack.magic_damage_boost && !owner.has_ex(Ex::LuckyRecovery)))
    .require("unsupported live equipment damage modifier")?;
    let mut adjustments = [0i16; 4];
    let mut accuracy_modifiers = Vec::new();
    // A hit can inherit a pair of protection conditions, but they describe one
    // modifier. Preserve the independent envelope's order and multiplicity.
    let mut magic = [None; 5];
    for (attacking, actor) in [(true, owner), (false, target)] {
        for condition in actor.conditions.effective().iter() {
            let mut adjust = |index: usize| -> Result<()> {
                adjustments[index] = adjustments[index]
                    .checked_add(actor.conditions.magnitude(condition))
                    .context("stat adjustment overflow")?;
                Ok(())
            };
            match condition {
                PoisonMild | PoisonSevere | Paralysis | MovementBoost | Heavy
                | ReduceItemEffect => continue,
                PhysicalBarrier | MagicalBarrier if attacking => continue,
                AttackUp | AttackDown | AccuracyUp | AccuracyDown | Acuity
                    if !physical || !attacking =>
                {
                    continue;
                }
                DefenseUp | DefenseDown | EvasionDown if !physical || attacking => continue,
                MagicAttackUp | MagicAttackDown if physical || !attacking => continue,
                MagicDefenseUp | MagicDefenseDown if physical || attacking => continue,
                HolySong if !physical => continue,
                AttackUp | AttackDown => adjust(0)?,
                DefenseUp | DefenseDown => adjust(1)?,
                AccuracyUp | AccuracyDown | Acuity => {
                    accuracy_modifiers.push(condition);
                    // The two accuracy flags share one signed stat adjustment.
                    if condition != Acuity && actor.conditions.base().contains(condition) {
                        adjustments[2] = actor.conditions.magnitude(condition);
                    }
                    continue;
                }
                EvasionDown => adjust(3)?,
                MagicAttackUp => magic[0] = Some("magic_attack_up"),
                MagicAttackDown => magic[1] = Some("magic_attack_down"),
                MagicDefenseDown => magic[2] = Some("magic_defense_down"),
                MagicDefenseUp => magic[3] = Some("magic_defense_up"),
                PhysicalProtection | MagicalProtection if attacking && !physical => {
                    magic[4] = Some("physical_protection");
                }
                _ => anyhow::bail!(
                    "unsupported live {:?} condition {condition:?}",
                    input.rule.kind
                ),
            };
        }
    }
    let element = match input.rule.element {
        HitElement::Inherited => owner.inherited_element(),
        HitElement::Neutral => None,
        HitElement::Element(element) => Some(element),
    };
    let affinity =
        match target.equipment.affinities[element.map_or(0, |element| element as usize + 1)] {
            Affinity::Normal => "normal",
            Affinity::Weak => "weak",
            Affinity::Resistant => "resistant",
            _ => anyhow::bail!("unsupported live affinity"),
        };
    let protection = target.reaction.protection.mode;
    let window = target.reaction.stagger.window;
    let (recovery_avoided, protection_shift) = match protection {
        ProtectionMode::None | ProtectionMode::Armor => (false, 0),
        ProtectionMode::Down if window != 0 && input.rule.hits_down => (false, 0),
        ProtectionMode::Down if window != 0 => (false, 3),
        ProtectionMode::Down if target.side == Side::Enemy => (false, 2),
        ProtectionMode::Recovery | ProtectionMode::Escape if target.side == Side::Enemy => {
            (false, 3)
        }
        ProtectionMode::Down | ProtectionMode::Recovery => (true, 0),
        _ => anyhow::bail!("unsupported avoided contact protection"),
    };
    let (guard, guard_reduction) = match result.guard {
        GuardResult::None | GuardResult::Broken => (None, None),
        GuardResult::Blocked { special, .. } => {
            (physical
                && (if special {
                    !target.has_ex(Ex::SpecialGuardReduction)
                } else {
                    !owner.has_ex(Ex::GuardDamageBoost)
                }))
            .require("unsupported guard modifier")?;
            if special {
                (Some("special"), None)
            } else {
                (target.guard.reduction <= 100).require("invalid guard reduction")?;
                (Some("normal"), Some(target.guard.reduction))
            }
        }
    };
    (guard.is_none() || guard_reduction == Some(0) || protection_shift == 0)
        .require("combined protection and guard is unsupported")?;
    let power_percent = match input.rule.power {
        Power::Normal | Power::AdjustAfterContact(_) => 100,
        Power::Percent(value) => value,
        _ => anyhow::bail!("unsupported contact power rule"),
    };
    let stats = &owner.equipment.stats;
    let defending = &target.equipment.stats;
    let stats_json = |stats: &resonance_battle::CombatStats| {
        json!({
        "conditions":[], "stats":{"slash":stats.slash,"thrust":stats.thrust,
        "defense":stats.defense,"intelligence":stats.intelligence,"accuracy":stats.accuracy,
        "evasion":stats.evasion,"level":stats.level}})
    };
    let magic_modifiers = magic.into_iter().flatten().collect::<Vec<_>>();
    Ok(json!({
        "rule":{"kind":input.rule.kind,
            "power":{"percent":power_percent}},
        "attacker":stats_json(stats), "defender":stats_json(defending),
        "context":{
            "strength_percent":input.attack_power,
            "proficiency":[owner.proficiency,owner.proficiency,owner.proficiency],
            "familiarity_percent":target.familiarity_percent(),
            "accuracy_modifiers":accuracy_modifiers,
            "accuracy_quarters":if physical { owner.combat_adjustments.accuracy_quarters } else { 0 },
            "critical":null, "target_accuracy_override":input.activity == Activity::Stunned,
            "affinity":affinity, "modifiers":[], "modifiers_verified":true,
            "weapon_species_match":physical && attack.weapon_species == Some(target.species),
            "guard":guard, "guard_reduction":guard_reduction,
            "protection_shift":protection_shift, "stat_adjustments":adjustments,
            "magic_modifiers":magic_modifiers},
        "avoided_protection":if recovery_avoided { Some(match protection { ProtectionMode::Down => "down_window_closed", _ => "recovery" }) } else { None },
        "hp_before":target.hp, "prevents_defeat":input.rule.prevents_defeat
    }))
}

#[test]
fn forced_magic_retains_damage_but_does_not_admit_avoided_or_guarded_contacts() {
    use DamageKind::{Magic, Slash};
    use GuardResult::{Broken, None};
    use ProtectionMode::{Down, Recovery};
    let open = ProtectionMode::None;
    for (kind, guarding, protection, hp_change, guard, admitted) in [
        (Magic, false, open, -994, None, true),
        (Magic, false, open, 0, None, false),
        (Magic, true, open, -994, None, false),
        (Slash, false, open, -994, None, false),
        (Magic, false, open, -994, Broken, false),
        (Magic, false, Down, -994, None, false),
        (Magic, false, Recovery, 0, None, false),
    ] {
        assert_eq!(
            forced_reaction_keeps_damage(true, kind, guarding, protection, hp_change, guard),
            admitted,
            "{kind:?} guard={guard:?}, held={guarding}, {protection:?}, HP change {hp_change}"
        );
    }
}
