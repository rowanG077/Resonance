//! Native test content and in-memory encounters. All cases share the decoded
//! session, then take independent copies of mutable party and menu data.
use super::*;
use crate::battle::{lifecycle::victory_selection::ColetteState, results::PreparedEnemy};
use resonance_battle::ActorAvailability;
use resonance_content::{battle_formation::Settings, menu_data::MenuData};
use std::collections::BTreeMap;

pub(in crate::battle) fn defeat(
    actors: &mut [resonance_battle::Actor],
    side: resonance_battle::Side,
) {
    for actor in actors.iter_mut().filter(|actor| actor.side == side) {
        actor.hp = 0;
        actor.availability = ActorAvailability::Dead;
    }
}

pub(crate) fn native_battle(actors: Vec<resonance_battle::Actor>) -> Result<Battle> {
    resonance_battle::PreparedBattle::from_actors(actors, 1)?.finish()
}

use crate::menu_fixture as native_source;
use resonance_content::{ex_skills::Key as Skill, menu_data::ExEffect, session::StatGrowth};

pub(in crate::battle) fn skill(id: u16) -> Skill {
    Skill::new(format!("ex-skills/projection-{id}")).unwrap()
}
pub(in crate::battle) fn effect(effect: ExEffect) -> Skill {
    let name = serde_json::to_value(effect).unwrap();
    Skill::new(format!("ex-skills/{}", name.as_str().unwrap())).unwrap()
}
pub(in crate::battle) fn description(name: &str) -> resonance_content::items::DescriptionKey {
    resonance_content::items::DescriptionKey::new(format!("equipment-descriptions/{name}")).unwrap()
}
pub(in crate::battle) fn equipped<const N: usize>(ids: [u16; N]) -> [Option<Skill>; N] {
    ids.map(|id| (id != 0).then(|| skill(id)))
}

pub(in crate::battle) fn key<T: resonance_content::resources::Resource>(
    id: u16,
) -> resonance_content::resources::Key<T> {
    let name = if matches!(T::FAMILY, "item" | "arte") {
        format!("test-{id:03}")
    } else {
        format!("test-{id}")
    };
    resonance_content::resources::Key::new(format!("{}/{name}", T::ROOT)).unwrap()
}
/// Give a test item the full rules of a wearable battle form.
pub(in crate::battle) fn doll(
    item: &mut resonance_content::items::Entry,
    board: resonance_content::menu_data::CharacterExSkills,
) -> Result<()> {
    let mut form = native_source::battle_form();
    form.normal_combo_limit = 4;
    form.ex_skills.board = board;
    form.ex_skills.initial = [2, 75, 101, 102].map(skill);
    item.category = symphonia_constants::ItemCategory::Doll;
    item.stack_limit = Some(1);
    item.properties.battle_form = Some(form.into());
    Ok(())
}

/// Reward tests use the same owners and learning catalogue with uniform growth.
pub(in crate::battle) fn reward_session() -> SessionData {
    let mut session = native_session().clone();
    for character in session.characters.values_mut() {
        character.base_stats = [100, 20, 30, 40, 50, 60, 70];
        character.growth = std::array::from_fn(|_| StatGrowth {
            base: 1,
            random: 1,
            title_bonus: 0,
        });
        character.allowed_techniques = vec![key(2), key(1)].into();
    }
    for id in [1, 2] {
        std::sync::Arc::make_mut(&mut session.rules)
            .techniques
            .insert(
                key(id),
                resonance_content::arte::document::Entry::fixture(0, 2),
            );
    }
    session
}

pub(crate) fn native_library() -> &'static Library {
    static SOURCE: std::sync::OnceLock<Library> = std::sync::OnceLock::new();
    SOURCE.get_or_init(|| native_source::library_with(write_native).unwrap().1)
}

