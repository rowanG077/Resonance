//! Cook directly into the target library, in final-owner order.
use crate::*;
use anyhow::{Context, Result, ensure};
use std::{path::Path, time::Instant};
use symphonia_constants::{ArenaId, BattleSequenceId, BattleSkillId, MonsterId};

const PASS_COUNT: usize = 62;
/// The carried shield prop borrows the completed blue shield's document.
const CARRIED_PROP: u16 = 528;

struct PassTiming {
    number: usize,
    name: &'static str,
    started: Instant,
}

impl Drop for PassTiming {
    fn drop(&mut self) {
        eprintln!(
            "[asset type {}/{}] {} took {:.3} seconds",
            self.number,
            PASS_COUNT,
            self.name,
            self.started.elapsed().as_secs_f64()
        );
    }
}

fn jobs<T: std::fmt::Debug + Sync>(
    label: &str,
    values: &[T],
    cook: impl Fn(&T) -> Result<()> + Sync,
) -> Result<()> {
    crate::parallel::for_each(values, |index, value| {
        eprintln!("  [{}/{} jobs] {label}: {value:?}", index + 1, values.len());
        cook(value)
    })
}

pub fn cook(root: &Path, library: &Path) -> Result<()> {
    let executable = root.join("disc1/sys/main.dol");
    ensure!(
        executable.is_file(),
        "missing extracted GameCube input {}; run resonance-import <disc-1-image> <disc-2-image> to extract both discs first",
        executable.display()
    );
    let destination = crate::Destination::new(library, &[root])?;
    destination
        .clear()
        .context("clear previous cooked output")?;
    let library = destination.path();
    let started = std::time::Instant::now();
    eprintln!("Writing asset library to {}", library.display());
    let mut pass = 0;
    let mut timing = None;
    let mut heading = |name: &'static str| {
        drop(timing.take());
        pass += 1;
        eprintln!("\n[asset type {pass}/{PASS_COUNT}] Cooking {name}");
        timing = Some(PassTiming {
            number: pass,
            name,
            started: Instant::now(),
        });
    };
    heading("Descriptor");
    descriptor::cook(library).context("library descriptor")?;
    heading("Scripts");
    scripts::cook(library).context("script definitions and behaviors")?;
    heading("Game data and interface");
    let mut fields = game_ui::cook(&destination).context("game and interface")?;

    heading("Character models");
    character_models::cook(root, library, None).context("character models and media")?;
    heading("Field models");
    field_npc_models::cook(root, library).context("shared field models")?;
    heading("Native models");
    field_resource_models::cook_native_models(root, library)
        .context("native shared and standalone models")?;
    heading("Original models");
    original_models::cook(root, library).context("original model variants")?;
    heading("Native cameras");
    field_resource_models::cook_native_cameras(root, library).context("shared cameras")?;
    heading("Mesh mappings");
    mesh_mappings::cook(root, library).context("mesh mappings")?;
    heading("Field overlay media");
    field_overlays::cook(root, library).context("field overlays")?;
    heading("Field settings");
    field_settings::cook(root, library).context("field settings")?;
    heading("Field core");
    field_core::cook(root, library, None).context("field scripts and collision")?;

    heading("Figurine media");
    figurine_media::cook(root, library, None).context("figurines")?;
    // Native battle and world definitions use these explicit audio bindings.
    heading("Speech");
    audio_speech::cook(root, library).context("speech")?;
    heading("Audio catalogue");
    audio_catalogue::cook(root, library).context("sound effects")?;
    heading("Battle formations");
    battle_formations::cook(&destination).context("battle formations")?;
    heading("Battle recoil");
    battle_recoil::cook(root, library).context("battle recoil")?;
    heading("Battle defense");
    battle_defense::cook(root, library).context("battle defense")?;
    heading("Battle unison");
    battle_unison::cook(&destination).context("battle unison")?;
    heading("Battle projectiles");
    battle_projectiles::cook(root, library).context("battle projectiles")?;
    heading("Battle trails");
    battle_trails::cook(root, library).context("battle trails")?;
    heading("Battle victory groups");
    battle_victory_groups::cook(root, library).context("battle victory groups")?;
    heading("Battle effects");
    battle_effect_recipes::cook(root, library).context("battle effects")?;
    heading("Battle party");
    let costumes = battle_party_mappings::cook(root, library).context("battle party mappings")?;
    battle_party_rules::cook(&destination).context("battle party rules")?;
    let characters = (1..=9u8).collect::<Vec<_>>();
    crate::parallel::for_each(&characters, |_, &selected| {
        for (index, &(character, costume)) in costumes.iter().enumerate() {
            if character != selected {
                continue;
            }
            eprintln!(
                "  [{}/{} jobs] Battle party: character {character}, costume {costume}",
                index + 1,
                costumes.len()
            );
            battle_party_model::cook(root, library, character, costume)
                .with_context(|| format!("battle party {character}:{costume}"))?;
        }
        Ok(())
    })?;
    heading("Battle equipment");
    let equipment = battle_equipment::source_bindings(root)
        .context("battle equipment sources")?
        .into_iter()
        .filter_map(|(id, key)| key.map(|_| id))
        .map(|id| u16::try_from(id).map_err(Into::into))
        .collect::<Result<Vec<_>>>()?;
    let models = equipment
        .iter()
        .copied()
        .filter(|&id| id != CARRIED_PROP)
        .collect::<Vec<_>>();
    jobs("Battle equipment", &models, |&id| {
        battle_equipment::cook(root, library, id).with_context(|| format!("battle equipment {id}"))
    })?;
    if equipment.contains(&CARRIED_PROP) {
        battle_equipment::cook(root, library, CARRIED_PROP)
            .with_context(|| format!("battle equipment {CARRIED_PROP}"))?;
    }
    heading("Battle arenas");
    battle_stages::cook_battle_stage_mappings(root, library).context("battle arena mappings")?;
    jobs("Battle arenas", &ArenaId::ALL, |entry| {
        let id = entry.raw();
        battle_stages::cook(root, library, id).with_context(|| format!("battle arena {id}"))
    })?;
    heading("Battle scenes");
    battle_scene_mappings::cook(root, library).context("battle scene mappings")?;
    jobs("Battle scenes", &BattleSequenceId::ALL, |entry| {
        let id = entry.raw();
        battle_scene_package::cook(root, library, id).with_context(|| format!("battle scene {id}"))
    })?;
    heading("Battle skills");
    battle_scene_mappings::cook_battle_skill_mappings(root, library)
        .context("battle skill mappings")?;
    jobs("Battle skills", &BattleSkillId::ALL, |entry| {
        let id = entry.raw();
        battle_skill_package::cook(root, library, id).with_context(|| format!("battle skill {id}"))
    })?;
    heading("Battle event scripts");
    battle_event_scripts::cook(root, library, None).context("battle event scripts")?;
    heading("Battle event media");
    battle_event_media::cook(root, library, None).context("battle event media")?;
    heading("Battle enemy mappings");
    battle_enemy_mappings::cook(root, library).context("battle enemy mappings")?;
    let enemies = MonsterId::ALL.iter().map(|id| id.raw()).collect::<Vec<_>>();
    heading("Battle enemy media group");
    battle_enemy_media::cook(root, library, &enemies).context("battle enemy media")?;
    heading("Battle enemy effects group");
    battle_enemy_effects::cook(root, library, &enemies).context("battle enemy effects")?;
    heading("Battle victories");
    battle_party_victory::cook(root, library).context("battle victory performances")?;
    heading("Enemy rules");
    {
        let enemy_rules = battle_enemy_rules::publisher(&destination)?;
        jobs("Enemy rules", &enemies, |&id| {
            enemy_rules(id).with_context(|| format!("battle enemy {id} rules"))
        })?;
    }

    // Shared motions can reuse the already published party, NPC and battle clips.
    heading("Shared animations");
    shared_animations::cook(root, library, None).context("shared animations")?;
    heading("Original animations");
    shared_animations::cook_original_animations(root, library)
        .context("unassigned native animations")?;
    heading("Shared animation bindings");
    shared_animations::cook_shared_animation_bindings(root, library, None)
        .context("shared animation bindings")?;
    heading("Field scenery and actors");
    fields.sort_unstable();
    field_scene::cook(root, library, &fields).context("field scenery and actors")?;

    heading("Local animation rigs");
    field_bank_bindings::cook(root, library).context("field-local animation rigs")?;

    // The strict field and enemy conversions precede music and movie rendering.
    heading("Music");
    audio_music::cook(root, library, None).context("music")?;
    heading("Menu audio");
    audio_config::cook_menu_audio(root, library).context("menu audio")?;
    heading("Mix audio");
    audio_config::cook_mix_audio(root, library).context("audio mix")?;
    heading("Synthesis audio");
    audio_config::cook_synthesis_audio(root, library).context("audio synthesis")?;
    heading("Battle audio");
    battle_audio::cook(root, library).context("battle audio")?;
    heading("Movies");
    movies::cook(root, library, None).context("movies")?;
    heading("Skits");
    skit_assets::cook(&destination).context("skits")?;
    heading("Skit portraits");
    skit_portraits::cook_skit_portraits(root, library).context("skit portraits")?;
    heading("Shared texture banks");
    shared_texture_banks::cook(root, library).context("shared texture banks")?;
    heading("Field definitions");
    jobs("Field definitions", &fields, |&id| {
        field_definition::cook(root, library, id).with_context(|| format!("field {id} definition"))
    })?;

    heading("World terrain");
    world_terrain_directory::cook(root, library).context("world terrain")?;
    heading("World movement");
    world_movement::cook(root, library).context("world movement")?;
    heading("World encounters");
    world_encounters::cook(root, library).context("world encounters")?;
    heading("World dust");
    world_dust::cook(root, library).context("world dust")?;
    heading("World skies");
    world_skies::cook(root, library).context("world skies")?;
    heading("World actors common");
    world_actors::cook_world_actors_common(root, library).context("common world actors")?;
    heading("World actors party");
    world_actors::cook_world_actors_party(root, library).context("party world actors")?;
    heading("World landmarks");
    world_landmarks::cook(root, library).context("world landmarks")?;
    heading("World markers");
    world_markers::cook(root, library).context("world markers")?;
    heading("World cinematics");
    world_cinematics::cook(root, library, None).context("world cinematics")?;
    heading("World script");
    world_script::cook(root, library).context("world script")?;
    heading("World definition");
    world_definition::cook(root, library).context("world definition")?;
    drop(heading);
    drop(timing);
    resonance_content::library::Library::open(library, &[])
        .context("admit completed cooked library")?;
    eprintln!(
        "Cook complete in {:.1}s: {}",
        started.elapsed().as_secs_f64(),
        library.display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_cook_rejects_output_overlapping_its_source_before_cleanup() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let extracted = directory.path().join("extracted");
        let executable = extracted.join("disc1/sys/main.dol");
        std::fs::create_dir_all(executable.parent().unwrap())?;
        std::fs::write(&executable, b"native input")?;
        for library in [
            directory.path().to_path_buf(),
            extracted.clone(),
            executable.parent().unwrap().to_path_buf(),
            extracted.join("new-library"),
        ] {
            let error = cook(&extracted, &library).unwrap_err();
            assert!(error.to_string().contains("overlaps protected input"));
            assert_eq!(std::fs::read(&executable)?, b"native input");
        }
        Ok(())
    }
}
