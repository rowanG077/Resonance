use super::*;
use crate::{GameWorld, ResourceLibrary, SavedProgress};
use resonance_content::{arte::document::Entry as Arte, observe};
use resonance_content::{
    menu_data::{self, MenuData, TechniqueUse::*},
    resources::{Key, Resource},
    session::{CharacterDefinition, StatGrowth},
};
use serde_json::{Value, json};
use std::sync::Arc;
use symphonia_constants::ItemCategory;
use symphonia_constants::ServiceCue::{self, Recovery, Remedy};

use super::native_test_source as native_source;
use crate::scene::{self, commands};

pub(super) fn roster(data: &SessionData) -> Party {
    Party::new(data, Default::default()).unwrap()
}

pub(super) fn sample() -> (SessionData, Party) {
    let data = data();
    let party = roster(&data);
    (data, party)
}

#[track_caller]
pub(super) fn snapshot<T: serde::Serialize>(state: &T) -> Value {
    serde_json::to_value(state).unwrap()
}

#[track_caller]
pub(super) fn round_trip<T: serde::Serialize + serde::de::DeserializeOwned>(state: &T) -> T {
    serde_json::from_slice(&serde_json::to_vec(state).unwrap()).unwrap()
}

#[track_caller]
fn unchanged<T>(party: &mut Party, attempt: impl FnOnce(&mut Party) -> T) -> T {
    let before = snapshot(party);
    let result = attempt(party);
    assert_eq!(snapshot(party), before);
    result
}

pub(super) fn keys<const N: usize>(names: [&str; N]) -> resonance_content::input::InputChord {
    use resonance_content::input::{InputChord, PhysicalInput::Key};
    InputChord(names.map(|name| Key(name.into())).into())
}

pub(super) fn empty_doll() -> Box<Doll> {
    Box::new(Doll {
        item: key(3),
        training: Training::default(),
    })
}

pub(super) fn target(owner: u8, id: u16) -> TechniqueShortcut {
    TechniqueShortcut {
        character: native_source::character(owner),
        technique: native_source::arte(id),
    }
}

#[test]
fn script_item_and_title_selectors_keep_their_width() {
    use symphonia_script::vm::{NativeAssetResolver, NativeValue};

    let (_root, library) = fixture::package(json!({
        "bindings/items.jsonc": {
            "1": native_source::item(1), "32769": native_source::item(2)
        }
    }))
    .unwrap();
    let resources = ResourceLibrary {
        content: library.into(),
        ..Default::default()
    };
    for (id, selectors) in [(1, &[1][..]), (2, &[32769, -32767])] {
        let expected = native_source::item(id);
        let asset = expected.script_value();
        let matches = |n| {
            resources
                .matches_native(asset.asset_ref().unwrap(), n)
                .unwrap()
        };
        for &number in selectors {
            assert_eq!(
                resources.item(&NativeValue::Scalar(number)).unwrap(),
                expected
            );
            assert!(matches(number), "item {id}, selector {number}");
        }
        for number in [65537, -65535] {
            assert!(resources.item(&NativeValue::Scalar(number)).is_err());
            assert!(!matches(number));
        }
    }
    let title = |n| resources.key::<resonance_content::titles::Entry>(&NativeValue::Scalar(n));
    let asset = title(0).unwrap().script_value();
    for number in [65536, -65536] {
        assert!(title(number).is_err());
        assert!(
            !resources
                .matches_native(asset.asset_ref().unwrap(), number)
                .unwrap()
        );
    }
}

fn native() -> &'static SessionData {
    static SOURCE: std::sync::OnceLock<SessionData> = std::sync::OnceLock::new();
    SOURCE.get_or_init(|| {
        // Slots zero and ten are extra playable owners in the arithmetic cases.
        let (_root, library) = fixture::package(json!({
            "characters/test-0/character.jsonc":{"name":"Zero"},
            "characters/test-10/character.jsonc":{"name":"Ten"},
            "costumes/test-0/costume.jsonc":{"character":"characters/test-0"},
            "costumes/test-10/costume.jsonc":{"character":"characters/test-10"}
        }))
        .unwrap();
        let mut data = fixture::session(&library).unwrap();
        data.experience = vec![0, 0, 10, 30, 60];
        for character in data.characters.values_mut() {
            character.initial.techniques.clear();
        }
        data
    })
}
pub(crate) fn native_data() -> SessionData {
    native().clone()
}

pub(crate) fn key<T: Resource>(id: u16) -> Key<T> {
    Key::new(format!("{}/test-{id}", T::ROOT)).unwrap()
}

pub(super) fn table<T: Resource, V>(
    range: std::ops::Range<u16>,
    make: impl Fn(u16) -> V,
) -> BTreeMap<Key<T>, V> {
    range.map(|id| (key(id), make(id))).collect()
}

