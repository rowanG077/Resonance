//! Equipment and EX stat domains shared by menus and battle; no devices.
use crate::installed;
use resonance_content::menu_data::{ExStat, MenuData};
use resonance_content::observe;
use resonance_content::{ex_skills::Skill, items::Entry as Item, library::Library};
use resonance_events::party::{Member, Party};

fn fixture(character: u32) -> (MenuData, Member, Library) {
    let session = installed::session(&installed::asset_root("../../local/steam-assets"));
    let party = Party::new(&session, Default::default()).unwrap();
    let library = session.namespace.clone();
    let character = library.native_key(character).unwrap();
    let mut member = party.member(&character).unwrap().clone();
    let menus = std::sync::Arc::unwrap_or_clone(session.rules);
    member.equipment = Default::default();
    member.training.ex_skills = Default::default();
    member.training.compound_ex_skills.clear();
    member.training.recent_compound_ex_skills.clear();
    (menus, member, library)
}

#[test]
#[ignore = "requires imported menu and session data"]
fn equipment_luck_is_nonnegative_and_matches_menu_stats() {
    let (menus, mut member, library) = fixture(8);
    let cursed = library.native_key::<Item>(263).unwrap();
    let foot = library.native_key::<Item>(420).unwrap();
    assert_eq!(menus.items[&cursed].stats.luck, -10);
    assert_eq!(menus.items[&foot].stats.luck, 30);
    member.luck = 1;
    for (equipment, expected) in [
        ([263, 0, 0, 0, 0, 0], 0),
        ([0, 0, 0, 420, 0, 0], 31),
        ([263, 0, 0, 420, 0, 0], 30),
        ([263, 0, 0, 420, 420, 0], 60),
    ] {
        member.equipment = equipment.map(|id| match id {
            0 => None,
            263 => Some(cursed.clone()),
            420 => Some(foot.clone()),
            _ => unreachable!(),
        });
        let saved = serde_json::to_value(&member).unwrap();
        let field = member.stats(&menus);
        assert_eq!(field.luck, expected);
        assert_eq!(member.stats(&menus).luck, expected);
        assert_eq!(member.stats(&menus), field);
        assert_eq!(serde_json::to_value(&member).unwrap(), saved);
    }
}

#[test]
#[ignore = "requires imported menu and session data"]
fn authored_lucky_ex_uses_base_luck_and_rounds_before_adding_to_equipment() {
    let (menus, mut member, library) = fixture(2);
    let lucky = library.native_key::<Skill>(19).unwrap();
    let foot = library.native_key::<Item>(420).unwrap();
    let luck_rows: Vec<_> = menus
        .ex_skills
        .skills
        .iter()
        .flat_map(|(id, skill)| {
            skill
                .stat_bonuses
                .iter()
                .filter(|bonus| bonus.stat == ExStat::Luck)
                .map(move |bonus| (id.clone(), bonus.percent))
        })
        .collect();
    assert_eq!(luck_rows, [(lucky.clone(), 10)]);
    assert!(
        menus
            .ex_skills
            .characters
            .values()
            .all(|character| !character.compounds.contains_key(&lucky))
    );
    member.training.ex_skills = [None, Some(lucky.clone()), None, None];
    member.equipment[3] = Some(foot.clone());
    // EX luck uses the base value, so Rabbit's Foot does not increase
    // that contribution. Products 400 and 500 straddle its rounding threshold.
    for (base, expected) in [(4, 34), (5, 36), (14, 45), (15, 47)] {
        member.luck = base;
        assert_eq!(member.stats(&menus).luck, expected);
    }
    member.equipment[4] = Some(foot.clone());
    member.luck = 5;
    assert_eq!(member.stats(&menus).luck, 66);
    member.training.compound_ex_skills = menus.ex_skills.characters[&member.character]
        .compounds
        .keys()
        .cloned()
        .collect();
    assert_eq!(member.stats(&menus).luck, 66);
}

