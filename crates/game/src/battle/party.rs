//! Prepare the first four formation members as independent battle actors.
mod conditional_stats;
use symphonia_constants::ItemCategory;
#[cfg(test)]
pub(super) mod projection_tests;
use super::model::ModelSetup;
use anyhow::{Context, Result, ensure};
use resonance_battle::{Actor, Affinity, CombatStats, Control, Side};
use resonance_content::menu_data::{ExEffect, MenuData, ex_effect as ex};
use resonance_content::{battle_profile::Combat, requirements};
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

impl Setup {
    pub fn stationary(resource: u32) -> Self {
        Self {
            position: [0.; 3],
            heading: 0.,
            model: Some(ModelSetup {
                resource: resonance_battle::ResourceId(resource),
                initial: resonance_battle::Playback::new(0, 0., 0.5, true),
                suppress_root_translation: [true; 3],
            }),
        }
    }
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
    member.validate_ex(&menus.ex_skills)?;
    requirements! {
        "invalid party level or Over Limit" => member.overlimit <= 100, member.level > 0;
        "missing or foreign party title" =>
            menus.titles.get(&member.title).is_some_and(|t| t.character == member.character);
    }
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

/// The first equipped source wins when two skills grant the same effect.
pub(super) type ExSources = std::collections::BTreeMap<ExEffect, resonance_content::ex_skills::Key>;

/// Runtime behavior derived from the equipped skills and gear. Discovery history is irrelevant.
pub struct Loadout {
    pub attributes: resonance_battle::EquipmentAttributes,
    pub(super) gear: super::conditions::GearEffects,
    conditions: resonance_battle::conditions::Traits,
    pub arte_chain_limit: Option<u8>,
    pub spell_charge: Option<resonance_battle::SpellChargeDefinition>,
    pub(super) effects: ExSources,
    kills_damage: bool,
}

pub fn loadout(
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
    profile_loadout(&session.rules, member, combat)
}

pub(super) fn profile_loadout(
    menus: &MenuData,
    member: &Member,
    combat: Combat,
) -> Result<Loadout> {
    validate_member(menus, member)?;
    // Resolve equipped skills and matching compounds once. Multiple EX effects
    // can enable a trait, while equipment and story modifiers remain explicit.
    let mut effects = ExSources::new();
    for (effect, key) in member.ex_sources() {
        effects.entry(effect).or_insert_with(|| key.clone());
    }
    let has = |effect| effects.contains_key(&effect);
    use resonance_battle as battle;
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
    let (normal_combo_limit, arte_chain_limit) = combo_limits(member.battle_form(), combat, has);
    Ok(Loadout {
        conditions: battle::conditions::Traits::from_skills(has),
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
            casting: battle::CastingTraits::from_skills(has),
            reaction_ex: battle::ContactEx::from_skills(has),
            combo_traits: battle::ComboTraits::from_skills(has),
            control_ex: battle::ControlExTraits::from_skills(has),
            damage: battle::DamageTraits {
                weapon_species: weapon.and_then(|item| item.properties.species_bonus),
                charge_guard_break,
                critical_chance_bonus,
                // Duplicate damage-boosting rings do not stack.
                physical_damage_boost: gear.physical_damage_boost,
                physical_damage_reduction: gear.physical_damage_reduction,
                magic_damage_boost: gear.magic_damage_boost,
                ..battle::DamageTraits::from_skills(has)
            },
            recovery: battle::RecoveryTraits {
                lethal: battle::LethalRescueTraits {
                    equipment: rescue,
                    ..battle::LethalRescueTraits::from_skills(has)
                },
                common: battle::CommonRecoveryTraits::from_skills(has),
                ..battle::RecoveryTraits::from_skills(has)
            },
            contact: battle::ContactTraits {
                technique_balance: member.active_balance(),
                ..battle::ContactTraits::from_skills(has)
            },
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
        arte_chain_limit,
        spell_charge: has(ex::SPELL_CHARGE).then_some(resonance_battle::SpellChargeDefinition {
            automatic: combat.automatic_spell_charge,
            enabled: true,
        }),
        effects,
        kills_damage: weapon.is_some_and(|item| item.properties.kills_damage),
        gear,
    })
}

impl Loadout {
    /// Rewards, formation bonuses and combat share the same active skill selection.
    pub(super) fn has(&self, effect: ExEffect) -> bool {
        self.effects.contains_key(&effect)
    }
    #[cfg(test)]
    pub(super) fn standing(self, member: &Member) -> Result<Actor> {
        actor(self, member, Control::Manual, [0.; 3], 0.)
    }