pub(crate) fn data() -> SessionData {
    let mut rules = technique_menu();
    rules.items = menu_data::MenuItems::new(table(0..4, |id| {
        let mut item = equipment();
        if id != 0 {
            item.category = ItemCategory::Sword;
        }
        if id == 3 {
            item.stack_limit = Some(1);
        }
        item
    }))
    .unwrap();
    for id in 10..13 {
        rules
            .techniques
            .insert(key(id), Arte::fixture(0, if id == 10 { 2 } else { 0 }));
    }
    rules.titles.insert(key(10), title(10));
    SessionData {
        rules: Arc::new(rules),
        namespace: native().namespace.clone(),
        experience: native().experience.clone(),
        initial: resonance_content::session::NewGameDefaults {
            start_field: key(0),
            start_position: [0.; 3],
            start_heading: 0.,
            start_idle: None,
            new_game_plus_field: key(0),
            members: (0..9).map(key).collect(),
            formation: vec![key(0)],
            leader: key(0),
            chef: key(0),
            items: BTreeMap::new(),
            gald: 0,
            recipes: BTreeSet::new(),
        },
        characters: table(0..9, |id| CharacterDefinition {
            initial: serde_json::from_value(json!({
                "costume":format!("costumes/test-{id}"),"title":format!("titles/test-{id}"),
                "titles":[format!("titles/test-{id}")], "stats":{}, "luck":10, "overlimit":50
            }))
            .unwrap(),
            base_stats: [100, 20, 30, 40, 50, 60, 70],
            allowed_techniques: vec![key(10)].into(),
            growth: std::array::from_fn(|_| StatGrowth {
                base: 1,
                random: 1,
                title_bonus: 0,
            }),
        }),
    }
}

resonance_content::scenarios! {
    setup { let mut data = data(); }

    saved_overlimit_is_a_percentage(percentage in [0, 100]) {
        data.characters.get_mut(&key(0)).unwrap().initial.overlimit = percentage;
        let mut party = roster(&data);
        party.validate(&data)?;
        for invalid in [101, 255] {
            party.members[0].overlimit = invalid;
            assert!(party.validate(&data).is_err());
        }
    }

    level_acquisition_uses_catalogue_order_and_preserves_disabled_membership(battle_growth in [false, true]) {
        let member = data.characters.get_mut(&key(0)).unwrap();
        member.allowed_techniques = vec![key(12), key(10), key(11)].into();
        member.initial.techniques = vec![key(11)];
        for id in 10..13 { Arc::make_mut(&mut data.rules).techniques.insert(key(id), Arte::fixture(0,2)); }
        let mut party = roster(&data);
        party.members[0].disabled_techniques.insert(key(11));
        if battle_growth {
            party.gain_experience(&data, 0, 10, [0; 7], |_| Ok(true), || 0).unwrap();
        } else {
            party.raise_level(&data, 0, 2, None, || 0).unwrap();
        }
        party.validate(&data)?;
        let member = &party.members[0];
    } => [
        member.training.techniques => [key(10), key(11), key(12)].into(),
        member.disabled_techniques => [key(11)].into(),
        member.active_shortcuts() => [Some(key(12)), Some(key(10)), None, None],
        member.training.technique_uses.is_empty(),
    ];

    current_techniques_and_forgotten_use_counts_survive_save_restore {
        let character = data.characters.get_mut(&key(0)).unwrap();
        character.allowed_techniques = vec![key(10), key(11)].into();
        character.initial.techniques = vec![key(10)];
        let added = key::<resonance_content::characters::Entry>(10);
        let mut definition = character.clone();
        definition.initial.title = key(10);
        definition.initial.titles = [key(10)].into();
        definition.initial.costume = key(10);
        data.characters.insert(added.clone(), definition);
        let mut party = roster(&data);
        party.formation = data.initial.members[..MAX_FORMATION_SIZE].to_vec();
        observe!(!party.add_member(&data, &added).unwrap(), party.member(&added).is_none());
        party.formation = data.initial.formation.clone();
        assert!(party.add_member(&data, &added).unwrap());
        assert!(!party.add_member(&data, &added).unwrap());
        assert_eq!(party.members.last().unwrap().character, added);
        party.members[0].training.technique_uses.insert(key(11), 42);
        let mut saved = SavedProgress::new(party);
        saved.random_state = 7;
        let encoded = snapshot(&saved);
        let restored: crate::SavedProgress = serde_json::from_value(encoded.clone()).unwrap();
        let party = restored.into_state(&data).unwrap().story.party.unwrap();
    } => [
        party.members[0].training.techniques => [key(10)].into(),
        party.members[0].training.technique_uses[&key(11)] => 42,
        party.members.last().unwrap().character => added,
        snapshot(&party) => encoded["party"],
    ];

    starting_techniques_are_not_limited_to_a_64_bit_mask {
        let character = data.characters.get_mut(&key(0)).unwrap();
        character.allowed_techniques = (1..=65).map(key).collect::<Vec<_>>().into();
        character.initial.techniques = character.allowed_techniques.to_vec();
        for id in 1..66 { Arc::make_mut(&mut data.rules).techniques.insert(key(id), Arte::fixture(0,2)); }
        let party = roster(&data);
    } => [party.members[0].training.techniques.len() => 65];

    zero_maximum_hp_cannot_revive_and_small_revivals_restore_one_hp {
        data.characters.get_mut(&key(0)).unwrap().base_stats[0] = 0;
        let mut party = roster(&data);
        party.validate(&data)?;
        assert!(!party.members[0].revive(30));
        party.heal(|| 0);
        assert!(party.members[0].knocked_out());
        party.validate(&data)?;
        party.raise_level(&data, 0, 2, None, || 0).unwrap();
        assert_eq!(party.members[0].hp, 1);
        party.validate(&data)?;
        party.members[0].hp = 0;
        observe!(party.members[0].revive(30), party.members[0].hp => 1);
        party.validate(&data)?;
    }
}

