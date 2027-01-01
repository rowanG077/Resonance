//! Gear projection against the same real metadata namespace used by menu tests.
use super::*;
use crate::battle::fixtures::{
    description, effect, equipped, native_battle, native_session, skill,
};
use crate::menu_fixture as source;
use resonance_content::{battle_profile::Species, ex_skills::Key as Skill};

use crate::menu::stats::Projection;
use resonance_battle::conditions::{Condition, ConditionSet};
use resonance_battle::{
    ActionDefinition, ActionKey, Element, EquipmentAttributes, EquipmentReplacement,
    PreparedAttack, PreparedBattle, RescueEquipment, conditions,
};
use resonance_content::menu_data::{EquipmentProperties, EquipmentRescue, ExStat, ExStatBonus};

use resonance_content::menu_data::{CompoundExSkill, ExEffect, TpDiscount};
use source::{arte, character, item};

fn properties(menus: &mut MenuData, id: u16) -> &mut EquipmentProperties {
    &mut menus.items[&item(id)].properties
}
fn gear<const N: usize>(ids: [u16; N]) -> [Option<resonance_content::items::Key>; N] {
    ids.map(|id| (id != 0).then(|| item(id)))
}

fn fixture() -> Result<(MenuData, Member)> {
    let data = native_session();
    let menus = data.rules.as_ref();
    let mut party = Party::new(data, Default::default())?;
    let mut member = party.members.remove(0);
    member.equipment = std::array::from_fn(|_| None);
    member.experience = 0;
    member.training.ex_gems = [5; 4];
    member.base_stats = [100, 40, 1000, 500, 300, 200, 400];
    member.hp = 37;
    member.tp = 9;
    member.luck = 1;
    Ok((menus.clone(), member))
}

// A changed content view rebinds immutable rules through the production Party API.
fn bound_loadout(menus: &MenuData, member: &Member) -> Result<Loadout> {
    let mut data = native_session().clone();
    data.rules = Arc::new(menus.clone());
    let mut party = Party::new(&data, Default::default())?;
    *party.members = vec![member.clone()];
    party.bind_rules(&data);
    super::loadout(&party.members[0], &data)
}
fn projected_actor(menus: &MenuData, member: &Member) -> Result<Actor> {
    let loadout = bound_loadout(menus, member)?;
    loadout.standing(member)
}

fn entry(
    menus: &MenuData,
    member: &Member,
) -> Result<(EquipmentAttributes, conditions::Conditions)> {
    let actor = projected_actor(menus, member)?;
    Ok((actor.equipment, actor.conditions))
}

fn compound(menus: &mut MenuData, member: &Member, key: Skill) {
    let boards = &mut menus.ex_skills.characters;
    let board = boards.get_mut(&member.character).unwrap();
    board.compounds.insert(
        key,
        CompoundExSkill {
            required: vec![skill(1), skill(2)],
        },
    );
}

fn select_owner(member: &mut Member, id: u8) {
    member.character = character(id);
    member.title = resonance_content::titles::Key::new(format!("titles/test-{id}")).unwrap();
    member.costume = resonance_content::costumes::Key::new(format!("costumes/test-{id}")).unwrap();
}

