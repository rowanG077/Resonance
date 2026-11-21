//! Built-in Library fields in schema order. Each row describes the type the
//! runtime receives, its source, and any checks beyond the Rust schema.
use super::{NativeBindings, Registry, Resource, Selectors};
use crate::characters::CharacterBound;
use crate::skit::document::portraits;
use crate::{
    arte, battle_effect, battle_enemy, battle_event, battle_model, battle_rules, battle_scene,
    battle_stage, battle_victory, characters, cooking, costumes, ex_skills, field, font, items,
    menu_data, overworld, physical_scene, skit, sound,
};
use anyhow::Result;
use std::collections::BTreeMap;
use std::sync::LazyLock;
use symphonia_script::schema::TypeId;

/// Exports default to the UpperCamelCase family (resources) or field (documents).
fn type_name(identifier: &str, explicit: &str) -> String {
    if !explicit.is_empty() {
        return explicit.into();
    }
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

// A field with no explicit source is a Resource catalogue. The optional
// binding map and script aliases are necessarily for that same Rust type.
// Single files and directory documents use the same typed validation hooks.
macro_rules! fields {
    ($registry:ident; $(
        $field:ident: $ty:ty $(as $export:ident)?
        $(= $kind:ident($($arg:expr),+) $(.$check:ident($($validator:expr)?))*)?
        $(=> $bindings:expr)? $(, $alias:literal)*;
    )+) => {$(
        fields!(@register $registry, $ty, stringify!($field), stringify!($($export)?);
            $(=> $bindings)? $(, $alias)* $(= $kind($($arg),+) $(.$check($($validator)?))*)?
        );
    )+};
    (@register $registry:ident, $ty:ty, $field:expr, $export:expr;
        $(=> $bindings:expr)? $(, $alias:literal)*
    ) => {{
        let family = <$ty as Resource>::FAMILY;
        let name = type_name(family, $export);
        $registry.register::<$ty>($field, &format!("assets::{name}"))?;
        $($registry.alias::<$ty>($alias)?;)*
        $($registry.bindings::<$ty>(
            family, &family.replace('-', "_"), &name, $bindings, Selectors::Original,
        )?;)?
    }};
    (@register $registry:ident, $ty:ty, $field:expr, $export:expr;
        = bindings($domain:expr, $path:expr, $selectors:expr)
    ) => {
        $registry.bindings::<$ty>($domain, $field, &type_name($field, $export), $path, $selectors)?
    };
    (@register $registry:ident, $ty:ty, $field:expr, $export:expr;
        = $kind:ident($($arg:expr),+) $(.$check:ident($($validator:expr)?))*
    ) => {{
        let name = type_name($field, $export);
        $registry.$kind::<$ty>($field, $($arg,)+ &format!("assets::{name}"))?
            $(.$check(fields!(@validator $ty, $check $(, $validator)?)))*;
    }};
    (@validator $ty:ty, $method:ident) => { <$ty>::$method };
    (@validator $ty:ty, $method:ident, $check:expr) => { $check };
}

pub(crate) fn registry() -> Result<(&'static Registry, TypeId)> {
    static SCHEMA: LazyLock<Result<(Registry, TypeId)>> = LazyLock::new(build);
    SCHEMA
        .as_ref()
        .map(|(registry, root)| (registry, *root))
        .map_err(|error| anyhow::anyhow!("{error:#}"))
}

type ByCharacter<T> = BTreeMap<characters::Key, NativeBindings<T>>;

fn build() -> Result<(Registry, TypeId)> {
    let mut registry = Registry::default();
    let art = &[
        "effects/overlays",
        "ui/location-titles",
        "ui/emotions",
        "ui/ending",
        "ui/izoold",
    ];
    fields! { registry;
        native_projectiles: crate::battle_projectile::Table as NativeProjectileRecipes =
            document(crate::battle_projectile::PATH);
        battle_tints: battle_effect::Tints = document(battle_effect::TINTS_PATH);
        battle_trails: BTreeMap<String, battle_model::TrailMaterial> =
            document(battle_model::document::trails::MATERIALS);
        synthesis: resonance_audio::music_voice::Tables = document(resonance_audio::effect::recipe::TABLES).validate();
        sound_recipes: resonance_audio::effect::Definition as SoundRecipe =
            documents(&[sound::Definition::ROOT], Some("recipe.jsonc"));
        sound_programs: resonance_audio::effect::recipe::SharedProgram as SoundProgram =
            documents(&["audio/effects/programs"], Some("program.jsonc"));
        input_prompts: crate::input_prompts::Atlas = document(crate::input_prompts::MANIFEST_PATH).validate();
        controller_textures: physical_scene::TextureCatalogue = document(crate::input_prompts::FIELD_BANK_PATH).validate();
        overlay_art: physical_scene::TextureCatalogue = documents(art, None).validate();
        title_art: physical_scene::TextureCatalogue = document("ui/title/title-screen.jsonc").validate();
        party_model_bindings: ByCharacter<battle_model::document::PartyDefinition> =
            document("bindings/party-models.jsonc");
        items: items::Entry => "bindings/items.jsonc", "game::items::Item", "game::text::Item";
        equipment_descriptions: items::Description;
        preview_models: crate::model_preview::ModelPreview;
        monsters: crate::monster::Monster => crate::monster::BINDINGS;
        figurines: crate::figurine::Figurine => crate::figurine::BINDINGS;
        monster_book: crate::monster::Labels = document(menu_data::MONSTER_BOOK_PATH);
        figurine_book: crate::figurine::Labels = document(menu_data::FIGURINES_PATH);
        characters: characters::Entry => "bindings/characters.jsonc",
            "game::characters::Character", "game::party::Character", "game::text::Character";
        growth_profiles: characters::GrowthTable as GrowthProfile;
        learning: characters::Learning;
        titles: crate::titles::Entry, "game::titles::Title";
        costumes: costumes::Entry;
        artes: arte::document::Entry => arte::document::BINDINGS, "game::artes::Arte";
        actions: crate::action::Definition;
        particles: crate::effect::Particle;
        battle_effects: crate::action::Effect;
        projectiles: crate::action::Projectile;
        ex_skills: ex_skills::Skill => "bindings/ex-skills.jsonc";
        recipes: cooking::Recipe => "bindings/recipes.jsonc", "game::recipes::Recipe";
        ingredient_groups: cooking::Group;
        shops: menu_data::world_map::Shop => "bindings/shops.jsonc", "game::ui::Shop";
        crafting_recipes: menu_data::crafting::Recipe;
        crafting_vendors: menu_data::crafting::Vendor => "bindings/crafting-vendors.jsonc", "game::ui::Vendor";
    }
    battle(&mut registry)?;
    scenes(&mut registry)?;
    menus(&mut registry)?;
    field_assets(&mut registry)?;
    let root = registry.root()?;
    Ok((registry, root))
}

fn battle(registry: &mut Registry) -> Result<()> {
    let scenes = &[
        "battle/scenes",
        "battle/skills",
        battle_stage::document::Definition::ROOT,
    ];
    fields! { registry;
        enemies: battle_enemy::document::Entry => battle_enemy::document::MAPPINGS, "game::battle::Enemy";
        native_enemy_effects: battle_effect::document::Definition;
        native_scene_effects: battle_effect::document::Definition = documents(scenes, Some("effects.jsonc"));
        native_common_effects: battle_effect::document::Definition = document(battle_effect::document::COMMON);
        native_technique_effects: battle_effect::document::Definition = document(battle_effect::document::TECHNIQUES);
        formations: battle_rules::Formation => "bindings/formations.jsonc", "game::battle::Formation";
        encounter_pools: battle_rules::FormationPool => "bindings/encounter-pools.jsonc", "game::battle::EncounterPool";
        arenas: battle_stage::document::Definition => battle_stage::document::MAPPINGS, "game::battle::Arena";
        battle_profiles: battle_rules::Character;
        enemy_ai: crate::battle_action::Engagement = document(battle_rules::ENEMY_AI);
        battle_rules: battle_rules::Party = document(battle_rules::PARTY).validate().validate_links();
        native_unison_matching: battle_rules::NativeMatching = document(battle_rules::UNISON_MATCHING);
        unison: battle_rules::Unison = document(crate::battle_unison::PATH).validate().validate_links();
        battle_scenes: battle_scene::document::Definition as Scene;
        scene: battle_scene::document::Definition =
            bindings("scene", battle_scene::document::TECHNIQUES, Selectors::Forward);
        skill_scene: battle_scene::document::Definition =
            bindings("skill", battle_scene::document::SKILLS, Selectors::Forward);
        defense_system: battle_rules::DefenseSystem = document(crate::battle_defense_system::PATH)
            .validate(battle_rules::DefenseSystem::validate_rules)
            .validate_links(|defense, path, library| {
                sound::require_role_at(library, path, r#"$["repair_sound"]"#, &defense.repair_sound, sound::Role::Effect)
            });
        recoil: battle_rules::Recoil = document(crate::battle_recoil::PATH)
            .validate(|recoil| recoil.clone().prepare().map(drop));
        victory_lineups: battle_victory::Lineups = document(battle_victory::LINEUPS).validate();
        victory_groups: Vec<battle_victory::document::NamedGroup> = document(battle_victory::document::GROUPS);
        victories: battle_victory::document::Definition as Victory =
            documents(&[battle_model::document::PartyDefinition::ROOT], Some("victory.jsonc"));
    }
    Ok(())
}

fn scenes(registry: &mut Registry) -> Result<()> {
    let continents = &["world/sylvarant", "world/tethe-alla"];
    fields! { registry;
        fields: field::document::Definition => crate::library::FIELDS, "game::field::Field";
        field_animations: field::document::script::Animation;
        field_cameras: field::document::script::Camera;
        field_overlays: field::document::script::Overlay;
        field_models: field::document::Model => field::document::MODELS;
        party_models: battle_model::document::PartyDefinition;
        equipment_models: battle_model::document::WeaponDefinition;
        battle_events: battle_event::document::Definition => battle_event::document::MAPPINGS;
        battle_event_actors: battle_event::document::Actor as BattleEventActor =
            documents(&["battle/events/actors"], Some("actor.jsonc"));
        world_models: overworld::document::Model, "game::world::Model";
        worlds: overworld::document::Definition;
        locations: overworld::landmarks::Landmark as Location =>
            overworld::document::LOCATIONS, "game::world::Location";
        world_actor: overworld::document::Model = bindings("world_actor", overworld::document::ACTORS, Selectors::Forward);
        world_marker: overworld::document::Model = bindings("world_marker", overworld::document::MARKERS, Selectors::Forward);
        continents: overworld::document::Continent as Continent = documents(continents, Some("continent.jsonc"))
            .validate_links(|continent, path, _| continent.validate(path));
        world_movement: overworld::MovementParameters = document("world/movement.jsonc").validate();
        world_encounters: overworld::encounters::Definition = document("world/encounters.jsonc");
        world_terrain: overworld::document::Terrain = documents(continents, Some("terrain.jsonc"));
        world_alternate_terrain: overworld::document::Terrain = documents(continents, Some("alternate.jsonc"));
        fonts: font::BitmapFont;
        skits: skit::document::Definition => skit::document::BINDINGS, "game::skits::Skit";
        portraits: portraits::Document => portraits::PATH, "game::portraits::Portrait";
    }
    Ok(())
}

fn menus(registry: &mut Registry) -> Result<()> {
    // Character-local selector maps don't have a global numeric namespace.
    fields! { registry;
        title_bindings: ByCharacter<crate::titles::Entry> = document(crate::titles::Entry::BINDINGS)
            .validate_links(|bindings, _, library| {
                characters::validate_bindings(bindings, |owner, title| {
                    characters::require_owner(library, owner, title, |row| &row.character)
                })
            });
        costume_bindings: ByCharacter<costumes::Entry> = document(costumes::Entry::BINDINGS)
            .validate_links(|bindings, _, library| {
                characters::validate_bindings(bindings, |owner, costume| {
                    characters::require_owner(library, owner, costume, |row| &row.character)
                })
            });
        compound_ex_skill_bindings: ByCharacter<ex_skills::Skill> = document(ex_skills::Skill::BINDINGS)
            .validate_links(|bindings, _, library| {
                // A mod can replace an owner's learnable list independently of this recipe.
                let skills = library.catalogue::<ex_skills::Skill>()?;
                characters::validate_bindings(bindings, |owner, skill| {
                    anyhow::ensure!(
                        skills.get(skill)?.recipe_for(owner).is_some(),
                        "compound {skill} requires one recipe for {owner}"
                    );
                    Ok(())
                })
            });
        party_rules: crate::session::PartyRules = document(crate::session::PARTY_RULES);
        ex_skill_configuration: ex_skills::Configuration = document(ex_skills::PATH);
        cooking: cooking::Configuration = document(cooking::PATH);
        foraging: menu_data::FieldForaging = document(crate::foraging::PATH);
        strategy: crate::strategy::Document = document(crate::strategy::PATH);
        world_map: menu_data::world_map::document::Document = document(menu_data::WORLD_MAP_PATH);
        crafting: menu_data::crafting::document::Document = document(menu_data::CRAFTING_PATH);
        menu_presentation: menu_data::document::Presentation = document(menu_data::PRESENTATION_PATH);
        menu_screens: crate::menu_screen::Screen, "game::ui::Screen";
        grade_shop: crate::grade::Shop = document(menu_data::GRADE_SHOP_PATH).validate();
        manual: menu_data::TrainingManual as TrainingManual = document(menu_data::MANUAL_PATH).validate();
        synopsis: menu_data::SynopsisData = document(menu_data::SYNOPSIS_PATH).validate();
        rename: menu_data::RenameData = document(menu_data::RENAME_PATH).validate();
        options: crate::options::Document = document(crate::options::PATH)
            .validate(|options| options.validated_defaults().map(drop));
        dialogue: font::DialogueArt = document("ui/dialogue.jsonc").validate();
        title: crate::startup::Definition as TitleScreen = document(crate::startup::PATH).validate().validate_links();
        boot: crate::startup::boot::Sequence as BootSequence = document(crate::startup::BOOT)
            .validate(|sequence| sequence.duration().map(drop));
        menu_audio: crate::startup::Cues = document("audio/menu.jsonc")
            .validate_links(|cues, path, library| {
                for cue in cues.cues.values() {
                    sound::require_role_at(library, path, r#"$["cues"]"#, cue, sound::Role::Effect)?;
                }
                Ok(())
            });
        menu_art: crate::menu::MenuArt = document("ui/menu.jsonc").validate(crate::menu::MenuArt::validate_structure);
        game_over: crate::game_over::Art = document(crate::game_over::document::PATH).validate();
        battle_ui: crate::battle_ui::Art<String> = document(crate::battle_ui::document::PATH);
        credits: crate::credits::document::Definition = document(crate::credits::document::PATH);
    }
    Ok(())
}

fn field_assets(registry: &mut Registry) -> Result<()> {
    use field::document::*;
    let fields = &[Definition::ROOT];
    fields! { registry;
        field_scenes: Scene as FieldScene = documents(fields, Some("scene.jsonc"))
            .validate_links(|scene, _, library| {
                if !scene.environment.is_empty() {
                    let settings = crate::resources::property(
                        r#"$["settings"]"#,
                        library.document::<field::settings::Settings>(&scene.effects),
                    )?;
                    crate::resources::property(
                        r#"$["environment"]"#,
                        scene.environment.clone().resolve(&settings.environment),
                    )?;
                }
                Ok(())
            });
        physical_scenes: physical_scene::Scene as PhysicalScene = documents(fields, Some("physical.jsonc"))
            .validate(physical_scene::Scene::validate_metadata);
        field_actors: Actors = documents(fields, Some("actors.jsonc"));
        standalone_model: Model = bindings("standalone_model", STANDALONE_MODELS, Selectors::Original);
        field_model_groups: BTreeMap<String, ModelGroup> = document(MODEL_GROUPS);
        field_model_joints: BTreeMap<String, String> = document(JOINT_MAPPINGS);
        animation_bindings: AnimationMappings = document(ANIMATIONS);
        animation_targets: SharedBankBindings = document(ANIMATION_BINDINGS);
        camera_bindings: CameraBindings = document(CAMERAS);
        field_settings: field::settings::Settings = document(field::settings::PATH).validate();
        portrait_tracks: BTreeMap<u16, skit::PortraitRecipe> = document(portraits::TRACKS);
    }
    sound::register(registry)?;
    fields! { registry;
        music: crate::music::Definition => crate::field_audio::document::MUSIC, "game::audio::Music";
        movies: crate::movie::Definition => crate::movie::BINDINGS, "game::movies::Movie";
        world_cinematics: overworld::document::cinematics::Presentation =>
            overworld::document::cinematics::BINDINGS, "game::world::Cinematic";
    }
    Ok(())
}