resonance_content::scenarios! {
    setup { let (data, mut party) = sample(); }

    crafting_checks_combined_materials_and_capacity_before_mutating_inventory {
        use resonance_content::menu_data::crafting::Recipe;
        let recipe = |ingredient, count| Recipe {
            result: key(3),
            ingredients: [(key(ingredient), count)].into(),
        };
        // One sequence covers missing ingredients, capacity, and consuming
        // the recipe's own result at the stack limit.
        for (stock, recipe, expected) in [
            (vec![(1, 2)], recipe(1, 3), Err(CraftError::MissingMaterials)),
            (vec![(1, 3), (3, 1)], recipe(1, 3), Err(CraftError::InventoryFull)),
            (vec![(1, 3)], recipe(1, 3), Ok(())),
            (vec![(3, 1)], recipe(3, 1), Ok(())),
        ] {
            party.items = stock.into_iter().map(|(id, n)| (key(id), n)).collect();
            let after = if expected.is_ok() { [(key(3), 1)].into() } else { party.items.clone() };
            observe!(party.craft(&data, &recipe) => expected, party.items => after);
        }
    }

    field_leaders_need_hp_and_cannot_be_petrified {
        for (hp, petrified) in [(0, false), (1, false), (1, true)] {
            let member = &mut party.members[0];
            member.hp = hp;
            member.ailments.petrified = petrified;
            observe!(member.knocked_out() => hp == 0, member.can_lead_field() => hp != 0 && !petrified);
            party.validate(&data)?;
        }
    }

    usage_limit_applies_to_learned_and_forgotten_techniques(learned in [false, true]) {
        if learned {
            party.members[0].training.techniques.insert(key(10));
        }
        for (count, valid) in [(999, true), (1000, false)] {
            party.members[0].training.technique_uses.insert(key(10), count);
            assert_eq!(party.validate(&data).is_ok(), valid, "count {count}");
        }
    }
}

resonance_content::scenarios! {
    setup { let mut party = roster(&data()); }

    percentage_recovery_and_damage_preserve_conditions_and_clamp_vitals {
        party.members[0].hp = 60;
        party.members[0].tp = 7;
        party.members[0].ailments.paralysis = true;
        for (delta, expected) in [([50, -50], (100, 0)), ([-100, 100], (1, 20))] {
            party.adjust_vitals_percent(delta);
            assert_eq!((party.members[0].hp, party.members[0].tp), expected);
        }
    } => [party.members[0].ailments.paralysis];

    field_damage_leaves_one_hp_without_reviving_or_spending_tp {
        for (member, hp) in party.members.iter_mut().zip([1, 0, 100, 9]) {
            member.hp = hp;
        }
        party.damage_hp_percent(10);
    } => [
        [0, 1, 2, 3].map(|i| party.members[i].hp) => [1, 0, 90, 1],
        party.members[2].tp => 20,
    ];
}

#[test]
fn new_game_starts_with_empty_battle_history() {
    let party = roster(&data());
    assert_eq!(*party.battles, BattleStatistics::default());
    let mut saved = snapshot(&party);
    saved.as_object_mut().unwrap().remove("battles");
    assert!(serde_json::from_value::<Party>(saved).is_err());
}

#[test]
fn event_acquisition_preserves_disabled_choices_shortcuts_and_use_counts() {
    let main = commands![LearnTechnique(1, 10)];
    let program = scene::program(&main, &[(2, 42, &commands![])], None);
    for already_learned in [false, true] {
        let data = native_data();

        let arte = native_source::arte(10);
        let mut party = roster(&data);
        let owner = &mut party.members[0];
        owner.training.technique_uses.insert(arte.clone(), 42);
        if already_learned {
            owner.training.techniques.insert(arte.clone());
            owner.disabled_techniques.insert(arte.clone());
        }
        let world = GameWorld::with_party(party);
        let mut events = scene::runtime(program.clone(), fixture::resources(data), world);
        events.step().unwrap();
        let member = &events.world.party.as_ref().unwrap().members[0];
        assert_eq!(member.training.techniques, [arte.clone()].into());
        assert_eq!(member.disabled_techniques.contains(&arte), already_learned);
        assert_eq!(member.active_shortcuts(), [None, None, None, None]);
        assert_eq!(member.training.technique_uses[&arte], 42);
    }
}

fn title(character: u16) -> Title {
    serde_json::from_value(
        json!({"character": key::<resonance_content::characters::Entry>(character)}),
    )
    .unwrap()
}

pub(super) fn equipment() -> menu_data::Item {
    serde_json::from_value(json!({"category":"unclassified","characters":"all"})).unwrap()
}

