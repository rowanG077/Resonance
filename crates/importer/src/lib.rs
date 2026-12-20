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
mod battle_effects;
mod battle_enemies;
mod battle_enemy_media;
mod battle_enemy_profile;
mod battle_enemy_projectiles;
mod battle_environments;
mod battle_equipment;
mod battle_event_media;
mod battle_event_scripts;
#[cfg(test)]
mod battle_fixtures;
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
mod figurines;
mod formations;
mod game_over;
mod input_prompts;
pub mod installation;
mod items;
mod le;
mod localization;
mod media;
mod menu_art;
mod menu_catalogues;
mod menu_labels;
mod menu_presentation;
mod menu_settings;
mod menu_synopsis;
mod mesh_mappings;
mod modding_examples;
mod model;
mod monsters;
mod movies;
mod native;
mod native_archive;
pub mod output;
mod package;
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
mod world_gpl;
mod world_landmarks;
mod world_markers;
mod world_motion;
mod world_texture;

#[cfg(test)]
use crate::prelude::Stage;
use crate::prelude::{AudioBindings, Import, NativeBindings, ReadAssets};
use anyhow::{Context, Result};
pub use battle_enemy_projectiles::inspect_enemy_projectiles;
pub use category::{Category, cook_category};
pub use diagnostics::{bind_fixture_motion, inspect_effect_templates};
pub use output::check_separate_directory;
#[cfg(test)]
use script::cook_scripts;
pub use source::Language;
use std::{path::Path, time::Instant};

const TABLE_PASSES: usize = 10;
const ALL_PASSES: usize = TABLE_PASSES + 48;

/// Keep progress, error context, and the converter that owns each pass
/// together. Pass results bind in this scope for later converters.
macro_rules! passes {
    ($report:ident;
        $($module:ident::$pass:ident($($arg:expr),*) $(-> $result:pat)? =>
            $name:literal, $context:literal;)+
    ) => {$(
        $report($name);
        $(let $result =)? $module::$pass($($arg),*)
            .context(concat!("Steam ", $context))?;
    )+};
}