    /// Hand off entry-only abilities before the actor takes ownership of equipment.
    pub(super) fn setup(&self) -> resonance_battle::ActorSetup {
        resonance_battle::ActorSetup {
            item_user: Some(resonance_battle::item::User {
                motion: None,
                quick: self.has(ex::QUICK_ITEM),
            }),
            extended_overlimit: self.has(ex::EXTENDED_OVERLIMIT),
            aerial_spells: self.has(ex::AERIAL_SPELL),
            arte_chain_limit: self.arte_chain_limit,
            spell_charge: self.spell_charge.clone(),
            ..Default::default()
        }
    }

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
            |effect| self.has(effect),
            formation,
        )
    }

    /// Refresh gear layers without replacing live condition clocks or profile layers.
    pub(super) fn equipment_attributes(
        self,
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
                current,
                member.ailments,
                &member.queued_buffs,
                &self.gear,
                self.attributes.recovery.boost,
            )?
        } else {
            self.gear.refresh(current)?
        };
        Ok((self.attributes, conditions))
    }
}

pub(super) fn actor(
    loadout: Loadout,
    member: &Member,
    control: Control,
    position: [f32; 3],
    heading: f32,
) -> Result<Actor> {
    let (attributes, conditions) =
        loadout.equipment_attributes(member, &Default::default(), true)?;
    requirements! {
        "invalid party battle vitals" => attributes.max_hp > 0,
            i32::from(member.hp) <= attributes.max_hp, member.tp <= attributes.max_tp;
        "invalid battle placement" => position.iter().all(|v| v.is_finite()), heading.is_finite();
    }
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
        use crate::battle::fixtures::{Source, asset_root, native_battle, native_member};
        use crate::menu_fixture::write;
        use resonance_battle::conditions::{
            Condition::{
                AilmentResistance, AttackUp, CastingSpeed, Curse, Paralysis, PoisonMild,
                RegenerateHp,
            },
            ConditionSet,
        };
        use resonance_battle::{ActorId, BattleInput, EquipmentReplacement};
        use resonance_content::{battle_profile, library::Library};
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
            intrinsic: AilmentResistance.into(),
            immunities: Paralysis.into(),
            hp_regeneration: 1,
            ..Default::default()
        };
        let modification = crate::common::temporary_mod()?;
        write(modification.path(), &profile_key.entry_path(), &lloyd)?;
        write(modification.path(), &accessory.entry_path(), &item)?;
        let library = Library::open_paths(&root, &[modification.path().to_owned()])?;
        let source = Source::from_library(&library)?;
        let data = source.session.as_ref();
        let mut party = source.party(&[1])?;
        let index = native_member(&party, data, 1)?;
        party.members[index].equipment = [Some(weapon), None, None, None, None, Some(accessory)];
        party.members[index].ailments.poison = resonance_events::party::Poison::Mild;
        party.members[index].ex_skills = std::array::from_fn(|_| None);
        let inputs = source.capture(&party, 1)?;
        let member = inputs
            .prepare_party_members([Setup::stationary(1)], resonance_battle::ResourceId(100))?
            .remove(0);
        observe!("actor collider";
            member.actor.body.collider => Some(resonance_battle::Collider::standing(42., 180.));
            member.actor.body_radius() => 42. * member.actor.body.scale;
            member.actor.body_top() => 180. * member.actor.body.scale;
        );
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
        let (attributes, conditions) = loadout(&party.members[index], data)?.equipment_attributes(
            &party.members[index],
            &before,
            false,
        )?;
        battle.replace_equipment_batch(vec![EquipmentReplacement {
            actor: ActorId::from_index(0)?,
            attributes,
            conditions,
            equipment: None,
        }])?;
        let after = &battle.actors()[0].conditions;
        observe!("retained conditions";
            after.effective() => profile.union(ConditionSet::of(&[AttackUp, PoisonMild]));
            after.immunity() => ConditionSet::of(&[Paralysis, Curse]);
            after.active_effects() => before.active_effects();
            after.periodic_effects().len() => 1;
            after.periodic_effects()[0] => before.periodic_effects()[0];
        );
        Ok(())
    }
}