pub(super) fn technique_menu() -> MenuData {
    let mut techniques: BTreeMap<ArteKey, _> = table(0..4, |_| Arte::fixture(0, 0));
    techniques.get_mut(&key(2)).unwrap().menu.forget_with = vec![key(2), key(3)];
    let healing = |hp, party| Recover { hp, party };
    for (id, tp, action) in [
        (4, 8, healing(30, false)),
        (5, 48, Revive { hp: 40 }),
        (6, 10, Cure { party: false }),
        (7, 28, healing(45, true)),
        (8, 24, Cure { party: true }),
    ] {
        let mut entry = Arte::fixture(tp, 0);
        entry.rules.capabilities.spell = true;
        entry.menu.field_use = Some(action);
        techniques.insert(key(id), entry);
    }
    let titles: BTreeMap<TitleKey, _> = table(0..9, title);
    let skills: BTreeMap<ExSkillKey, _> = table(31..47, |_| menu_data::ExSkill {
        save_point_tp_cost: Some(1),
        ..Default::default()
    });
    let characters: BTreeMap<CharacterKey, _> = table(0..9, |_| menu_data::CharacterExSkills {
        levels: std::array::from_fn(|level| {
            std::array::from_fn(|choice| key(31 + level as u16 * 4 + choice as u16))
        }),
        compounds: Default::default(),
    });
    let gem_items = [1, 2, 3, 1, 2].map(key::<resonance_content::items::Entry>);
    MenuData {
        titles: Catalogue::new(titles).unwrap(),
        techniques: resonance_content::resources::Catalogue::new(techniques).unwrap(),
        ex_skills: menu_data::ExSkillData {
            skills: resonance_content::resources::Catalogue::new(skills).unwrap(),
            characters,
            gem_items: gem_items.to_vec(),
            ..Default::default()
        },
        ..Default::default()
    }
}

#[test]
fn costume_unlock_depends_on_owned_titles_and_selected_outfit() {
    let titles = Catalogue::new(table(1..4, |id| Title {
        order: i32::from(id - 1),
        costume: [None, Some(key(2)), Some(key(1))][usize::from(id - 1)].clone(),
        ..title(0)
    }))
    .unwrap();
    let mut party = roster(&data());
    let member = &mut party.members[0];
    member.titles = [key(1), key(2)].into();
    member.costume = key(2);
    member.title = key(1);
    assert_eq!(member.costume_title(&titles), Some(key(2)));
    member.title = key(3); // Scripts can temporarily equip an unlearned title.
    assert_eq!(member.costume_title(&titles), Some(key(2)));
    member.costume = key(1);
    assert_eq!(member.costume_title(&titles), None, "title 3 is not owned");
    member.costume = key(0);
    assert_eq!(member.costume_title(&titles), None, "default has no unlock");
}

#[test]
fn saved_titles_are_checked_against_each_characters_prepared_rules() {
    let mut data = data();
    let mut menus = technique_menu();
    for id in 10..50 {
        menus.titles.insert(key(id), title(0));
    }
    data.rules = Arc::new(menus);
    let mut party = roster(&data);
    party.members[0].title = key(32);
    party.members[0].titles.insert(key(32));
    let mut loaded = round_trip(&party);
    loaded.bind_rules(&data);
    loaded.validate(&data).unwrap();
    let saved = snapshot(&loaded);
    assert!(saved["members"][0].get("rules").is_none());
    for (owner, equipped, owned) in [(0, 0, 50), (0, 50, 50), (1, 0, 2), (0, 1, 1)] {
        let mut invalid = saved.clone();
        let title_key = key::<resonance_content::titles::Entry>;
        invalid["members"][owner]["title"] = json!(title_key(equipped));
        invalid["members"][owner]["titles"] = json!([title_key(0), title_key(owned)]);
        let invalid: Party = serde_json::from_value(invalid).unwrap();
        assert!(invalid.validate(&data).is_err());
    }
    data.rules = Arc::new(technique_menu());
    assert!(loaded.validate(&data).is_err());
    roster(&data).validate(&data).unwrap();
}

#[test]
fn menu_forgetting_preserves_use_counts_and_clears_assignments() {
    let mut menus = technique_menu();
    menus.techniques.get_mut(&key(2)).unwrap().menu.forget_with = (2..=7).map(key).collect();
    let mut data = data();
    let character = data.characters.get_mut(&key(0)).unwrap();
    character.allowed_techniques = (1..=7).map(key).collect::<Vec<_>>().into();
    character.initial.techniques = character.allowed_techniques.to_vec();
    let mut party = roster(&data);
    party.formation = vec![key(0), key(1), key(2)];
    party.members[1].training.techniques.insert(key(10));
    party.members[0].disabled_techniques.insert(key(2));
    party.members[0].training.technique_uses.insert(key(2), 500);
    party.members[0].set_active_shortcuts([Some(key(1)), None, Some(key(3)), None]);
    let shortcut = |owner, id| {
        Some(TechniqueShortcut {
            character: key(owner),
            technique: key(id),
        })
    };
    assert!(party.assign_technique(0, 1, shortcut(0, 2)).unwrap());
    assert!(!party.assign_technique(0, 1, shortcut(0, 2)).unwrap());
    assert!(party.assign_technique(2, 4, shortcut(0, 3)).unwrap());
    let before = snapshot(&party);
    for (slot, owner, tech) in [(1, 1, 10), (4, u16::MAX, 3), (4, 0, 20), (6, 0, 2)] {
        let result = party.assign_technique(0, slot, shortcut(owner, tech));
        assert!(result.is_err(), "slot {slot}, member {owner}, arte {tech}");
    }
    assert_eq!(snapshot(&party), before);
    party.members[0].doll = Some(empty_doll());
    assert!(!party.forget_technique(&menus, 0, &key(2)).unwrap());
    party.members[0].doll = None;
    observe!(
        !party.forget_technique(&menus, 0, &key(1)).unwrap(),
        party.forget_technique(&menus, 0, &key(2)).unwrap(),
        party.members[0].training.techniques => [key(1)].into(),
        party.members[0].training.technique_uses[&key(2)] => 500,
        party.members[0].disabled_techniques.is_empty(),
        party.members[0].active_shortcuts() => [Some(key(1)), None, None, None],
        party.members[2].assist_shortcuts()[0] => None,
    );
    party.validate(&data).unwrap();
}

