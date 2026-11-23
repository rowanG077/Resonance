//! Resolve an encounter's enemy requirements before combat or resource activation.
mod assets;
mod common;
#[cfg(any(test, feature = "test-support"))]
#[path = "../../../resonance-events/tests/common/formation.rs"]
pub mod fixtures;
mod form;
pub use common::{
    Body as CommonBody, Common, Equipment as CommonEquipment, ModelKind as CommonModelKind,
};
pub(crate) mod event_assets;
pub(in crate::battle) use assets::PartyInput;
pub use assets::{Assets, Capture, EncounterScene};
mod placement;
mod preparation;
pub mod preview;
mod render;
pub(crate) mod resources;
use anyhow::{Context, Result, ensure};
pub use preparation::{PrepareOptions, PreparedEnemyMember, PreparedPartyMember, preview_effect};
pub use render::{
    AccessoryStyle, ModelAccessory, RenderEffect, RenderInstances, RenderModel, RenderTrail,
    TargetAnchor, effects as render_effects,
};
use resonance_content::{
    battle_formation::Settings,
    battle_rules::{Formation, FormationKey},
    monster::{Monster, MonsterBook},
    prepared::Files,
};
use std::sync::Arc;

/// A complete, inactive candidate. Presentation prepares these descriptors before
/// constructing the live battle; every ID belongs only to this candidate.
pub struct Prepared {
    pub core: resonance_battle::Battle,
    pub lifecycle: super::lifecycle::Lifecycle,
    /// Native bodies for scripted scenes when the combat form uses a different rig.
    pub event_bodies: std::collections::BTreeMap<
        resonance_content::characters::Key,
        (f32, Arc<resonance_battle::ModelDefinition>),
    >,
    pub models: Vec<RenderModel>,
    pub accessories: Vec<ModelAccessory>,
    pub effects: Vec<RenderEffect>,
    pub effect_banks: Vec<resonance_battle::EffectBank>,
    pub feedback: super::feedback::Feedback,
    pub poison_effect: resonance_battle::EffectAppearance,
    pub holy_song_effect: resonance_battle::EffectAppearance,
    pub stun_particle: Option<(
        resonance_battle::ResourceId,
        Arc<resonance_battle::ParticleDefinition>,
    )>,
    pub head_anchors: Vec<resonance_battle::HeadAnchor>,
    pub ambient_effect: Option<resonance_battle::AmbientEffect>,
    pub passive_effects: Vec<resonance_battle::PassiveEffect>,
    pub trails: Vec<RenderTrail>,
    pub characters: Vec<resonance_content::characters::Key>,
    pub music: resonance_content::music::Key,
    pub results: super::results::Setup,
}

pub struct Enemies {
    /// Keep every declared resource, including reserves with no initial actor.
    pub resources: Vec<EnemyResource>,
    pub spawns: Vec<Spawn>,
    pub formation_drops: Vec<resonance_content::monster::BonusDrops>,
    pub settings: Settings,
}

pub struct EnemyResource {
    pub key: resonance_content::battle_enemy::document::Key,
    pub monster_key: resonance_content::monster::Key,
    pub monster: Arc<Monster>,
    pub hidden_name: bool,
}

pub struct Spawn {
    pub resource: usize,
    pub variant: usize,
    pub texture_variant: u8,
    pub weapon_variant: u8,
    /// X/Z supplied by the encounter, or None for automatic placement.
    pub position: Option<[i16; 2]>,
    pub unsupported_reason: Option<String>,
}

/// The catalogue is the session's already loaded Monster Book. Both consumers
/// use its shared statistics and model publications. This resolves requirements;
/// it does not certify that models, behavior or battle presentation are ready.
pub fn enemies(
    files: &Files,
    catalogue: &MonsterBook,
    formations: &[FormationKey],
) -> Result<Enemies> {
    ensure!(!formations.is_empty(), "empty encounter");
    enemies_from_formations(
        |key| files.resource(key),
        files.catalogue()?,
        catalogue,
        formations,
    )
}