/// Extend the menu fixture once. Cases share the resulting immutable files and
/// change their own party or rules after admission.
fn write_native(root: &std::path::Path) -> Result<()> {
    use native_source::{arte, bindings, character, item, publish, write};
    use resonance_content::{
        battle_conditions::{Buff, Cure},
        items::{BattlePolicy, BattleUse},
        session::PARTY_RULES,
    };
    use serde_json::json;

    let read = |path: &str| -> Result<serde_json::Value> {
        Ok(serde_json::from_slice(&std::fs::read(root.join(path))?)?)
    };
    let mut rules = read(PARTY_RULES)?;
    rules["experience"] = json!([0, 0, 10, 30]);
    write(root, PARTY_RULES, &rules)?;
    for (id, capability) in [
        (1, None),
        (2, None),
        (6, Some(ExEffect::Dash)),
        (69, Some(ExEffect::CriticalBonus)),
        (75, Some(ExEffect::TpCostReduction)),
    ]
    .into_iter()
    .chain((100..106).map(|id| (id, None)))
    {
        write(
            root,
            &skill(id).entry_path(),
            &json!({"effects":capability.into_iter().collect::<Vec<_>>(),"text":{"name":format!("Skill {id}"),"description":""}}),
        )?;
    }
    for capability in [
        ExEffect::SpellCharge,
        ExEffect::LifeDrain,
        ExEffect::SpiritDrain,
        ExEffect::AerialSpell,
        ExEffect::ChargeGuardBreak,
    ] {
        write(
            root,
            &effect(capability).entry_path(),
            &json!({"effects":[capability],"text":{"name":format!("{capability:?}"),"description":""}}),
        )?;
    }
    for name in [
        "third-tp-cost",
        "half-tp-cost",
        "small-hp-regeneration",
        "large-hp-regeneration",
    ] {
        write(root, &description(name).entry_path(), &json!(name))?;
    }

    // Compound definitions and each character's board have to agree.
    // Generate both from the same rows while assembling each owner once.
    let mut compounds: BTreeMap<u8, Vec<Skill>> = BTreeMap::new();
    for (capability, owners, required) in [
        (ExEffect::HpGrowth, &[1][..], [1, 2]),
        (ExEffect::TpGrowth, &[1], [1, 6]),
        (ExEffect::ItemFinder, &[2], [1, 2]),
        (ExEffect::GaldFinder, &[2], [1, 6]),
        (ExEffect::SpiritHealer, &[5], [1, 2]),
        (ExEffect::IncreaseExperience, &[6, 9], [1, 2]),
        (ExEffect::ToughExperience, &[7], [1, 2]),
    ] {
        let key = effect(capability);
        write(
            root,
            &key.entry_path(),
            &json!({
                "text":{"name":key.as_str(),"description":""},
                "effects":[capability],
                "combinations":[{
                    "characters":owners.iter().copied().map(character).collect::<Vec<_>>(),
                    "requires":required.map(skill)
                }]
            }),
        )?;
        for &id in owners {
            compounds.entry(id).or_default().push(key.clone());
        }
    }
    for owner in 1..=9 {
        let path = character(owner).entry_path();
        let mut row = read(&path)?;
        row["initial"]["stats"] = json!({
            "hp":100,"tp":20,"strength":3,"defense":4,"intelligence":5,"evasion":6,"accuracy":7
        });
        row["initial"]["experience"] = json!(8);
        row["initial"]["luck"] = json!(10);
        row["initial"]["equipment"] = json!({});
        row["initial"]["techniques"] = json!([]);
        row["growth"] = json!({
            "hp":[1,2],"tp":[1,2],"strength":[0.1,0.2],"defense":[0.1,0.2],
            "intelligence":[0.1,0.2],"evasion":[0.1,0.2],"accuracy":[0.1,0.2]
        });
        row["ex"] = json!({"levels":{
                "1":[skill(1),skill(2),skill(6),skill(69)],
                "2":[effect(ExEffect::SpellCharge),skill(75),effect(ExEffect::LifeDrain),effect(ExEffect::SpiritDrain)],
                "3":[effect(ExEffect::AerialSpell),effect(ExEffect::ChargeGuardBreak),skill(100),skill(101)],
                "4":[skill(102),skill(103),skill(104),if owner==4 { effect(ExEffect::Happiness) } else { skill(105) }]
            }, "compounds":compounds.remove(&owner).unwrap_or_default()});
        write(root, &path, &row)?;
        write(
            root,
            &format!("{}/learning.jsonc", character(owner)),
            &json!({(arte(2).to_string()):0,(arte(1).to_string()):1}),
        )?;
    }
    let items = 1..=50;
    for id in items.clone() {
        let entry = item(id).entry_path();
        let mut value: serde_json::Value = if root.join(&entry).is_file() {
            read(&entry)?
        } else {
            json!({"category":"article","characters":"all","stack_limit":20,"text":{"name":format!("Item {id}"),"description":""}})
        };
        let effect = match id {
            1 => Some(BattleUse::Recover {
                hp: 30,
                tp: 0,
                party: false,
            }),
            13 => Some(BattleUse::Cure {
                scope: Cure::AntiMagic,
            }),
            14 => Some(BattleUse::Grant { buff: Buff::Flare }),
            18 => Some(BattleUse::Grant {
                buff: Buff::PhysicalAilmentGuard,
            }),
            37 => Some(BattleUse::Scan),
            38 => Some(BattleUse::AllDivide),
            39 => Some(BattleUse::Hourglass),
            44 => Some(BattleUse::Grant {
                buff: Buff::Quartz(resonance_content::menu_data::Element::Water),
            }),
            _ => None,
        };
        value["battle_use"] = serde_json::to_value(effect.map(|effect| BattlePolicy {
            effect,
            records_gel_use: id == 1,
            records_potion_use: matches!(id, 14 | 18),
        }))?;
        write(root, &entry, &value)?;
    }
    for (id, category) in [
        (1, "charm"),
        (2, "ring"),
        (3, "dual_blades"),
        (4, "armor"),
        (5, "helmet"),
        (6, "shield"),
    ] {
        write(
            root,
            &format!("items/reward-{id}/item.jsonc"),
            &json!({"category":category,"characters":"all","stack_limit":20,"text":{"name":format!("Reward gear {id}"),"description":"","details":""}}),
        )?;
    }
    for id in [1, 2, 223, 224] {
        let rules = resonance_content::arte::Definition {
            required_level: if id <= 2 { 2 } else { 1 },
            learn_on_level_up: id == 1,
            ..Default::default()
        };
        write(
            root,
            &arte(id).entry_path(),
            &json!({"action":"battle/artes/test","rules":rules,"text":{"name":format!("Technique {id}"),"description":""}}),
        )?;
    }

    let formations = bindings([0, 1, 15, 19].into_iter(), |id| {
        format!("battle/formations/test-{id}")
    });
    for key in formations.values() {
        write(
            root,
            &format!("{key}/formation.jsonc"),
            &json!({"actors":[]}),
        )?;
    }
    let cooks: BTreeMap<_, _> = (1..=9)
        .map(|id| {
            (
                character(id),
                json!({"stars":1,"grades":vec![json!({"recovery":40}); 3]}),
            )
        })
        .collect();
    publish(
        root,
        json!({
            "bindings/items.jsonc": bindings(items, item),
            "bindings/artes.jsonc": bindings((1..=12).chain([223,224]), arte),
            "bindings/arenas.jsonc": {"13":"battle/arenas/test"},
            "bindings/formations.jsonc": formations,
            "bindings/monsters.jsonc": {"0":"monsters/test-0"},
            "costumes/projection-alt/costume.jsonc": {"character":character(1)},
            "costumes/reward-inactive-alt/costume.jsonc": {"character":character(4)},
            (effect(ExEffect::Happiness).entry_path()): {
                "text":{"name":"Happiness","description":""}, "effects":[ExEffect::Happiness]
            },
            "battle/arenas/test/arena.jsonc": {
                "light_position":[0,1,0], "layers":[{"name":"fixture","model":{"mesh":"fixture/arena.glb"}}]
            },
            "cooking/recipes/test-0/recipe.jsonc": {
                "order":0, "text":{"name":"Meal","description":""}, "cooks":cooks,
                "effects":resonance_content::menu_data::MealEffect::ALL, "required":[{"item":item(1)}]
            },
            "models/previews/test/model.jsonc": {"parts":[{"mesh":"models/previews/test/model.glb"}]},
            "monsters/test-0/monster.jsonc": {
                "number":1,"name":"Enemy","location":"","category":"","unseen_count_group":0,
                "statistics":[{
                    "hp":1,"tp":0,"initial_hp":0,"initial_tp":0,"attack":0,"thrust":0,"defense":0,
                    "intelligence":0,"accuracy":0,"evasion":0,"luck":0,"level":1,"experience":0,"gald":0
                }],
                "drops":[null,null],"drop_chances":[0,0],"grade":0,"steal":null,"steal_chance":0,
                "attack_element":null,"preview":"models/previews/test"
            }
        }),
    )
}

