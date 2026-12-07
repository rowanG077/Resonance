//! Small regular-file metadata namespace shared by menu and scene ownership tests.
use anyhow::Result;
use resonance_content::{
    library::{DESCRIPTOR, Descriptor, GAME, Library, VERSION},
    menu_data::STRATEGY_COUNTS,
    prepared::Files,
    resources::Key,
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path, sync::Arc};

pub fn item(id: u16) -> resonance_content::items::Key {
    Key::new(format!("items/test-{id:03}")).unwrap()
}
pub fn character(id: u8) -> resonance_content::characters::Key {
    Key::new(format!("characters/test-{id}")).unwrap()
}
pub fn arte(id: u16) -> resonance_content::arte::document::Key {
    Key::new(format!("battle/artes/test-{id:03}")).unwrap()
}

/// A minimal doll that can enter the party and supply battle-form metadata.
#[allow(dead_code)]
pub fn battle_form() -> resonance_content::menu_data::BattleForm {
    let skills = ["ex-skills/test"; 4];
    let levels = [skills; 4];
    serde_json::from_value(json!({
        "model":"battle/party/test", "profile":"battle/profiles/test",
        "artes":[arte(1)], "guard":arte(1), "normal_combo_limit":3,
        "shortcuts":[null,null,null,null],
        "ex_skills":{"name":"Test","initial":skills,"board":{"levels":levels,"compounds":{}}}
    }))
    .unwrap()
}

pub fn write(root: &Path, path: &str, value: &impl serde::Serialize) -> Result<()> {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap())?;
    std::fs::write(path, serde_json::to_vec_pretty(value)?)?;
    Ok(())
}

/// Materialize an embedded namespace through the same regular-file writer as overrides.
pub fn publish(root: &Path, documents: Value) -> Result<()> {
    for (name, value) in documents.as_object().expect("expected a document map") {
        write(root, name, value)?;
    }
    Ok(())
}

pub fn bindings<I: Copy + ToString, T>(
    ids: impl Iterator<Item = I>,
    key: impl Fn(I) -> T,
) -> BTreeMap<String, T> {
    ids.map(|id| (id.to_string(), key(id))).collect()
}

/// Extend the same source namespace before admission, rather than fabricating SessionData.
pub fn library_with(
    extra: impl FnOnce(&Path) -> Result<()>,
) -> Result<(tempfile::TempDir, Library)> {
    library_with_roster(character, extra)
}

