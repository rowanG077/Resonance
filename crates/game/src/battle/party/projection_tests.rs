//! Gear projection against the same real metadata namespace used by menu tests.
use super::*;
use crate::battle::results::test_support::{
    description, effect, equipped, native_battle, native_session, skill,
};
use crate::menu_fixture as source;
use resonance_content::{battle_profile::Species, ex_skills::Key as Skill};

use resonance_battle::conditions::ConditionSet;
use resonance_battle::{Element, EquipmentReplacement, PreparedBattle, conditions};
use resonance_content::menu_data::{
    CompoundExSkill, EquipmentAilment, ExEffect, Technique, TpDiscount,
};
use source::{arte, character, item};

fn properties(
    menus: &mut MenuData,
    id: u16,
) -> &mut resonance_content::menu_data::EquipmentProperties {
    &mut menus.items[&item(id)].properties
}
fn gear<const N: usize>(ids: [u16; N]) -> [Option<resonance_content::items::Key>; N] {
    ids.map(|id| (id != 0).then(|| item(id)))
}

fn fixture() -> Result<(MenuData, Member)> {
    let data = native_session();
    let menus = data.rules.as_deref().unwrap();
    let mut party = Party::new(data, Default::default())?;
    let mut member = party.members.remove(0);
    member.equipment = std::array::from_fn(|_| None);
    member.experience = 0;
    member.ex_gems = [5; 4];
    member.base_stats = [100, 40, 1000, 500, 300, 200, 400];
    member.hp = 37;
    member.tp = 9;
    member.luck = 1;
    Ok((menus.clone(), member))
}

// A changed content view rebinds immutable rules through the production Party API.
fn bound_loadout(menus: &MenuData, member: &Member) -> Result<Loadout> {
    let mut data = native_session().clone();
    data.rules = Some(Arc::new(menus.clone()));
    let mut party = Party::new(&data, Default::default())?;
    party.members = vec![member.clone()];
    party.bind_rules(&data);
    super::loadout(menus, &party.members[0], &data)
}
fn projected_actor(menus: &MenuData, member: &Member) -> Result<Actor> {
    actor(
        &bound_loadout(menus, member)?,
        member,
        Control::Manual,
        [0.; 3],
        0.,
    )
}

fn compound(menus: &mut MenuData, member: &Member, key: Skill) {
    let board = menus
        .ex_skills
        .characters
        .get_mut(&member.character)
        .unwrap();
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

#[test]
fn costume_titles_do_not_prevent_battle_loadouts() -> Result<()> {
    let (mut menus, mut member) = fixture()?;
    menus.titles.get_mut(&member.title).unwrap().costume = Some(
        resonance_content::costumes::Key::new("costumes/projection-alt")?,
    );
    member.costume = resonance_content::costumes::Key::new("costumes/projection-alt")?;
    bound_loadout(&menus, &member)?;
    member.title = resonance_content::titles::Key::new("titles/missing")?;
    assert!(bound_loadout(&menus, &member).is_err());
    Ok(())
}

#[test]
fn gear_bonuses_saturate_and_weapon_species_uses_only_the_primary_weapon() -> Result<()> {
    let (mut menus, mut member) = fixture()?;
    member.equipment = gear([1, 2, 3, 4, 5, 6]);
    for id in 1..=6 {
        properties(&mut menus, id).critical_chance_bonus = 50;
    }
    for (id, species) in [(1, Species::Human), (2, Species::Plant)] {
        let gear = properties(&mut menus, id);
        gear.species_bonus = Some(species);
        gear.neutral_resistance = 64;
        gear.resistance.insert(Element::Fire, 64);
    }
    let attributes = bound_loadout(&menus, &member)?.attributes;
    assert_eq!(attributes.damage.weapon_species, Some(Species::Human));
    assert_eq!(attributes.damage.critical_chance_bonus, 100);
    assert_eq!(attributes.affinities[0], Affinity::Absorb);
    assert_eq!(
        attributes.affinities[1 + Element::Fire as usize],
        Affinity::Absorb
    );
    properties(&mut menus, 1).species_bonus = None;
    assert_eq!(
        bound_loadout(&menus, &member)?
            .attributes
            .damage
            .weapon_species,
        None
    );
    properties(&mut menus, 1).unsupported_modifier = true;
    assert!(bound_loadout(&menus, &member).is_err());
    Ok(())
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
        assert_eq!(
            [
                damage.physical_damage_boost,
                damage.physical_damage_reduction,
                damage.magic_damage_boost
            ],
            expected
        );
    }
    let current = projected_actor(&menus, &member)?;
    let mut battle = native_battle(vec![current])?;
    let id = battle.actor_ids().next().unwrap();
    member.equipment[4..].clone_from_slice(&gear([2, 0]));
    let (attributes, conditions) = bound_loadout(&menus, &member)?.equipment_attributes(
        &member,
        &battle.actors()[0].conditions,
        false,
    )?;
    battle.replace_equipment_batch(vec![EquipmentReplacement {
        actor: id,
        attributes,
        conditions,
        equipment: None,
    }])?;
    let live = &battle.actors()[0];
    assert!(live.equipment.damage.physical_damage_reduction);
    assert!(
        !live.equipment.damage.physical_damage_boost && !live.equipment.damage.magic_damage_boost
    );
    assert_eq!((live.hp, live.tp), (37, 9));
    Ok(())
}