resonance_content::scenarios! {
    "requires locally cooked menu and session data; CPU only";
    setup {
        let (mut menus, mut member, library) = fixture(2);
        let cursed = library.native_key::<Item>(263).unwrap();
    }

    equipment_luck_is_monotonic_and_caps_without_narrowing {
        let lucky = library.native_key::<Skill>(19).unwrap();
        menus.items.get_mut(&cursed).unwrap().stats.luck = 200;
        member.luck = 255;
        let mut previous = member.stats(&menus).luck;
        for slot in 0..6 {
            member.equipment[slot] = Some(cursed.clone());
            let luck = member.stats(&menus).luck;
            observe!(luck >= previous && luck <= 999, luck => member.stats(&menus).luck);
            previous = luck;
        }
        assert_eq!(previous, 999);
        member.training.ex_skills = [Some(lucky.clone()), None, None, None];
        assert_eq!(member.stats(&menus).luck, 999);
        member.training.ex_skills = Default::default();
        menus.items.get_mut(&cursed).unwrap().stats.luck = i16::MAX;
        assert_eq!(member.stats(&menus).luck, 999);
        menus.items.get_mut(&cursed).unwrap().stats.luck = i16::MIN;
        assert_eq!(member.stats(&menus).luck, 0);
        member.equipment = Default::default();
        menus.items.get_mut(&cursed).unwrap().stats.luck = i16::MAX;
    } => [member.stats(&menus).luck => u16::from(member.luck)];

    high_base_stats_and_signed_bonuses_stay_capped_without_changing_the_save {
        let lucky = library.native_key::<Skill>(19).unwrap();
        member.base_stats = [u16::MAX; 7];
        member.luck = u8::MAX;
        let derived = |member: &Member, menus: &MenuData| {
            let saved = serde_json::to_value(member).unwrap();
            let stats = member.stats(menus);
            assert_eq!(serde_json::to_value(member).unwrap(), saved);
            assert_eq!([stats.hp, stats.tp], [9999, 999]);
            [
                stats.strength,
                stats.slash,
                stats.thrust,
                stats.defense,
                stats.intelligence,
                stats.accuracy,
                stats.evasion,
                stats.luck,
            ]
        };
        for (equipment, bonus, expected) in [
            (0, 0, [3000, 3000, 3000, 3000, 999, 999, 999, 255]),
            (263, -50, [3000, 2950, 2950, 2950, 949, 949, 949, 205]),
            (263, i16::MAX, [3000, 3000, 3000, 3000, 999, 999, 999, 999]),
            (263, i16::MIN, [3000, 0, 0, 0, 0, 0, 0, 0]),
        ] {
            member.equipment[0] = (equipment != 0).then(|| cursed.clone());
            menus.items.get_mut(&cursed).unwrap().stats = resonance_content::items::EquipmentStats {
                slash: bonus,
                thrust: bonus,
                defense: bonus,
                intelligence: bonus,
                accuracy: bonus,
                evasion: bonus,
                luck: bonus,
            };
            assert_eq!(derived(&member, &menus), expected);
        }
        let bonus = &mut menus.ex_skills.skills.get_mut(&lucky).unwrap().stat_bonuses[0];
        bonus.stat = ExStat::Strength;
        bonus.percent = u8::MAX;
        member.training.ex_skills[0] = Some(lucky.clone());
    } => [derived(&member, &menus) => [3000, 3000, 3000, 0, 0, 0, 0, 0]];

    critical_equipment_bonus_is_monotonic_and_caps_at_a_probability {
        let set_bonus = |menus: &mut MenuData, bonus| {
            let item = menus.items.get_mut(&cursed).unwrap();
            item.properties.critical_chance_bonus = bonus;
        };
        set_bonus(&mut menus, 30);
        for count in 0..=6 {
            member.equipment = Default::default();
            member.equipment[..count].fill(Some(cursed.clone()));
            assert_eq!(
                member.equipment_traits(&menus).critical_chance_bonus,
                (count as u16 * 30).min(100)
            );
        }
        set_bonus(&mut menus, u8::MAX);
        assert_eq!(member.equipment_traits(&menus).critical_chance_bonus, 100);
        member.equipment = Default::default();
        set_bonus(&mut menus, u8::MAX);
    } => [member.equipment_traits(&menus).critical_chance_bonus => 0];
}
