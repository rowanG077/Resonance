//! Convert a Steam installation into an editable asset library.
mod actor_model;
mod animation;
mod archive;
mod audio_effects;
mod audio_fields;
mod audio_settings;
mod audio_streams;
mod awb;
mod battle_audio;
mod battle_callbacks;
mod battle_defense;
mod battle_effects;
mod battle_enemies;
mod battle_environments;
mod battle_martial;
mod battle_normal;
mod battle_party_mappings;
mod battle_party_model;
mod battle_party_rules;
mod battle_profiles;
mod battle_projectiles;
mod battle_rules_extra;
mod battle_scenes;
mod battle_ui;
mod battle_unison;
mod battle_voices;
mod category;
mod character_dynamics;
mod character_models;
pub use category::{Category, cook_category};
mod characters;
mod cooking;
mod coordinates;
mod corrections;
mod dialogue;
mod dialogue_font;
mod effect_atlas;
mod ending;
mod equipment;
mod ex_skills;
mod field_actors;
mod field_core;
mod field_directory;
mod field_extra;
mod field_models;
mod field_overlays;
mod field_scene;
mod field_services;
mod field_settings;
mod figurines;
mod formations;
mod game_over;
mod items;
mod legacy_motion;
mod localization;
mod menu_art;
mod menu_catalogues;
mod menu_labels;
mod menu_presentation;
mod menu_settings;
mod menu_synopsis;
mod menu_world_map;
mod model;
mod monsters;
mod movies;
mod output;
mod package;
mod pe;
mod preview_model;
mod recoil;
mod resources;
mod script;
mod script_actor_coordinates;
mod script_audio;
mod script_input;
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
mod world_landmarks;
use anyhow::{Context, Result, ensure};
use resonance_importer::{ImportProgress, augment::Disc, check_separate_directory};
pub use source::Language;
use std::{path::Path, time::Instant};

/// Convert all categories in dependency order, then install the finished library.
pub fn cook_all(installation: &Path, output: &Path) -> Result<()> {
    cook_all_with_progress(installation, output, &|_| {})
}

fn cook_all_with_progress(
    installation: &Path,
    output: &Path,
    progress: &dyn Fn(ImportProgress),
) -> Result<()> {
    resonance_importer::cook_library(installation, output, |output| {
        let source = source::Source::open(installation)?;
        cook_source(&source, output, progress)?;
        progress(ImportProgress::Publishing);
        Ok(())
    })
}

/// Full import shared by the command line and the first-run window. Validate
/// the optional disc before replacing any installed assets.
pub fn import(
    installation: &Path,
    assets: &Path,
    mods: &Path,
    gamecube: Option<&Path>,
    progress: &dyn Fn(ImportProgress),
) -> Result<()> {
    check_separate_directory(mods, &[assets, installation])?;
    let source = gamecube
        .map(|disc| {
            check_separate_directory(assets, &[disc])?;
            check_separate_directory(mods, &[disc])?;
            Disc::open(disc)
        })
        .transpose()?;
    cook_all_with_progress(installation, assets, progress)?;
    if let Some(source) = source {
        source.install(assets, mods)?;
    }
    let example = mods.join("000100-ghost-wolf");
    if resonance_importer::install_ghost_wolf(assets, &example)? {
        println!("Installed Ghost Wolf: {}", example.display());
    } else {
        println!(
            "Kept existing Ghost Wolf files in {}. To refresh after an upgrade, move this folder outside {} and rerun the full Steam import.",
            example.display(),
            mods.display()
        );
    }
    progress(ImportProgress::Finished);
    Ok(())
}

const TABLE_PASSES: usize = 11;
const ALL_PASSES: usize = TABLE_PASSES + 52;