fn cook_tables(
    job: Import<'_>,
    audio: &battle_audio::Audio<'_>,
    heading: &mut impl FnMut(&'static str),
) -> Result<menu_art::Atlas> {
    passes! { heading;
        script::treasure(job) => "treasure notices", "treasure notices";
        field_directory::cook(job) => "field directory and foraging", "field directory";
        techniques::cook(job, audio) =>
            "techniques and battle actions", "techniques";
    }
    let atlas = cook_table_text(job, heading)?;
    passes! { heading;
        formations::cook(job) => "battle formations", "battle formations";
        recoil::cook(job) => "recoil", "battle recoil";
    }
    Ok(atlas)
}

fn cook_table_text(
    job: Import<'_>,
    heading: &mut impl FnMut(&'static str),
) -> Result<menu_art::Atlas> {
    heading("items");
    let atlas = menu_art::sprites(job.source).context("Steam menu sprites")?;
    items::cook(job, &atlas).context("Steam items")?;
    heading("recipes and ingredient groups");
    cooking::cook(job, &atlas).context("Steam cooking rules")?;
    heading("EX skills");
    let menu = job.source.menu().context("Steam EX skills")?;
    let ex = ex_skills::cook(job.output, &menu).context("Steam EX skills")?;
    heading("titles and award bindings");
    let titles = titles::cook(job).context("Steam titles")?;
    heading("character defaults and progression");
    characters::cook(job, &ex, &titles).context("Steam characters")?;
    Ok(atlas)
}

fn cook_menu_text(
    job: Import<'_>,
    font: &resonance_content::font::BitmapFont,
    heading: &mut impl FnMut(&'static str),
) -> Result<()> {
    passes! { heading;
        strategy::cook(job) => "strategy rules and presets", "strategy";
        menu_catalogues::cook(job) => "Grade Shop and crafting", "menu catalogues";
        menu_synopsis::cook(job, font) => "journal entries", "journal";
        world_landmarks::cook(job) => "world shops, landmarks and guideposts", "world map";
        menu_presentation::cook(job) => "shared menu page captions", "menu presentation";
    }
    Ok(())
}

fn cook_audio(job: Import<'_>, heading: &mut impl FnMut(&'static str)) -> Result<AudioBindings> {
    passes! { heading;
        audio_streams::cook(job) -> (stream_effects, mut voices, music) =>
            "music and speech recordings", "stream audio";
        battle_voices::cook(job, &mut voices) => "party battle speech", "party speech";
        battle_voices::enemies(job, &mut voices) => "enemy battle speech", "enemy speech";
    }
    let voices = NativeBindings::new(voices).context("Steam speech bindings")?;
    heading("effect recordings and mappings");
    let sounds = audio_effects::cook(job, stream_effects).context("Steam effect audio")?;
    heading("menu audio and mix settings");
    audio_settings::cook(job.source.image(), job.output).context("Steam audio settings")?;
    Ok(AudioBindings {
        music,
        sounds,
        voices,
    })
}

fn cook_source(job: Import<'_>) -> Result<()> {
    let start = Instant::now();
    let mut heading = pass_logger(ALL_PASSES);
    // Technique timelines bind sounds while publishing the gameplay tables.
    let mut banks = cook_audio(job, &mut heading)?;
    // Freeze combat's selectors before script-only silence aliases are added.
    let audio = battle_audio::sound_keys(banks.clone());
    heading("descriptor");
    descriptor::cook(job.output).context("library descriptor")?;
    heading("scripts");
    script::definitions()?
        .cook(job.output)
        .context("Steam script definitions")?;
    let atlas = cook_tables(job, &audio, &mut heading)?;
    passes! { heading;
        menu_settings::cook(job) => "manual, name editor and options", "menu settings";
        dialogue_font::cook(job) -> font => "dialogue font and artwork", "dialogue font";
    }
    dialogue::cook(job).context("Steam dialogue artwork")?;
    passes! { heading;
        menu_art::cook(job, atlas) => "menu artwork and captions", "menu artwork";
        game_over::cook(job) => "defeat artwork and captions", "defeat artwork";
    }
    cook_menu_text(job, &font, &mut heading)?;
    passes! { heading;
        monsters::catalogue(job) => "Monster Book records", "Monster Book";
        figurines::catalogue(job) => "figurine records", "figurine catalogue";
        character_models::cook(job) -> mut models =>
            "party models and field motions", "party models and field motions";
        field_models::cook(&mut models) => "shared field models", "shared field models";
        field_settings::cook(job) => "shared field settings", "field settings";
        field_actors::cook(&mut models) -> fields =>
            "field scripts, collision, scenery, actors and motion", "field resources";
        figurines::models(job, &models.resources) => "figurine previews", "figurine previews";
        startup::cook(job) => "boot logos and title artwork", "startup artwork";
        skits::cook(job, &mut banks) => "skit catalogue and scenarios", "skit catalogue";
        skit_portraits::cook(job, &models.resources) => "skit portrait images and tracks", "skit portraits";
        movies::cook(job, &font) => "movies and subtitles", "movies";
        ending::cook(job, &mut banks.music) => "ending artwork and credits", "ending and credits";
        battle_audio::cook(job) => "battle audio settings and common cues", "battle audio";
        audio_fields::cook(job, fields, &mut banks) => "field audio and movie selections", "field audio";
        battle_defense::cook(job, &banks) => "Defense System rules", "Defense System";
        battle_unison::cook(job, &audio) => "Unison rules and scene mappings", "Unison rules";
        battle_projectiles::cook(job) => "resident projectiles", "resident projectiles";
        battle_effects::cook_resident(job) => "resident battle effect banks", "resident effects";
        battle_party_mappings::cook(job) => "battle party costume mappings", "battle party mappings";
        battle_party_model::cook(job) -> bodies =>
            "battle party models and motions", "battle party models";
        battle_normal::cook(job) -> normals => "party normal attacks", "normal attacks";
        battle_party_rules::cook(job, normals, &audio) =>
            "party battle profiles and policies", "party battle rules";
        equipment::cook(job) => "equipment models and controls", "equipment";
        battle_environments::cook(job) =>
            "battle environments and local effects", "battle environments";
        battle_ui::cook(job) => "battle HUD, fonts and portraits", "battle UI";
        battle_scenes::cook(job, &audio) =>
            "stored battle scenes and skill artwork", "stored battle scenes";
        battle_enemies::cook(job, None, &audio) =>
            "enemy models, effects and battle rules", "enemy owners";
        battle_rules_extra::cook(job, &bodies, &audio) =>
            "victory tracks and battle event owners", "battle presentation rules";
        battle_rules_extra::cook_events(job, &models.resources, bodies, &mut banks) => "battle event scripts and actors", "battle events";
        world::cook(&models, &mut banks) => "world terrain, travel and cinematics", "world owners";
    }
    audio_fields::publish(job.output, &banks)?;
    heading("localized text and artwork");
    localization::cook(job, &font, &banks)?;
    heading("model and effect corrections");
    corrections::finish(job)?;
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