#[test]
fn disabling_both_arte_paths_cleans_the_whole_roster_without_losing_counts() {
    use resonance_content::arte::LearningRoute::{Strike, Technical};
    let mut data = data();
    let mut menus = technique_menu();
    menus
        .techniques
        .get_mut(&key(2))
        .unwrap()
        .rules
        .learning
        .route = Some(Technical);
    menus
        .techniques
        .get_mut(&key(3))
        .unwrap()
        .rules
        .learning
        .route = Some(Strike);
    menus.techniques.get_mut(&key(4)).unwrap().menu.event_only = true;
    data.rules = Arc::new(menus);
    for character in data.characters.values_mut() {
        character.allowed_techniques = vec![key(1), key(2), key(3), key(4)].into();
        character.initial.techniques = character.allowed_techniques.to_vec();
    }
    let mut party = roster(&data);
    for (index, member) in party.members.iter_mut().enumerate() {
        member.training.technique_balance = [-100, 0, 100][index % 3];
        member.set_active_shortcuts([1, 2, 3, 4].map(|i| Some(key(i))));
        member.disabled_techniques = [key(2), key(3)].into();
        member.training.technique_uses = [(key(2), 145), (key(3), 234)].into();
        let other = (index + 1) % 9;
        member
            .training
            .arte_bindings
            .push(resonance_content::input::ArteBinding {
                chord: resonance_content::input::InputChord::shortcut(4).unwrap(),
                caster: Some(key(other as u16)),
                technique: key(if other % 3 == 2 { 2 } else { 3 }),
            });
    }
    party.settings.preferences.learn_both_arte_paths = true;
    let check_paths = |party: &Party, enabled| {
        let encoded = snapshot(party);
        assert_eq!(encoded["settings"]["learn_both_arte_paths"], enabled);
        let restored: Party = serde_json::from_value(encoded).unwrap();
        assert_eq!(restored.settings.preferences.learn_both_arte_paths, enabled);
        restored
    };
    let mut loaded = check_paths(&party, true);
    loaded.bind_rules(&data);
    loaded.forget_opposite_path_artes();
    for member in &loaded.members {
        let kept = if member.training.technique_balance <= 0 {
            2
        } else {
            3
        };
        let expected = [1, 2, 3, 4].map(|i| (i == 1 || i == 4 || i == kept).then(|| key(i)));
        observe!(
            member.training.techniques => [key(1), key(kept), key(4)].into(),
            member.disabled_techniques => [key(kept)].into(),
            member.active_shortcuts() => expected,
            member.assist_shortcuts() => [None, None],
            member.training.technique_uses => [(key(2), 145), (key(3), 234)].into(),
        );
    }
    loaded.settings.preferences.learn_both_arte_paths = false;
    check_paths(&loaded, false).validate(&data).unwrap();
}

const ALL_AILMENTS: Ailments = Ailments {
    poison: Poison::Both,
    paralysis: true,
    petrified: true,
    curse: true,
};

fn caster_party(formation: &[u16], artes: &[u16]) -> Party {
    let mut party = roster(&data());
    party.formation = formation.iter().copied().map(key).collect();
    let caster = &mut party.members[3];
    caster
        .training
        .techniques
        .extend(artes.iter().copied().map(key));
    caster.base_stats[1] = 100;
    caster.tp = 100;
    party
}

/// Rejected casts leave the entire party unchanged, including the caster's TP.
#[track_caller]
pub(super) fn cast(
    party: &mut Party,
    menu: &MenuData,
    caster: usize,
    target: usize,
    arte: u16,
    save_point: bool,
    cue: Option<ServiceCue>,
) {
    let run = |p: &mut Party| {
        p.cast_technique(menu, caster, target, &key(arte), save_point)
            .unwrap()
    };
    let result = if cue.is_none() {
        unchanged(party, run)
    } else {
        run(party)
    };
    assert_eq!(
        result, cue,
        "member {caster} casting arte {arte} on {target}"
    );
}

#[test]
fn field_techniques_heal_cure_revive_and_reject_without_spending_tp() {
    let menus = technique_menu();
    let mut party = caster_party(&[0, 3], &[4, 5, 6]);
    party.members[0].hp = 1;
    cast(&mut party, &menus, 3, 0, 4, false, Some(Recovery));
    assert_eq!((party.members[0].hp, party.members[3].tp), (31, 92));
    for (hp, petrified, tp) in [(100, false, 92), (1, true, 92), (1, false, 7)] {
        party.members[0].hp = hp;
        party.members[3].ailments.petrified = petrified;
        party.members[3].tp = tp;
        cast(&mut party, &menus, 3, 0, 4, false, None);
    }
    party.members[3].ailments = Default::default();
    party.members[3].tp = 100;
    let target = &mut party.members[0];
    target.hp = 0;
    target.tp = 0;
    target.ailments.poison = Poison::Both;
    target.queued_buffs.insert(StatBuff::AttackUp);
    cast(&mut party, &menus, 3, 0, 5, false, Some(Remedy));
    let target = &mut party.members[0];
    observe!(
        (target.hp, target.tp, target.ailments) => (40, 0, Ailments::default()),
        party.members[3].tp => 52,
    );
    party.members[0].ailments = ALL_AILMENTS;
    cast(&mut party, &menus, 3, 0, 6, false, Some(Remedy));
    assert!(party.members[0].ailments.is_empty());
    assert_eq!(party.members[0].queued_buffs, [StatBuff::AttackUp].into());
    assert_eq!(party.members[3].tp, 42);
    for (caster, arte) in [(9, 4), (3, 99)] {
        let result = unchanged(&mut party, |p| {
            p.cast_technique(&menus, caster, 0, &key(arte), false)
        });
        assert!(result.is_err(), "caster {caster}, arte {arte}");
    }
    cast(&mut party, &menus, 3, 8, 4, false, None);
}

