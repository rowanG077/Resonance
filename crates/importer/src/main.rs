use anyhow::{Context, Result, ensure};
use resonance_importer::*;
use std::{
    env,
    ffi::OsString,
    fmt::Display,
    path::{Path, PathBuf},
    str::FromStr,
};

fn number<T: FromStr>(args: &[OsString], index: usize) -> Result<T>
where
    T::Err: Display,
{
    let value = args
        .get(index)
        .context("missing selection")?
        .to_str()
        .context("selection is not UTF-8")?;
    value
        .parse()
        .map_err(|error| anyhow::anyhow!("invalid selection {value:?}: {error}"))
}

/// The selected owner determines the native integer type of each argument.
struct Selections<'a> {
    args: &'a [OsString],
    extracted: &'a Path,
    library: &'a Path,
}

impl Selections<'_> {
    fn one<T: FromStr>(&self, cook: fn(&Path, &Path, T) -> Result<()>) -> Result<()>
    where
        T::Err: Display,
    {
        cook(self.extracted, self.library, number(self.args, 3)?)
    }

    fn optional<T: FromStr>(&self, cook: fn(&Path, &Path, Option<T>) -> Result<()>) -> Result<()>
    where
        T::Err: Display,
    {
        let id = self.args.get(3).map(|_| number(self.args, 3)).transpose()?;
        cook(self.extracted, self.library, id)
    }

    fn pair<T: FromStr, U: FromStr>(&self, cook: fn(&Path, &Path, T, U) -> Result<()>) -> Result<()>
    where
        T::Err: Display,
        U::Err: Display,
    {
        cook(
            self.extracted,
            self.library,
            number(self.args, 3)?,
            number(self.args, 4)?,
        )
    }
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    ensure!(
        (3..=5).contains(&args.len()),
        "usage: resonance-importer <owner> <extraction-root> <output> [selection]"
    );
    cook(&args, &PathBuf::from(&args[1]), &PathBuf::from(&args[2]))
        .with_context(|| format!("cook asset owner {:?}", args[0]))
}