resonance_content::scenarios! {
    costume_titles_do_not_prevent_battle_loadouts((menus, member) = fixture()?) {
        {
            let costume = resonance_content::costumes::Key::new("costumes/projection-alt")?;
            menus.titles.get_mut(&member.title).unwrap().costume = Some(costume.clone());
            member.costume = costume;
        } => [bound_loadout(menus, member).is_ok()];
        { member.title = resonance_content::titles::Key::new("titles/missing")?; }
            => [bound_loadout(menus, member).is_err()];
    }

    gear_bonuses_saturate_and_weapon_species_uses_only_the_primary_weapon(
        (menus, member) = fixture()?
    ) {
        {
            member.equipment = gear([1, 2, 3, 4, 5, 6]);
            for id in 1..=6 {
                properties(menus, id).critical_chance_bonus = 50;
            }
            for (id, species) in [(1, Species::Human), (2, Species::Plant)] {
                let piece = properties(menus, id);
                piece.species_bonus = Some(species);
                piece.neutral_resistance = 64;
                piece.resistance.insert(Element::Fire, 64);
            }
            let stats = bound_loadout(menus, member)?.attributes;
        } => [
            stats.damage.weapon_species => Some(Species::Human),
            stats.damage.critical_chance_bonus => 100,
            stats.affinities[0] => Affinity::Absorb,
            stats.affinities[1 + Element::Fire as usize] => Affinity::Absorb,
        ];
        { properties(menus, 1).species_bonus = None; }
            => [bound_loadout(menus, member)?.attributes.damage.weapon_species => None];
        { properties(menus, 1).unsupported_modifier = true; }
            => [bound_loadout(menus, member).is_err()];
    }

    equipped_compounds_supply_critical_and_cost_traits_without_learned_history(
        (menus, member) = fixture()?
    ) {
        {
            for id in [69, 75] {
                compound(menus, member, skill(id));
            }
            menus.ex_skills.skills.get_mut(&skill(75)).unwrap().save_point_tp_cost = Some(2);
            member.equipment[0] = Some(item(1));
            properties(menus, 1).critical_chance_bonus = 92;
            member.training.ex_skills = equipped([1, 2, 0, 0]);
            let stats = bound_loadout(menus, member)?.attributes;
        } => [
            stats.damage.critical_chance_bonus => 97,
            stats.ex.has(ExEffect::TpCostReduction),
            member.technique_cost(menus, &arte(1), true) => 2,
        ];
        { properties(menus, 1).critical_chance_bonus = 100; }
            => [bound_loadout(menus, member)?.attributes.damage.critical_chance_bonus => 100];
        {
            member.training.compound_ex_skills.extend([skill(69), skill(75)]);
            properties(menus, 1).critical_chance_bonus = 92;
            member.training.ex_skills[1] = None;
            let stats = bound_loadout(menus, member)?.attributes;
        } => [!stats.ex.has(ExEffect::TpCostReduction), stats.damage.critical_chance_bonus => 92];
    }

    movement_ignores_empty_items_and_combines_dash_with_heavy_boots((menus, member) = fixture()?) {
        { properties(menus, 7).movement_bonus = 1; }
            => [member.equipment.iter().all(Option::is_none)];
        {
            let boots = properties(menus, 1);
            boots.movement_bonus = -1;
            boots.ailments.insert(Condition::Heavy);
            member.training.ex_skills = equipped([6, 0, 0, 0]);
            let dash = bound_loadout(menus, member)?.attributes;
        } => [(dash.speed_multiplier - 1.1).abs() < 0.0001];
        {
            member.equipment[3] = Some(item(1));
            let (stats, conditions) = entry(menus, member)?;
        } => [
            (stats.speed_multiplier - 1.0).abs() < 0.0001,
            conditions.layers().equipment_overlay => Condition::Heavy.into(),
        ];
    }

    rescue_equipment_uses_capabilities_and_retains_consumption_slot_order(
        (menus, member) = fixture()?
    ) {
        {
            use RescueEquipment::{Chance, Consumable};
            member.equipment = gear([0, 0, 0, 1, 2, 3]);
            properties(menus, 1).rescue = Some(EquipmentRescue::Consumable);
            properties(menus, 2).rescue = Some(EquipmentRescue::Chance);
            properties(menus, 3).rescue = Some(EquipmentRescue::Consumable);
            let stats = bound_loadout(menus, member)?.attributes;
        } => [stats.rescue => [Consumable(5), Consumable(3), Chance].map(Some)];
    }
}

#[test]
fn damage_rings_rebuild_without_stacking_and_keep_live_vitals() -> Result<()> {
    let (mut menus, mut member) = fixture()?;
    properties(&mut menus, 1).physical_damage_boost = true;
    properties(&mut menus, 2).physical_damage_reduction = true;
    properties(&mut menus, 3).magic_damage_boost = true;
    for (items, expected) in [
        ([1, 1], [true, false, false]),
        ([2, 2], [false, true, false]),
        ([3, 3], [false, false, true]),
        ([1, 3], [true, false, true]),
    ] {
        member.equipment[4..].clone_from_slice(&gear(items));
        let damage = bound_loadout(&menus, &member)?.attributes.damage;
        observe!(format_args!("ring pair {items:?}");
            damage.physical_damage_boost => expected[0];
            damage.physical_damage_reduction => expected[1];
            damage.magic_damage_boost => expected[2];
        );
    }
    let current = projected_actor(&menus, &member)?;
    let mut battle = native_battle(vec![current])?;
    let id = battle.actor_ids().next().unwrap();
    member.equipment[4..].clone_from_slice(&gear([2, 0]));
    let loadout = bound_loadout(&menus, &member)?;
    let (attributes, conditions) = loadout.refresh(&battle.actors()[0].conditions);
    battle.replace_equipment_batch(vec![EquipmentReplacement {
        actor: id,
        attributes,
        conditions,
        equipment: None,
    }])?;
    let live = &battle.actors()[0];
    observe!("replaced rings";
        live.equipment.damage.physical_damage_reduction;
        !live.equipment.damage.physical_damage_boost;
        !live.equipment.damage.magic_damage_boost;
        (live.hp, live.tp) => (37,9);
    );
    Ok(())
}

