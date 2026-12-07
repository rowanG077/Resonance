use super::*;
use battle::party::Setup;
use resonance_battle::{ActorAvailability, Affinity, Control, Element};
use resonance_content::session::SessionData;
use resonance_events::party::Party;

fn snapshot() -> Result<(Files, SessionData, Party)> {
    let fixture = ColdEncounter::load()?;
    fixture.session.rules.validate()?;
    let party = fixture.party(&[1, 2, 3, 4, 9])?;
    Ok((fixture.files, Arc::unwrap_or_clone(fixture.session), party))
}

fn activate_party(members: Vec<battle::encounter::PreparedPartyMember>) -> Result<Battle> {
    stage(members.into_iter().map(|member| member.actor))?.finish()
}

fn setups(count: usize) -> Vec<Setup> {
    (0..count)
        .map(|slot| Setup {
            position: [-300. + slot as f32 * 50., 0., 0.],
            heading: 90.,
            ..PartySetup::stationary(slot as u32 + 1)
        })
        .collect()
}

#[test]
#[ignore = "requires current cooked party/item publications; no devices"]
fn cold_activation_applies_signed_technique_drift_once_to_active_candidates() -> Result<()> {
    let (files, data, mut field) = snapshot()?;
    let keys = source::formation_keys(&data, &[1, 2, 3])?;
    let mut menus = Arc::unwrap_or_clone(data.rules);
    let library = namespace(&files)?;
    let item = |id| native_key::<resonance_content::items::Entry>(&files, id);
    let skill = |id| native_key::<resonance_content::ex_skills::Skill>(&files, id);
    for (id, drift) in [(445, -1), (446, 1), (476, 2)] {
        assert_eq!(
            menus.items[&item(id)?].properties.technique_drift,
            drift,
            "item {id}"
        );
    }
    for member in &mut field.members {
        member.equipment = Default::default();
        member.ex_skills = Default::default();
        member.technique_balance = 0;
    }
    field.members[0].equipment[4..].clone_from_slice(&[Some(item(445)?), Some(item(476)?)]);
    field.members[0].ex_skills = native_slots(&files, [1, 2, 3, 5])?; // +1,+1,-1,-1.
    field.members[0]
        .compound_ex_skills
        .insert(owned_key(&files, &native_key(&files, 1)?, 0)?); // EX Attack contributes zero.
    field.members[1].equipment[4] = Some(item(446)?);
    field.members[1].ex_skills[0] = Some(skill(2)?);
    field.members[1].technique_balance = 99;
    field.members[2].ex_skills[0] = Some(skill(23)?);
    field.members[2].technique_balance = -99;
    field.members[3].technique_balance = 17;
    field.cooking.full = true;
    let mut candidate = field.clone();
    let active = keys
        .iter()
        .cloned()
        .zip(&field.members)
        .map(|(key, member)| Ok((key, member.activated_technique_balance(&menus)?)))
        .collect::<Result<Vec<_>>>()?;
    candidate.begin_battle(&active, library)?;
    assert_eq!(
        candidate.members[..4]
            .iter()
            .map(|m| m.technique_balance)
            .collect::<Vec<_>>(),
        [2, 100, -100, 17]
    );
    observe!("activated candidate";
        candidate.battles.total => 1;
        candidate.battles.participation => keys.into_iter().map(|key| (key, 1)).collect();
        !candidate.cooking.full;
    );

    field.members[0].equipment[3..5].clone_from_slice(&[Some(item(445)?), Some(item(446)?)]);
    field.members[0].equipment[5] = None;
    field.members[0].ex_skills = Default::default();
    for (drift, initial, one_item, expected) in [(64, -100, 28, 100), (-64, 100, -28, -100)] {
        for id in [445, 446] {
            menus
                .items
                .get_mut(&item(id)?)
                .unwrap()
                .properties
                .technique_drift = drift;
        }
        menus.validate()?;
        field.members[0].technique_balance = initial;
        field.members[0].equipment[4] = None;
        let single = field.members[0].activated_technique_balance(&menus)?;
        assert_eq!(single, one_item);
        field.members[0].equipment[4] = Some(item(446)?);
        let doubled = field.members[0].activated_technique_balance(&menus)?;
        assert_eq!(doubled, expected);
        assert_eq!((doubled - single).signum(), drift.signum());
        candidate = field.clone();
        candidate.begin_battle(&[(native_key(&files, 1)?, doubled)], library)?;
        assert_eq!(candidate.members[0].technique_balance, expected);
    }

    field.members[2].equipment[0] = Some(resonance_content::items::Key::new("items/missing")?);
    let before = serde_json::to_value(&field)?;
    assert!(
        field.members[2]
            .activated_technique_balance(&menus)
            .is_err()
    );
    for (second, balance) in [(2, 101), (1, 0)] {
        let active = [
            (native_key(&files, 1)?, 0),
            (native_key(&files, second)?, balance),
        ];
        assert!(field.begin_battle(&active, library).is_err());
    }
    assert_eq!(serde_json::to_value(&field)?, before);
    Ok(())
}