/// Capture the immutable metadata once. Cases clone only the values they edit.
pub(crate) fn native_session() -> &'static SessionData {
    static DATA: std::sync::OnceLock<SessionData> = std::sync::OnceLock::new();
    DATA.get_or_init(|| SessionData::prepare(native_library(), &Default::default()).unwrap())
}

/// Small native encounter shared by result arithmetic and lifecycle boundary tests.
pub(in crate::battle) struct Native {
    pub party: Party,
    pub menus: MenuData,
    pub bindings: Vec<resonance_battle::ActorSetup>,
    pub actions: resonance_battle::ActionDefinitions,
    pub policies: BTreeMap<u16, resonance_battle::item::Policy>,
}

impl Native {
    pub fn new(formation: &[u8]) -> Result<Self> {
        Self::encounter(formation, 1)
    }

    pub fn encounter(formation: &[u8], enemies: usize) -> Result<Self> {
        let session = native_session();
        let participants = formation.len().min(resonance_battle::PARTY_CAPACITY) + enemies;
        Ok(Self {
            party: fixture_party(session, formation)?,
            menus: session.rules.as_ref().clone(),
            bindings: vec![Default::default(); participants],
            actions: Default::default(),
            policies: Default::default(),
        })
    }

    pub fn unison(&mut self, slot: usize, ids: &[u32]) -> Result<()> {
        let member = &mut self.party.members[slot];
        self.menus.unison_members.insert(member.character.clone());
        for &id in ids {
            let key = native_key::<resonance_content::arte::document::Entry>(native_session(), id)?;
            let placement = resonance_content::battle_unison::Placement {
                matches: None,
                duration: 1,
                distance: 0,
                altitude: 0,
                draw_resolved_start: false,
            };
            self.menus
                .unison_artes
                .insert(key.clone(), (key.clone(), placement));
            member.training.techniques.insert(key);
        }
        Ok(())
    }

