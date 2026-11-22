//! Small regular-file metadata namespace shared by menu and scene ownership tests.
use anyhow::Result;
use resonance_content::{
    library::{DESCRIPTOR, Descriptor, GAME, Library, VERSION},
    menu_data::{MenuData, STRATEGY_COUNTS},
    prepared::Files,
    resources::Key,
    session::SessionData,
};
use resonance_events::party::Party;
use serde_json::{Value, json};
use std::{path::Path, sync::Arc};

pub const SPARE_WEAPON: u16 = 2;
pub fn item(id: u16) -> resonance_content::items::Key {
    Key::new(format!("items/test-{id:03}")).unwrap()
}
pub fn character(id: u8) -> resonance_content::characters::Key {
    Key::new(format!("characters/test-{id}")).unwrap()
}
pub fn arte(id: u16) -> resonance_content::arte::document::Key {
    Key::new(format!("battle/artes/test-{id:03}")).unwrap()
}

pub fn write(root: &Path, path: &str, value: &impl serde::Serialize) -> Result<()> {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap())?;
    std::fs::write(path, serde_json::to_vec_pretty(value)?)?;
    Ok(())
}

/// Extend the same source namespace before admission, rather than fabricating SessionData.
pub fn library_with(
    extra: impl FnOnce(&Path) -> Result<()>,
) -> Result<(tempfile::TempDir, Library)> {
    let root = tempfile::tempdir()?;
    let path = root.path();
    write(
        path,
        DESCRIPTOR,
        &Descriptor {
            version: VERSION,
            game: GAME.into(),
        },
    )?;
    write(
        path,
        "fields/test/field.jsonc",
        &json!({
            "script":"fields/test/scenario.sym", "scene":"fields/test/scene.glb", "actors":"fields/test/actors.jsonc"
        }),
    )?;
    write(path, "fields/test/actors.jsonc", &json!({"models":[]}))?;
    write(path, "bindings/fields.jsonc", &json!({"100":"fields/test"}))?;
    let members: Vec<_> = (1..=9).map(character).collect();
    write(
        path,
        resonance_content::session::PARTY_RULES,
        &json!({
            "experience":[0,0,100], "initial":{
                "start_field":"fields/test", "start_position":[0,0,0], "start_heading":0,
                "new_game_plus_field":"fields/test", "members":members,
                "formation":[character(1)], "leader":character(1), "chef":character(1)
            }
        }),
    )?;
    for id in 1..=7 {
        write(
            path,
            &item(id).entry_path(),
            &json!({
                "category":if id<=2 {"dual_blades"} else {"article"}, "characters":"all", "stack_limit":20,
                "text":{"name":format!("Weapon {id}"),"description":"","details":""}
            }),
        )?;
    }
    write(
        path,
        "bindings/items.jsonc",
        &(1..=7)
            .map(|id| (id.to_string(), item(id)))
            .collect::<std::collections::BTreeMap<_, _>>(),
    )?;
    let mut rules: resonance_content::arte::Definition = Default::default();
    rules.required_level = 1;
    rules.capabilities.offensive = true;
    write(
        path,
        "battle/artes/test/action.jsonc",
        &json!({"execution":{"kind":"martial","duration":1,"recovery":0,"events":[]}}),
    )?;
    for id in 1..=12 {
        write(
            path,
            &arte(id).entry_path(),
            &json!({
                "action":"battle/artes/test", "rules":rules,
                "text":{"name":format!("Technique {id}"),"description":format!("Description {id}")}
            }),
        )?;
    }
    write(
        path,
        "bindings/artes.jsonc",
        &(1..=12)
            .map(|id| (id.to_string(), arte(id)))
            .collect::<std::collections::BTreeMap<_, _>>(),
    )?;
    for id in 1..=9 {
        let owner = character(id);
        let costume = format!("costumes/test-{id}");
        let title = format!("titles/test-{id}");
        write(
            path,
            &format!("{costume}/costume.jsonc"),
            &json!({"character":owner}),
        )?;
        write(
            path,
            &format!("{title}/title.jsonc"),
            &json!({"character":owner,"text":{"name":"Title","description":""}}),
        )?;
        write(
            path,
            &owner.entry_path(),
            &json!({
                "name":format!("Member {}",id-1), "growth":{},
                "native_role":resonance_content::overworld::PartyCharacter::try_from(id).unwrap(),
                "native_actor_slot":id,
                "initial":{"costume":costume,"title":title,"luck":0,"stats":{"hp":100,"tp":20,"strength":1,"defense":1,"intelligence":1,"evasion":1,"accuracy":1},
                    "equipment":{"weapon":item(1)},"techniques":(1..=12).map(arte).collect::<Vec<_>>()}
            }),
        )?;
        write(
            path,
            &format!("{owner}/learning.jsonc"),
            &(0..12)
                .map(|order| {
                    let id = if order == 0 {
                        2
                    } else if order == 1 {
                        1
                    } else {
                        order + 1
                    };
                    (
                        format!("entry-{order:02}"),
                        json!({"arte":arte(id),"order":order}),
                    )
                })
                .collect::<std::collections::BTreeMap<_, _>>(),
        )?;
    }
    write(
        path,
        "bindings/characters.jsonc",
        &(1..=9)
            .map(|id| (id.to_string(), character(id)))
            .collect::<std::collections::BTreeMap<_, _>>(),
    )?;
    write(
        path,
        "bindings/titles.jsonc",
        &(1..=9)
            .map(|id| {
                (
                    character(id),
                    serde_json::json!({"0":format!("titles/test-{id}")}),
                )
            })
            .collect::<std::collections::BTreeMap<_, _>>(),
    )?;
    let mut groups = serde_json::Map::new();
    for (group, count) in ["action", "skill_magic", "position"]
        .into_iter()
        .zip(STRATEGY_COUNTS)
    {
        groups.insert(
            group.into(),
            json!({"name":"", "options":(0..count).map(|id|json!({
            "name":format!("choice-{id}"),"text":{"name":format!("Option {id}"),"description":[""]},
            "lane":if group=="position"&&id>0 {Some("front")} else {None}
        })).collect::<Vec<_>>()}),
        );
    }
    let presets = ["First", "Second", "Third"].map(|name| json!({
        "name":name,"default":{"action":"choice-0","skill_magic":"choice-0","position":"choice-0"}
    }));
    write(
        path,
        resonance_content::strategy::PATH,
        &json!({
            "groups":groups,"presets":presets,
            "default_position":"front", "labels":{},"keyboard":{"rows":vec!["A".repeat(10);9],"actions":{"move_right":"","move_left":"","delete":"","confirm":"","cancel":"","initial":""}}
        }),
    )?;
    write(
        path,
        "ex-skills/test/skill.jsonc",
        &json!({"text":{"name":"Skill","description":""}}),
    )?;
    write(
        path,
        resonance_content::ex_skills::PATH,
        &json!({"gem_items":(3..=7).map(item).collect::<Vec<_>>(),"labels":{},"activation_labels":{}}),
    )?;
    write(
        path,
        resonance_content::foraging::PATH,
        &resonance_content::menu_data::FieldForaging::default(),
    )?;
    write(
        path,
        resonance_content::cooking::PATH,
        &json!({"preferences":{},"bonus_skill":null,"affinity_owner":null,"labels":{},
            "effect_names":resonance_content::menu_data::MealEffect::ALL.into_iter().map(|effect|(effect,Value::String(String::new()))).collect::<std::collections::BTreeMap<_,_>>()
        }),
    )?;
    write(
        path,
        resonance_content::menu_data::GRADE_SHOP_PATH,
        &resonance_content::grade::fixture(),
    )?;
    write(
        path,
        resonance_content::menu_data::CRAFTING_PATH,
        &resonance_content::menu_data::crafting::document::Document {
            labels: Default::default(),
        },
    )?;
    write(
        path,
        resonance_content::menu_data::WORLD_MAP_PATH,
        &json!({"names":{"sylvarant":"Sylvarant","tethe_alla":"Tethe'alla"},"field_locations":{}}),
    )?;
    write(
        path,
        resonance_content::menu_data::MONSTER_BOOK_PATH,
        &json!({"labels":{}}),
    )?;
    write(
        path,
        resonance_content::menu_data::PRESENTATION_PATH,
        &json!({
            "labels":{},"items":{"item_categories":vec!["";48],"inventory_categories":vec!["";9],"item_group_prompt":"","item_bottle_count":""},
            "status":{"equipment_effects":{},"technical_type":"","strike_type":"","conditions":{
                "poison":"", "severe_poison":"", "paralysis":"", "petrified":"", "curse":"",
                "attack_up":"", "attack_down":"", "defense_up":"", "defense_down":"", "accuracy_up":"", "accuracy_down":"",
                "magic_attack_up":"", "magic_attack_down":"", "magic_defense_up":"", "knockout":""
            }}
        }),
    )?;
    extra(path)?;
    let library = Library::open(path, &[])?;
    Ok((root, library))
}

pub fn files(library: &Library) -> Result<Arc<Files>> {
    let snapshot = library.metadata_snapshot()?;
    Ok(Arc::new(Files::from_snapshot(
        snapshot,
        || false,
        resonance_content::diagnostics::Diagnostics::new(false),
    )?))
}

pub fn fixture() -> (Arc<SessionData>, MenuData, Party) {
    static SOURCE: std::sync::OnceLock<(tempfile::TempDir, Library)> = std::sync::OnceLock::new();
    let (_, library) = SOURCE.get_or_init(|| library_with(|_| Ok(())).unwrap());
    let files = files(library).unwrap();
    let data = Arc::new(SessionData::load(&files).unwrap());
    let menu = MenuData::load(&files).unwrap();
    let mut party = Party::new(&data, Default::default()).unwrap();
    party.formation = (1..=8).map(character).collect();
    party.members[0].technique_uses.insert(arte(3), 7);
    for member in &mut party.members {
        member.unison_arte = None;
    }
    (data, menu, party)
}