resonance_content::scenarios! {
    "requires current cooked party/item publications; no devices";
    setup { let (files, data, mut session) = snapshot()?; }

    cold_party_projects_starting_stats_models_and_controller_slots {
        // The field leader does not select a battle actor or controller slot.
        session.field_leader = Some(native_key(&files, 9)?);
        session.settings.battle_controls = [0, 1, 2, 0];
        session.members[0].hp = 123;
        session.members[0].tp = 9;
        session.members[0].overlimit = 37;
        let prepared = prepare_party_fixture(&files, &data, &session, setups(4))?;
        assert_eq!(prepared[0].actor.overlimit.charge(), 370);
        assert!(!prepared[0].actor.overlimit.is_active());
        assert_eq!(
            prepared
                .iter()
                .map(|p| p.character.clone())
                .collect::<Vec<_>>(),
            source::formation_keys(&data, &[1, 2, 3, 4])?
        );
        use Control::*;
        // HP, TP, attack/defence stats, recovery bonus, controller and weapon count.
        let expected = [
            (200, 26, [114, 104, 26, 40, 76, 64], 0, Manual, 2),
            (172, 32, [102, 34, 19, 50, 65, 68], 5, SemiAuto, 2),
            (140, 52, [88, 28, 19, 62, 50, 50], 10, Auto, 1),
            (160, 48, [110, 30, 20, 66, 50, 40], 10, Manual, 1),
        ];
        for (value, (hp, tp, stats, bonus, control, weapons)) in prepared.iter().zip(expected) {
            let actor = &value.actor;
            let gear = &actor.equipment;
            let s = &gear.stats;
            let parts = &value.model.as_ref().unwrap().weapons;
            observe!(format_args!("party member {}",value.character);
                (gear.max_hp,gear.max_tp) => (hp,tp);
                [s.slash,s.thrust,s.defense,s.intelligence,s.accuracy,s.evasion] => stats;
                (gear.luck,s.level) => (50,1);
                actor.guard.break_pressure => u32::try_from(hp)? / 100 + 3;
                actor.guard.recovery_bonus => bonus;
                actor.guard.auto_chance => 0;
                actor.control => control;
                parts.len() => weapons;
            );
            for (index, part) in parts.iter().enumerate() {
                assert_eq!(part.slot, Some(resonance_battle::WeaponSlot(index as u8)));
            }
        }
        assert_eq!((prepared[0].actor.hp, prepared[0].actor.tp), (123, 9));
        // The prepared body and weapon attachments activate together.
        activate_party(prepared)?;
        session.formation = source::formation_keys(&data, &[3, 1, 2])?;
        for (preference, expected) in [(0, [10, 0, 5]), (3, [25, 0, 5])] {
            session.members[2].strategy[2] = preference;
            let reordered = prepare_party_fixture(&files, &data, &session, setups(3))?;
            assert_eq!(
                reordered
                    .iter()
                    .map(|p| p.actor.guard.recovery_bonus)
                    .collect::<Vec<_>>(),
                expected,
                "character defaults follow identity; explicit position strategy takes precedence"
            );
        }
        session.formation = source::formation_keys(&data, &[9, 3, 1])?;
        // Kratos's starting Long Sword selects the human species bonus.
        let reordered = prepare_party_fixture(&files, &data, &session, setups(3))?;
        assert_eq!(
            reordered[0].actor.equipment.damage.weapon_species,
            Some(resonance_battle::Species::Human)
        );
        assert_eq!(reordered[0].actor.species, resonance_battle::Species::Human);

        // The same saved knockout state governs field actions and battle admission.
        session.formation = source::formation_keys(&data, &[1, 4])?;
        session.field_leader = Some(native_key(&files, 1)?);
        session.members[0].hp = 1;
        session.members[3].hp = 0;
        let first_aid = native_key(&files, 98)?;
        let apple_gel = native_key(&files, 1)?;
        let life_bottle = native_key(&files, 11)?;
        session.members[3].techniques.insert(first_aid.clone());
        session.items.insert(apple_gel.clone(), 1);
        session.items.insert(life_bottle.clone(), 1);
        session.validate(&data).map_err(anyhow::Error::msg)?;
        assert!(!session.members[3].can_lead_field());
        let tp = session.members[3].tp;
        let cast = |party: &mut Party| {
            party
                .cast_technique(&data.rules, 3, 0, &first_aid, false)
                .map_err(anyhow::Error::msg)
        };
        let apply_item =
            |party: &mut Party, item| party.use_item(&data, item, 3).map_err(anyhow::Error::msg);
        assert_eq!(cast(&mut session)?, None);
        assert_eq!(session.members[0].hp, 1);
        assert_eq!(session.members[3].tp, tp);
        run_steps!(|item| apply_item(&mut session,item).unwrap();
            [&apple_gel => None] session.items[&apple_gel] => 1;
        );
        for (revived, state) in [
            (false, ActorAvailability::Dead),
            (true, ActorAvailability::Active),
        ] {
            if revived {
                assert!(apply_item(&mut session, &life_bottle)?.is_some());
                assert!(session.members[3].hp > 0);
                assert!(session.members[3].can_lead_field());
                assert!(cast(&mut session)?.is_some());
                assert!(session.members[0].hp > 1);
                session.validate(&data).map_err(anyhow::Error::msg)?;
            }
            let members = prepare_party_fixture(&files, &data, &session, setups(2))?;
            let live = activate_party(members)?;
            let raine = &live.actors()[1];
            observe!(format_args!("Raine revived={revived}");
                raine.available() => revived;
                raine.availability => state;
                raine.hp => i32::from(session.members[3].hp);
            );
        }
    }

    ex71_uses_equipped_lloyd_recipe_and_live_admission_not_learned_history_or_reserves {
        session.formation = source::formation_keys(&data, &[1])?;
        session.members[0].equipment = native_slots(&files, [135, 0, 0, 0, 0, 0])?;
        session.members[0].ex_skills = native_slots(&files, [6, 3, 0, 0])?;
        session.members[0].ex_gems = [2, 1, 0, 0];
        session.members[0].compound_ex_skills.clear();
        session.members[0].recent_compound_ex_skills.clear();
        let prepare = |party: &Party| prepare_party_fixture(&files, &data, party, setups(1));
        for (hp, petrified, availability) in [
            (1, false, ActorAvailability::Active),
            (0, false, ActorAvailability::Dead),
            (1, true, ActorAvailability::Petrified),
        ] {
            session.members[0].hp = hp;
            session.members[0].ailments.petrified = petrified;
            let prepared = prepare(&session)?;
            let equipment = &prepared[0].actor.equipment;
            assert!(equipment.quick_escape && equipment.taunt_enabled);
            let live = activate_party(prepared)?;
            let actor = &live.actors()[0];
            assert_eq!(actor.availability, availability);
            assert_eq!(actor.available(), availability == ActorAvailability::Active);
        }
        session.members[0].hp = 1;
        session.members[0].ailments.petrified = false;

        // Quick Escape can coexist with Quick Turn or Taunt Cancel.
        for (skills, gems, quick_turn, taunt_cancel) in [
            ([6, 3, 2, 0], [2, 1, 1, 0], true, false),
            ([6, 3, 5, 0], [2, 1, 2, 0], false, true),
        ] {
            session.members[0].ex_skills = native_slots(&files, skills)?;
            session.members[0].ex_gems = gems;
            let equipment = &prepare(&session)?[0].actor.equipment;
            observe!(format_args!("EX loadout {skills:?}");
                equipment.quick_escape && equipment.taunt_enabled;
                equipment.quick_turn => quick_turn;
                equipment.taunt_cancel => taunt_cancel;
            );
        }
        for (skills, gems, compound) in [
            ([6, 3, 1, 2], [2, 1, 1, 1], 54),
            ([6, 3, 5, 7], [2, 1, 2, 2], 55),
        ] {
            session.members[0].ex_skills = native_slots(&files, skills)?;
            session.members[0].ex_gems = gems;
            let damage = &prepare(&session)?[0].actor.equipment.damage;
            observe!(format_args!("compound {compound}");
                damage.guard_damage_boost => compound == 54;
                damage.physical_stability => compound == 55;
            );
        }
        let (compound, _) = compound_recipe(
            &data.rules,
            &session.members[0].character,
            resonance_content::menu_data::ex_effect::QUICK_ESCAPE,
        )?;
        session.members[0]
            .compound_ex_skills
            .insert(compound.clone());
        session.members[0].ex_skills = Default::default();
        assert!(!prepare(&session)?[0].actor.equipment.quick_escape);
        session.members[0].ex_skills = native_slots(&files, [6, 3, 0, 0])?;
        session.formation = source::formation_keys(&data, &[2])?;
        session.members[1].ex_skills = Default::default();
        let prepared = prepare(&session)?;
    } => [
        prepared[0].character => native_key(&files, 2)?,
        !prepared[0].actor.equipment.quick_escape,
    ];
}

