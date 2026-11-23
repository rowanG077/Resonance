//! Prepare the first four formation members as independent battle actors.
mod conditional_stats;
use symphonia_constants::ItemCategory;
#[cfg(test)]
pub(super) mod projection_tests;
use super::model::ModelSetup;
use anyhow::{Context, Result, ensure};
use resonance_battle::{Actor, Affinity, CombatStats, Control, Side};
use resonance_content::battle_profile::Combat;
use resonance_content::menu_data::{ExEffect, MenuData, ex_effect as ex};
use resonance_events::party::Member;
#[cfg(test)]
use resonance_events::party::Party;
#[cfg(test)]
use std::sync::Arc;

pub use symphonia_constants::PartyCharacterId as Character;

#[derive(Debug, Clone)]
pub struct Setup {
    pub position: [f32; 3],
    pub heading: f32,
    pub model: Option<ModelSetup>,
}

/// Native weapon bonuses count original character roles in the active formation.
pub(crate) fn native_formation(
    catalogue: &resonance_content::resources::Catalogue<resonance_content::characters::Entry>,
    formation: &[resonance_content::characters::Key],
) -> Result<Vec<u8>> {
    let mut roles = Vec::new();
    for key in formation.iter().take(4) {
        if let Some(role) = catalogue.get(key)?.native_role {
            roles.push(u8::from(role));
        }
    }
    Ok(roles)
}

fn validate_member(menus: &MenuData, member: &Member) -> Result<()> {
    member.validate_ex(Some(&menus.ex_skills))?;
    ensure!(
        member.overlimit <= 100 && member.level > 0,
        "invalid party level or Over Limit"
    );
    ensure!(
        menus
            .titles
            .get(&member.title)
            .is_some_and(|title| title.character == member.character),
        "missing or foreign party title"
    );
    for key in member.equipment.iter().flatten() {
        let item = menus
            .items
            .get(key)
            .with_context(|| format!("missing equipped item {key}"))?;
        ensure!(
            !item.properties.unsupported_modifier,
            "equipment item {key} has unavailable modifier"
        );
    }
    Ok(())
}

/// Runtime behavior derived from the equipped skills and gear. Discovery history is irrelevant.
pub struct Loadout {
    pub attributes: resonance_battle::EquipmentAttributes,
    pub(super) gear: super::conditions::GearEffects,
    conditions: resonance_battle::conditions::Traits,
    pub(super) guard_reduction_bonus: u8,
    pub arte_chain_limit: Option<u8>,
    pub spell_charge: Option<resonance_battle::SpellChargeDefinition>,
    pub aerial_spells: bool,
    pub quick_item: bool,
    pub extended_overlimit: bool,
    pub(super) happiness: bool,
    pub(super) spirit_healer: bool,
    pub(super) maximum_vital_growth: [bool; 2],
    pub(super) increase_experience: bool,
    pub(super) tough_experience: bool,
    pub(super) experience_plus: bool,
    pub(super) item_finder: bool,
    pub(super) gald_finder: bool,
    battle_cry: bool,
    chivalry: bool,
    guilt: bool,
    kills_damage: bool,
}

/// Reward eligibility also queries inactive members, whose battle resources are not prepared.
pub(super) fn happiness(member: &Member) -> bool {
    member.has_ex_effect(ex::HAPPINESS)
}

pub fn loadout(
    menus: &MenuData,
    member: &Member,
    session: &resonance_content::session::SessionData,
) -> Result<Loadout> {
    let owner = session
        .catalogue::<resonance_content::characters::Entry>()?
        .get(&member.character)?;
    let profile = member
        .battle_form()
        .map(|form| &form.profile)
        .or(owner.battle.as_ref());
    let combat = match profile {
        Some(key) => {
            session
                .catalogue::<resonance_content::battle_rules::Character>()?
                .get(key)?
                .combat
        }
        None => Combat::default(),
    };
    profile_loadout(menus, member, combat)
}