fn enemies_from_formations<'a>(
    mut definition: impl FnMut(&FormationKey) -> Result<&'a Formation>,
    definitions: &resonance_content::resources::Catalogue<
        resonance_content::battle_enemy::document::Entry,
    >,
    catalogue: &MonsterBook,
    formations: &[FormationKey],
) -> Result<Enemies> {
    ensure!(!formations.is_empty(), "empty encounter");
    let mut resources: Vec<EnemyResource> = Vec::new();
    let mut spawns = Vec::new();
    let mut formation_drops = Vec::new();
    let mut settings = None;
    for formation in formations {
        let row = definition(formation)
            .with_context(|| format!("unknown battle formation {formation}"))?;
        if !row.bonus_drops.is_empty() {
            formation_drops.push(row.bonus_drops.clone());
        }
        let combined = settings.get_or_insert_with(|| row.settings());
        combined.escape_restricted |= row.escape_restricted;
        let actors = row.bind(|key, hidden_name| {
            if let Some(index) = resources
                .iter()
                .position(|r| r.key == *key && r.hidden_name == hidden_name)
            {
                Ok(index)
            } else {
                let entry = definitions.get(key)?;
                let monster = catalogue.records.get(&entry.monster).with_context(|| {
                    format!(
                        "formation {formation} requires missing monster {}",
                        entry.monster
                    )
                })?;
                resources.push(EnemyResource {
                    key: key.clone(),
                    monster_key: entry.monster.clone(),
                    monster: Arc::new(monster.clone()),
                    hidden_name,
                });
                Ok(resources.len() - 1)
            }
        })?;
        for (resource, actor) in actors {
            let variant = usize::from(actor.variant);
            ensure!(
                variant < resources[resource].monster.statistics.len(),
                "formation {formation} requires missing enemy {} variant {variant}",
                resources[resource].key
            );
            spawns.push(Spawn {
                resource,
                variant,
                texture_variant: actor.texture_variant,
                weapon_variant: actor.weapon_variant,
                position: if formations.len() == 1 {
                    actor.position
                } else {
                    None
                },
                unsupported_reason: actor.unsupported_reason.clone(),
            });
        }
    }
    Ok(Enemies {
        resources,
        spawns,
        formation_drops,
        settings: settings.unwrap(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu_fixture as source;
    use resonance_content::{
        battle_enemy::document as enemy, battle_rules::FormationKey, library::Library,
        monster::MonsterStats, resources::Key,
    };
    use serde_json::json;

    struct Inputs {
        root: tempfile::TempDir,
        library: Library,
        catalogue: MonsterBook,
    }
    fn formation(name: &str) -> FormationKey {
        Key::new(format!("battle/formations/{name}")).unwrap()
    }
    fn enemy(name: &str) -> enemy::Key {
        Key::new(format!("battle/enemies/{name}")).unwrap()
    }
    fn monster(name: &str) -> resonance_content::monster::Key {
        Key::new(format!("monsters/{name}")).unwrap()
    }
    impl Inputs {
        fn select(&self, names: &[&str]) -> Result<Enemies> {
            enemies(
                source::files(&self.library)?.as_ref(),
                &self.catalogue,
                &names.iter().map(|name| formation(name)).collect::<Vec<_>>(),
            )
        }
        fn edit(&mut self, change: impl FnOnce(&mut resonance_content::battle_rules::Formation)) {
            let path = self.root.path().join(formation("encounter").entry_path());
            let mut row = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            change(&mut row);
            source::write(self.root.path(), &formation("encounter").entry_path(), &row).unwrap();
        }
        fn reopen(&mut self) -> Result<()> {
            self.library = Library::open(self.root.path(), &[])?;
            Ok(())
        }
    }
    fn inputs() -> Inputs {
        let statistics = MonsterStats {
            hp: 320,
            tp: 10,
            initial_hp: 0,
            initial_tp: 0,
            attack: 144,
            thrust: 143,
            defense: 10,
            intelligence: 31,
            accuracy: 73,
            evasion: 48,
            luck: 25,
            level: 4,
            experience: 5,
            gald: 20,
        };
        let (root, library) = source::library_with(|root| {
            source::write(root,"models/previews/enemy/model.jsonc",&json!({
                "parts":[{"mesh":"meshes/enemy.glb"}]}))?;
            for name in ["enemy","reserve"] {
                source::write(root,&monster(name).entry_path(),&json!({
                    "number":1,"name":name,"location":"field","category":"beast",
                    "unseen_count_group":0,"statistics":[statistics,MonsterStats{hp:700,..statistics.clone()}],
                    "drops":[null,null],"drop_chances":[0,0],"grade":0,"steal":null,
                    "steal_chance":0,"attack_element":null,"preview":"models/previews/enemy"}))?;
                source::write(root,&enemy(name).entry_path(),&json!({
                    "monster":monster(name),"rules":{"body_collider":{"radius":35,"height":160},
                    "entry_row":"random","actions":{"rows":[]},"profile":{
                        "walk_speed":1.0,"run_speed":2.0,"turn_ticks":1,"idle_ticks":1,"idle_variation":0,
                        "recoil_weight":"light","species":"unknown","stagger_threshold":1,"stagger_ticks":1,
                        "guard_reduction":0,"guard_pressure_limit":1,"armor":0,"center_offset":[0.0,0.0,0.0],
                        "target_anchor":"center","head_anchor":{"bone":"root"},"shadow":null,
                        "size":"small","death_motion":"idle","overlimit_bone":"root",
                        "casting":{"base_ticks":1,"opening_clip":"walk","opening_rate":1.0,"opening_blend":0,
                        "release_clip":"walk","release_rate":1.0,"release_blend":0,"release_start":0.0}}}}))?;
            }
            source::write(root,&formation("encounter").entry_path(),&json!({
                "escape_restricted":true,"actors":[
                    {"enemy":enemy("enemy"),"hidden_name":true,"statistics_variant":1,"position":[-50,30],
                     "unsupported_reason":"encounter appearance override is not prepared"},
                    {"enemy":enemy("enemy"),"hidden_name":true}],
                "reserves":[{"enemy":enemy("reserve"),"hidden_name":true}]}))?;
            Ok(())
        }).unwrap();
        let catalogue = MonsterBook {
            records: library
                .catalogue::<Monster>()
                .unwrap()
                .iter()
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect(),
            labels: Default::default(),
        };
        Inputs {
            root,
            library,
            catalogue,
        }
    }

    #[test]
    fn selects_variants_and_retains_resource_names_reserves_and_spawn_support() {
        let inputs = inputs();
        let selected = inputs.select(&["encounter"]).unwrap();
        assert_eq!(selected.resources.len(), 2);
        assert_eq!(selected.spawns.len(), 2);
        assert!(selected.settings.escape_restricted);
        assert!(
            selected
                .resources
                .iter()
                .all(|resource| resource.hidden_name)
        );
        let first = &selected.spawns[0];
        let second = &selected.spawns[1];
        assert_eq!(first.resource, second.resource);
        assert_eq!(
            selected.resources[first.resource].monster.statistics[first.variant].hp,
            700
        );
        assert_eq!(
            selected.resources[second.resource].monster.statistics[second.variant].hp,
            320
        );
        assert!(first.unsupported_reason.is_some());
        assert!(second.unsupported_reason.is_none());
        assert_eq!(first.position, Some([-50, 30]));
        assert_eq!(selected.resources[1].monster_key, monster("reserve"));
    }

    #[test]
    fn combined_formations_retain_every_spawn_and_share_resources() {
        let inputs = inputs();
        let combined = inputs.select(&["encounter"; 6]).unwrap();
        assert_eq!(combined.spawns.len(), 12);
        assert_eq!(combined.resources.len(), 2);
        assert!(combined.spawns.iter().all(|s| s.position.is_none()));
        assert_eq!(
            combined
                .spawns
                .iter()
                .map(|s| s.variant)
                .collect::<Vec<_>>(),
            [1, 0].repeat(6)
        );
        assert!(combined.settings.escape_restricted);
    }

    #[test]
    fn two_layers_award_monster_and_formation_drops_alongside_book_slots() -> Result<()> {
        use crate::battle::rewards::{self, EnemyReward, RewardInput};
        use resonance_events::{GameplayRandom, party::Party};
        use source::item;

        let inputs = inputs();
        let mut original = inputs.catalogue.records[&monster("enemy")].clone();
        original.drops = [Some(item(1)), Some(item(2))];
        original.drop_chances = [100; 2];
        source::write(
            inputs.root.path(),
            &monster("enemy").entry_path(),
            &original,
        )?;
        let mods = tempfile::tempdir()?;
        let layers = ["first", "second"].map(|name| mods.path().join(name));
        for (root, id, count) in [(&layers[0], 3, 99), (&layers[1], 4, 1)] {
            resonance_content::library::init_mod(root)?;
            std::fs::write(
                root.join("overlay.sym"),
                format!(
                    r#"
                script assets;
                use assets::Library;
                use assets::Monster;
                use assets::Formation;
                use std;
                pub fn patch(original: Library) -> Library {{
                    let mut library = original;
                    let mut enemy = library.monsters["monsters/enemy"];
                    enemy.bonus_drops = std::map::insert(enemy.bonus_drops, "{key}",
                        Monster::BonusDrop {{ chance: 50, count: {count}, modifiers: true }});
                    library.monsters["monsters/enemy"] = enemy;
                    let mut group = library.formations["battle/formations/encounter"];
                    group.bonus_drops = std::map::insert(group.bonus_drops, "{key}",
                        Formation::BonusDrop {{ chance: 100, count: 2, modifiers: false }});
                    library.formations["battle/formations/encounter"] = group;
                    return library;
                }}"#,
                    key = item(id)
                ),
            )?;
        }
        let files = source::files(&Library::open_paths(inputs.root.path(), &layers)?)?;
        let session = resonance_content::session::SessionData::load(&files)?;
        let menus = session.rules.as_ref().unwrap();
        let selected = enemies(&files, menus.monsters()?, &[formation("encounter")])?;
        let roster = selected
            .spawns
            .iter()
            .map(|spawn| {
                let enemy = &selected.resources[spawn.resource];
                EnemyReward::from_monster(&enemy.monster_key, &enemy.monster, spawn.variant)
            })
            .collect::<Result<Vec<_>>>()?;
        let random = GameplayRandom::new(1);
        let award = rewards::award(
            Party::new(&session, Default::default())?,
            &session,
            &resonance_content::arte::Catalogue::load(&files)?,
            &menus.titles,
            RewardInput {
                enemies: &roster,
                formation_drops: &selected.formation_drops,
                formation_count: 1,
                maximum_combo: 0,
                technical_smash_bonus: 100,
                level_difference: 0,
                modifiers: Default::default(),
            },
            random,
        )?;
        assert_eq!(award.party.monsters[&monster("enemy")].drops, [true; 2]);
        assert_eq!(award.party.items[&item(4)], 4);
        assert_eq!(award.party.items[&item(3)], 20);
        let overflow = &award.rewards.items[2];
        assert_eq!(
            (&overflow.item, overflow.count, overflow.overflow),
            (&item(3), 200, true)
        );
        assert_eq!(award.random, random);
        Ok(())
    }

    #[test]
    fn automatic_placement_does_not_use_stored_coordinates() {
        let mut inputs = inputs();
        inputs.edit(|row| {
            row.escape_restricted = false;
            for actor in &mut row.actors {
                actor.position = None;
            }
        });
        inputs.reopen().unwrap();
        let selected = inputs.select(&["encounter"]).unwrap();
        assert!(!selected.settings.escape_restricted);
        assert!(selected.spawns.iter().all(|spawn| spawn.position.is_none()));
    }

    #[test]
    fn runtime_validates_only_the_selected_formation() -> Result<()> {
        let mut inputs = inputs();
        let mut broken = inputs
            .library
            .catalogue::<resonance_content::battle_rules::Formation>()?
            .get(&formation("encounter"))?
            .clone();
        broken.actors[0].variant = u8::MAX;
        source::write(
            inputs.root.path(),
            &formation("broken").entry_path(),
            &broken,
        )?;
        inputs.reopen()?;
        assert_eq!(inputs.select(&["encounter"])?.spawns.len(), 2);
        assert!(inputs.select(&["broken"]).is_err());
        Ok(())
    }

    #[test]
    fn missing_inputs_resources_variants_and_invalid_slots_fail_before_activation() {
        let inputs = inputs();
        assert!(
            enemies(
                &Files::default(),
                &inputs.catalogue,
                &[formation("encounter")]
            )
            .is_err()
        );
        assert!(inputs.select(&["missing"]).is_err());
        for change in [
            |row: &mut resonance_content::battle_rules::Formation| {
                row.reserves[0].enemy = enemy("missing")
            },
            |row: &mut resonance_content::battle_rules::Formation| row.actors[0].variant = 2,
            |row: &mut resonance_content::battle_rules::Formation| row.actors[0].count = 0,
        ] {
            let mut changed = self::inputs();
            changed.edit(change);
            assert!(
                changed
                    .reopen()
                    .and_then(|_| changed.select(&["encounter"]))
                    .is_err()
            );
        }
        assert_eq!(
            inputs.catalogue.records[&monster("enemy")].statistics[0].hp,
            320
        );
        // Drop/steal references are now validated by the actual namespace, not a native ordinal bound.
        for name in ["enemy", "reserve"] {
            let inputs = self::inputs();
            let mut value = serde_json::to_value(
                inputs
                    .library
                    .catalogue::<Monster>()
                    .unwrap()
                    .get(&monster(name))
                    .unwrap(),
            )
            .unwrap();
            let property = if name == "enemy" { "drops" } else { "steal" };
            let item = source::item(7);
            value[property] = if name == "enemy" {
                json!([item, null])
            } else {
                json!(item)
            };
            source::write(inputs.root.path(), &monster(name).entry_path(), &value).unwrap();
            let valid = Library::open(inputs.root.path(), &[]).unwrap();
            let admitted = valid
                .catalogue::<Monster>()
                .unwrap()
                .get(&monster(name))
                .unwrap();
            assert_eq!(
                if name == "enemy" {
                    &admitted.drops[0]
                } else {
                    &admitted.steal
                },
                &Some(item),
            );
            value[property] = if name == "enemy" {
                json!(["items/missing", null])
            } else {
                json!("items/missing")
            };
            source::write(inputs.root.path(), &monster(name).entry_path(), &value).unwrap();
            let error =
                Library::open(inputs.root.path(), &[]).expect_err("missing item was admitted");
            let message = format!("{error:#}");
            assert!(message.contains(&monster(name).entry_path()), "{message}");
            assert!(message.contains(property), "{message}");
            assert!(message.contains("items/missing"), "{message}");
        }
    }
}