#[test]
fn slasher_uses_the_equipped_dolls_skills_and_respects_profile_limits() -> Result<()> {
    use resonance_content::session::NARIKIRI_SLOT;
    let mut data = native_session().clone();
    let doll = item(7);
    let menus = Arc::make_mut(&mut data.rules);
    for (id, effect) in [(1, ExEffect::SixHitCombo), (100, ExEffect::SuperBlast)] {
        let row = menus.ex_skills.skills.get_mut(&skill(id)).unwrap();
        row.effects.insert(effect);
    }
    let mut board = menus.ex_skills.characters[&character(1)].clone();
    board.compounds.insert(
        skill(100),
        CompoundExSkill {
            required: vec![skill(1), skill(103)],
        },
    );
    crate::battle::fixtures::doll(&mut menus.items[&doll], board)?;
    let mut party = Party::new(&data, Default::default())?;
    party.items.insert(doll.clone(), 1);
    let project = |party: &Party, arte_chain_limit| -> Result<_> {
        let combat = Combat {
            arte_chain_limit,
            ..Default::default()
        };
        let loadout = profile_loadout(
            &data.rules,
            &party.members[0],
            combat,
            &mut Default::default(),
        )?;
        let gear = loadout.attributes;
        Ok((
            gear.normal_combo_limit,
            loadout.arte_chain_limit,
            gear.ex.has(ExEffect::SuperBlast),
        ))
    };
    party.members[0].training.ex_gems = [1, 0, 0, 0];
    party.members[0].training.ex_skills = equipped([1, 0, 0, 0]);
    assert_eq!(project(&party, None)?, (6, None, false));
    assert!(party.equip_slot(&data, 0, NARIKIRI_SLOT, Some(&doll))?);
    assert_eq!(project(&party, None)?, (4, None, false));
    party.set_ex_skill(&data, 0, 0, &skill(1)).unwrap();
    assert_eq!(project(&party, None)?, (6, Some(3), false));
    for limit in [2, 5] {
        assert_eq!(project(&party, Some(limit))?, (6, Some(limit), false));
    }
    party.set_ex_skill(&data, 0, 3, &skill(103)).unwrap();
    assert_eq!(project(&party, None)?, (6, Some(3), true));
    Ok(())
}

/// Grant direct or compound skills using the same projected level-1 gem.
fn grant(menus: &mut MenuData, capability: ExEffect) -> Skill {
    let skills = &mut menus.ex_skills.skills;
    let mut row = skills[&skill(1)].clone();
    row.effects.insert(capability);
    let id = effect(capability);
    skills.insert(id.clone(), row);
    id
}

/// Both caption cases install two competing descriptions on the same actor.
/// Only the winning description is visible. Gameplay combines their properties.
fn competing_captions(visible: &str, hidden: &str, slots: [u16; 2]) -> Result<(MenuData, Member)> {
    let (mut menus, mut member) = fixture()?;
    for id in [1, slots[0], slots[1]] {
        member.equipment[usize::from(id - 1)] = Some(item(id));
    }
    for (id, name) in slots.into_iter().zip([visible, hidden]) {
        properties(&mut menus, id).descriptions = vec![description(name)];
    }
    let caption = menus.status.get_mut(&description(visible))?;
    assert!(caption.suppresses().is_empty());
    *caption =
        resonance_content::items::Description::new(visible.into(), vec![description(hidden)]);
    Ok((menus, member))
}

