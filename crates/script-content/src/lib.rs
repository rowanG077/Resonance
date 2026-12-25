//! Authored behaviors and definitions for cooking and development tools.
//! The game also uses the menu pack for screens omitted from cooked content.
use std::{collections::BTreeMap, fmt::Write};
use symphonia_constants::*;

include!(concat!(env!("OUT_DIR"), "/sources.rs"));
pub const PREVIEW_BINDINGS: &str = include_str!("../../../scripts/preview/bindings.json");

/// An importer can supply the complete member list for a differently numbered enum.
pub type EnumMembers = BTreeMap<i64, String>;

fn enumeration<T: KnownId>(source: &mut String, members: Option<&EnumMembers>) {
    documentation(source, "", T::DOCUMENTATION);
    writeln!(source, "pub enum {} {{", T::TYPE_NAME).unwrap();
    if let Some(members) = members {
        for (value, name) in members {
            writeln!(source, "    {name} = {value},").unwrap();
        }
    } else {
        for &id in T::ALL {
            documentation(source, "    ", id.documentation());
            writeln!(source, "    {} = {},", id.name(), id.script_value()).unwrap();
        }
    }
    source.push_str("}\n");
}

struct SceneDefinitions<'a>(&'a mut String);

impl SceneFlagVisitor for SceneDefinitions<'_> {
    fn visit<T: KnownId>(&mut self) {
        enumeration::<T>(self.0, None);
    }
}

fn documentation(source: &mut String, indent: &str, notes: &str) {
    for line in notes.lines() {
        let line = line.strip_prefix(' ').unwrap_or(line);
        if line.is_empty() {
            writeln!(source, "{indent}//").unwrap();
        } else {
            writeln!(source, "{indent}// {line}").unwrap();
        }
    }
}

/// Definitions are generated from the same declarations used by Rust consumers.
pub fn definitions() -> BTreeMap<String, String> {
    definitions_with(&BTreeMap::new())
}

