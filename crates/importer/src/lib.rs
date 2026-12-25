//! Shared Steam import codecs, asset publication and optional GameCube visuals.
pub mod augment;
pub mod authoring;
mod diagnostics;
pub use battle_enemy_projectiles::inspect_enemy_projectiles;
pub use diagnostics::{bind_fixture_motion, inspect_effect_templates};
pub mod scripts;
pub use scripts::cook as cook_scripts;
pub mod battle_audio;
pub mod battle_effect_media;
pub mod battle_effect_recipes;
pub mod battle_enemy_media;
mod battle_enemy_profile;
pub use battle_enemy_profile::{
    enemy_profile_with_voices as decode_enemy_profile,
    party_profile_with_voices as decode_party_profile, traits as decode_profile_traits,
    voices_from_lines as decode_actor_voice_roles,
};
pub mod battle_enemy_projectiles;
pub mod battle_equipment;
pub mod battle_event_media;
pub mod battle_event_scripts;
pub mod battle_party_native;
pub mod battle_party_rules;

pub mod battle_projectiles;
pub mod battle_scene_package;
pub mod battle_trails;
pub mod battle_unison;
mod character_dynamics;
pub mod character_models;
pub mod characters;
mod compression;
pub mod descriptor;
mod dol;
pub mod field_actors;

pub mod field_core;
pub mod field_definition;
pub mod field_npc_models;
pub mod field_overlays;
pub mod field_resource_models;
pub mod field_scene;
pub mod field_settings;
pub mod figurine_media;
pub mod items;
pub mod le;
pub mod menu_monster_book;
pub mod mesh_mappings;
mod modding_examples;
pub use modding_examples::install_ghost_wolf;
mod native_archive;
pub mod output;
pub use output::{Destination, check_layout, check_separate_directory};
pub mod parallel;

mod rel;
pub mod skit_assets;
pub mod skit_portraits;
mod text;
pub mod world_actors;
pub mod world_cinematics;
pub use world_cinematics::camera as convert_camera;
pub mod world_definition;
pub mod world_encounters;
mod world_gpl;
pub use world_gpl::animation_bindings as model_animation_bindings;
pub mod world_landmarks;
pub mod world_markers;
mod world_motion;
pub use character_models::pose_chains as character_pose_chains;
pub use compression::decode as expand_resource;
pub use world_motion::{encode_bound as convert_motion, source_names as motion_source_names};
pub mod world_terrain_collision;
mod world_texture;

pub use skit_portraits::{PortraitSource, compose_portrait, decode_portrait_sources};

pub mod input_prompts;

pub mod catalogue;
mod publication;
mod script_text;
pub use authoring::read_json as read_cooked_json;
pub use character_dynamics::bind as bind_character_dynamics;
pub use output::{json as write_json, write as write_asset};
pub use publication::{cook_library, install_mod, update_library};
pub use script_text::normalize_scenario_text;
pub use text::decode as decode_menu_text;