resonance_content::scenarios! {
    spell_charge_is_available_to_each_character_that_equips_it(
        (menus, member) = fixture()?;
        owner in [Character::Genis, Character::Zelos, Character::Kratos]
    ) {
        {
            member.training.ex_skills = [None, None, None, Some(grant(menus, ExEffect::SpellCharge))];
            select_owner(member, owner.raw());
        } => [bound_loadout(menus, member)?.spell_charge.is_some()];
        {
            let charge = |automatic_spell_charge| -> Result<_> {
                let combat = Combat { automatic_spell_charge, ..Default::default() };
                let charge = profile_loadout(menus, member, combat, &mut Default::default())?.spell_charge.unwrap();
                Ok((charge.enabled, charge.automatic))
            };
        } => [charge(false)? => (true, false), charge(true)? => (true, true)];
    }

    seal_and_aerial_compounds_follow_equipped_recipes_without_spell_charge(
        (menus, member) = fixture()?
    ) {
        {
            for skill in [ExEffect::LifeDrain, ExEffect::SpiritDrain, ExEffect::AerialSpell, ExEffect::ChargeGuardBreak] {
                let key = grant(menus, skill);
                compound(menus, member, key);
            }
            member.training.ex_skills = equipped([1, 2, 0, 0]);
            let on = bound_loadout(menus, member)?;
        } => [
            on.attributes.ex.has(ExEffect::LifeDrain), on.attributes.ex.has(ExEffect::SpiritDrain), on.setup().aerial_spells,
            !on.attributes.ex.has(ExEffect::ChargeGuardBreak), on.spell_charge.is_none(),
        ];
        {
            member.training.ex_skills[1] = None;
            let off = bound_loadout(menus, member)?;
        } => [!off.attributes.ex.has(ExEffect::LifeDrain), !off.attributes.ex.has(ExEffect::SpiritDrain), !off.setup().aerial_spells];
        {
            member.training.ex_skills[1] = Some(effect(ExEffect::ChargeGuardBreak));
        } => [bound_loadout(menus, member)?.attributes.ex.has(ExEffect::ChargeGuardBreak)];
    }

    caption_suppression_does_not_remove_equipment_gameplay(
        (menus, member) = competing_captions("half-tp-cost", "third-tp-cost", [1, 2])?
    ) {
        {
            for (id, discount, experience) in [(1, TpDiscount::Half, 50), (2, TpDiscount::Third, 100)] {
                let props = properties(menus, id);
                props.tp_discount = discount;
                props.experience_percent = experience;
            }
            properties(menus, 1).movement_bonus = 1;
            let gear = super::super::conditions::GearEffects::equipped(menus, member)?;
        } => [
            gear.movement_bonus => 1,
            gear.experience_percent => 100,
            member.equipment_captions(menus).unwrap() => [&description("half-tp-cost")],
        ];
        {
            menus.techniques.insert(arte(1), resonance_content::arte::document::Entry::fixture(12,1));
            let field = member.technique_cost(menus, &arte(1), false);
            let owner = projected_actor(menus, member)?;
            let attack = ActionDefinition::attack(PreparedAttack::new(0), 12);
            let prepared = PreparedBattle::new(vec![(owner, Default::default())], vec![attack].into(), 1)?;
            let id = prepared.actor_ids().next().unwrap();
        } => [
            field => 6,
            prepared.finish()?.technique_tp_cost(id, ActionKey(0)) => Some(u32::from(field)),
        ];
    }

    regeneration_stacks_independently_of_caption_suppression(
        (menus, member) = competing_captions("large-hp-regeneration", "small-hp-regeneration", [3, 2])?;
        recovery in [Condition::KillHpRecovery, Condition::KillTpRecovery]
    ) {
        {
            properties(menus, 2).hp_regeneration = 1;
            properties(menus, 3).hp_regeneration = 3;
            let (_, conditions) = entry(menus, member)?;
        } => [
            member.equipment_captions(menus).unwrap() => [&description("large-hp-regeneration")],
            conditions.gear_regeneration() => conditions::GearRegeneration { hp_percent: 4, tp_percent: 0 },
        ];
        {
            properties(menus, 1).intrinsic = recovery.into();
            let (_, conditions) = entry(menus, member)?;
        } => [conditions.layers().intrinsic => ConditionSet::of(&[Condition::RegenerateHp, recovery])];
    }

    actor_projection_keeps_saved_overlimit_and_clamps_negative_luck((menus, member) = fixture()?) {
        {
            member.equipment[0] = Some(item(1));
            menus.items[&item(1)].stats.luck = -10;
            for value in [0, 99, 100] {
                member.overlimit = value;
                let projected = projected_actor(menus, member)?;
                observe!(format_args!("saved Over Limit {value}");
                    projected.overlimit.charge() => u16::from(value) * 10;
                    projected.equipment.luck => 0;
                    !projected.overlimit.is_active();
                );
            }
            for value in [101, 125, 255] {
                member.overlimit = value;
                assert!(bound_loadout(menus, member).is_err());
            }
            // Unbound saves use the explicit character's compound rules.
            member.overlimit = 0;
            member.luck = 15;
            member.training.ex_skills = equipped([1, 2, 0, 0]);
            select_owner(member, 2);
            compound(menus, member, skill(69));
            let luck = menus.ex_skills.skills.get_mut(&skill(69)).unwrap();
            luck.stat_bonuses.push(ExStatBonus { stat: ExStat::Luck, percent: 10 });
        } => [bound_loadout(menus, member)?.attributes.luck => 7];
        {
            member.training.compound_ex_skills.insert(skill(69));
            let saved = serde_json::to_value(&*member)?;
            let mut other = member.clone();
            select_owner(&mut other, 1);
        } => [
            bound_loadout(menus, &other).is_err(),
            bound_loadout(menus, member)?.attributes.luck => 7,
            serde_json::to_value(&*member)? => saved,
        ];
        { member.training.ex_skills[1] = None; } => [bound_loadout(menus, member)?.attributes.luck => 5];
    }
}

