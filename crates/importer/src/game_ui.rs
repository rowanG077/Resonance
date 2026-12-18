//! The game tables and interface artwork, in their final library locations.
use crate::*;
use anyhow::{Context, Result};

pub fn cook(destination: &Destination) -> Result<Vec<u32>> {
    let source = destination.extraction()?;
    let library = destination.path();
    // The world-map menu names field destinations from this mapping.
    let fields = field_directory::cook(source, library).context("field names")?;

    manual::cook(source, library).context("training manual")?;
    rename::cook(source, library).context("name editor")?;
    options::cook(source, library).context("customize")?;
    titles::cook(destination).context("character titles")?;
    ex_skills::cook(destination).context("EX skills")?;
    strategy::cook(source, library).context("strategy")?;
    let menu = menu_sprites::read(source).context("menu atlas")?;
    cooking::cook_with_menu(destination, &menu).context("cooking")?;
    items::cook_with_menu(destination, &menu).context("items")?;
    techniques::cook(destination).context("techniques")?;
    characters::cook(destination).context("characters")?;
    menu_catalogues::cook(destination).context("Grade Shop and crafting")?;
    menu_figurines::cook(destination).context("figurine catalogue")?;
    menu_synopsis::cook(source, library).context("synopsis")?;
    menu_presentation::cook(source, library).context("menu presentation")?;
    menu_world_map::cook(destination).context("world-map menu")?;
    menu_monster_book::cook(destination).context("monster book")?;

    dialogue_font::cook(source, library).context("dialogue font")?;
    dialogue_font::cook_dialogue_art(source, library).context("dialogue artwork")?;
    battle_font::cook(source, library).context("battle font")?;
    menu_art::cook_with_menu(source, library, menu).context("menu artwork")?;
    battle_ui_portraits::cook(source, library).context("battle portraits")?;
    battle_ui_hud::cook(source, library).context("battle interface")?;
    boot::cook(source, library).context("boot artwork")?;
    ending::cook(source, library).context("ending artwork")?;
    title_screen::cook(source, library).context("title screen")?;
    ui_controls::cook(source, library).context("controller help")?;
    input_prompts::cook(library).context("input button atlas")?;
    ui_emotions::cook(source, library).context("emotions")?;
    ui_location_titles::cook(source, library, None).context("location titles")?;
    credits_screen::cook(source, library).context("credits")?;
    game_over_screen::cook(source, library).context("game over")?;
    Ok(fields)
}
