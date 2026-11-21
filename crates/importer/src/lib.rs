//! Import a Steam installation, publish a library and optionally augment it from GameCube discs.
mod actor_model;
mod animation;
mod archive;
mod audio_effects;
mod audio_fields;
mod audio_settings;
mod audio_streams;
pub mod augment;
mod authoring;
mod awb;
mod battle_audio;
mod battle_callbacks;
mod battle_defense;
mod battle_effect_media;
mod battle_effect_recipes;
mod battle_effects;
mod battle_enemies;
mod battle_enemy_media;
mod battle_enemy_profile;
mod battle_enemy_projectiles;
mod battle_environments;
mod battle_equipment;
mod battle_event_media;
mod battle_event_scripts;
mod battle_martial;
mod battle_normal;
mod battle_party_mappings;
mod battle_party_model;
mod battle_party_native;
mod battle_party_rules;
mod battle_profiles;
mod battle_projectiles;
mod battle_rules_extra;
mod battle_scene_package;
mod battle_scenes;
mod battle_trails;
mod battle_ui;
mod battle_unison;
mod battle_voices;
mod catalogue;
mod category;
mod character_dynamics;
mod character_models;
mod characters;
mod collections;
mod compression;
mod cooking;
mod coordinates;
mod corrections;
pub mod descriptor;
mod diagnostics;
mod dialogue;
mod dialogue_font;
mod dol;
mod effect_atlas;
mod ending;
mod equipment;
mod ex_skills;
mod field_actors;
mod field_core;
mod field_directory;
mod field_extra;
mod field_models;
mod field_npc_models;
mod field_overlays;
mod field_resource_models;
mod field_scene;
mod field_services;
mod field_settings;
mod figurine_media;
mod figurines;
mod formations;
mod game_over;
mod input_prompts;
mod items;
mod le;
mod legacy_motion;
mod localization;
mod media;
mod menu_art;
mod menu_catalogues;
mod menu_labels;
mod menu_presentation;
mod menu_settings;
mod menu_synopsis;
mod menu_world_map;
mod mesh_mappings;
mod modding_examples;
mod model;
mod monsters;
mod movies;
mod native_archive;
pub mod output;
mod package;
mod parallel;
mod pe;
mod prelude;
mod preview_model;
mod publication;
mod recoil;
mod rel;
mod resources;
mod script;
mod skit_assets;
mod skit_portraits;
mod skits;
mod source;
mod startup;
mod strategy;
mod techniques;
mod text;
mod texture;
mod titles;
mod translations;
mod ui_images;
mod world;
mod world_actors;
mod world_cinematics;
mod world_definition;
mod world_encounters;
mod world_gpl;
mod world_landmarks;
mod world_markers;
mod world_motion;
mod world_terrain_collision;
mod world_texture;

use crate::prelude::{NativeBindings, Stage};
use anyhow::{Context, Result, ensure};
pub use battle_enemy_projectiles::inspect_enemy_projectiles;
pub use category::{Category, cook_category};
pub use diagnostics::{bind_fixture_motion, inspect_effect_templates};
pub use modding_examples::install_ghost_wolf;
pub use output::check_separate_directory;
pub use script::cook_scripts;
pub use source::Language;
use std::{path::Path, time::Instant};

/// Convert all categories in dependency order, then install the finished library.
pub fn cook_all(installation: &Path, output: &Path) -> Result<()> {
    publication::cook_library(installation, output, |output| {
        let source = source::Source::open(installation)?;
        cook_source(&source, output)
    })
}

const TABLE_PASSES: usize = 11;
const ALL_PASSES: usize = TABLE_PASSES + 51;

/// Keep progress, error context, and the converter that owns each pass
/// together. Extra inputs follow the common source and staging directory.
/// Pass results bind in this scope for later converters.
macro_rules! passes {
    ($report:ident($source:ident, $output:ident);
        $($module:ident::$pass:ident($($arg:expr),*) $(-> $result:pat)? =>
            $name:literal, $context:literal;)+
    ) => {$(
        $report($name);
        $(let $result =)? $module::$pass($source, $output, $($arg),*)
            .context(concat!("Steam ", $context))?;
    )+};
}