pub(super) fn profile_loadout(
    menus: &MenuData,
    member: &Member,
    combat: Combat,
) -> Result<Loadout> {
    validate_member(menus, member)?;
    // Resolve equipped skills and matching compounds once. Multiple EX effects
    // can enable a trait, while equipment and story modifiers remain explicit.
    let effects = member
        .ex_effects()
        .collect::<std::collections::BTreeSet<_>>();
    let has = |effect| effects.contains(&effect);
    macro_rules! traits {
        ($name:ident { $($field:ident: $first:ident $(| $other:ident)*),+ $(,)? } $($extra:tt)*) => {
            resonance_battle::$name { $($field: has(ex::$first) $(|| has(ex::$other))*,)+ $($extra)* }
        }
    }
    let traits = member.equipment_traits(menus);
    let gear = super::conditions::GearEffects::equipped(menus, member);
    let weapon = member.equipment[0]
        .as_ref()
        .and_then(|key| menus.items.get(key));
    let equipped = member
        .equipment
        .iter()
        .flatten()
        .map(|key| &menus.items[key].properties);
    let rescue = [5, 3, 4].map(|slot| {
        use resonance_battle::RescueEquipment;
        use resonance_content::menu_data::EquipmentRescue;
        let key = member.equipment[slot].as_ref()?;
        menus.items[key]
            .properties
            .rescue
            .map(|rescue| match rescue {
                EquipmentRescue::Chance => RescueEquipment::Chance,
                EquipmentRescue::Consumable => RescueEquipment::Consumable(slot as u8),
            })
    });
    // The guard check looks only at the defender's four EX slots.
    let charge_guard_break = member.active_skills().iter().flatten().any(|key| {
        menus.ex_skills.skills[key]
            .effects
            .contains(&ex::CHARGE_GUARD_BREAK)
    });
    // Critical Up adds five after the equipment bonuses.
    let critical_chance_bonus = traits
        .critical_chance_bonus
        .saturating_add(5 * u16::from(has(ex::CRITICAL_BONUS)))
        .min(100);

    let stats = member.stats(menus);
    let mut affinities = [Affinity::Normal; 9];
    affinities[0] = affinity(traits.neutral_resistance);
    for (target, value) in affinities[1..].iter_mut().zip(traits.resistance) {
        *target = affinity(value);
    }
    // S. Guard protects against both physical and magical ailments.
    let s_guard = has(ex::PHYSICAL_AILMENT_GUARD_COMPOUND);
    let (normal_combo_limit, arte_chain_limit) = combo_limits(member.battle_form(), combat, has);
    Ok(Loadout {
        conditions: resonance_battle::conditions::Traits {
            physical_ailment_guard: s_guard || has(ex::PHYSICAL_AILMENT_GUARD),
            magical_ailment_guard: s_guard || has(ex::MAGICAL_AILMENT_GUARD),
            extended_duration: has(ex::EXTENDED_CONDITIONS),
        },
        attributes: resonance_battle::EquipmentAttributes {
            weapon: member.equipment[0].clone(),
            max_hp: i32::from(stats.hp),
            max_tp: stats.tp,
            luck: stats.luck,
            guaranteed_steal: has(ex::STEAL_SUCCESS),
            stats: CombatStats {
                slash: i32::from(stats.slash),
                thrust: i32::from(stats.thrust),
                defense: i32::from(stats.defense),
                intelligence: i32::from(stats.intelligence),
                accuracy: i32::from(stats.accuracy),
                evasion: i32::from(stats.evasion),
                level: member.level,
            },
            base_element: traits.attack_element,
            affinities,
            dagger_reach: combat.dagger_reach
                && weapon.is_some_and(|item| item.category == ItemCategory::Dagger),
            casting: traits!(CastingTraits {
                speed_cast: SPEED_CAST,
                angel_song: ANGEL_SONG,
                rhythm: RHYTHM,
                spell_save: SPELL_SAVE,
                reprise: REPRISE,
                nimble: NIMBLE,
                reducer: REDUCER,
                random: RANDOM_CAST,
                lucky_magic: LUCKY_MAGIC,
                quick: QUICK_CAST,
            }),
            reaction_ex: traits!(ContactEx {
                follow_up: FOLLOW_UP,
                combo_hp: COMBO_HP,
                combo_tp: COMBO_TP,
                down_tp: DOWN_TP,
                damage_tp: DAMAGE_TP,
                reflect_damage: REFLECT_DAMAGE,
                hammer_revenge: HAMMER_REVENGE,
                aid_revenge: AID_REVENGE,
            }),
            damage: traits!(DamageTraits {
                alone: ALONE, rear_guard: REAR_GUARD, guard_damage_boost: GUARD_DAMAGE_BOOST,
                special_guard_reduction: SPECIAL_GUARD_REDUCTION,
                low_hp_special_guard: LOW_HP_SPECIAL_GUARD,
                special_guard_survival: SPECIAL_GUARD_SURVIVAL,
                physical_stability: PHYSICAL_STABILITY, elemental_stability: ELEMENTAL_STABILITY,
                casting_stability: CASTING_STABILITY | CASTING_STABILITY_COMPOUND,
                stored_spell_stability: STORED_SPELL_STABILITY,
                elemental_damage_reduction: ELEMENTAL_DAMAGE_REDUCTION,
                run_magic_stability: RUN_MAGIC_STABILITY,
                charged_neutral_stability: CHARGED_NEUTRAL_STABILITY,
                charged_run_stability: CHARGED_RUN_STABILITY, stability: STABILITY,
                physical_arte_boost: PHYSICAL_ARTE_BOOST, damage_reduction: DAMAGE_REDUCTION,
                ailment_resistance: AILMENT_RESISTANCE, physical_counter: PHYSICAL_COUNTER,
                elemental_physical_boost: ELEMENTAL_PHYSICAL_BOOST, variable_attack: VARIABLE_ATTACK,
                suppress_small_hits: SUPPRESS_SMALL_HITS,
                nullify_damage: NULLIFY_DAMAGE | NULLIFY_DAMAGE_COMPOUND,
            }
                weapon_species: weapon.and_then(|item| item.properties.species_bonus),
                charge_guard_break, critical_chance_bonus,
                // Duplicate damage-boosting rings do not stack.
                physical_damage_boost: gear.physical_damage_boost,
                physical_damage_reduction: gear.physical_damage_reduction,
                magic_damage_boost: gear.magic_damage_boost,
            ),
            combo_traits: traits!(ComboTraits {
                sky_combo: SKY_COMBO,
                aerial_arte: AERIAL_ARTE | AERIAL_ARTE_COMPOUND,
                ability_plus: ABILITY_PLUS,
                super_chain: SUPER_CHAIN,
                flash: FLASH,
                counter_combo: COUNTER_COMBO,
                jump_combo: JUMP_COMBO,
                landing: LANDING,
                super_blast: SUPER_BLAST,
                combo_force: COMBO_FORCE,
            }),
            recovery: traits!(RecoveryTraits {
                boost: BOOST, lucky: LUCKY_RECOVERY, life_drain: LIFE_DRAIN, spirit_drain: SPIRIT_DRAIN,
            }
                lethal: traits!(LethalRescueTraits {
                    resurrect: RESURRECT, angel_tear: ANGEL_TEAR,
                } equipment: rescue),
                common: traits!(CommonRecoveryTraits {
                    low_hp: LOW_HP_RECOVERY, last_hit: LAST_HIT_RECOVERY, self_cure: SELF_CURE,
                    idle_hp_tp: IDLE_HP_TP, idle_hp: IDLE_HP, idle_tp: IDLE_TP,
                }),
            ),
            contact: traits!(ContactTraits {
                endure: ENDURE, hard_hit: HARD_HIT, air_brake: AIR_BRAKE, prolong: PROLONG,
            } technique_balance: member.active_balance()),
            control_ex: traits!(ControlExTraits {
                counter: COUNTER,
                rebound: REBOUND,
                roll: ROLL,
                aerial_guard: AERIAL_GUARD,
                timed_guard: TIMED_GUARD,
                double_jump: DOUBLE_JUMP,
                charge: CHARGE,
                lucky_charge: LUCKY_CHARGE,
                taunt_hp: TAUNT_HP,
                taunt_vitals: TAUNT_VITALS,
            }),
            spell_revenge: has(ex::SPELL_REVENGE),
            quick_escape: has(ex::QUICK_ESCAPE),
            taunt_guard: has(ex::TAUNT_GUARD),
            taunt_cancel: has(ex::TAUNT_CANCEL),
            quick_turn: has(ex::QUICK_TURN),
            backstep_guard: has(ex::BACKSTEP_GUARD),
            normal_guard: has(ex::NORMAL_GUARD),
            tp_cost_reduction: has(ex::TP_COST_REDUCTION),
            taunt_enabled: has(ex::TAUNT),
            speed_multiplier: 1.0 + (gear.movement_bonus + i32::from(has(ex::DASH))) as f32 * 0.1,
            normal_combo_limit,
            stun_ex_bonus: has(ex::STUN_BONUS),
            free_arte_chance: equipped
                .clone()
                .map(|gear| gear.free_arte_chance)
                .max()
                .unwrap_or_default(),
            combo_damage: equipped
                .map(|gear| gear.combo_damage)
                .filter(|curve| curve.limit > 0)
                .collect(),
        },
        guard_reduction_bonus: 5 * u8::from(has(ex::GUARD_REDUCTION)),
        arte_chain_limit,
        spell_charge: has(ex::SPELL_CHARGE).then_some(resonance_battle::SpellChargeDefinition {
            automatic: combat.automatic_spell_charge,
            enabled: true,
        }),
        aerial_spells: has(ex::AERIAL_SPELL),
        quick_item: has(ex::QUICK_ITEM),
        extended_overlimit: has(ex::EXTENDED_OVERLIMIT),
        happiness: has(ex::HAPPINESS),
        spirit_healer: has(ex::SPIRIT_HEALER),
        maximum_vital_growth: [has(ex::HP_GROWTH), has(ex::TP_GROWTH)],
        increase_experience: has(ex::INCREASE_EXPERIENCE),
        tough_experience: has(ex::TOUGH_EXPERIENCE),
        experience_plus: has(ex::EXPERIENCE_PLUS),
        item_finder: has(ex::ITEM_FINDER),
        gald_finder: has(ex::GALD_FINDER),
        battle_cry: has(ex::BATTLE_CRY),
        chivalry: has(ex::CHIVALRY),
        guilt: has(ex::GUILT),
        kills_damage: weapon.is_some_and(|item| item.properties.kills_damage),
        gear,
    })
}

