//! Focused development cooks write the same owners as the full importer.
use super::*;
use resonance_content::Required;

macro_rules! categories {
    ($($name:ident => $spelling:literal),+ $(,)?) => {
        #[derive(Debug, Clone, Copy)]
        pub enum Category { $($name),+ }

        impl std::str::FromStr for Category {
            type Err = anyhow::Error;
            fn from_str(value: &str) -> Result<Self> {
                match value {
                    $($spelling => Ok(Self::$name),)+
                    _ => {
                        let (last, rest) = [$($spelling),+].split_last().unwrap();
                        let choices = rest.join(", ");
                        anyhow::bail!("unknown Steam category {value}; expected {choices} or {last}; field scenery, field actors and audio require a full cook")
                    }
                }
            }
        }
    };
}

categories! {
    Tables => "tables",
    MenuArt => "menu-art",
    MenuScripts => "menu-scripts",
    BattleUi => "battle-ui",
    FieldScripts => "field-scripts",
    FieldSettings => "field-settings",
    PartyModels => "party-models",
    MartialAttacks => "martial-attacks",
    EnemyModels => "enemy-models",
    EnemyEffects => "enemy-effects",
    EnemyRules => "enemy-rules",
    ResidentEffects => "resident-effects",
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
            (ids.len() <= 1).require("field categories accept at most one --id")?
        }
        _ => ids
            .is_empty()
            .require("this category does not accept --id")?,
    }
    crate::publication::update_library(installation, output, |inputs, output| {
        if matches!(
            category,
            Category::Tables | Category::FieldScripts | Category::MenuScripts
        ) {
            script::definitions()?
                .check_definitions(inputs.root)
                .context(
                    "script definitions changed, run a full Steam import before updating scripts",
                )?;
        }
        let voices = battle_voices::check_stream_bindings(inputs).context(
            "category updates require a complete Steam library. Run a full Steam import first",
        )?;
        inputs
            .root
            .join("localization/english")
            .is_dir()
            .require("category updates require a full multilingual Steam import first")?;
        let source = source::Source::open(installation)?;
        let audio = crate::battle_audio::sound_keys(AudioBindings {
            voices,
            sounds: inputs.load(resonance_content::field_audio::document::EFFECTS)?,
            ..Default::default()
        });
        let job = source.stage(output).with_inputs(inputs);
        let selected = (!ids.is_empty()).then_some(ids);
        let field = ids.first().copied().map(u32::from);
        let mut retired = Vec::new();
        match category {
            Category::Tables => {
                cook_tables(job, &audio, &mut crate::pass_logger(TABLE_PASSES)).map(drop)
            }
            Category::MenuArt => {
                dialogue::cook(job)?;
                menu_art::cook(job, menu_art::sprites(&source)?)
            }
            Category::MenuScripts => script::cook_menu(output),
            Category::BattleUi => battle_ui::cook(job),
            Category::FieldScripts => {
                retired = field_core::update(job, field)?;
                Ok(())
            }
            Category::FieldSettings => field_settings::cook(job),
            Category::PartyModels => {
                battle_party_mappings::cook(job)?;
                battle_party_model::cook(job).map(drop)
            }
            Category::MartialAttacks => techniques::cook(job, &audio),
            Category::EnemyModels => monsters::visit(&source, selected, "models", |enemy| {
                enemy.model(job).map(drop)
            }),
            Category::EnemyEffects => battle_effects::cook_enemies(job, selected),
            Category::EnemyRules => {
                retired = battle_enemies::cook(job, selected, &audio)?;
                Ok(())
            }
            Category::ResidentEffects => {
                battle_projectiles::cook(job)?;
                techniques::casts(job, None)?;
                battle_effects::cook_resident(job)
            }
        }?;
        localization::category(job, category)?;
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
        crate::descriptor::cook(output.path())?;
        crate::cook_scripts(output.path())?;
        for category in [Category::FieldScripts, "menu-scripts".parse()?] {
            rejected(category, &[], "incompatible script definitions");
        }
        rejected(Category::MenuScripts, &[1], "does not accept --id");
        output.path().save(
            "audio/sounds/shared/sound.jsonc",
            &serde_json::json!({"kind":"voice","source":"line.flac"}),
        )?;
        let shared = BattleStream::ALL
            .into_iter()
            .map(|voice| (voice.raw(), "audio/sounds/shared"))
            .collect::<std::collections::BTreeMap<_, _>>();
        output.path().save(SPEECH, &shared)?;
        rejected(
            Category::EnemyEffects,
            &[217],
            "require a complete Steam library",
        );
        script::definitions()?.cook(output.path())?;
        script::definitions()?.check_definitions(output.path())
    }
}
