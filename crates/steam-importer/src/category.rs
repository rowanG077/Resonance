//! Focused development cooks write the same owners as the full importer.
use super::*;

#[derive(Debug, Clone, Copy)]
pub enum Category {
    Tables,
    MenuArt,
    MenuScripts,
    BattleUi,
    FieldScripts,
    FieldSettings,
    PartyModels,
    MartialAttacks,
    EnemyModels,
    EnemyEffects,
    EnemyRules,
    ResidentEffects,
}

impl std::str::FromStr for Category {
    type Err = anyhow::Error;
    fn from_str(value: &str) -> Result<Self> {
        Ok(match value {
            "tables" => Self::Tables,
            "menu-art" => Self::MenuArt,
            "menu-scripts" => Self::MenuScripts,
            "battle-ui" => Self::BattleUi,
            "field-scripts" => Self::FieldScripts,
            "field-settings" => Self::FieldSettings,
            "party-models" => Self::PartyModels,
            "martial-attacks" => Self::MartialAttacks,
            "enemy-models" => Self::EnemyModels,
            "enemy-effects" => Self::EnemyEffects,
            "enemy-rules" => Self::EnemyRules,
            "resident-effects" => Self::ResidentEffects,
            _ => anyhow::bail!(
                "unknown Steam category {value}; expected tables, menu-art, menu-scripts, battle-ui, field-scripts, field-settings, party-models, martial-attacks, enemy-models, enemy-effects, enemy-rules or resident-effects; field scenery, field actors and audio require a full cook"
            ),
        })
    }
}

/// Recook selected owners; dependencies must already exist in the output library.
pub fn cook_category(
    installation: &Path,
    output: &Path,
    category: Category,
    ids: &[u16],
) -> Result<()> {
    match category {
        Category::EnemyModels | Category::EnemyEffects | Category::EnemyRules => (),
        Category::FieldScripts => {
            ensure!(ids.len() <= 1, "field categories accept at most one --id")
        }
        _ => ensure!(ids.is_empty(), "this category does not accept --id"),
    }
    resonance_importer::update_library(installation, output, |inputs, output| {
        if matches!(
            category,
            Category::Tables | Category::FieldScripts | Category::MenuScripts
        ) {
            script::scripts()?.check_definitions(inputs).context(
                "script definitions changed, run a full Steam import before updating scripts",
            )?;
        }
        battle_voices::check_stream_bindings(inputs).context(
            "category updates require a complete Steam library. Run a full Steam import first",
        )?;
        ensure!(
            inputs.join("localization/english").is_dir(),
            "category updates require a full multilingual Steam import first"
        );
        let source = source::Source::open(installation)?;
        let audio = resonance_importer::battle_audio::sound_keys(inputs)?;
        let selected = (!ids.is_empty()).then_some(ids);
        let field = ids.first().copied().map(u32::from);
        let mut retired = Vec::new();
        match category {
            Category::Tables => cook_tables(
                &source,
                output,
                &audio,
                &mut crate::pass_logger(TABLE_PASSES),
            )
            .map(drop),
            Category::MenuArt => {
                dialogue::cook(&source, output)?;
                menu_art::cook(&source, output, menu_art::sprites(&source)?)
            }
            Category::MenuScripts => resonance_importer::scripts::cook_menu(output),
            Category::BattleUi => battle_ui::cook(&source, output),
            Category::FieldScripts => {
                retired = field_core::cook(&source, inputs, output, field)?.1;
                Ok(())
            }
            Category::FieldSettings => field_settings::cook(&source, output),
            Category::PartyModels => {
                battle_party_mappings::cook(&source, output)?;
                battle_party_model::cook(&source, inputs, output)
            }
            Category::MartialAttacks => techniques::cook(&source, output, &audio).map(drop),
            Category::EnemyModels => monsters::models_selected(&source, output, selected),
            Category::EnemyEffects => {
                battle_effects::cook_enemies(&source, inputs, output, selected)
            }
            Category::EnemyRules => {
                let martial = battle_martial::read(&source)?;
                retired = battle_enemies::cook(&source, inputs, output, selected, martial, &audio)?;
                Ok(())
            }
            Category::ResidentEffects => {
                battle_projectiles::cook(&source, output)?;
                techniques::casts(&source, output, None)?;
                battle_effects::cook_resident(&source, output)
            }
        }?;
        localization::category(&source, output, category, &audio)?;
        if matches!(category, Category::PartyModels | Category::EnemyModels) {
            corrections::motion::apply(output)?;
        }
        translations::retire(inputs, output, &mut retired)?;
        Ok(retired)
    })
    .with_context(|| format!("Steam {category:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_cooking_rejects_incomplete_owners_and_obsolete_libraries() -> Result<()> {
        use resonance_content::field_audio::document::SPEECH;
        use symphonia_constants::BattleStream;

        for name in ["field-actors", "field-scenery", "audio"] {
            assert!(name.parse::<Category>().is_err());
        }
        let source = tempfile::tempdir()?;
        let output = tempfile::tempdir()?;
        let rejected = |category, ids: &[u16], expected: &str| {
            let error = cook_category(source.path(), output.path(), category, ids).unwrap_err();
            assert!(format!("{error:#}").contains(expected), "{error:#}");
        };
        let path = output.path().join(resonance_content::library::DESCRIPTOR);
        let bytes = serde_json::to_vec(&resonance_content::library::Descriptor {
            version: resonance_content::library::VERSION - 1,
            game: resonance_content::library::GAME.into(),
        })?;
        std::fs::write(&path, &bytes)?;
        rejected(Category::Tables, &[], "unsupported cooked layout");
        assert_eq!(std::fs::read(path)?, bytes);

        // Both platforms share a layout version, but their native selectors differ.
        resonance_importer::descriptor::cook(output.path())?;
        resonance_importer::scripts::cook(output.path())?;
        rejected(
            Category::FieldScripts,
            &[],
            "incompatible script definitions",
        );
        rejected(
            "menu-scripts".parse()?,
            &[],
            "incompatible script definitions",
        );
        rejected(Category::MenuScripts, &[1], "does not accept --id");
        output::json(
            &output.path().join("audio/sounds/shared/sound.jsonc"),
            &serde_json::json!({"kind":"voice","source":"line.flac"}),
        )?;
        let shared = BattleStream::ALL
            .into_iter()
            .map(|voice| (voice.raw(), "audio/sounds/shared"))
            .collect::<std::collections::BTreeMap<_, _>>();
        output::json(&output.path().join(SPEECH), &shared)?;
        rejected(
            Category::EnemyEffects,
            &[217],
            "require a complete Steam library",
        );
        script::scripts()?.cook(output.path())?;
        script::scripts()?.check_definitions(output.path())
    }
}