impl Loadout {
    pub(crate) fn battle_stats(
        &self,
        formation: &[u8],
        devils_arms_unlocked: bool,
        kills: u16,
    ) -> CombatStats {
        conditional_stats::project(
            self.attributes.stats,
            self.kills_damage,
            kills,
            devils_arms_unlocked,
            self.battle_cry,
            self.chivalry,
            self.guilt,
            formation,
        )
    }

    /// Refresh gear layers without replacing live condition clocks or profile layers.
    pub(super) fn equipment_attributes(
        &self,
        member: &Member,
        live_conditions: &resonance_battle::conditions::Conditions,
        entering: bool,
    ) -> Result<(
        resonance_battle::EquipmentAttributes,
        resonance_battle::conditions::Conditions,
    )> {
        let current = live_conditions.clone().with_traits(self.conditions);
        let conditions = if entering {
            super::conditions::prepare_reload(
                &current,
                member.ailments,
                &member.queued_buffs,
                &self.gear,
                self.attributes.recovery.boost,
            )?
        } else {
            self.gear.refresh(&current)?
        };
        Ok((self.attributes.clone(), conditions))
    }
}

pub(super) fn actor(
    loadout: &Loadout,
    member: &Member,
    control: Control,
    position: [f32; 3],
    heading: f32,
) -> Result<Actor> {
    let (attributes, conditions) =
        loadout.equipment_attributes(member, &Default::default(), true)?;
    ensure!(
        attributes.max_hp > 0
            && i32::from(member.hp) <= attributes.max_hp
            && member.tp <= attributes.max_tp,
        "invalid party battle vitals"
    );
    ensure!(
        position.iter().all(|v| v.is_finite()) && heading.is_finite(),
        "invalid battle placement"
    );
    Ok(Actor {
        availability: if member.hp == 0 {
            resonance_battle::ActorAvailability::Dead
        } else if member.ailments.petrified {
            resonance_battle::ActorAvailability::Petrified
        } else {
            resonance_battle::ActorAvailability::Active
        },
        overlimit: resonance_battle::OverLimit::new(u16::from(member.overlimit) * 10)?,
        hp: i32::from(member.hp),
        tp: member.tp,
        conditions,
        position,
        heading,
        facing_direction: resonance_battle::direction_from_heading(heading),
        ..Actor::new(Side::Party, control, attributes)
    })
}

