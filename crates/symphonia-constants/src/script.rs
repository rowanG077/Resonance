//! The published identity modules, in resolver order. Only scene flags have fixed
//! numbering. Importers can replace the member set of any other declaration.
use super::*;

pub trait ScriptVisitor: SceneFlagVisitor {
    fn declaration<T: KnownId>(&mut self);
}

macro_rules! modules {
    (@domain $module:ident, [$group:ident]) => {};
    (@domain $module:ident, $ty:ident) => {
        impl $ty {
            /// Published qualifier used in native signatures and scenario operands.
            pub const SCRIPT_DOMAIN: &'static str = concat!(stringify!($module), "::", stringify!($ty));
        }
    };
    (@visit $visitor:ident, [$group:ident]) => { $group($visitor) };
    (@visit $visitor:ident, $ty:ident) => { $visitor.declaration::<$ty>() };
    ($($module:ident { $($item:tt),+ $(,)? })+) => {
        $($(modules!(@domain $module, $item);)+)+
        pub const SCRIPT_MODULES: &[&str] = &[$(stringify!($module)),+];

        pub fn visit_script_module(module: &str, visitor: &mut impl ScriptVisitor) {
            match module {
                $(stringify!($module) => { $(modules!(@visit visitor, $item);)+ })+
                _ => {}
            }
        }
    };
}

modules! {
    story {
        StoryFlag, ManaLeafHerbStage, ShadowPactStage, CelsiusPactStage, GnomePactStage,
        KateRescueStage, SideEventState,
        StoryFlagBase, [visit_scene_flag_bases], DebugActorSlotFlag, DebugLightningFlag,
        [visit_scene_flags],
        GlobalId, PalmacostaGlobalId, ByteOffset, HalfwordOffset,
        StoryStage, Field0006StoryStage, Field0221StoryStage, Field0351StoryStage,
        Field0370StoryStage, Field0371StoryStage,
        ColetteAngelStage,
        FireSealStage, WaterSealStage, WindSealStage, LightSealStage,
        BoltzmanTowerKeyStage, PietroInfiltrationStage, AsgardRanchEarlyRouteStage,
        AsgardRanchLaterRouteStage, BookOfRegenerationStage, LinkiteTreeStage,
        LuinRebuildingStage,
        PalmacostaRanchAssaultStage, PalmacostaRanchDorrStage, AsgardRanchStage,
    }
    characters { CharacterId, PartyCharacterId, TitleId, ExSkillId }
    monsters { MonsterId }
    items { ItemId, EquipmentSlot }
    fields { FieldId, FieldSystemCommand }
    music { MusicId }
    battle {
        BattleEventId, FormationId, BattleOutcome, BattleDefeatPolicy, BattleMusicSelection,
        ArenaId, BattleSequenceId, BattleSkillId,
        BattleCameraCommand, BattleControlSlot, BattleControlMode,
    }
    locations { WorldLocationId }
    world {
        WorldId, WorldActorId, MountId, MusicBankId, WorldInteraction, SylvarantMarkerId,
        TetheAllaMarkerId, CaravanStopId,
    }
    effects { EffectId }
    treasure { TreasureKind, TreasureFlag, TreasureRewardEncoding }
    figurines { FigurineId, FigurineOperation }
    scenario {
        WaitCondition, ActorProperty,
        CameraProperty, CameraSelector, CameraTrackStart, CameraTrackRepeat, CameraTrackCommand,
        WorldTransferId, CameraPathCommand, TransitionMode, HeadingOperation,
        MovementFacing, AnimationProperty, AnimationSlot, AnimationFlag, AnimationControl,
        AnimationSource,
        TitleSelection, TitleLookup, PartySelection, PartySnapshotOperation,
        FormationSlotSelector,
        SorcerersRingMode, RingLightningColor, RingCallColor, RingBubblePhase, ExGemUpdate,
        MusicControl, SoundControl, AmbientSoundControl, SoundVolume, SoundBinding,
        SpatialSoundVolume, SoundSlotOperation,
        DialogueFlag, DialogueAnchor, DialogueSlot, MessageControl, DialogueGrid,
        DialogueFlagOperation, DialogueStatus,
        ActorBehavior, SceneryLayer, SceneryAnimationChannel,
        PartyVitalsMode, MenuCommand, SessionCommand, BattleRule,
        RenderingCommand, RenderingToggle, ScreenCopyCommand, SessionToggle,
        VoiceBankSlot, VoiceControl, EmoteId, GeometryQuery,
        ResultRegister,
        EventKind, TriggerKind, EventControl,
        ActorSelector, OverlayActorId, BoneControllerSlot, BodyPartId,
        EmitterRecipe, ParticleRecipe, EffectProperty, ModelParticleProperty,
    }
    techniques { TechniqueId }
    recipes { RecipeId }
    resources {
        BuiltinFieldModelId, FieldModelId, Field0519ModelId, Field0520ModelId, Field0521ModelId,
        FieldAnimationId, FieldOverlayId, VoiceArchiveReference,
    }
    skits { SkitId, PortraitId, PortraitTalkMode }
}