#[test]
fn equipped_compounds_supply_critical_and_cost_traits_without_learned_history() -> Result<()> {
    let (mut menus, mut member) = fixture()?;
    for id in [69, 75] {
        compound(&mut menus, &member, skill(id));
    }
    let cost_skill = menus.ex_skills.skills.get_mut(&skill(75)).unwrap();
    cost_skill.save_point_tp_cost = Some(2);
    member.equipment[0] = Some(item(1));
    properties(&mut menus, 1).critical_chance_bonus = 92;
    member.ex_skills = equipped([1, 2, 0, 0]);
    let equipped = bound_loadout(&menus, &member)?;
    assert_eq!(equipped.attributes.damage.critical_chance_bonus, 97);
    assert!(equipped.attributes.tp_cost_reduction);
    assert_eq!(member.technique_cost(&menus, &arte(1), true), 2);
    properties(&mut menus, 1).critical_chance_bonus = 100;
    assert_eq!(
        bound_loadout(&menus, &member)?
            .attributes
            .damage
            .critical_chance_bonus,
        100
    );
    member.compound_ex_skills.extend([skill(69), skill(75)]);
    properties(&mut menus, 1).critical_chance_bonus = 92;
    member.ex_skills[1] = None;
    let removed = bound_loadout(&menus, &member)?;
    assert!(!removed.attributes.tp_cost_reduction);
    assert_eq!(removed.attributes.damage.critical_chance_bonus, 92);
    Ok(())
}