    pub fn stock(&mut self, items: &[(u16, u8)]) -> Result<()> {
        self.party.items.clear();
        for &(id, count) in items {
            let key = native_item(native_session(), id)?;
            self.menus.items.get_mut(&key).unwrap().battle_usable = true;
            self.party.items.insert(key, count);
        }
        Ok(())
    }

    pub fn start(self) -> Result<Scenario> {
        self.stage(|_, _| {})
    }

    /// Every case, including control, item and enemy AI cases, enters through
    /// the same validation path. Bindings follow the admitted actor order.
    pub fn stage(self, edit: impl FnOnce(&mut [Actor], &mut Setup)) -> Result<Scenario> {
        use crate::battle::{lifecycle::Lifecycle, party, rewards};
        use resonance_battle::{Control, Side};
        let mut session = native_session().clone();
        let mut field = self.party;
        session.rules = Arc::new(self.menus);
        field.bind_rules(&session);
        let roster = field
            .formation
            .iter()
            .take(4)
            .enumerate()
            .map(|(slot, character)| Ok((ActorId::from_index(slot)?, character.clone())))
            .collect::<Result<Vec<_>>>()?;
        let mut actors = roster
            .iter()
            .map(|(_, character)| {
                let member = field
                    .member(character)
                    .context("fixture member is missing")?;
                party::loadout(member, &session)?.standing(member)
            })
            .collect::<Result<Vec<_>>>()?;
        let mut enemies = vec![];
        while actors.len() < self.bindings.len() {
            enemies.push(PreparedEnemy {
                actor: ActorId::from_index(actors.len())?,
                level: 1,
                grade: 0,
                steal: None,
                steal_chance: 0,
                reward: rewards::EnemyReward {
                    monster: native_key(&session, 0)?,
                    experience: 0,
                    gald: 0,
                    drops: [None, None],
                    drop_chances: [0; 2],
                    bonus_drops: Default::default(),
                },
            });
            let mut enemy = actors[0].clone();
            enemy.side = Side::Enemy;
            enemy.control = Control::Enemy;
            actors.push(enemy);
        }
        let mut setup = Setup {
            devils_arms_unlocked: false,
            species_history: field.battles.species_history,
            enemies,
            level_difference: 0,
            actors: roster,
            formation: native_key::<resonance_content::battle_rules::Formation>(&session, 1)?,
            formation_count: 1,
            formation_drops: Vec::new(),
            hunting_symbol: None,
            lineups: None,
            fixed_result_view: false,
            style: Settings {
                entry_voice: false,
                escape_restricted: false,
                play_music: false,
                celebrate: false,
                victory_performance: true,
            },
            story: 0,
            colette_state: ColetteState::Normal,
            victory_story_flags: [false; 2],
            groups: vec![],
            performances: vec![],
            postures: vec![],
            victory_voices: Default::default(),
        };
        edit(&mut actors, &mut setup);
        let mut prepared = resonance_battle::PreparedBattle::new(
            actors.into_iter().zip(self.bindings),
            self.actions,
            1,
        )?;
        if !self.policies.is_empty() {
            prepared = prepared.with_items(Arc::new(self.policies))?;
        }
        let battle = prepared.finish()?;
        Scenario::admit(
            Arc::new(session),
            field,
            setup,
            battle,
            Lifecycle::new(None),
        )
    }
}