resonance_content::scenarios! { "requires current cooked party/item publications; no devices";
    setup {}
    cold_party_equipment_affinities_ex_stats_and_incapacitation_are_prepared {
        let (files, mut data, mut session) = snapshot()?;
        session.formation = source::formation_keys(&data, &[1, 3])?;
        session.members[0].equipment[3] = Some(native_key(&files, 398)?);
        session.members[0].equipment[4] = Some(native_key(&files, 399)?);
        session.members[0].ex_skills = native_slots(&files, [1, 7, 12, 0])?;
        session.members[0].ex_gems = [1, 2, 3, 0];
        // Drop private bindings as loading an ordinary save does; explicit roster
        // identity must still select the loaded EX rules without persistent mutation.
        session = serde_json::from_value(serde_json::to_value(&session)?)?;
        session.members[2].ailments.petrified = true;

        let menus = Arc::make_mut(&mut data.rules);
        let weapon = menus.items.get_mut(&native_key(&files, 135)?).unwrap();
        weapon.properties.attack_element = Some(Element::Fire);
        let water = menus.items.get_mut(&native_key(&files, 398)?).unwrap();
        water.properties = Default::default();
        water.properties.attack_element = Some(Element::Water);
        water.properties.neutral_resistance = 5;
        let wind = menus.items.get_mut(&native_key(&files, 399)?).unwrap();
        wind.properties = Default::default();
        wind.properties.attack_element = Some(Element::Wind);
        wind.properties.resistance =
            [(Element::Water, -2), (Element::Wind, 2), (Element::Fire, 7)].into();
        let prepared = prepare_party_fixture(&files, &data, &session, setups(2))?;
        let actor = &prepared[0].actor;
        let expected = session.members[0].stats(&data.rules);
        let affinities = [
            Affinity::Immune,
            Affinity::Weak,
            Affinity::Resistant,
            Affinity::Absorb,
        ];
        observe!("saved equipment";
            actor.equipment.max_hp => i32::from(expected.hp);
            actor.equipment.stats.slash => i32::from(expected.slash);
            actor.equipment.stats.defense => i32::from(expected.defense);
            actor.guard.reduction => 80;
            actor.equipment.base_element => Some(Element::Water);
            actor.equipment.affinities[..4] => affinities;
            prepared[1].actor.is_petrified();
        );
        let menus = Arc::make_mut(&mut data.rules);
        for item in [398, 399] {
            let gear = menus.items.get_mut(&native_key(&files, item)?).unwrap();
            gear.properties.neutral_resistance = 64;
        }
        let stacked = prepare_party_fixture(&files, &data, &session, setups(2))?;
        assert_eq!(stacked[0].actor.equipment.affinities[0], Affinity::Absorb);
        session.members[0].hp = 0;
        let prepared = prepare_party_fixture(&files, &data, &session, setups(2))?;
        assert_eq!(prepared.len(), 2);
        assert_eq!(prepared[0].actor.hp, 0);
    }

    cold_party_validation_rejects_invalid_members_and_placements {
        let (files, data, session) = snapshot()?;
        let activate = |session: &Party, placements| {
            let actors = prepare_party_fixture(&files, &data, session, placements)?;
            activate_party(actors)
        };
        activate(&session, setups(4))?;
        type InvalidCase = (&'static str, fn(&mut Party, &mut [Setup]));
        let cases: [InvalidCase; 8] = [
            ("duplicate battle character", |party, _| {
                party.formation[1] = party.formation[0].clone()
            }),
            ("missing party member", |party, _| {
                party.formation[1] =
                    resonance_content::characters::Key::new("characters/missing").unwrap()
            }),
            ("invalid battle control for slot 1", |party, _| {
                party.settings.battle_controls[1] = 3;
            }),
            ("missing equipment items/missing", |party, _| {
                party.members[1].equipment[0] =
                    Some(resonance_content::items::Key::new("items/missing").unwrap());
            }),
            ("invalid saved EX skills", |party, _| {
                party.members[1].ex_skills = [
                    Some(resonance_content::ex_skills::Key::new("ex-skills/missing").unwrap()),
                    None,
                    None,
                    None,
                ];
            }),
            ("invalid party level", |party, _| party.members[1].level = 0),
            ("invalid battle placement", |_, placements| {
                placements[1].position[0] = f32::NAN;
            }),
            ("invalid party battle vitals", |party, _| {
                party.members[1].hp = u16::MAX;
            }),
        ];
        for (expected, invalidate) in cases {
            let mut invalid = session.clone();
            let mut placements = setups(4);
            invalidate(&mut invalid, &mut placements);
            let error = activate(&invalid, placements)
                .err()
                .context("invalid party candidate was activated")?;
            assert!(
                format!("{error:#}").contains(expected),
                "{expected}: {error:#}"
            );
        }
    }
}
