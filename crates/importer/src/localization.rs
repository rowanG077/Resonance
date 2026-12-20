//! Only run converters that read a text directory or localized artwork. The
//! complete English library supplies all shared media and native bindings.
use crate::prelude::*;
use crate::{
    Category, battle_defense, battle_party_rules, battle_scenes, battle_ui, battle_unison,
    cook_menu_text, cook_table_text, field_overlays, field_settings, figurines, game_over,
    menu_art, menu_settings, monsters, movies, skits, startup, techniques, translations, world,
};
use resonance_content::font::BitmapFont;

fn translate(job: Import<'_>, cook: impl Fn(Import<'_>) -> Result<()>) -> Result<()> {
    for language in Language::ALL.into_iter().skip(1) {
        let source = job.source.localized(language);
        translations::stage(language, job.output, |output| {
            cook(source.stage(output).with_inputs(job.output))
        })
        .with_context(|| format!("Steam {language:?} translation"))?;
    }
    Ok(())
}

pub(super) fn tables(job: Import<'_>) -> Result<menu_art::Atlas> {
    techniques::localized(job)?;
    cook_table_text(job, &mut |_| {})
}

pub(crate) fn cook(job: Import<'_>, font: &BitmapFont, banks: &AudioBindings) -> Result<()> {
    translate(job, |local| {
        let atlas = tables(local)?;
        menu_settings::cook(local)?;
        menu_art::localized(local, atlas)?;
        game_over::localized(local)?;
        cook_menu_text(local, font, &mut |_| {})?;
        monsters::catalogue(local)?;
        figurines::catalogue(local)?;
        field_settings::localized(local)?;
        field_overlays::localized(local)?;
        startup::localized(local)?;
        skits::titles(local)?;
        movies::localized(local, font)?;
        battle_defense::cook(local, banks)?;
        battle_party_rules::localized(local)?;
        battle_unison::localized(local)?;
        battle_ui::localized(local)?;
        battle_scenes::localized(local)?;
        world::localized(local)
    })
}

pub(crate) fn category(job: Import<'_>, category: Category) -> Result<()> {
    let localize: fn(Import<'_>) -> Result<()> = match category {
        Category::Tables => |job| tables(job).map(drop),
        Category::MenuArt => |job| menu_art::localized(job, menu_art::sprites(job.source)?),
        Category::BattleUi => battle_ui::localized,
        Category::FieldSettings => field_settings::localized,
        Category::MartialAttacks => techniques::localized,
        _ => return Ok(()),
    };
    translate(job, localize)
}