fn cook_tables(
    source: &source::Source,
    output: &Path,
    audio: &battle_audio::Audio<'_>,
    heading: &mut impl FnMut(&'static str),
) -> Result<(menu_art::Atlas, battle_martial::Catalogue)> {
    heading("descriptor");
    descriptor::cook(output).context("library descriptor")?;
    heading("scripts");
    script::definitions()?
        .cook(output)
        .context("Steam script definitions")?;
    script::treasure(source, output).context("Steam treasure notices")?;
    passes! { heading(source, output);
        field_directory::cook() => "field directory and foraging", "field directory";
        techniques::cook(audio) -> (learning, martial) =>
            "techniques and battle actions", "techniques";
    }
    let atlas = cook_table_text(source, output, learning, heading)?;
    passes! { heading(source, output);
        formations::cook() => "battle formations", "battle formations";
        recoil::cook() => "recoil", "battle recoil";
    }
    Ok((atlas, martial))
}

fn cook_table_text(
    source: &source::Source,
    output: &Path,
    learning: techniques::Learning,
    heading: &mut impl FnMut(&'static str),
) -> Result<menu_art::Atlas> {
    heading("items");
    let atlas = menu_art::sprites(source).context("Steam menu sprites")?;
    items::cook(source, output, &atlas).context("Steam items")?;
    heading("recipes and ingredient groups");
    cooking::cook(source, output, &atlas).context("Steam cooking rules")?;
    heading("EX skills");
    let menu = source.menu().context("Steam EX skills")?;
    let ex = ex_skills::cook(output, &menu).context("Steam EX skills")?;
    heading("titles and award bindings");
    let titles = titles::cook(source, output).context("Steam titles")?;
    heading("character defaults and progression");
    characters::cook(output, &menu, &ex, learning, &titles).context("Steam characters")?;
    Ok(atlas)
}

fn cook_menu_text(
    source: &source::Source,
    output: &Path,
    font: &resonance_content::font::BitmapFont,
    heading: &mut impl FnMut(&'static str),
) -> Result<()> {
    passes! { heading(source, output);
        strategy::cook() => "strategy rules and presets", "strategy";
        menu_catalogues::cook() => "Grade Shop and crafting", "menu catalogues";
        menu_synopsis::cook(font) => "journal entries", "journal";
        menu_world_map::cook() => "world-map shops and destinations", "world-map menu";
        menu_presentation::cook() => "shared menu page captions", "menu presentation";
    }
    Ok(())
}

fn cook_audio(
    source: &source::Source,
    output: &Path,
    heading: &mut impl FnMut(&'static str),
) -> Result<()> {
    passes! { heading(source, output);
        audio_streams::cook() -> (stream_effects, mut voices) =>
            "music and speech recordings", "stream audio";
        battle_voices::cook(&mut voices) => "party battle speech", "party speech";
        battle_voices::enemies(&mut voices) => "enemy battle speech", "enemy speech";
    }
    output
        .save(
            resonance_content::field_audio::document::SPEECH,
            &NativeBindings::new(voices)?,
        )
        .context("Steam speech bindings")?;
    heading("effect recordings and mappings");
    audio_effects::cook(source, output, stream_effects).context("Steam effect audio")?;
    heading("menu audio and mix settings");
    audio_settings::cook(&source.executable, output).context("Steam audio settings")?;
    Ok(())
}

fn cook_source(source: &source::Source, output: &Path) -> Result<()> {
    let start = Instant::now();
    let mut heading = pass_logger(ALL_PASSES);
    // Technique timelines bind sounds while publishing the gameplay tables.
    cook_audio(source, output, &mut heading)?;
    let audio = battle_audio::sound_keys(output)?;
    let (atlas, martial) = cook_tables(source, output, &audio, &mut heading)?;
    passes! { heading(source, output);
        menu_settings::cook() => "manual, name editor and options", "menu settings";
        dialogue_font::cook() -> font => "dialogue font and artwork", "dialogue font";
    }
    dialogue::cook(source, output).context("Steam dialogue artwork")?;
    passes! { heading(source, output);
        menu_art::cook(atlas) => "menu artwork and captions", "menu artwork";
        game_over::cook() => "defeat artwork and captions", "defeat artwork";
    }
    cook_menu_text(source, output, &font, &mut heading)?;
    passes! { heading(source, output);
        monsters::catalogue() => "Monster Book records", "Monster Book";
        figurines::catalogue() => "figurine records", "figurine catalogue";
        character_models::cook() -> party =>
            "party models and field motions", "party models and field motions";
        field_models::cook(party) -> mut models => "shared field models", "shared field models";
        field_settings::cook() => "shared field settings", "field settings";
        field_core::cook(output, None) -> (fields, _) =>
            "field scripts and collision", "field scripts and collision";
        field_scene::cook(&fields) => "field scenery and cameras", "field scenery and cameras";
        field_actors::cook(&mut models, &fields) =>
            "field actors and animation bindings", "field actors";
        figurines::models(&models.resources) => "figurine previews", "figurine previews";
        startup::cook() => "boot logos and title artwork", "startup artwork";
        skits::cook() => "skit catalogue and scenarios", "skit catalogue";
        skit_portraits::cook() => "skit portrait images and tracks", "skit portraits";
        movies::cook(&font) => "movies and subtitles", "movies";
        ending::cook() => "ending artwork and credits", "ending and credits";
        battle_audio::cook() => "battle audio settings and common cues", "battle audio";
        audio_fields::cook(fields) => "field audio and movie selections", "field audio";
        battle_defense::cook() => "Defense System rules", "Defense System";
        battle_unison::cook(&audio) => "Unison rules and scene mappings", "Unison rules";
        battle_projectiles::cook() => "resident projectiles", "resident projectiles";
        battle_effects::cook_resident() => "resident battle effect banks", "resident effects";
        battle_party_mappings::cook() => "battle party costume mappings", "battle party mappings";
        battle_party_model::cook(output) =>
            "battle party models and motions", "battle party models";
        battle_normal::cook() -> normals => "party normal attacks", "normal attacks";
        battle_party_rules::cook(normals, &martial, &audio) =>
            "party battle profiles and policies", "party battle rules";
        equipment::cook() => "equipment models and controls", "equipment";
        battle_environments::cook() =>
            "battle environments and local effects", "battle environments";
        battle_ui::cook() => "battle HUD, fonts and portraits", "battle UI";
        battle_scenes::cook(&audio) =>
            "stored battle scenes and skill artwork", "stored battle scenes";
        monsters::models() => "enemy models and battle motions", "enemy model media";
        battle_effects::cook_enemies(output, None) =>
            "enemy effect programs, textures and models", "enemy effect programs, textures and models";
        battle_enemies::cook(output, None, martial, &audio) =>
            "enemy rules and artwork owners", "enemy owners";
        battle_rules_extra::cook() =>
            "victory tracks and battle event owners", "battle presentation rules";
        battle_rules_extra::cook_events() => "battle event scripts and actors", "battle events";
        world_landmarks::cook() => "world landmarks and guideposts", "world landmarks";
        world::cook() => "world terrain, travel and cinematics", "world owners";
    }
    heading("localized text and artwork");
    localization::cook(source, output, &font)?;
    heading("model and effect corrections");
    corrections::finish(source, output)?;
    drop(heading);
    eprintln!(
        "Steam categories cooked in {:.3} seconds.",
        start.elapsed().as_secs_f64()
    );
    Ok(())
}

#[cfg(test)]
mod tests;

struct PassTiming {
    number: usize,
    total: usize,
    name: &'static str,
    started: Instant,
}

impl Drop for PassTiming {
    fn drop(&mut self) {
        eprintln!(
            "[asset type {}/{}] {} took {:.3} seconds",
            self.number,
            self.total,
            self.name,
            self.started.elapsed().as_secs_f64()
        );
    }
}

/// Report each conversion pass and its duration, including the final pass on drop.
fn pass_logger(total: usize) -> impl FnMut(&'static str) {
    let mut pass = 0;
    let mut timing = None;
    move |name| {
        drop(timing.take());
        pass += 1;
        eprintln!("\n[asset type {pass}/{total}] Cooking {name}");
        timing = Some(PassTiming {
            number: pass,
            total,
            name,
            started: Instant::now(),
        });
    }
}