pub fn library_with_roster(
    character: fn(u8) -> resonance_content::characters::Key,
    extra: impl FnOnce(&Path) -> Result<()>,
) -> Result<(tempfile::TempDir, Library)> {
    let root = tempfile::tempdir()?;
    let path = root.path();
    let members: Vec<_> = (1..=9).map(character).collect();
    let titles: BTreeMap<_, _> = (1..=9)
        .map(|id| (character(id), json!({"0":format!("titles/test-{id}")})))
        .collect();
    let placements: BTreeMap<_, _> = (2..=12)
        .map(|id| (arte(id), json!({"distance":80,"duration":1})))
        .collect();
    publish(
        path,
        json!({
            (DESCRIPTOR): Descriptor {version:VERSION,game:GAME.into()},
            "fields/test/field.jsonc": {
                "script":"fields/test/scenario.sym", "scene":"fields/test/scene.glb", "actors":"fields/test/actors.jsonc"
            },
            "fields/test/actors.jsonc": {"models":[]},
            "bindings/fields.jsonc": {"100":"fields/test"},
            "bindings/characters.jsonc": bindings(1..=9, character),
            "bindings/items.jsonc": bindings(1..=7, item),
            "bindings/artes.jsonc": bindings(1..=12, arte),
            "bindings/titles.jsonc": titles,
            (resonance_content::session::PARTY_RULES): {
                "experience":[0,0,100], "initial":{
                    "start_field":"fields/test", "start_position":[0,0,0], "start_heading":0,
                    "new_game_plus_field":"fields/test", "members":members,
                    "formation":[character(1)], "leader":character(1), "chef":character(1)
                }
            },
            "battle/artes/test/action.jsonc":{"execution":{"kind":"martial","duration":1,"recovery":0,"events":[]}},
            (resonance_content::battle_unison::PATH): {
                "host":{"placement":[[0,0,-1],[-1,0,0],[1,0,0],[0,0,1]],
                    "minimum_distance":25,"short_weapon_penalty":40,"restore_height":0.1,
                    "windup_rate":0.5,"windup_color":[16,16,16],
                    "entry_recovery":30,"combination_recovery":20,
                    "prelude":{"duration":76,"first_x":-75,"spacing":150,"camera_eye":[0,200,1500],
                        "camera_target":[0,75,0],"color":[64,64,64]}},
                "members":{(character(1).as_str()):{"opener":"battle/artes/test","contact_ticks":1}},
                "placements":placements,"combinations":[]
            }
        }),
    )?;
    for id in 1..=7 {
        let equipment = json!({
            "category":if id<=2 {"dual_blades"} else {"article"}, "characters":"all", "stack_limit":20,
            "text":{"name":format!("Weapon {id}"),"description":"","details":""}
        });
        write(path, &item(id).entry_path(), &equipment)?;
    }
    let mut rules = resonance_content::arte::Definition {
        required_level: 1,
        ..Default::default()
    };
    rules.capabilities.offensive = true;
    for id in 1..=12 {
        let entry = json!({
            "action":"battle/artes/test", "rules":rules,
            "text":{"name":format!("Technique {id}"),"description":format!("Description {id}")}
        });
        write(path, &arte(id).entry_path(), &entry)?;
    }
    let techniques: Vec<_> = (1..=12).map(arte).collect();
    // Learning order deliberately differs from the native IDs.
    let learning: BTreeMap<_, _> = [2, 1]
        .into_iter()
        .chain(3..=12)
        .enumerate()
        .map(|(order, id)| (arte(id), order))
        .collect();
    for id in 1..=9 {
        let owner = character(id);
        let costume = format!("costumes/test-{id}");
        let title = format!("titles/test-{id}");
        let role = resonance_content::overworld::PartyCharacter::try_from(id).unwrap();
        publish(
            path,
            json!({
                (format!("{costume}/costume.jsonc")):{"character":owner},
                (format!("{title}/title.jsonc")):{"character":owner,"text":{"name":"Title","description":""}},
                (format!("{owner}/learning.jsonc")):learning,
                (owner.entry_path()):{
                    "name":format!("Member {}",id-1), "growth":{},"native_role":role,"native_actor_slot":id,
                    "initial":{"costume":costume,"title":title,"luck":0,
                        "stats":{"hp":100,"tp":20,"strength":1,"defense":1,"intelligence":1,"evasion":1,"accuracy":1},
                        "equipment":{"weapon":item(1)},"techniques":techniques}
                }
            }),
        )?;
    }
    let groups = STRATEGY_COUNTS.map(|count| {
        (0..count)
            .map(|id| json!({"text":{"name":format!("Option {id}"),"description":[""]}}))
            .collect::<Vec<_>>()
    });
    let presets = ["First", "Second", "Third"].map(|name| json!({"name":name,"default":[0,0,0]}));
    use resonance_content::menu_data as menu;
    let effects: BTreeMap<_, _> = menu::MealEffect::ALL
        .into_iter()
        .map(|effect| (effect, String::new()))
        .collect();
    publish(
        path,
        json!({
            (resonance_content::strategy::PATH): {
                "groups":groups,"group_labels":["","",""],"presets":presets,
                "positions":vec!["front";6],"default_position":"front","labels":{},
                "keyboard":"A".repeat(90),"keys":[" "," "," ","","","","","",""]
            },
            "ex-skills/test/skill.jsonc":{"text":{"name":"Skill","description":""}},
            (resonance_content::ex_skills::PATH):{
                "gem_items":(3..=7).map(item).collect::<Vec<_>>(),"labels":{},"activation_labels":{}
            },
            (resonance_content::foraging::PATH):menu::FieldForaging::default(),
            (resonance_content::cooking::PATH):{
                "preferences":{},"bonus_skill":null,"affinity_owner":null,"labels":{},"effect_names":effects
            },
            (menu::GRADE_SHOP_PATH):resonance_content::grade::fixture(),
            (menu::CRAFTING_PATH):{"labels":{
                "heading":"Craft", "confirmation":"Craft this?", "yes":"Yes", "no":"No",
                "missing_materials":"Missing materials", "inventory_full":"Inventory full"
            }},
            (menu::WORLD_MAP_PATH):{"names":["Sylvarant","Tethe'alla"],"field_locations":{}},
            (menu::MONSTER_BOOK_PATH):{"labels":{}},
            (menu::PRESENTATION_PATH):{
                "labels":{},"items":{
                    "item_categories":vec!["";48],"inventory_categories":vec!["";9],
                    "item_group_prompt":"","item_bottle_count":""
                },
                "status":{"equipment_effects":{},"technical_type":"","strike_type":"","conditions":{
                    "poison":"", "severe_poison":"", "paralysis":"", "petrified":"", "curse":"",
                    "attack_up":"", "attack_down":"", "defense_up":"", "defense_down":"", "accuracy_up":"", "accuracy_down":"",
                    "magic_attack_up":"", "magic_attack_down":"", "magic_defense_up":"", "knockout":""
                }}
            }
        }),
    )?;
    extra(path)?;
    let library = Library::open(path, &[])?;
    Ok((root, library))
}

#[allow(dead_code)] // Some script fixtures exercise only the source library.
pub fn files(library: &Library) -> Result<Arc<Files>> {
    let snapshot = library.metadata_snapshot()?;
    Ok(Arc::new(Files::from_snapshot(
        snapshot,
        || false,
        resonance_content::diagnostics::Diagnostics::new(false),
    )?))
}