fn cook_tables(
    source: &source::Source,
    output: &Path,
    heading: &mut impl FnMut(&'static str),
) -> Result<menu_art::Atlas> {
    heading("descriptor");
    resonance_importer::descriptor::cook(output).context("library descriptor")?;
    heading("scripts");
    script::scripts()?
        .cook(output)
        .context("Steam script definitions")?;
    script::treasure(source, output).context("Steam treasure notices")?;
    heading("field directory and foraging");
    field_directory::cook(source, output).context("Steam field directory")?;
    let atlas = cook_table_text(source, output, heading)?;
    heading("battle formations");
    formations::cook(source, output).context("Steam battle formations")?;
    heading("recoil");
    recoil::cook(source, output).context("Steam battle recoil")?;
    Ok(atlas)
}

fn cook_table_text(
    source: &source::Source,
    output: &Path,
    heading: &mut impl FnMut(&'static str),
) -> Result<menu_art::Atlas> {
    heading("items");
    let atlas = menu_art::sprites(source).context("Steam menu sprites")?;
    items::cook(source, output, &atlas).context("Steam items")?;
    heading("recipes and ingredient groups");
    cooking::cook(source, output, &atlas).context("Steam cooking rules")?;
    heading("techniques");
    let learning = techniques::cook(source, output).context("Steam techniques")?;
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
    heading("strategy rules and presets");
    strategy::cook(source, output).context("Steam strategy")?;
    heading("Grade Shop and crafting");
    menu_catalogues::cook(source, output).context("Steam menu catalogues")?;
    heading("journal entries");
    menu_synopsis::cook(source, output, font).context("Steam journal")?;
    heading("world-map shops and destinations");
    menu_world_map::cook(source, output).context("Steam world-map menu")?;
    heading("shared menu page captions");
    menu_presentation::cook(source, output).context("Steam menu presentation")
}

fn cook_audio(
    source: &source::Source,
    output: &Path,
    heading: &mut impl FnMut(&'static str),
) -> Result<()> {
    heading("music and speech recordings");
    let (stream_effects, mut voices) =
        audio_streams::cook(source, output).context("Steam stream audio")?;
    heading("party battle speech");
    battle_voices::cook(source, output, &mut voices).context("Steam party speech")?;
    heading("enemy battle speech");
    battle_voices::enemies(source, output, &mut voices).context("Steam enemy speech")?;
    resonance_importer::output::json(
        &output.join(resonance_content::field_audio::document::SPEECH),
        &resonance_content::resources::NativeBindings::new(voices)?,
    )
    .context("Steam speech bindings")?;
    heading("effect recordings and mappings");
    audio_effects::cook(source, output, stream_effects).context("Steam effect audio")?;
    heading("menu audio and mix settings");
    audio_settings::cook(&source.executable, output).context("Steam audio settings")?;
    Ok(())
}

fn cook_source(
    source: &source::Source,
    output: &Path,
    progress: &dyn Fn(ImportProgress),
) -> Result<()> {
    let start = Instant::now();
    let mut heading = pass_logger_with_progress(ALL_PASSES, progress);
    let atlas = cook_tables(source, output, &mut heading)?;
    heading("manual, name editor and options");
    menu_settings::cook(source, output).context("Steam menu settings")?;
    heading("dialogue font and artwork");
    let font = dialogue_font::cook(source, output).context("Steam dialogue font")?;
    dialogue::cook(source, output).context("Steam dialogue artwork")?;
    heading("menu artwork and captions");
    menu_art::cook(source, output, atlas).context("Steam menu artwork")?;
    heading("defeat artwork and captions");
    game_over::cook(source, output).context("Steam defeat artwork")?;
    cook_menu_text(source, output, &font, &mut heading)?;
    heading("Monster Book records");
    monsters::catalogue(source, output).context("Steam Monster Book")?;
    heading("figurine records");
    figurines::catalogue(source, output).context("Steam figurine catalogue")?;
    heading("party models and field motions");
    let party =
        character_models::cook(source, output).context("Steam party models and field motions")?;
    heading("shared field models");
    let mut models =
        field_models::cook(source, output, party).context("Steam shared field models")?;
    heading("shared field settings");
    field_settings::cook(source, output).context("Steam field settings")?;
    heading("field scripts and collision");
    let (fields, _) = field_core::cook(source, output, output, None)
        .context("Steam field scripts and collision")?;
    heading("field scenery and cameras");
    field_scene::cook(source, output, &fields).context("Steam field scenery and cameras")?;
    heading("field actors and animation bindings");
    field_actors::cook(source, output, &mut models, &fields).context("Steam field actors")?;
    heading("figurine previews");
    figurines::models(source, output, &models.resources).context("Steam figurine previews")?;
    cook_audio(source, output, &mut heading)?;
    heading("boot logos and title artwork");
    startup::cook(source, output).context("Steam startup artwork")?;
    heading("skit catalogue and scenarios");
    skits::cook(source, output).context("Steam skit catalogue")?;
    heading("skit portrait images and tracks");
    skit_portraits::cook(source, output).context("Steam skit portraits")?;
    heading("movies and subtitles");
    movies::cook(source, output, &font).context("Steam movies")?;
    heading("ending artwork and credits");
    ending::cook(source, output).context("Steam ending and credits")?;
    heading("battle audio settings and common cues");
    battle_audio::cook(source, output).context("Steam battle audio")?;
    heading("field audio and movie selections");
    audio_fields::cook(source, output, fields).context("Steam field audio")?;
    heading("Defense System rules");
    battle_defense::cook(source, output).context("Steam Defense System")?;
    heading("Unison rules and scene mappings");
    battle_unison::cook(source, output).context("Steam Unison rules")?;
    heading("resident projectiles and spell rules");
    battle_projectiles::cook(source, output).context("Steam resident projectiles")?;
    heading("resident battle effect banks");
    battle_effects::cook_resident(source, output).context("Steam resident effects")?;
    heading("battle party costume mappings");
    battle_party_mappings::cook(source, output).context("Steam battle party mappings")?;
    heading("battle party models and motions");
    battle_party_model::cook(source, output, output).context("Steam battle party models")?;
    heading("party normal attacks");
    battle_normal::cook(source, output).context("Steam normal attacks")?;
    heading("party martial attacks");
    battle_martial::cook(source, output).context("Steam martial attacks")?;
    heading("party battle profiles and policies");
    battle_party_rules::cook(source, output).context("Steam party battle rules")?;
    heading("equipment models and controls");
    equipment::cook(source, output).context("Steam equipment")?;
    heading("battle environments and local effects");
    battle_environments::cook(source, output).context("Steam battle environments")?;
    heading("battle HUD, fonts and portraits");
    battle_ui::cook(source, output).context("Steam battle UI")?;
    heading("stored battle scenes and skill artwork");
    battle_scenes::cook(source, output).context("Steam stored battle scenes")?;
    heading("enemy models and battle motions");
    monsters::models(source, output).context("Steam enemy model media")?;
    heading("enemy effect programs, textures and models");
    battle_effects::cook_enemies(source, output, output, None)
        .context("Steam enemy effect programs, textures and models")?;
    heading("enemy rules and artwork owners");
    battle_enemies::cook(source, output, output, None).context("Steam enemy owners")?;
    heading("victory tracks and battle event owners");
    battle_rules_extra::cook(source, output).context("Steam battle presentation rules")?;
    heading("battle event scripts and actors");
    battle_rules_extra::cook_events(source, output).context("Steam battle events")?;
    heading("world landmarks and guideposts");
    world_landmarks::cook(source, output).context("Steam world landmarks")?;
    heading("world terrain, travel and cinematics");
    world::cook(source, output).context("Steam world owners")?;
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
    pass_logger_with_progress(total, &|_| {})
}

fn pass_logger_with_progress(
    total: usize,
    progress: &dyn Fn(ImportProgress),
) -> impl FnMut(&'static str) {
    let mut pass = 0;
    let mut timing = None;
    move |name| {
        drop(timing.take());
        pass += 1;
        progress(ImportProgress::Cooking { stage: pass, total });
        eprintln!("\n[asset type {pass}/{total}] Cooking {name}");
        timing = Some(PassTiming {
            number: pass,
            total,
            name,
            started: Instant::now(),
        });
    }
}
