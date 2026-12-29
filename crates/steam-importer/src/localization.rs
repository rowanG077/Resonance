//! Only run converters that read a text directory or localized artwork. The
//! complete English library supplies all shared media and native bindings.
use crate::{
    Category, Language, battle_audio::Audio, battle_defense, battle_effects, battle_enemies,
    battle_martial, battle_party_rules, battle_scenes, battle_ui, battle_unison, cook_menu_text,
    cook_table_text, field_overlays, field_settings, figurines, game_over, menu_art, menu_settings,
    monsters, movies, skits, source::Source, startup, techniques, translations, world,
    world_landmarks,
};
use anyhow::{Context, Result};
use resonance_content::{font::BitmapFont, library::FIELDS};
use resonance_importer::{authoring, output};
use std::path::Path;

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

pub(super) fn tables(
    source: &Source,
    english: &Path,
    stage: &Path,
    audio: &Audio<'_>,
) -> Result<(menu_art::Atlas, battle_martial::Catalogue)> {
    // Characters and shops refer to fields by the common English bindings.
    output::write(
        &stage.join(FIELDS),
        &authoring::read_document(english, FIELDS)?,
    )?;
    cook_table_text(source, stage, audio, &mut |_| {})
}

pub(crate) fn cook(
    source: &Source,
    output: &Path,
    font: &BitmapFont,
    audio: &Audio<'_>,
) -> Result<()> {
    translate(source, output, |source, stage| {
        let (atlas, martial) = tables(source, output, stage, audio)?;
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
        battle_enemies::localized(source, output, stage, &martial)?;
        battle_effects::localized(source, output, stage)?;
        battle_ui::localized(source, output, stage)?;
        battle_scenes::localized(source, output, stage, audio)?;
        world_landmarks::cook(source, stage)?;
        world::localized(source, output, stage)
    })
}

pub(crate) fn category(
    source: &Source,
    output: &Path,
    category: Category,
    audio: &Audio<'_>,
) -> Result<()> {
    match category {
        Category::Tables => translate(source, output, |source, stage| {
            tables(source, output, stage, audio).map(drop)
        }),
        Category::MenuArt => translate(source, output, |source, stage| {
            menu_art::localized(source, output, stage, menu_art::sprites(source)?)
        }),
        Category::BattleUi => translate(source, output, |source, stage| {
            battle_ui::localized(source, output, stage)
        }),
        Category::FieldSettings => translate(source, output, |source, stage| {
            field_settings::localized(source, output, stage)
        }),
        Category::MartialAttacks => translate(source, output, |source, stage| {
            techniques::cook(source, stage, audio).map(drop)
        }),
        Category::EnemyRules => translate(source, output, |source, stage| {
            battle_enemies::localized(source, output, stage, &battle_martial::read(source)?)
        }),
        Category::EnemyEffects => translate(source, output, |source, stage| {
            battle_effects::localized(source, output, stage)
        }),
        _ => Ok(()),
    }
}
