//! Only run converters that read a text directory or localized artwork. The
//! complete English library supplies all shared media and native bindings.
use crate::prelude::*;
use crate::{
    Category, battle_defense, battle_effects, battle_party_rules, battle_scenes, battle_ui,
    battle_unison, cook_menu_text, cook_table_text, field_overlays, field_settings, figurines,
    game_over, menu_art, menu_settings, monsters, movies, skits, startup, techniques, translations,
    world, world_landmarks,
};
use resonance_content::{font::BitmapFont, library::FIELDS};

fn translate(
    source: &Source,
    output: &Path,
    cook: impl Fn(&Source, &Path) -> Result<()>,
) -> Result<()> {
    for language in Language::ALL.into_iter().skip(1) {
        let translated = source.localized(language);
        translations::stage(language, output, |stage| cook(&translated, stage))
            .with_context(|| format!("Steam {language:?} translation"))?;
    }
    Ok(())
}

pub(super) fn tables(source: &Source, english: &Path, stage: &Path) -> Result<menu_art::Atlas> {
    // Characters and shops refer to fields by the common English bindings.
    stage.save_bytes(FIELDS, &authoring::read_document(english, FIELDS)?)?;
    let learning = techniques::localized(source, stage)?;
    cook_table_text(source, stage, learning, &mut |_| {})
}

pub(crate) fn cook(source: &Source, output: &Path, font: &BitmapFont) -> Result<()> {
    translate(source, output, |source, stage| {
        let atlas = tables(source, output, stage)?;
        menu_settings::cook(source, stage)?;
        menu_art::localized(source, output, stage, atlas)?;
        game_over::localized(source, output, stage)?;
        cook_menu_text(source, stage, font, &mut |_| {})?;
        monsters::catalogue(source, stage)?;
        figurines::catalogue(source, stage)?;
        field_settings::localized(source, output, stage)?;
        field_overlays::localized(source, output, stage)?;
        startup::localized(source, output, stage)?;
        skits::titles(source, output, stage)?;
        movies::localized(source, output, stage, font)?;
        battle_defense::publish(source, output, stage)?;
        battle_party_rules::localized(output, stage)?;
        battle_unison::localized(source, output, stage)?;
        battle_effects::localized(source, output, stage)?;
        battle_ui::localized(source, output, stage)?;
        battle_scenes::localized(source, output, stage)?;
        world_landmarks::cook(source, stage)?;
        world::localized(source, output, stage)
    })
}

pub(crate) fn category(source: &Source, output: &Path, category: Category) -> Result<()> {
    let localize: fn(&Source, &Path, &Path) -> Result<()> = match category {
        Category::Tables => |source, base, stage| tables(source, base, stage).map(drop),
        Category::MenuArt => |source, base, stage| {
            menu_art::localized(source, base, stage, menu_art::sprites(source)?)
        },
        Category::BattleUi => battle_ui::localized,
        Category::FieldSettings => field_settings::localized,
        Category::MartialAttacks => {
            |source, _, stage| techniques::localized(source, stage).map(drop)
        }
        Category::EnemyEffects => battle_effects::localized,
        _ => return Ok(()),
    };
    translate(source, output, |source, stage| {
        localize(source, output, stage)
    })
}