fn definitions_with(overrides: &BTreeMap<&str, EnumMembers>) -> BTreeMap<String, String> {
    let mut files = BTreeMap::new();
    macro_rules! module {
        (@emit $source:ident, [$group:ident]) => { $group(&mut SceneDefinitions(&mut $source)) };
        (@emit $source:ident, $id:ident) => {
            enumeration::<$id>(&mut $source, overrides.get($id::TYPE_NAME))
        };
        ($path:literal, $($id:tt),+ $(,)?) => {{
            let mut source = String::from("script library;\n");
            $(module!(@emit source, $id);)+
            files.insert(concat!("std/", $path, ".sym").into(), source);
        }};
    }
    module!(
        "characters",
        CharacterId,
        PartyCharacterId,
        TitleId,
        ExSkillId
    );
    module!("techniques", TechniqueId);
    module!("recipes", RecipeId);
    module!(
        "resources",
        BuiltinFieldModelId,
        FieldModelId,
        Field0519ModelId,
        Field0520ModelId,
        Field0521ModelId,
        FieldAnimationId,
        FieldOverlayId,
        VoiceArchiveReference
    );
    module!("skits", SkitId, PortraitId, PortraitTalkMode);
    module!(
        "scenario",
        WaitCondition,
        ActorProperty,
        CameraProperty,
        CameraSelector,
        CameraTrackStart,
        CameraTrackRepeat,
        CameraTrackCommand,
        WorldTransferId,
        CameraPathCommand,
        TransitionMode,
        HeadingOperation,
        MovementFacing,
        AnimationProperty,
        AnimationSlot,
        AnimationFlag,
        AnimationControl,
        AnimationSource,
        TitleSelection,
        TitleLookup,
        PartySelection,
        PartySnapshotOperation,
        FormationSlotSelector,
        SorcerersRingMode,
        RingLightningColor,
        RingCallColor,
        RingBubblePhase,
        ExGemUpdate,
        MusicControl,
        SoundControl,
        AmbientSoundControl,
        SoundVolume,
        SoundBinding,
        SpatialSoundVolume,
        SoundSlotOperation,
        DialogueFlag,
        DialogueAnchor,
        DialogueSlot,
        MessageControl,
        DialogueGrid,
        DialogueFlagOperation,
        DialogueStatus,
        ActorBehavior,
        SceneryLayer,
        SceneryAnimationChannel,
        PartyVitalsMode,
        MenuCommand,
        SessionCommand,
        BattleRule,
        RenderingCommand,
        RenderingToggle,
        ScreenCopyCommand,
        SessionToggle,
        VoiceBankSlot,
        VoiceControl,
        EmoteId,
        GeometryQuery,
        ResultRegister,
        EventKind,
        TriggerKind,
        EventControl,
        ActorSelector,
        OverlayActorId,
        BoneControllerSlot,
        BodyPartId,
        EmitterRecipe,
        ParticleRecipe,
        EffectProperty,
        ModelParticleProperty
    );
    module!("items", ItemId, EquipmentSlot);
    module!("monsters", MonsterId);
    module!("figurines", FigurineId, FigurineOperation);
    module!("fields", FieldId, FieldSystemCommand);
    module!("music", MusicId);
    module!(
        "battle",
        BattleEventId,
        FormationId,
        BattleOutcome,
        BattleDefeatPolicy,
        BattleMusicSelection,
        ArenaId,
        BattleSequenceId,
        BattleSkillId,
        BattleCameraCommand,
        BattleControlSlot,
        BattleControlMode
    );
    module!("locations", WorldLocationId);
    module!("effects", EffectId);
    module!(
        "treasure",
        TreasureKind,
        TreasureFlag,
        TreasureRewardEncoding
    );
    module!(
        "story",
        StoryFlag,
        ManaLeafHerbStage,
        ShadowPactStage,
        CelsiusPactStage,
        GnomePactStage,
        KateRescueStage,
        SideEventState,
        StoryFlagBase,
        [visit_scene_flag_bases],
        DebugActorSlotFlag,
        DebugLightningFlag,
        [visit_scene_flags],
        GlobalId,
        PalmacostaGlobalId,
        ByteOffset,
        HalfwordOffset,
        StoryStage,
        Field0006StoryStage,
        Field0221StoryStage,
        Field0351StoryStage,
        Field0370StoryStage,
        Field0371StoryStage,
        ColetteAngelStage,
        FireSealStage,
        WaterSealStage,
        WindSealStage,
        LightSealStage,
        BoltzmanTowerKeyStage,
        PietroInfiltrationStage,
        AsgardRanchEarlyRouteStage,
        AsgardRanchLaterRouteStage,
        BookOfRegenerationStage,
        LinkiteTreeStage,
        LuinRebuildingStage,
        PalmacostaRanchAssaultStage,
        PalmacostaRanchDorrStage,
        AsgardRanchStage
    );
    module!(
        "world",
        WorldId,
        WorldActorId,
        MountId,
        MusicBankId,
        WorldInteraction,
        SylvarantMarkerId,
        TetheAllaMarkerId,
        CaravanStopId
    );
    let mut nodes = String::from("script library;\n");
    for &(symbol, name) in MODEL_NODES {
        writeln!(nodes, "pub const {symbol}: string = {name:?};").unwrap();
    }
    files.insert("std/model_nodes.sym".into(), nodes);
    files
}

/// Paths relative to the cooked `scripts/` directory.
pub fn files() -> BTreeMap<String, String> {
    files_with_enums(&BTreeMap::new())
}

/// The complete menu layer, with paths relative to a library or mod root.
pub fn menu_files() -> impl Iterator<Item = (String, &'static str)> {
    MENU_SCREENS
        .iter()
        .chain(MENU_SCRIPTS)
        .map(|&(path, source)| (path.to_owned(), source))
}

pub fn files_with_enums(overrides: &BTreeMap<&str, EnumMembers>) -> BTreeMap<String, String> {
    let mut files = definitions_with(overrides);
    for &(path, source) in AUTHORED_FILES {
        assert!(
            files.insert(path.into(), source.into()).is_none(),
            "authored source shadows generated definition: {path}"
        );
    }
    files
}

pub fn modules() -> BTreeMap<String, String> {
    modules_from(files())
}

pub fn modules_from(files: BTreeMap<String, String>) -> BTreeMap<String, String> {
    files
        .into_iter()
        .filter_map(|(path, source)| {
            path.strip_suffix(".sym")
                .map(|path| (path.replace('/', "::"), source))
        })
        .collect()
}