#[test]
fn slasher_uses_the_equipped_dolls_skills_and_respects_profile_limits() -> Result<()> {
    use resonance_content::session::{NARIKIRI_KIND, NARIKIRI_SLOT};
    let mut data = native_session().clone();
    let doll = item(7);
    data.items.get_mut(&doll).unwrap().equipment_kind = Some(NARIKIRI_KIND);
    let menus = Arc::make_mut(data.rules.as_mut().unwrap());
    for (id, effect) in [(1, ex::SIX_HIT_COMBO), (100, ex::SUPER_BLAST)] {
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
    let form = serde_json::from_value(serde_json::json!({
        "model":"battle/party/test", "profile":"battle/profiles/test",
        "artes":[arte(1)], "guard":arte(1), "shortcuts":[null,null,null,null],
        "normal_combo_limit":4,
        "ex_skills":{"name":"Test", "board":board,
            "initial":[skill(2),skill(75),skill(101),skill(102)]}
    }))?;
    let item = menus.items.get_mut(&doll).unwrap();
    item.category = ItemCategory::Doll;
    item.properties.battle_form = Some(form);
    let mut party = Party::new(&data, Default::default())?;
    party.items.insert(doll.clone(), 1);
    let project = |party: &Party, arte_chain_limit| -> Result<_> {
        let combat = Combat {
            arte_chain_limit,
            ..Default::default()
        };
        let loadout = profile_loadout(data.rules.as_ref().unwrap(), &party.members[0], combat)?;
        let gear = loadout.attributes;
        Ok((
            gear.normal_combo_limit,
            loadout.arte_chain_limit,
            gear.combo_traits.super_blast,
        ))
    };
    party.members[0].ex_gems = [1, 0, 0, 0];
    party.members[0].ex_skills = equipped([1, 0, 0, 0]);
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

fn add_skill(menus: &mut MenuData, capability: ExEffect) {
    let mut row = menus.ex_skills.skills[&skill(1)].clone();
    row.effects.insert(capability);
    menus.ex_skills.skills.insert(effect(capability), row);
}

#[test]
fn spell_charge_is_available_to_each_character_that_equips_it() -> Result<()> {
    let (mut menus, mut member) = fixture()?;
    add_skill(&mut menus, ex::SPELL_CHARGE);
    member.ex_skills = [None, None, None, Some(effect(ex::SPELL_CHARGE))];
    for character in [Character::Genis, Character::Zelos, Character::Kratos] {
        select_owner(&mut member, character.raw());
        assert!(bound_loadout(&menus, &member)?.spell_charge.is_some());
        for automatic in [false, true] {
            let combat = Combat {
                automatic_spell_charge: automatic,
                ..Default::default()
            };
            let charge = profile_loadout(&menus, &member, combat)?
                .spell_charge
                .unwrap();
            assert!(charge.enabled);
            assert_eq!(charge.automatic, automatic);
        }
    }
    Ok(())
}

#[test]
fn seal_and_aerial_compounds_follow_equipped_recipes_without_spell_charge() -> Result<()> {
    let (mut menus, mut member) = fixture()?;
    for skill in [
        ex::LIFE_DRAIN,
        ex::SPIRIT_DRAIN,
        ex::AERIAL_SPELL,
        ex::CHARGE_GUARD_BREAK,
    ] {
        add_skill(&mut menus, skill);
        compound(&mut menus, &member, effect(skill));
    }
    member.ex_skills = equipped([1, 2, 0, 0]);
    let equipped = bound_loadout(&menus, &member)?;
    assert!(equipped.attributes.recovery.life_drain);
    assert!(equipped.attributes.recovery.spirit_drain);
    assert!(equipped.aerial_spells);
    assert!(!equipped.attributes.damage.charge_guard_break);
    assert!(equipped.spell_charge.is_none());
    member.ex_skills[1] = None;
    let removed = bound_loadout(&menus, &member)?;
    assert!(!removed.attributes.recovery.life_drain);
    assert!(!removed.attributes.recovery.spirit_drain);
    assert!(!removed.aerial_spells);
    member.ex_skills[1] = Some(effect(ex::CHARGE_GUARD_BREAK));
    let direct = bound_loadout(&menus, &member)?;
    assert!(direct.attributes.damage.charge_guard_break);
    Ok(())
}

#[test]
fn movement_ignores_empty_items_and_combines_dash_with_heavy_boots() -> Result<()> {
    let (mut menus, mut member) = fixture()?;
    properties(&mut menus, 7).movement_bonus = 1;
    assert!(member.equipment.iter().all(Option::is_none));
    properties(&mut menus, 1).movement_bonus = -1;
    properties(&mut menus, 1)
        .ailments
        .insert(EquipmentAilment::Heavy);
    member.ex_skills = equipped([6, 0, 0, 0]);
    let attributes = bound_loadout(&menus, &member)?.attributes;
    assert!((attributes.speed_multiplier - 1.1).abs() < 0.0001);
    member.equipment[3] = Some(item(1));
    let (attributes, conditions) =
        bound_loadout(&menus, &member)?.equipment_attributes(&member, &Default::default(), true)?;
    assert!((attributes.speed_multiplier - 1.0).abs() < 0.0001);
    assert_eq!(
        conditions.layers().equipment_overlay,
        conditions::Condition::Heavy.into()
    );
    Ok(())
}

fn suppress(menus: &mut MenuData, shown: &str, hidden: &str) {
    let caption = menus
        .status
        .equipment_effects
        .get_mut(&description(shown))
        .unwrap();
    assert!(caption.suppresses.is_empty());
    caption.suppresses.push(description(hidden));
}

#[test]
fn caption_suppression_does_not_remove_equipment_gameplay() -> Result<()> {
    let (mut menus, mut member) = fixture()?;
    member.equipment[..2].clone_from_slice(&gear([1, 2]));
    for (id, discount, experience, name) in [
        (1, TpDiscount::Half, 50, "half-tp-cost"),
        (2, TpDiscount::Third, 100, "third-tp-cost"),
    ] {
        let props = properties(&mut menus, id);
        props.tp_discount = discount;
        props.descriptions = vec![description(name)];
        props.experience_percent = experience;
    }
    properties(&mut menus, 1).movement_bonus = 1;
    suppress(&mut menus, "half-tp-cost", "third-tp-cost");
    let gear = super::super::conditions::GearEffects::equipped(&menus, &member);
    assert_eq!(gear.movement_bonus, 1);
    assert_eq!(gear.experience_percent, 100);
    assert_eq!(
        member.equipment_captions(&menus).unwrap(),
        [&description("half-tp-cost")]
    );
    menus.techniques.insert(
        arte(1),
        Technique {
            tp: 12,
            level: 1,
            ..Default::default()
        },
    );
    let field_cost = member.technique_cost(&menus, &arte(1), false);
    assert_eq!(
        field_cost, 6,
        "discounts belong to properties, regardless of item identity"
    );
    let owner = projected_actor(&menus, &member)?;
    let action = resonance_battle::ActionDefinition {
        normal: None,
        tp_cost: 12,
        execution: resonance_battle::ActionExecution::Attack(
            resonance_battle::PreparedAttack::new(0),
        ),
    };
    let prepared =
        PreparedBattle::new(vec![(owner, Default::default())], (vec![action]).into(), 1)?;
    let id = prepared.actor_ids().next().unwrap();
    assert_eq!(
        prepared
            .finish()?
            .technique_tp_cost(id, resonance_battle::ActionKey(0)),
        Some(u32::from(field_cost))
    );
    Ok(())
}

#[test]
fn regeneration_stacks_independently_of_caption_suppression() -> Result<()> {
    let (mut menus, mut member) = fixture()?;
    member.equipment = gear([1, 2, 3, 0, 0, 0]);
    for (id, amount, name) in [
        (2, 1, "small-hp-regeneration"),
        (3, 3, "large-hp-regeneration"),
    ] {
        let props = properties(&mut menus, id);
        props.hp_regeneration = amount;
        props.descriptions = vec![description(name)];
    }
    suppress(&mut menus, "large-hp-regeneration", "small-hp-regeneration");
    assert_eq!(
        member.equipment_captions(&menus).unwrap(),
        [&description("large-hp-regeneration")]
    );
    let (_, conditions) =
        bound_loadout(&menus, &member)?.equipment_attributes(&member, &Default::default(), true)?;
    assert_eq!(
        conditions.gear_regeneration(),
        conditions::GearRegeneration {
            hp_percent: 4,
            tp_percent: 0
        }
    );
    for (hp, tp, recovery) in [
        (true, false, conditions::Condition::KillHpRecovery),
        (false, true, conditions::Condition::KillTpRecovery),
    ] {
        properties(&mut menus, 1).kill_hp_recovery = hp;
        properties(&mut menus, 1).kill_tp_recovery = tp;
        let (_, conditions) = bound_loadout(&menus, &member)?.equipment_attributes(
            &member,
            &Default::default(),
            true,
        )?;
        assert_eq!(
            conditions.layers().intrinsic,
            ConditionSet::of(&[conditions::Condition::RegenerateHp, recovery])
        );
    }
    Ok(())
}

#[test]
fn actor_projection_keeps_saved_overlimit_and_clamps_negative_luck() -> Result<()> {
    let (mut menus, mut member) = fixture()?;
    member.equipment[0] = Some(item(1));
    menus.items[&item(1)].equipment_stats[6] = -10;
    for value in [0, 99, 100] {
        member.overlimit = value;
        let projected = projected_actor(&menus, &member)?;
        assert_eq!(projected.overlimit.charge(), u16::from(value) * 10);
        assert_eq!(projected.equipment.luck, 0);
        assert!(!projected.overlimit.is_active());
    }
    for value in [101, 125, 255] {
        member.overlimit = value;
        assert!(bound_loadout(&menus, &member).is_err());
    }
    // Unbound saves must use the explicit character's compound rules for luck too.
    member.overlimit = 0;
    member.luck = 15;
    member.ex_skills = equipped([1, 2, 0, 0]);
    select_owner(&mut member, 2);
    compound(&mut menus, &member, skill(69));
    let luck = menus.ex_skills.skills.get_mut(&skill(69)).unwrap();
    luck.stat_bonuses
        .push(resonance_content::menu_data::ExStatBonus {
            stat: resonance_content::menu_data::ExStat::Luck,
            percent: 10,
        });
    assert_eq!(bound_loadout(&menus, &member)?.attributes.luck, 7);
    member.compound_ex_skills.insert(skill(69));
    let saved = serde_json::to_value(&member)?;
    let mut wrong_owner = member.clone();
    select_owner(&mut wrong_owner, 1);
    assert!(bound_loadout(&menus, &wrong_owner).is_err());
    assert_eq!(bound_loadout(&menus, &member)?.attributes.luck, 7);
    assert_eq!(serde_json::to_value(&member)?, saved);
    member.ex_skills[1] = None;
    assert_eq!(bound_loadout(&menus, &member)?.attributes.luck, 5);
    Ok(())
}

#[test]
fn rescue_equipment_uses_capabilities_and_retains_consumption_slot_order() -> Result<()> {
    use resonance_battle::RescueEquipment;
    use resonance_content::menu_data::EquipmentRescue;
    let (mut menus, mut member) = fixture()?;
    member.equipment = gear([0, 0, 0, 1, 2, 3]);
    properties(&mut menus, 1).rescue = Some(EquipmentRescue::Consumable);
    properties(&mut menus, 2).rescue = Some(EquipmentRescue::Chance);
    properties(&mut menus, 3).rescue = Some(EquipmentRescue::Consumable);
    assert_eq!(
        bound_loadout(&menus, &member)?
            .attributes
            .recovery
            .lethal
            .equipment,
        [
            Some(RescueEquipment::Consumable(5)),
            Some(RescueEquipment::Consumable(3)),
            Some(RescueEquipment::Chance)
        ]
    );
    Ok(())
}

#[test]
fn devils_arms_display_matches_combat_without_changing_the_saved_base() -> Result<()> {
    let (mut menus, mut member) = fixture()?;
    properties(&mut menus, 1).kills_damage = true;
    menus.items[&item(2)].equipment_stats = [400, 350, 0, 0, 0, 0, 0];
    // The display must continue past the ordinary equipment stat cap, as combat does.
    for character in Character::ALL {
        select_owner(&mut member, character.raw());
        for strength in [1000, 30000] {
            member.base_stats[2] = strength;
            for weapon in [1, 2] {
                member.equipment[0] = Some(item(weapon));
                let saved = serde_json::to_value(&member)?;
                let base = member.stats(&menus);
                let loadout = bound_loadout(&menus, &member)?;
                for unlocked in [false, true] {
                    for kills in [0, 255, 256, 1234, 5000] {
                        let display = crate::menu::stats::Projection::new(
                            unlocked,
                            &(1..=9).map(|id| (self::character(id), kills)).collect(),
                        )
                        .member(&menus, &member);
                        let combat = loadout.battle_stats(&[], unlocked, kills);
                        assert_eq!(i32::from(display.slash), combat.slash);
                        assert_eq!(i32::from(display.thrust), combat.thrust);
                        assert_eq!(display.strength, base.strength);
                        assert_eq!(display.defense, base.defense);
                        assert_eq!(member.stats(&menus), base);
                        assert_eq!(serde_json::to_value(&member)?, saved);
                    }
                }
            }
        }
    }
    Ok(())
}

#[test]
fn devils_arms_previews_and_item_values_share_the_character_bonus() -> Result<()> {
    use crate::menu::stats::Projection;
    let (mut menus, mut member) = fixture()?;
    properties(&mut menus, 1).kills_damage = true;
    menus.items[&item(1)].equipment_stats = [0, 0, -40, 10, -20, 60, -30];
    menus.items[&item(2)].equipment_stats = [400, 350, 0, 0, 0, 0, 0];
    let kills = [101, 202, 303, 404, 505, 606, 707, 808, 909]
        .into_iter()
        .enumerate()
        .map(|(id, kills)| (character(id as u8 + 1), kills))
        .collect();
    let stats = Projection::new(true, &kills);
    for (owner, kills) in [(6, 606), (9, 909)] {
        select_owner(&mut member, owner);
        member.equipment[0] = Some(item(2));
        let saved = serde_json::to_value(&member)?;
        let current = stats.member(&menus, &member);
        let preview = stats.preview_equipment(&menus, &member, 0, Some(&item(1)));
        assert_eq!(preview.slash, current.strength + kills);
        assert_eq!(
            stats.equipment(&menus.items[&item(1)], Some(&member.character)),
            [i32::from(kills), i32::from(kills), -40, 10, -20, 60, -30,]
        );
        member.equipment[0] = Some(item(1));
        assert_eq!(stats.member(&menus, &member), preview);
        assert_eq!(
            stats.preview_equipment(&menus, &member, 0, Some(&item(2))),
            current
        );
        // Changing armor keeps the equipped weapon's bonus.
        assert_eq!(stats.preview_equipment(&menus, &member, 1, None), preview);
        member.equipment[0] = Some(item(2));
        assert_eq!(serde_json::to_value(&member)?, saved);
    }
    Ok(())
}

#[test]
fn shared_weapon_item_stats_require_an_explicit_wielder() -> Result<()> {
    use crate::menu::stats::Projection;
    let (mut menus, _) = fixture()?;
    properties(&mut menus, 1).kills_damage = true;
    let kills: std::collections::BTreeMap<_, _> = [(character(6), 123), (character(9), 987)].into();
    for unlocked in [false, true] {
        let stats = Projection::new(unlocked, &kills);
        for (wielder, bonus) in [
            (None, 0),
            (Some(character(6)), 123),
            (Some(character(9)), 987),
        ] {
            let item = &menus.items[&item(1)];
            assert_eq!(
                stats.equipment(item, wielder.as_ref())[0],
                if unlocked { bonus } else { 0 },
                "wielder {wielder:?}, unlocked {unlocked}"
            );
        }
    }
    Ok(())
}