#[test]
fn group_field_techniques_include_reserves_skip_knockouts_and_charge_once() {
    let menus = technique_menu();
    let mut party = caster_party(&[0, 1, 2, 3, 4], &[7, 8]);
    for i in [0, 1, 2, 4] {
        party.members[i].hp = u16::from(i != 1);
        party.members[i].ailments = ALL_AILMENTS;
    }
    for (arte, cue, tp) in [(7, Recovery, 72), (8, Remedy, 48)] {
        cast(&mut party, &menus, 3, 1, arte, false, Some(cue));
        assert_eq!(party.members[3].tp, tp, "arte {arte}");
    }
    for i in [0, 1, 2, 4] {
        let member = &party.members[i];
        let expected = if i == 1 {
            (0, ALL_AILMENTS)
        } else {
            (46, Ailments::default())
        };
        assert_eq!((member.hp, member.ailments), expected, "member {i}");
    }
    cast(&mut party, &menus, 3, 4, 8, false, None);
}

#[test]
fn only_a_learned_guard_uses_max_tp_for_a_shared_arte() {
    let mut menus = technique_menu();
    let arte = key(10);
    menus.techniques.insert(arte.clone(), Arte::fixture(8, 0));
    menus.special_guards.insert(key(0), arte.clone());
    let mut data = data();
    data.rules = Arc::new(menus);
    let mut party = roster(&data);
    let menus = &data.rules;
    assert_eq!(party.members[0].technique_cost(menus, &arte, false), 8);
    for member in &mut party.members[..2] {
        member.training.techniques.insert(arte.clone());
        member.base_stats[1] = 179;
    }
    assert_eq!(party.members[0].technique_cost(menus, &arte, false), 17);
    assert_eq!(party.members[1].technique_cost(menus, &arte, false), 8);
    party.members[0].base_stats[1] = 9;
    assert_eq!(party.members[0].technique_cost(menus, &arte, false), 8);
}

#[test]
fn equipment_and_save_point_skills_apply_the_actual_cast_cost() {
    use resonance_content::menu_data::TpDiscount;
    let mut data = data();
    let menus = Arc::make_mut(&mut data.rules);
    for (id, discount) in [(1, TpDiscount::Third), (2, TpDiscount::Half)] {
        let item = &mut menus.items[&key(id)];
        item.category = ItemCategory::Ring;
        item.properties.tp_discount = discount;
    }
    let mut party = roster(&data);
    let menus = &data.rules;
    party.formation = vec![key(0), key(3)];
    party.members[3].training.techniques.insert(key(4));
    party.members[3].equipment[3] = Some(key(1));
    assert_eq!(party.members[3].technique_cost(menus, &key(4), false), 5);
    party.members[3].equipment[3] = Some(key(2));
    assert_eq!(party.members[3].technique_cost(menus, &key(4), false), 4);
    party.items.insert(key(1), 1);
    assert!(party.set_ex_gem(&data, 3, 0, 1).unwrap());
    assert!(party.set_ex_skill(&data, 3, 0, &key(31)).unwrap());
    party.members[0].hp = 1;
    party.members[3].tp = 1;
    assert_eq!(party.members[3].technique_cost(menus, &key(4), true), 1);
    cast(&mut party, menus, 3, 0, 4, false, None);
    cast(&mut party, menus, 3, 0, 4, true, Some(Recovery));
    assert_eq!((party.members[0].hp, party.members[3].tp), (31, 0));
    cast(&mut party, menus, 3, 0, 4, true, None);
}

