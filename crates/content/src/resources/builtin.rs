//! The application registers each actual Rust document family once here.
use super::{NativeBindings, Registry, Resource, Selectors, registry::DocumentRegistration};
use crate::characters::CharacterBound;
use crate::skit::document::portraits;
use crate::{
    arte, battle_enemy, battle_event, battle_model, battle_rules, battle_stage, characters,
    cooking, costumes, ex_skills, field, font, items, menu_data, overworld, skit, titles,
};
use anyhow::Result;
use std::collections::BTreeMap;

/// Script types use UpperCamelCase for the same family and field names used by Rust.
fn type_name(identifier: &str) -> String {
    let mut name = String::new();
    for word in identifier.split(['-', '_']) {
        let mut letters = word.chars();
        if let Some(initial) = letters.next() {
            name.push(initial.to_ascii_uppercase());
            name.push_str(letters.as_str());
        }
    }
    name
}

impl Registry {
    fn fixed<T>(&mut self, field: &str, path: &str) -> Result<DocumentRegistration<'_, T>>
    where
        T: serde::de::DeserializeOwned
            + symphonia_script::schema::AssetSchema
            + Send
            + Sync
            + 'static,
    {
        self.document(field, path, &format!("assets::{}", type_name(field)))
    }

    fn family<T: Resource + symphonia_script::schema::AssetSchema>(
        &mut self,
        field: &str,
        native: Option<&str>,
    ) -> Result<()> {
        self.named_family::<T>(field, &type_name(T::FAMILY), &[], native)
    }

    fn named_family<T: Resource + symphonia_script::schema::AssetSchema>(
        &mut self,
        field: &str,
        name: &str,
        aliases: &[&str],
        native: Option<&str>,
    ) -> Result<()> {
        self.register::<T>(field, &format!("assets::{name}"))?;
        for alias in aliases {
            self.alias::<T>(alias)?;
        }
        if let Some(path) = native {
            self.bindings::<T>(
                T::FAMILY,
                &T::FAMILY.replace('-', "_"),
                name,
                path,
                Selectors::Original,
            )?;
        }
        Ok(())
    }
}

pub(crate) fn registry() -> Result<(&'static Registry, symphonia_script::schema::TypeId)> {
    use std::sync::LazyLock;
    static SCHEMA: LazyLock<Result<(Registry, symphonia_script::schema::TypeId)>> =
        LazyLock::new(build);
    SCHEMA
        .as_ref()
        .map(|(registry, root)| (registry, *root))
        .map_err(|error| anyhow::anyhow!("{error:#}"))
}