fn cook(args: &[OsString], extracted: &Path, library: &Path) -> Result<()> {
    let selected = Selections {
        args,
        extracted,
        library,
    };
    let owner = (args[0].to_str(), args.len());
    match owner {
        (Some("all"), 3) => return all::cook(extracted, library),
        (Some("world-terrain-collision"), 3) => {
            return world_terrain_collision::cook(extracted, library);
        }
        (Some("world-terrain-texture"), 5) => return selected.pair(world_texture::cook),
        (Some("world-terrain-visual"), 4) => return selected.one(world_gpl::cook),
        _ => {}
    }
    let destination = Destination::new(library, &[extracted])?;
    check_layout(destination.path())?;
    let job: fn(&Path, &Path) -> Result<()> = match owner {
        (Some("descriptor"), 3) => return descriptor::cook(library),
        (Some("extra-artwork"), 3) => shared_texture_banks::cook_extra_artwork,
        (Some("music-extras"), 3) => audio_music::cook_extra_music,
        (Some("font-styles"), 3) => dialogue_font::cook_font_styles,
        (Some("original-models"), 3) => original_models::cook,
        (Some("original-animations"), 3) => shared_animations::cook_original_animations,
        (Some("local-animation-rigs"), 3) => field_bank_bindings::cook,
        (Some("unassigned-skits"), 3) => skit_assets::cook_unassigned_skits,
        (Some("scripts"), 3) => return scripts::cook(library),
        (Some("battle-victories"), 3 | 4) => {
            return if let Some(selection) = args.get(3) {
                let ids = selection
                    .to_str()
                    .context("victory IDs are not UTF-8")?
                    .split(',')
                    .map(|id| id.parse::<u8>().context("invalid victory character"))
                    .collect::<Result<Vec<_>>>()?;
                battle_party_victory::cook_battle_victory_group(extracted, library, &ids)
            } else {
                battle_party_victory::cook(extracted, library)
            };
        }
        (Some("battle-party-rules"), 3) => return battle_party_rules::cook(&destination),
        (Some("game-ui"), 3) => return game_ui::cook(&destination).map(|_| ()),
        (Some("field-overlay-media"), 3) => field_overlays::cook,
        (Some("figurine-media"), 3 | 4) => return selected.optional(figurine_media::cook),
        (Some("manual"), 3) => manual::cook,
        (Some("rename"), 3) => rename::cook,
        (Some("options"), 3) => options::cook,
        (Some("titles"), 3) => return titles::cook(&destination),
        (Some("ex-skills"), 3) => return ex_skills::cook(&destination),
        (Some("strategy"), 3) => strategy::cook,
        (Some("cooking"), 3) => return cooking::cook(&destination),
        (Some("credits"), 3) => credits_screen::cook,
        (Some("boot"), 3) => boot::cook,
        (Some("ending"), 3) => ending::cook,
        (Some("title-screen"), 3) => title_screen::cook,
        (Some("input-prompts"), 3) => return input_prompts::cook(library),
        (Some("ui-controls"), 3) => ui_controls::cook,
        (Some("ui-emotions"), 3) => ui_emotions::cook,
        (Some("ui-location-titles"), 3 | 4) => {
            return ui_location_titles::cook(
                extracted,
                library,
                args.get(3)
                    .map(|value| value.to_str().context("title name is not UTF-8"))
                    .transpose()?,
            );
        }
        (Some("dialogue-font"), 3) => dialogue_font::cook,
        (Some("dialogue-art"), 3) => dialogue_font::cook_dialogue_art,
        (Some("battle-font"), 3) => battle_font::cook,
        (Some("items"), 3) => return items::cook(&destination),
        (Some("techniques"), 3) => return techniques::cook(&destination),
        (Some("characters"), 3) => return characters::cook(&destination),
        (Some("character-attachments"), 3 | 4) => {
            return character_attachments::cook(
                extracted,
                library,
                args.get(3)
                    .map(|value| value.to_str().context("attachment name is not UTF-8"))
                    .transpose()?,
            );
        }
        (Some("character-models"), 3 | 4) => return selected.optional(character_models::cook),
        (Some("music"), 3 | 4) => return selected.optional(audio_music::cook),
        (Some("speech"), 3) => audio_speech::cook,
        (Some("skit-script"), 4) => return selected.one(skit_assets::cook_skit_script),
        (Some("skit-catalogue"), 3) => return skit_assets::cook_skit_catalogue(&destination),
        (Some("skits"), 3) => return skit_assets::cook(&destination),
        (Some("skit-portrait"), 4) => return selected.one(skit_portraits::cook_skit_portrait),
        (Some("skit-portraits"), 3) => skit_portraits::cook_skit_portraits,
        (Some("audio"), 3) => audio_catalogue::cook,
        (Some("effect"), 4) => {
            return audio_effects::cook_effects(extracted, library, Some(number(args, 3)?))
                .map(|_| ());
        }
        (Some("menu-audio"), 3) => audio_config::cook_menu_audio,
        (Some("mix-audio"), 3) => audio_config::cook_mix_audio,
        (Some("synthesis-audio"), 3) => audio_config::cook_synthesis_audio,
        (Some("field-core"), 3 | 4) => return selected.optional(field_core::cook),
        (Some("field-actors"), 4) => return selected.one(field_actors::cook),
        (Some("field-local-models"), 4) => return selected.one(field_local_models::cook),
        (Some("field-definition"), 4) => return selected.one(field_definition::cook),
        (Some("field-settings"), 3) => field_settings::cook,
        (Some("field-wings"), 3) => field_wings::cook,
        (Some("field-npc-model"), 4) => {
            return selected.one(field_npc_models::cook_field_npc_model);
        }
        (Some("field-models"), 3) => field_npc_models::cook,
        (Some("field-model"), 5) => return selected.pair(field_npc_models::cook_field_model),
        (Some("field-scene"), 4) => return selected.one(field_scene::cook_field),
        (Some("shared-animations"), 3 | 4) => return selected.optional(shared_animations::cook),
        (Some("shared-animations-field"), 4) => {
            return selected.one(shared_animations::cook_shared_animations_for_field);
        }
        (Some("shared-animation-bindings"), 3 | 4) => {
            return selected.optional(shared_animations::cook_shared_animation_bindings);
        }
        (Some("battle-formations"), 3) => return battle_formations::cook(&destination),
        (Some("battle-recoil"), 3) => battle_recoil::cook,
        (Some("battle-party-mappings"), 3) => {
            return battle_party_mappings::cook(extracted, library).map(|_| ());
        }
        (Some("battle-effect-tints"), 3) => battle_effect_tints::cook,
        (Some("battle-effects"), 3) => battle_effect_recipes::cook,
        (Some("battle-effect-atlases"), 3) => {
            return battle_effect_media::cook_battle_effect_atlases(extracted, library).map(|_| ());
        }
        (Some("battle-effect-models"), 3) => {
            return battle_effect_media::cook_battle_effect_models(extracted, library).map(|_| ());
        }
        (Some("battle-common-effects"), 3) => battle_effect_recipes::cook_common_effects,
        (Some("battle-technique-effects"), 3) => battle_effect_recipes::cook_technique_effects,
        (Some("battle-scene-mappings"), 3) => battle_scene_mappings::cook,
        (Some("battle-skill-mappings"), 3) => battle_scene_mappings::cook_battle_skill_mappings,
        (Some("battle-event-scripts"), 3 | 4) => {
            return selected.optional(battle_event_scripts::cook);
        }
        (Some("battle-event-media"), 3 | 4) => return selected.optional(battle_event_media::cook),
        (Some("battle-scene-parameters"), 4) => {
            return selected.one(battle_scene_package::cook_battle_scene_parameters);
        }
        (Some("battle-simple-scene"), 4) => return selected.one(battle_scene_package::cook),
        (Some("battle-skill"), 4) => return selected.one(battle_skill_package::cook),
        (Some("battle-effect-texture"), 5) => {
            return selected.pair(battle_effect_media::cook_battle_effect_texture);
        }
        (Some("battle-party-model"), 5) => return selected.pair(battle_party_model::cook),
        (Some("battle-projectiles"), 3) => battle_projectiles::cook,
        (Some("battle-defense"), 3) => battle_defense::cook,
        (Some("battle-unison"), 3) => return battle_unison::cook(&destination),
        (Some("battle-trails"), 3) => {
            return battle_trails::cook(extracted, library)
                .context("publish named battle trail materials");
        }
        (Some("battle-equipment"), 4) => return selected.one(battle_equipment::cook),
        (Some("battle-victory-groups"), 3) => battle_victory_groups::cook,
        (Some("battle-audio"), 3) => battle_audio::cook,
        (Some("battle-stage-mappings"), 3) => battle_stages::cook_battle_stage_mappings,
        (Some("battle-stage"), 4) => return selected.one(battle_stages::cook),
        (Some("battle-ui-portraits"), 3) => battle_ui_portraits::cook,
        (Some("battle-ui-hud"), 3) => battle_ui_hud::cook,
        (Some(owner @ ("battle-enemy-media" | "battle-enemy-effects")), 4) => {
            let ids = args[3]
                .to_str()
                .context("enemy IDs are not UTF-8")?
                .split(',')
                .map(|id| id.parse::<u8>().context("invalid enemy ID"))
                .collect::<Result<Vec<_>>>()?;
            let cook = if owner == "battle-enemy-media" {
                battle_enemy_media::cook
            } else {
                battle_enemy_effects::cook
            };
            return cook(extracted, library, &ids);
        }
        (Some("battle-enemy-rules"), 4) => return selected.one(battle_enemy_rules::cook),
        (Some("battle-enemy-mappings"), 3) => battle_enemy_mappings::cook,
        (Some("menu-catalogues"), 3) => return menu_catalogues::cook(&destination),
        (Some("menu-art"), 3) => menu_art::cook,
        (Some("menu-figurines"), 3) => return menu_figurines::cook(&destination),
        (Some("game-over"), 3) => game_over_screen::cook,
        (Some("native-models"), 3) => field_resource_models::cook_native_models,
        (Some("native-cameras"), 3) => field_resource_models::cook_native_cameras,
        (Some("texture-banks"), 3) => shared_texture_banks::cook,
        (Some("mesh-mappings"), 3) => {
            return mesh_mappings::cook(extracted, library).context("publish model ID mappings");
        }
        (Some("menu-world-map"), 3) => return menu_world_map::cook(&destination),
        (Some("menu-presentation"), 3) => menu_presentation::cook,
        (Some("menu-synopsis"), 3) => menu_synopsis::cook,
        (Some("menu-monster-book"), 3) => return menu_monster_book::cook(&destination),
        (Some("field-directory"), 3) => {
            return field_directory::cook(extracted, library).map(|_| ());
        }
        (Some("world-movement"), 3) => world_movement::cook,
        (Some("world-encounters"), 3) => world_encounters::cook,
        (Some("world-dust"), 3) => world_dust::cook,
        (Some("world-actors-common"), 3) => world_actors::cook_world_actors_common,
        (Some("world-actors-party"), 3) => world_actors::cook_world_actors_party,
        (Some("world-cinematics"), 3 | 4) => return selected.optional(world_cinematics::cook),
        (Some("world-definition"), 3) => world_definition::cook,
        (Some("world-landmarks"), 3) => world_landmarks::cook,
        (Some("world-markers"), 3) => world_markers::cook,
        (Some("world-terrain-directory"), 3) => world_terrain_directory::cook_directory,
        (Some("world-terrain"), 3) => world_terrain_directory::cook,
        (Some("world-script"), 3) => world_script::cook,
        (Some("world-skies"), 3) => world_skies::cook,
        (Some("world-terrain-tile"), 4 | 5) if args.len() == 4 || args[4] == "alternate" => {
            return world_terrain_tile::cook(
                extracted,
                library,
                args[3].to_str().context("terrain owner is not UTF-8")?,
                args.len() == 5,
            );
        }
        (Some("movies"), 3 | 4) => return selected.optional(movies::cook),
        _ => anyhow::bail!(
            "unknown asset owner or invalid argument count: {:?}",
            args[0]
        ),
    };
    job(extracted, library)
}