resonance_content::scenarios! {
    setup { let (data, mut party) = sample(); }

    ailments_and_queued_buffs_roundtrip {
        for petrified in [false, true] {
            let ailments = Ailments {
                petrified,
                ..ALL_AILMENTS
            };
            party.members[0].ailments = ailments;
            party.members[0]
                .queued_buffs
                .insert(StatBuff::MagicDefenseUp);
            let value = snapshot(&party);
            let loaded: Party = serde_json::from_value(value.clone()).unwrap();
            observe!(
                loaded.members[0].ailments => ailments,
                loaded.members[0].queued_buffs => [StatBuff::MagicDefenseUp].into(),
            );
            loaded.validate(&data).unwrap();
            assert_eq!(snapshot(&loaded), value);
        }
        let native = snapshot(&party);
        for missing in ["ailments", "queued_buffs"] {
            let mut incomplete = native.clone();
            incomplete["members"][0]
                .as_object_mut()
                .unwrap()
                .remove(missing);
            assert!(serde_json::from_value::<Party>(incomplete).is_err());
        }
        let mut legacy = native;
        legacy["members"][0]["conditions"] = json!(0);
    } => [serde_json::from_value::<Party>(legacy).is_err()];

    equipment_transfers_items_and_tracks_stack_limits_and_discoveries {
        party.change_item(&data, &key(1), 3).unwrap();
        party.change_item(&data, &key(2), 1).unwrap();
        party.equip(&data, 0, &key(1), EquipSource::Scenario)?;
        assert_eq!(party.items[&key(1)], 2);
        party.equip(&data, 0, &key(2), EquipSource::Scenario)?;
        assert_eq!(party.items[&key(1)], 3);
        assert!(!party.items.contains_key(&key(2)));
        assert_eq!(party.members[0].equipment[0], Some(key(2)));
        party.equip_slot(&data, 0, 0, None)?;
        assert_eq!(party.items[&key(2)], 1);
        assert_eq!(party.members[0].equipment[0], None);
        assert!(party.change_item(&data, &key(3), 10).unwrap());
        assert_eq!(party.items[&key(3)], 1);
        assert!(!party.change_item(&data, &key(3), 1).unwrap());
        party.change_item(&data, &key(3), -8).unwrap();
    } => [
        !party.items.contains_key(&key(3)),
        party.found_items.contains(&key(3)), party.recent_items[0] => key(3),
    ];

    an_equipment_swap_with_no_room_leaves_inventory_and_equipment_intact {
        party.change_item(&data, &key(3), 1).unwrap();
        party.equip(&data, 0, &key(3), EquipSource::Scenario)?;
        party.change_item(&data, &key(3), 1).unwrap();
        party.change_item(&data, &key(1), 2).unwrap();
        let before = party.items.clone();
        for equip in [true, false] {
            let result = if equip {
                party.equip(&data, 0, &key(1), EquipSource::Scenario)
            } else {
                party.equip_slot(&data, 0, 0, None)
            };
            assert!(result.is_err(), "equip {equip}");
            assert_eq!(party.items, before);
            assert_eq!(party.members[0].equipment[0], Some(key(3)));
        }
    }

    malformed_equipped_item_is_a_transaction_error_without_partial_swap {
        party.change_item(&data, &key(1), 1).unwrap();
        party.members[0].equipment[0] = Some(key(u16::MAX));
        let attempt = |p: &mut Party, d: &SessionData| {
            unchanged(p, |p| p.equip_slot(d, 0, 0, Some(&key(1))))
                .unwrap_err()
                .to_string()
        };
        assert_eq!(attempt(&mut party, &data), "unknown equipped item");
        party.members[0].equipment[0] = None;
        let mut stale = data.clone();
        stale.rules = Arc::new(technique_menu());
        party.bind_rules(&stale);
        party.validate(&data)?;
        assert_eq!(
            attempt(&mut party, &data),
            "equipment properties were not prepared for item items/test-1"
        );
        stale
            .characters
            .get_mut(&key(0))
            .unwrap()
            .initial
            .equipment
            .insert(resonance_content::titles::Slot::Weapon, key(1));
    } => [Party::new(&stale, Default::default()).is_err()];
}

#[test]
fn saved_equipment_and_edits_share_slot_and_character_eligibility() {
    let mut data = data();
    let items = &mut Arc::make_mut(&mut data.rules).items;
    items[&key(1)].characters = resonance_content::items::Characters::Named(vec![key(0)]);
    items[&key(2)].category = ItemCategory::Ring;
    items[&key(3)].category = ItemCategory::Unclassified;
    let mut party = roster(&data);
    party.validate(&data).unwrap(); // Empty equipment is valid.
    for id in 1..=3 {
        party.change_item(&data, &key(id), 2).unwrap();
    }
    for (member, slot, id) in [(0, 3, 1), (1, 0, 1), (0, 0, 3)] {
        let result = unchanged(&mut party, |p| {
            p.equip_slot(&data, member, slot, Some(&key(id)))
        });
        assert!(!result.unwrap(), "member {member}, slot {slot}, item {id}");
        let mut saved = party.clone();
        saved.members[member].equipment[slot] = Some(key(id));
        assert!(saved.validate(&data).is_err());
        let owner = key(member as u16);
        let slot = resonance_content::titles::Slot::ALL[slot];
        let mut invalid = data.clone();
        let initial = &mut invalid.characters.get_mut(&owner).unwrap().initial;
        initial.equipment.insert(slot, key(id));
        assert!(Party::new(&invalid, Default::default()).is_err());
    }
    assert!(party.equip_slot(&data, 0, 0, Some(&key(1))).unwrap());
    for slot in [3, 4] {
        assert!(party.equip_slot(&data, 0, slot, Some(&key(2))).unwrap());
    }
    party.validate(&data).unwrap();
    assert_eq!(
        party.members[0].equipment,
        [Some(key(1)), None, None, Some(key(2)), Some(key(2)), None]
    );
    party.equip_slot(&data, 0, 0, None).unwrap();
    party.validate(&data).unwrap();
    assert_eq!(party.items[&key(1)], 2);
    Arc::make_mut(&mut data.rules).items.remove(&key(2));
    assert_eq!(
        party.validate(&data).unwrap_err().to_string(),
        format!(
            "invalid saved equipment {} in slot 3 for {}",
            key::<resonance_content::items::Entry>(2),
            party.members[0].character
        )
    );
}