fn build() -> Result<(Registry, symphonia_script::schema::TypeId)> {
    let mut registry = Registry::default();
    let continents = &["world/sylvarant", "world/tethe-alla"];
    registry.document::<crate::battle_projectile::Table>(
        "native_projectiles",
        crate::battle_projectile::PATH,
        "assets::NativeProjectileRecipes",
    )?;
    registry
        .fixed::<crate::battle_effect::Tints>("battle_tints", crate::battle_effect::TINTS_PATH)?;
    registry.fixed::<BTreeMap<String, crate::battle_model::TrailMaterial>>(
        "battle_trails",
        crate::battle_model::document::trails::MATERIALS,
    )?;
    registry
        .fixed("synthesis", resonance_audio::effect::recipe::TABLES)?
        .validate(resonance_audio::music_voice::Tables::validate);
    registry.documents::<resonance_audio::effect::Definition>(
        "sound_recipes",
        &[crate::sound::Definition::ROOT],
        Some("recipe.jsonc"),
        "assets::SoundRecipe",
    )?;
    registry.documents::<resonance_audio::effect::recipe::SharedProgram>(
        "sound_programs",
        &["audio/effects/programs"],
        Some("program.jsonc"),
        "assets::SoundProgram",
    )?;
    registry
        .fixed("input_prompts", crate::input_prompts::MANIFEST_PATH)?
        .validate(crate::input_prompts::Atlas::validate);
    registry
        .fixed("controller_textures", crate::input_prompts::FIELD_BANK_PATH)?
        .validate(crate::physical_scene::TextureCatalogue::validate);
    registry
        .documents(
            "overlay_art",
            &[
                "effects/overlays",
                "ui/location-titles",
                "ui/emotions",
                "ui/ending",
                "ui/izoold",
            ],
            None,
            "assets::OverlayArt",
        )?
        .validate(crate::physical_scene::TextureCatalogue::validate);
    registry
        .fixed("title_art", "ui/title/title-screen.jsonc")?
        .validate(crate::physical_scene::TextureCatalogue::validate);
    registry.fixed::<BTreeMap<
        characters::Key,
        NativeBindings<crate::battle_model::document::PartyDefinition>,
    >>("party_model_bindings", "bindings/party-models.jsonc")?;
    registry.named_family::<items::Entry>(
        "items",
        "Item",
        &["game::items::Item", "game::text::Item"],
        Some("bindings/items.jsonc"),
    )?;
    registry.family::<items::Description>("equipment_descriptions", None)?;
    registry.family::<crate::model_preview::ModelPreview>("preview_models", None)?;
    registry.family::<crate::monster::Monster>("monsters", Some(crate::monster::BINDINGS))?;
    registry.family::<crate::figurine::Figurine>("figurines", Some(crate::figurine::BINDINGS))?;
    registry.fixed::<crate::monster::Labels>("monster_book", menu_data::MONSTER_BOOK_PATH)?;
    registry.fixed::<crate::figurine::Labels>("figurine_book", menu_data::FIGURINES_PATH)?;
    registry.named_family::<characters::Entry>(
        "characters",
        "Character",
        &[
            "game::characters::Character",
            "game::party::Character",
            "game::text::Character",
        ],
        Some("bindings/characters.jsonc"),
    )?;
    registry.named_family::<characters::GrowthTable>(
        "growth_profiles",
        "GrowthProfile",
        &[],
        None,
    )?;
    registry.family::<characters::Learning>("learning", None)?;
    registry.family::<titles::Entry>("titles", None)?;
    registry.family::<costumes::Entry>("costumes", None)?;
    registry.family::<arte::document::Entry>("artes", Some(arte::document::BINDINGS))?;
    registry.family::<crate::action::Definition>("actions", None)?;
    registry.family::<crate::effect::Particle>("particles", None)?;
    registry.family::<crate::action::Effect>("battle_effects", None)?;
    registry.family::<crate::action::Projectile>("projectiles", None)?;
    registry.family::<ex_skills::Skill>("ex_skills", Some("bindings/ex-skills.jsonc"))?;
    registry.family::<cooking::Recipe>("recipes", Some("bindings/recipes.jsonc"))?;
    registry.family::<cooking::Group>("ingredient_groups", None)?;
    registry.family::<menu_data::world_map::Shop>("shops", Some("bindings/shops.jsonc"))?;
    registry.family::<menu_data::crafting::Recipe>("crafting_recipes", None)?;
    registry.family::<menu_data::crafting::Vendor>(
        "crafting_vendors",
        Some("bindings/crafting-vendors.jsonc"),
    )?;
    registry.named_family::<battle_enemy::document::Entry>(
        "enemies",
        "Enemy",
        &["game::battle::Enemy"],
        Some(battle_enemy::document::MAPPINGS),
    )?;
    registry.family::<crate::battle_effect::document::Definition>("native_enemy_effects", None)?;
    registry.documents::<crate::battle_effect::document::Definition>(
        "native_scene_effects",
        &[
            "battle/scenes",
            "battle/skills",
            battle_stage::document::Definition::ROOT,
        ],
        Some("effects.jsonc"),
        "assets::NativeSceneEffects",
    )?;
    for (field, path) in [
        (
            "native_common_effects",
            crate::battle_effect::document::COMMON,
        ),
        (
            "native_technique_effects",
            crate::battle_effect::document::TECHNIQUES,
        ),
    ] {
        registry.fixed::<crate::battle_effect::document::Definition>(field, path)?;
    }
    registry.family::<battle_enemy::document::NativeActions>(
        "native_enemy_actions",
        Some(battle_enemy::document::NATIVE_ACTIONS),
    )?;
    registry.named_family::<battle_rules::Formation>(
        "formations",
        "Formation",
        &["game::battle::Formation"],
        Some("bindings/formations.jsonc"),
    )?;
    registry.named_family::<battle_rules::FormationPool>(
        "encounter_pools",
        "EncounterPool",
        &["game::battle::EncounterPool"],
        Some("bindings/encounter-pools.jsonc"),
    )?;
    registry.named_family::<battle_stage::document::Definition>(
        "arenas",
        "Arena",
        &["game::battle::Arena"],
        Some(battle_stage::document::MAPPINGS),
    )?;
    registry.family::<battle_rules::Character>("battle_profiles", None)?;
    registry.fixed::<crate::battle_action::Engagement>("enemy_ai", battle_rules::ENEMY_AI)?;
    registry
        .fixed("battle_rules", battle_rules::PARTY)?
        .validate(battle_rules::Party::validate)
        .validate_links(battle_rules::Party::validate_links);
    registry
        .fixed::<battle_rules::NativeNormals>(
            "native_normal_attacks",
            battle_rules::NORMAL_ATTACKS,
        )?
        .validate(|characters| {
            for attacks in characters.values() {
                crate::battle_normal::document::validate_native(attacks)?;
            }
            Ok(())
        });
    registry
        .fixed("native_martial_attacks", battle_rules::MARTIAL_ATTACKS)?
        .validate(crate::battle_martial::Catalogue::validate_bindings);
    registry.fixed::<battle_rules::NativeOpeners>(
        "native_unison_openers",
        battle_rules::UNISON_OPENERS,
    )?;
    registry.fixed::<battle_rules::NativeMatching>(
        "native_unison_matching",
        battle_rules::UNISON_MATCHING,
    )?;
    registry
        .fixed("unison", crate::battle_unison::PATH)?
        .validate(battle_rules::Unison::validate)
        .validate_links(battle_rules::Unison::validate_links);
    registry.named_family::<crate::battle_scene::document::Definition>(
        "battle_scenes",
        "Scene",
        &[],
        None,
    )?;
    registry.bindings::<crate::battle_scene::document::Definition>(
        "scene",
        "scene",
        "Scene",
        crate::battle_scene::document::TECHNIQUES,
        Selectors::Forward,
    )?;
    registry.bindings::<crate::battle_scene::document::Definition>(
        "skill",
        "skill_scene",
        "SkillScene",
        crate::battle_scene::document::SKILLS,
        Selectors::Forward,
    )?;
    registry
        .fixed("defense_system", crate::battle_defense_system::PATH)?
        .validate(battle_rules::DefenseSystem::validate_rules)
        .validate_links(|defense, path, library| {
            crate::sound::require_role_at(
                library,
                path,
                "$[\"repair_sound\"]",
                &defense.repair_sound,
                crate::sound::Role::Effect,
            )
        });
    registry
        .fixed::<battle_rules::Recoil>("recoil", crate::battle_recoil::PATH)?
        .validate(|recoil| recoil.clone().prepare().map(|_| ()));
    registry
        .document::<crate::battle_victory::Lineups>(
            "victory_lineups",
            crate::battle_victory::LINEUPS,
            "assets::VictoryLineups",
        )?
        .validate(crate::battle_victory::Lineups::validate);
    registry.fixed::<Vec<crate::battle_victory::document::NamedGroup>>(
        "victory_groups",
        crate::battle_victory::document::GROUPS,
    )?;
    registry.documents::<crate::battle_victory::document::Definition>(
        "victories",
        &[battle_model::document::PartyDefinition::ROOT],
        Some("victory.jsonc"),
        "assets::Victory",
    )?;
    registry.named_family::<field::document::Definition>(
        "fields",
        "Field",
        &["game::field::Field"],
        Some(crate::library::FIELDS),
    )?;
    registry.family::<field::document::script::Animation>("field_animations", None)?;
    registry.family::<field::document::script::Camera>("field_cameras", None)?;
    registry.family::<field::document::script::Overlay>("field_overlays", None)?;
    registry.family::<field::document::Model>("field_models", Some(field::document::MODELS))?;
    registry.family::<battle_model::document::PartyDefinition>("party_models", None)?;
    registry.family::<battle_model::document::WeaponDefinition>("equipment_models", None)?;
    registry.family::<battle_event::document::Definition>(
        "battle_events",
        Some(battle_event::document::MAPPINGS),
    )?;
    registry.documents::<battle_event::document::Actor>(
        "battle_event_actors",
        &["battle/events/actors"],
        Some("actor.jsonc"),
        "assets::BattleEventActor",
    )?;
    registry.named_family::<overworld::document::Model>(
        "world_models",
        "WorldModel",
        &["game::world::Model"],
        None,
    )?;
    registry.family::<overworld::document::Definition>("worlds", None)?;
    registry.named_family::<overworld::landmarks::Landmark>(
        "locations",
        "Location",
        &["game::world::Location"],
        Some(overworld::document::LOCATIONS),
    )?;
    registry.bindings::<overworld::document::Model>(
        "world_actor",
        "world_actor",
        "WorldActor",
        overworld::document::ACTORS,
        Selectors::Forward,
    )?;
    registry.bindings::<overworld::document::Model>(
        "world_marker",
        "world_marker",
        "WorldMarker",
        overworld::document::MARKERS,
        Selectors::Forward,
    )?;
    registry
        .documents::<overworld::document::Continent>(
            "continents",
            continents,
            Some("continent.jsonc"),
            "assets::Continent",
        )?
        .validate_links(|continent, path, _| continent.validate(path));
    registry
        .fixed("world_movement", "world/movement.jsonc")?
        .validate(overworld::MovementParameters::validate);
    registry
        .fixed::<overworld::encounters::Definition>("world_encounters", "world/encounters.jsonc")?;
    registry.documents::<overworld::document::Terrain>(
        "world_terrain",
        continents,
        Some("terrain.jsonc"),
        "assets::WorldTerrain",
    )?;
    registry.documents::<overworld::document::Terrain>(
        "world_alternate_terrain",
        continents,
        Some("alternate.jsonc"),
        "assets::WorldAlternateTerrain",
    )?;
    registry.family::<font::BitmapFont>("fonts", None)?;
    registry.named_family::<skit::document::Definition>(
        "skits",
        "Skit",
        &["game::skits::Skit"],
        Some(skit::document::BINDINGS),
    )?;
    registry.named_family::<portraits::Document>(
        "portraits",
        "Portrait",
        &["game::portraits::Portrait"],
        Some(portraits::PATH),
    )?;

    // These selectors are meaningful only with their explicit character owner.
    // Their native codecs consume these same typed documents; they are not
    // registered as fictitious global scalar selector namespaces.
    registry
        .fixed::<BTreeMap<characters::Key, NativeBindings<titles::Entry>>>(
            "title_bindings",
            titles::Entry::BINDINGS,
        )?
        .validate_links(|bindings, _, library| {
            characters::validate_bindings(bindings, |owner, title| {
                characters::require_owner(library, owner, title, |row| &row.character)
            })
        });
    registry
        .fixed::<BTreeMap<characters::Key, NativeBindings<costumes::Entry>>>(
            "costume_bindings",
            costumes::Entry::BINDINGS,
        )?
        .validate_links(|bindings, _, library| {
            characters::validate_bindings(bindings, |owner, costume| {
                characters::require_owner(library, owner, costume, |row| &row.character)
            })
        });
    registry
        .fixed::<BTreeMap<characters::Key, NativeBindings<ex_skills::Skill>>>(
            "compound_ex_skill_bindings",
            ex_skills::Skill::BINDINGS,
        )?
        .validate_links(|bindings, _, library| {
            // The native selector identifies a recipe. A mod can replace the
            // owner's learnable list independently of that selector.
            let skills = library.catalogue::<ex_skills::Skill>()?;
            characters::validate_bindings(bindings, |owner, skill| {
                anyhow::ensure!(
                    skills.get(skill)?.recipe_for(owner).is_some(),
                    "compound {skill} requires one recipe for {owner}"
                );
                Ok(())
            })
        });

    registry.fixed::<crate::session::PartyRules>("party_rules", crate::session::PARTY_RULES)?;
    registry.fixed::<ex_skills::Configuration>("ex_skill_configuration", ex_skills::PATH)?;
    registry.fixed::<cooking::Configuration>("cooking", cooking::PATH)?;
    registry.fixed::<menu_data::FieldForaging>("foraging", crate::foraging::PATH)?;
    registry.fixed::<crate::strategy::Document>("strategy", crate::strategy::PATH)?;
    registry.fixed::<menu_data::world_map::document::Document>(
        "world_map",
        menu_data::WORLD_MAP_PATH,
    )?;
    registry
        .fixed::<menu_data::crafting::document::Document>("crafting", menu_data::CRAFTING_PATH)?;
    registry.fixed::<menu_data::document::Presentation>(
        "menu_presentation",
        menu_data::PRESENTATION_PATH,
    )?;
    registry.named_family::<crate::menu_screen::Screen>(
        "menu_screens",
        "MenuScreen",
        &["game::ui::Screen"],
        None,
    )?;
    registry
        .fixed("grade_shop", menu_data::GRADE_SHOP_PATH)?
        .validate(crate::grade::Shop::validate);
    registry
        .document("manual", menu_data::MANUAL_PATH, "assets::TrainingManual")?
        .validate(menu_data::TrainingManual::validate);
    registry
        .fixed("synopsis", menu_data::SYNOPSIS_PATH)?
        .validate(menu_data::SynopsisData::validate);
    registry
        .fixed("rename", menu_data::RENAME_PATH)?
        .validate(menu_data::RenameData::validate);
    registry
        .fixed::<crate::options::Document>("options", crate::options::PATH)?
        .validate(|options| options.validated_defaults().map(drop));
    registry
        .fixed("dialogue", "ui/dialogue.jsonc")?
        .validate(font::DialogueArt::validate);
    registry
        .document("title", crate::startup::PATH, "assets::TitleScreen")?
        .validate(crate::startup::Definition::validate)
        .validate_links(crate::startup::Definition::validate_links);
    registry
        .document::<crate::startup::boot::Sequence>(
            "boot",
            crate::startup::BOOT,
            "assets::BootSequence",
        )?
        .validate(|sequence| sequence.duration().map(|_| ()));
    registry
        .fixed::<crate::startup::Cues>("menu_audio", "audio/menu.jsonc")?
        .validate_links(|cues, path, library| {
            for sound in cues.cues.values() {
                crate::sound::require_role_at(
                    library,
                    path,
                    "$[\"cues\"]",
                    sound,
                    crate::sound::Role::Effect,
                )?;
            }
            Ok(())
        });
    registry
        .fixed("menu_art", "ui/menu.jsonc")?
        .validate(crate::menu::MenuArt::validate_structure);
    registry
        .fixed("game_over", crate::game_over::document::PATH)?
        .validate(crate::game_over::Art::validate);
    registry
        .fixed::<crate::battle_ui::Art<String>>("battle_ui", crate::battle_ui::document::PATH)?;
    registry
        .fixed::<crate::credits::document::Definition>("credits", crate::credits::document::PATH)?;
    registry
        .documents::<field::document::Scene>(
            "field_scenes",
            &[field::document::Definition::ROOT],
            Some("scene.jsonc"),
            "assets::FieldScene",
        )?
        .validate_links(|scene, _, library| {
            if !scene.environment.is_empty() {
                let settings = crate::resources::property(
                    "$[\"settings\"]",
                    library.document::<field::settings::Settings>(&scene.effects),
                )?;
                crate::resources::property(
                    "$[\"environment\"]",
                    scene.environment.clone().resolve(&settings.environment),
                )?;
            }
            Ok(())
        });
    registry
        .documents(
            "physical_scenes",
            &[field::document::Definition::ROOT],
            Some("physical.jsonc"),
            "assets::PhysicalScene",
        )?
        .validate(crate::physical_scene::Scene::validate_metadata);
    registry.documents::<field::document::Actors>(
        "field_actors",
        &[field::document::Definition::ROOT],
        Some("actors.jsonc"),
        "assets::FieldActors",
    )?;
    registry.bindings::<field::document::Model>(
        "standalone_model",
        "standalone_model",
        "StandaloneModel",
        field::document::STANDALONE_MODELS,
        Selectors::Original,
    )?;
    registry.fixed::<BTreeMap<String, field::document::ModelGroup>>(
        "field_model_groups",
        field::document::MODEL_GROUPS,
    )?;
    registry
        .fixed::<BTreeMap<String, String>>("field_model_joints", field::document::JOINT_MAPPINGS)?;
    registry.fixed::<field::document::AnimationMappings>(
        "animation_bindings",
        field::document::ANIMATIONS,
    )?;
    registry.fixed::<field::document::SharedBankBindings>(
        "animation_targets",
        field::document::ANIMATION_BINDINGS,
    )?;
    registry
        .fixed::<field::document::CameraBindings>("camera_bindings", field::document::CAMERAS)?;
    registry
        .fixed("field_settings", field::settings::PATH)?
        .validate(field::settings::Settings::validate);
    registry.fixed::<BTreeMap<u16, skit::PortraitRecipe>>("portrait_tracks", portraits::TRACKS)?;

    crate::sound::register(&mut registry)?;
    registry.named_family::<crate::music::Definition>(
        "music",
        "Music",
        &["game::audio::Music"],
        Some(crate::field_audio::document::MUSIC),
    )?;
    registry.named_family::<crate::movie::Definition>(
        "movies",
        "Movie",
        &["game::movies::Movie"],
        Some(crate::movie::BINDINGS),
    )?;
    registry.named_family::<overworld::document::cinematics::Presentation>(
        "world_cinematics",
        "WorldCinematic",
        &["game::world::Cinematic"],
        Some(overworld::document::cinematics::BINDINGS),
    )?;
    let root = registry.root()?;
    Ok((registry, root))
}