/// Names come from the final model. Repeated labels use the model service's
/// occurrence selectors; distinct labels that sanitize alike keep distinct symbols.
pub fn node_definitions(names: &[&str]) -> String {
    let mut counts = BTreeMap::new();
    for &name in names {
        *counts.entry(name).or_insert(0) += 1;
    }
    let mut occurrences = BTreeMap::new();
    let mut symbols = std::collections::BTreeSet::new();
    let mut source = String::from("script library;\n");
    for (index, &name) in names.iter().enumerate() {
        let occurrence = occurrences.entry(name).or_insert(0);
        let mut selector = name.replace('#', "##");
        if counts[name] > 1 {
            write!(selector, "#{occurrence}").unwrap();
        }
        *occurrence += 1;
        let mut symbol = String::new();
        for part in name
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|part| !part.is_empty())
        {
            let mut chars = part.chars();
            symbol.extend(chars.next().unwrap().to_uppercase());
            symbol.extend(chars);
        }
        if symbol.is_empty() || symbol.starts_with(|c: char| c.is_ascii_digit()) {
            symbol.insert_str(0, "Node");
        }
        if counts[name] > 1 {
            write!(symbol, "{}", *occurrence - 1).unwrap();
        }
        while !symbols.insert(symbol.clone()) {
            write!(symbol, "_{index}").unwrap();
        }
        writeln!(source, "pub const {symbol}: string = {selector:?};").unwrap();
    }
    source
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standalone_menu_pack_includes_controller_and_painter_imports() {
        use symphonia_script_compiler::{ScriptKind, script_kind, selected_sources};

        let sources = modules();
        let mut entries = Vec::new();
        for (name, source) in &sources {
            if name.starts_with("menu::") && script_kind(name, source).unwrap() == ScriptKind::Menu
            {
                entries.push(name.clone());
            }
        }
        let pack = menu_files().collect::<BTreeMap<_, _>>();
        for name in selected_sources(&entries, &sources).unwrap() {
            let path = format!("scripts/{}.sym", name.replace("::", "/"));
            assert_eq!(
                pack.get(&path).copied(),
                Some(sources[&name].as_str()),
                "{path}"
            );
        }
    }

    #[test]
    fn generated_story_notes_keep_provenance_and_unidentified_bits_visible() {
        let files = definitions();
        let story = &files["std/story.sym"];
        let mut module_notes = String::new();
        documentation(&mut module_notes, "", Field0482Flag::DOCUMENTATION);
        assert!(story.contains(&module_notes));
        let notes = Field0482Flag::RetainedCleanupSuppressed.documentation();
        let mut member = notes
            .lines()
            .map(|note| format!("    // {}\n", note.trim()))
            .collect::<String>();
        member.push_str("    RetainedCleanupSuppressed = 196,");
        assert!(story.contains(&member));
        // Explanations do not turn unknown bits into supported identities.
        assert!(Field0482Flag::try_from(191).is_err());
        assert!(Field0254Flag::try_from(152).is_err());
    }

    #[test]
    fn documentation_lines_remain_comments_even_when_they_contain_source_syntax() {
        let mut source = String::new();
        documentation(
            &mut source,
            "    ",
            " heading\n\npub enum Fake { Value = 1 }\n",
        );
        assert_eq!(
            source,
            "    // heading\n    //\n    // pub enum Fake { Value = 1 }\n"
        );
    }

    #[test]
    fn generated_definitions_are_compilable_and_keep_unknown_ids_usable() {
        let mut sources = modules();
        for (path, _) in definitions() {
            let module = path.strip_suffix(".sym").unwrap().replace('/', "::");
            symphonia_script_compiler::check(&module, &sources, &[]).unwrap();
        }
        sources.insert(
            "example".into(),
            r#"script library;
            use std::items::ItemId;
            use std::fields::FieldId;
            use std::locations::WorldLocationId;
            pub fn item() -> i32 { return i32(ItemId::MemoryGem); }
            pub fn field() -> i32 { return i32(FieldId::Iselia0332); }
            pub fn landmark() -> i32 { return i32(WorldLocationId::Iselia); }
            pub fn mod_added() -> i32 { return 60000; }
        "#
            .into(),
        );
        symphonia_script_compiler::check("example", &sources, &[]).unwrap();
    }

    #[test]
    fn model_symbols_handle_duplicates_punctuation_and_escaped_selectors() {
        let source = node_definitions(&[
            "neck",
            "hand",
            "hand",
            "a#b",
            "a-b",
            "a_b",
            "123",
            "quote\"\\",
        ]);
        assert!(source.contains("Neck: string = \"neck\""));
        assert!(source.contains("Hand0: string = \"hand#0\""));
        assert!(source.contains("Hand1: string = \"hand#1\""));
        assert!(source.contains("\"a##b\""));
        symphonia_script_compiler::check("nodes", &BTreeMap::from([("nodes".into(), source)]), &[])
            .unwrap();
    }
}