fn affinity(value: i16) -> Affinity {
    // Combine resistance values before choosing the damage affinity.
    match value {
        ..=-2 => Affinity::Weak,
        -1..=1 => Affinity::Normal,
        2..=4 => Affinity::Resistant,
        5..=6 => Affinity::Immune,
        _ => Affinity::Absorb,
    }
}

/// Slasher overrides the normal count. For dolls it also requires Super Blast
/// to link past the third normal unless the profile sets its own limit.
fn combo_limits(
    form: Option<&resonance_content::menu_data::BattleForm>,
    combat: Combat,
    has: impl Fn(ExEffect) -> bool,
) -> (u8, Option<u8>) {
    let slasher = has(ex::SIX_HIT_COMBO);
    let base = if slasher {
        6
    } else {
        form.map_or(combat.normal_combo_limit, |form| form.normal_combo_limit)
    };
    let normals = base
        .saturating_add(u8::from(has(ex::ADDITIONAL_COMBO)))
        .saturating_add(u8::from(has(ex::ADD_COMBO_2)));
    let links = combat
        .arte_chain_limit
        .or((slasher && form.is_some()).then_some(3));
    (normals, links)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires current cooked encounter and equipment assets; CPU only"]
    fn prepared_profile_conditions_survive_live_equipment_changes() -> Result<()> {
        use crate::battle::results::test_support::{
            Source, asset_root, native_battle, native_member,
        };
        use crate::menu_fixture::write;
        use resonance_battle::conditions::{
            Condition::{
                AilmentResistance, AttackUp, CastingSpeed, Curse, Paralysis, PoisonMild,
                RegenerateHp,
            },
            ConditionSet,
        };
        use resonance_battle::{ActorId, BattleInput, EquipmentReplacement, Playback};
        use resonance_content::{battle_profile, diagnostics::Diagnostics, library::Library};
        let root = asset_root("cooked");
        let base = Library::open(&root, &[])?;
        let owner = base.native_key::<resonance_content::characters::Entry>(1)?;
        let weapon = base.native_key::<resonance_content::items::Entry>(135)?;
        let accessory = base.native_key::<resonance_content::items::Entry>(367)?;
        let profile_key = base
            .catalogue::<resonance_content::characters::Entry>()?
            .get(&owner)?
            .battle
            .clone()
            .context("Lloyd battle profile missing")?;
        let mut lloyd = base
            .catalogue::<resonance_content::battle_rules::Character>()?
            .get(&profile_key)?
            .clone();
        lloyd.body_collider = battle_profile::StandingCollider {
            radius: 42.,
            height: 180.,
        };
        lloyd.profile.initial_conditions = AttackUp.into();
        lloyd.profile.intrinsic_conditions = ConditionSet::of(&[CastingSpeed, AilmentResistance]);
        lloyd.profile.immunities = ConditionSet::of(&[Paralysis, Curse]);
        let mut item = base
            .catalogue::<resonance_content::items::Entry>()?
            .get(&accessory)?
            .clone();
        item.properties = resonance_content::menu_data::EquipmentProperties {
            ailment_resistance: true,
            immunities: [resonance_content::menu_data::EquipmentAilment::Paralysis].into(),
            hp_regeneration: 1,
            ..Default::default()
        };
        let modification = tempfile::tempdir()?;
        resonance_content::library::init_mod(modification.path())?;
        write(modification.path(), &profile_key.entry_path(), &lloyd)?;
        write(modification.path(), &accessory.entry_path(), &item)?;
        let library = Library::open_paths(&root, &[modification.path().to_owned()])?;
        let source = Source::load(&library, &Diagnostics::new(true))?;
        let menus = source.menus.as_ref();
        let data = source.session.as_ref();
        let mut party = source.party(&[1])?;
        let index = native_member(&party, data, 1)?;
        party.members[index].equipment = [Some(weapon), None, None, None, None, Some(accessory)];
        party.members[index].ailments.poison = resonance_events::party::Poison::Mild;
        party.members[index].ex_skills = std::array::from_fn(|_| None);
        let inputs = source.capture(&party, 1)?;
        let member = inputs.prepare_party_member(
            menus,
            0,
            loadout(menus, &party.members[index], data)?,
            Setup {
                position: [0.; 3],
                heading: 0.,
                model: Some(ModelSetup {
                    resource: resonance_battle::ResourceId(1),
                    initial: Playback {
                        clip: 0,
                        frame: 0.,
                        rate: 0.5,
                        repeat: true,
                    },
                    suppress_root_translation: [true; 3],
                }),
            },
            false,
            resonance_battle::ResourceId(100),
            None,
        )?;
        assert_eq!(
            member.actor.body.collider,
            Some(resonance_battle::Collider::standing(42., 180.))
        );
        assert_eq!(member.actor.body_radius(), 42. * member.actor.body.scale);
        assert_eq!(member.actor.body_top(), 180. * member.actor.body.scale);
        let mut battle = native_battle(vec![member.actor])?;
        let profile = ConditionSet::of(&[CastingSpeed, AilmentResistance]);
        assert_eq!(
            battle.actors()[0].conditions.effective(),
            profile.union(ConditionSet::of(&[AttackUp, PoisonMild, RegenerateHp]))
        );
        let initial_duration = battle.actors()[0].conditions.remaining(AttackUp).unwrap();
        for _ in 0..3 {
            battle.step(BattleInput::default())?;
        }
        let before = battle.actors()[0].conditions.clone();
        assert!(
            before
                .remaining(AttackUp)
                .is_some_and(|remaining| remaining < initial_duration)
        );
        party.members[index].equipment[5] = None;
        let (attributes, conditions) = loadout(menus, &party.members[index], data)?
            .equipment_attributes(&party.members[index], &before, false)?;
        battle.replace_equipment_batch(vec![EquipmentReplacement {
            actor: ActorId::from_index(0)?,
            attributes,
            conditions,
            equipment: None,
        }])?;
        let after = &battle.actors()[0].conditions;
        assert_eq!(
            after.effective(),
            profile.union(ConditionSet::of(&[AttackUp, PoisonMild]))
        );
        assert_eq!(after.immunity(), ConditionSet::of(&[Paralysis, Curse]));
        assert_eq!(after.active_effects(), before.active_effects());
        assert_eq!(after.periodic_effects().len(), 1);
        assert_eq!(after.periodic_effects()[0], before.periodic_effects()[0]);
        Ok(())
    }
}