#[test]
fn field_growth_and_healing_use_saved_gameplay_randomness() {
    let data = Arc::new(native_data());
    let main = commands![RaisePartyMemberLevel(1, 3), AdjustPartyVitals(0)];
    let program = scene::program(&main, &[], None);
    let gameplay = crate::GameplayRandom::new(41);
    let run = |cosmetic| {
        let mut party = roster(&data);
        party.members[0].hp = 1;
        party.members[0].ailments.poison = Poison::Both;
        let mut world = GameWorld::with_party(party);
        world.random_state = cosmetic;
        world.gameplay_random = gameplay;
        let events = scene::runtime(program.clone(), fixture::resources(data.clone()), world);
        assert_eq!(events.world.random_state, cosmetic);
        assert_ne!(events.world.gameplay_random, gameplay);
        let party = events.world.party.as_ref().unwrap();
        assert_eq!(party.members[0].level, 3);
        assert!(
            party
                .members
                .iter()
                .all(|member| [member.hp, member.tp] == member.maximum_vitals()
                    && member.ailments.is_empty())
        );
        (
            party
                .members
                .iter()
                .map(|member| (member.base_stats, member.luck))
                .collect::<Vec<_>>(),
            events.world.gameplay_random,
        )
    };
    assert_eq!(run(0), run(u32::MAX));
}

#[test]
fn level_recovery_and_currency_update_persistent_state() {
    let (data, mut party) = sample();
    let mut draws = 0;
    party
        .raise_level(&data, 0, 3, None, || {
            draws += 1;
            3
        })
        .unwrap();
    observe!(
        draws => 14,
        party.members[0].experience => 30,
        party.members[0].hp => 104,
        party.members[0].tp => 24,
        party.members[0].active_shortcuts() => [Some(key(10)), None, None, None],
    );
    party
        .raise_level(&data, 0, 2, None, || {
            panic!("lower level must not draw random numbers")
        })
        .unwrap();
    assert_eq!(party.members[0].level, 3);
    party.members[0].ailments.poison = Poison::Both;
    party.members[0].queued_buffs.insert(StatBuff::AttackUp);
    party.members[0].hp = 1;
    party.heal(|| 207);
    assert_eq!(party.members[0].hp, 104);
    assert!(party.members[0].ailments.is_empty());
    assert!(party.members[0].queued_buffs.is_empty());
    assert_eq!(party.members[0].luck, 7);
    assert_eq!(party.members[0].overlimit, 40);
    assert_eq!(party.add_gald(500), 500);
    assert_eq!(party.add_gald(-600), 0);
    assert_eq!(party.spent_gald, 500);
    assert_eq!(party.add_gald(i32::MAX), 99_999_999);
}
#[test]
fn scripted_minimal_recovery_revives_only_incapacitated_members() {
    let mut party = roster(&data());
    let cases = [
        (0, true, false, false, 1),
        (80, false, true, true, 1),
        (60, true, false, false, 60),
    ];
    for (member, (hp, paralysis, petrified, curse, _)) in party.members.iter_mut().zip(cases) {
        member.ailments = Ailments {
            paralysis,
            petrified,
            curse,
            ..Default::default()
        };
        member.hp = hp;
        member.tp = 7;
        member.luck = 33;
        member.overlimit = 50;
    }
    party.revive_incapacitated();
    for (i, (_, paralysis, _, curse, hp)) in cases.into_iter().enumerate() {
        let m = &party.members[i];
        let a = m.ailments;
        assert_eq!(
            (m.hp, a.paralysis, a.petrified, a.curse),
            (hp, paralysis, false, curse),
            "member {i}"
        );
        assert_eq!((m.tp, m.luck, m.overlimit), (7, 33, 50), "member {i}");
    }
}

#[test]
fn battle_growth_preserves_experience_vitals_and_technique_owner_order() {
    let mut data = data();
    let member = data.characters.get_mut(&key(0)).unwrap();
    member.allowed_techniques = vec![key(12), key(10), key(11), key(13), key(14), key(99)].into();
    for (id, level) in [(10, 2), (11, 2), (12, 2), (99, 2), (13, 3), (14, 4)] {
        Arc::make_mut(&mut data.rules)
            .techniques
            .insert(key(id), Arte::fixture(0, level));
    }
    member.growth[0].random = 0;
    let mut party = roster(&data);
    party.members[0].training.techniques.insert(key(99));
    party.members[0].hp = 17;
    party.members[0].tp = 3;
    party.members[0].ailments.poison = Poison::Mild;
    let mut draws = 0;
    let learned = party
        .gain_experience(
            &data,
            0,
            37,
            [1; 7],
            |id| {
                assert!(
                    id != &key(14) && id != &key(99),
                    "policy queried for an ineligible technique"
                );
                Ok(id != &key(11))
            },
            || {
                draws += 1;
                3
            },
        )
        .unwrap();
    assert_eq!(draws, 14); // Even a zero-random growth range consumes a draw.
    observe!(
        party.members[0].level => 3,
        party.members[0].experience => 37,
        (party.members[0].hp, party.members[0].tp) => (17, 3),
        party.members[0].ailments.poison => Poison::Mild,
        party.members[0].base_stats[0] => 104,
        learned.techniques => [key(12), key(10), key(13)],
        learned.notices => [key(10), key(13)],
        party.members[0].active_shortcuts() => [Some(key(12)), Some(key(10)), Some(key(13)), None],
    );
    party
        .gain_experience(&data, 0, 0, [1; 7], |_| Ok(true), || panic!("no new level"))
        .unwrap();
    assert_eq!(party.members[0].experience, 37);
    party
        .gain_experience(&data, 0, u32::MAX, [1; 7], |_| Ok(true), || 0)
        .unwrap();
    assert_eq!(party.members[0].experience, 9_999_999);
    assert_eq!((party.members[0].hp, party.members[0].tp), (17, 3));
}