// Display, preview and combat read the same two weapons. The first uses the
// wielder's kills and the second applies ordinary equipment statistics.
resonance_content::scenarios! {
    setup {
        let (mut menus, member) = fixture()?;
        properties(&mut menus, 1).kills_damage = true;
        menus.items[&item(2)].stats = resonance_content::items::EquipmentStats {
            slash: 400,
            thrust: 350,
            ..Default::default()
        };
        let weapons = (menus, member);
    }
    devils_arms_display_matches_combat_without_changing_the_saved_base {
        let (menus, mut member) = weapons;
        for owner in Character::ALL {
            select_owner(&mut member, owner.raw());
            for (strength, weapon) in [(1000, 1), (1000, 2), (30000, 1), (30000, 2)] {
                member.base_stats[2] = strength;
                member.equipment[0] = Some(item(weapon));
                let saved = serde_json::to_value(&member)?;
                let base = member.stats(&menus);
                let loadout = bound_loadout(&menus, &member)?;
                for kills in [0, 255, 256, 1234, 5000] {
                    let scores = (1..=9).map(|id| (character(id), kills)).collect();
                    for unlocked in [false, true] {
                        let display = Projection::new(unlocked, &scores).member(&menus, &member);
                        let combat = loadout.battle_stats(&[], unlocked, kills);
                        observe!(format_args!("{owner:?}, STR {strength}, weapon {weapon}, kills {kills}, unlocked {unlocked}");
                            i32::from(display.slash) => combat.slash;
                            i32::from(display.thrust) => combat.thrust;
                            display.strength => base.strength;
                            display.defense => base.defense;
                            member.stats(&menus) => base;
                            serde_json::to_value(&member)? => saved;
                        );
                    }
                }
            }
        }
    }

    devils_arms_previews_and_item_values_share_the_character_bonus {
        let (mut menus, mut member) = weapons;
        menus.items[&item(1)].stats = resonance_content::items::EquipmentStats {
            defense: -40,
            intelligence: 10,
            accuracy: -20,
            evasion: 60,
            luck: -30,
            ..Default::default()
        };
        let scores = (1..=9).map(|id| (character(id), u16::from(id) * 101)).collect();
        let stats = Projection::new(true, &scores);
        for (owner, kills) in [(6, 606), (9, 909)] {
            select_owner(&mut member, owner);
            member.equipment[0] = Some(item(2));
            let saved = serde_json::to_value(&member)?;
            let current = stats.member(&menus, &member);
            let preview = stats.preview_equipment(&menus, &member, 0, Some(&item(1)));
            let bonus = i32::from(kills);
            observe!(format_args!("weapon preview {owner}");
                preview.slash => current.strength + kills;
                stats.equipment(&menus.items[&item(1)], Some(&member.character)) =>
                    [bonus, bonus, -40, 10, -20, 60, -30];
            );
            member.equipment[0] = Some(item(1));
            observe!("previewed stats";
                stats.member(&menus, &member) => preview;
                stats.preview_equipment(&menus, &member, 0, Some(&item(2))) => current;
                stats.preview_equipment(&menus, &member, 1, None) => preview;
            );
            member.equipment[0] = Some(item(2));
            assert_eq!(serde_json::to_value(&member)?, saved);
        }
    }

    shared_weapon_item_stats_require_an_explicit_wielder {
        let (menus, _) = weapons;
        let scores = [(character(6), 123), (character(9), 987)].into();
        for unlocked in [false, true] {
            let stats = Projection::new(unlocked, &scores);
            let weapon = &menus.items[&item(1)];
            for (owner, bonus) in [(None, 0), (Some(character(6)), 123), (Some(character(9)), 987)] {
                let actual = stats.equipment(weapon, owner.as_ref())[0];
                assert_eq!(actual, if unlocked { bonus } else { 0 }, "wielder {owner:?}, unlocked {unlocked}");
            }
        }
    }
}
