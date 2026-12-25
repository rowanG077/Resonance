//! Symbols follow the same selectors as the cooked bindings. The bytecode keeps
//! its native operands, including the owner byte of packed title IDs.
use crate::{audio_effects, figurines, techniques, titles};
use anyhow::Result;
use resonance_importer::scripts::{EnumMembers, Scripts};
use std::{collections::BTreeMap, sync::LazyLock};
use symphonia_constants::{
    EffectId, FigurineId, FormationId, ItemId, KnownId, MonsterId, PartyCharacterId, ServiceCue,
    TechniqueId, TitleId,
};

pub(crate) fn scripts() -> Result<&'static Scripts> {
    static SCRIPTS: LazyLock<Result<Scripts>> = LazyLock::new(steam_scripts);
    SCRIPTS.as_ref().map_err(|e| anyhow::anyhow!("{e:#}"))
}

fn steam_scripts() -> Result<Scripts> {
    let mut figurines = EnumMembers::new();
    for id in 0..u16::try_from(figurines::COUNT)? {
        let (name, original) = figurines::identity(id)?;
        figurines.insert(
            i64::from(id),
            original.map_or_else(|| symbol(name), |id| id.name().into()),
        );
    }
    let mut techniques = EnumMembers::new();
    for (id, key) in techniques::native_bindings()?.iter() {
        let slug = key.as_str().trim_start_matches("battle/artes/");
        let name = match TechniqueId::try_from(id) {
            Ok(original) if original.resource_name() == Some(slug) => original.name().into(),
            _ => symbol(slug),
        };
        techniques.insert(i64::from(id), name);
    }
    Scripts::new(BTreeMap::from([
        (EffectId::TYPE_NAME, effect_symbols()?),
        (TitleId::TYPE_NAME, title_symbols()),
        (FigurineId::TYPE_NAME, figurines),
        (TechniqueId::TYPE_NAME, techniques),
        (
            ItemId::TYPE_NAME,
            with_changes::<ItemId>(&[
                (528, "FreePass"),
                (529, "TheaterTicket"),
                (530, "ForgetMeNot"),
            ]),
        ),
        (
            MonsterId::TYPE_NAME,
            with_changes::<MonsterId>(&[
                (251, "ShadowMagnius"),
                (252, "ShadowForcystus"),
                (253, "ShadowPronyma"),
                (254, "YuanTheHero"),
                (255, "KratosTheHero"),
                (256, "MithosTheHero"),
            ]),
        ),
        (
            FormationId::TYPE_NAME,
            with_changes::<FormationId>(&[
                (801, "ShadowMagniusAndShadowForcystusAndShadowPronyma"),
                (802, "YuanTheHeroAndKratosTheHeroAndMithosTheHero"),
            ]),
        ),
    ]))
}

fn effect_symbols() -> Result<EnumMembers> {
    // Keep shared script names such as TreasureChest for the TreasureOpen service.
    // Other low selectors can be unrelated battle aliases in the Steam library.
    let mut symbols = EnumMembers::new();
    for cue in ServiceCue::ALL {
        let effect = EffectId::try_from(i32::from(cue))?;
        symbols.insert(effect.script_value(), effect.name().into());
    }
    // The Holy Song and Elemental Summoner awards (fields 10 and 237) use
    // STR_SE streams 12 and 13 for the respective GameCube fanfares.
    for (native, effect) in [
        (0x800c, EffectId::AcquisitionFanfare),
        (0x800d, EffectId::LearningFanfare),
    ] {
        symbols.insert(i64::from(audio_effects::id(native)?), effect.name().into());
    }
    Ok(symbols)
}

fn symbol(slug: &str) -> String {
    let mut name = String::new();
    for word in slug.split('-') {
        let mut chars = word.chars();
        if let Some(initial) = chars.next() {
            name.push(initial.to_ascii_uppercase());
            name.push_str(chars.as_str());
        }
    }
    name
}

fn with_changes<T: KnownId>(changes: &[(i64, &str)]) -> EnumMembers {
    T::ALL
        .iter()
        .map(|id| (id.script_value(), id.name().into()))
        .chain(changes.iter().map(|&(id, name)| (id, name.into())))
        .collect()
}

fn title_symbols() -> EnumMembers {
    let mut symbols = EnumMembers::new();
    for (member, (inserted, appended)) in PartyCharacterId::ALL.into_iter().zip([
        ("UnrivaledBlade", "Guardian"),
        ("Twinsies", "GeniusResearcher"),
        ("ImNotCold", "NobleSon"),
        ("ChosenBeauty", "Vagabond"),
        ("StarStraddler", "BlastiaHunter"),
        ("AltamiranRider", "SwordForHire"),
        ("GentleWarmth", "PlushChanneler"),
        ("TheDuke", "KnightAcademyInstructor"),
        ("SteelDemon", "TransformingAgent"),
    ]) {
        let owner = member.raw() - 1;
        let base = i64::from(owner) << 8;
        let insertion = titles::insertion(member);
        let mut count = 0;
        for &title in TitleId::ALL
            .iter()
            .filter(|id| id.raw() >> 8 == u16::from(owner))
        {
            let name = match title {
                TitleId::LloydBlank11 => "LloydPalmacostaPro",
                TitleId::LloydBlank12 => "LloydBlank13",
                _ => title.name(),
            };
            symbols.insert(
                base + i64::from(title.local_selector(Some(insertion))),
                name.into(),
            );
            count += 1;
        }
        symbols.insert(
            base + i64::from(insertion),
            format!("{}{inserted}", member.name()),
        );
        symbols.insert(base + count + 2, format!("{}{appended}", member.name()));
    }
    symbols
}
