//! Selectors for scenario commands and their arguments.

ids! { pub enum WaitCondition: u8 {
    Ticks = 0, Resource = 1, DialogueClosed = 2, DialogueReady = 3,
    ActorMotion = 4, ActorExit = 6, ActorAnimation = 7, Camera = 8,
    CameraPathComplete = 9, CameraPathPosition = 10, CameraPathOffset = 11,
    CameraPathAngles = 12, CameraPathFov = 13, MediaReady = 14,
    MediaComplete = 15, MediaReadyAlternate = 16, MediaLoaded = 17,
    ActorHeading = 18, MediaPosition = 19,
} }

// Actors, sprites and portraits share these property selectors.
ids! { pub enum ActorProperty: u8 {
    Reserved0 = 0, PositionX = 1, PositionY = 2, PositionZ = 3,
    /// Reads the current heading. A write changes the target the actor turns toward.
    HeadingWithTurn = 4, MovementSpeed = 5, Reserved6 = 6, HeadingLock = 7,
    Opacity = 8, DisableCollision = 9, DisableGrounding = 10,
    DisableShadow = 11, HideModel = 12, CullingFlag0 = 13, CullingFlag1 = 14,
    WanderRadius = 15, Expression = 16, InteractionLabel = 17,
    ModelCollision = 18, Pushable = 19, ContactEvent = 20,
    EnemyEventParameter0 = 21, EnemyEventParameter1 = 22, EnemyNormalSpeed = 23,
    EnemyBehavior = 26, EnemyRandomTurns = 27, ScaleX = 30, ScaleY = 31,
    ScaleZ = 32, EmitterPhase = 33, Behavior = 34, TiltX = 35, TiltY = 36,
    /// Reads the current heading. A write sets both current and target heading.
    ImmediateHeading = 37,
    ToonLighting = 38, DrawLayer = 39, DisableSecondaryMotion = 40,
    Unlit = 41, TintRed = 42, TintGreen = 43, TintBlue = 44, Blend = 45,
    DisableDepthWrite = 46, Radius = 47, DisableRingContact = 48,
    EnemyAlerted = 49, DisableInteraction = 50, ShadowAlpha = 51,
    GroundAttributes = 52, GrabbedBlock = 53, EnemyPauseTicks = 54,
    EnemyReaction = 56, ShadeRed = 57, ShadeGreen = 58, ShadeBlue = 59,
    EnemyScriptFlag = 60, DisableRepulsion = 61, SpriteImage = 62,
    PortraitTimeline = 63, PortraitEyes = 64, PortraitMouth = 65,
    RerollLuck = 66, PauseOffscreen = 67,
    /// Overrides the body texture layout for Expression. A byte of 255 restores
    /// the model default, 0 selects two rows and other values select four.
    TextureVariantLayout = 68,
    Conditions = 100, Level = 101,
    Hp = 102, Tp = 104, Luck = 112,
    // The emitter recipe determines what each of the ten parameters controls.
    // Slots 0–3 take signed 16-bit values. Slots 4–9 store floats initialized
    // from signed values. Later writes truncate to unsigned 16 bits first.
    EmitterParameter0 = 113, EmitterParameter1 = 114, EmitterParameter2 = 115,
    EmitterParameter3 = 116, EmitterParameter4 = 117, EmitterParameter5 = 118,
    EmitterParameter6 = 119, EmitterParameter7 = 120, EmitterParameter8 = 121,
    EmitterParameter9 = 122,
} }

ids! { pub enum CameraProperty: u8 {
    Follow = 0, AnchorToActor = 1, FovHundredths = 2,
    PositionRate = 3, TargetRate = 4, AxisX = 5, AxisY = 6, AxisZ = 7,
    PositionMinX = 8, PositionMaxX = 9, PositionMinY = 10, PositionMaxY = 11,
    PositionMinZ = 12, PositionMaxZ = 13, TargetMinX = 14, TargetMaxX = 15,
    TargetMinY = 16, TargetMaxY = 17, TargetMinZ = 18, TargetMaxZ = 19,
    AngleX = 20, AngleY = 21, AngleZ = 22, Distance = 23,
} }

ids! {
    /// Each field has eight independently editable camera templates.
    /// ScriptPath starts a path and NextFieldEntry edits the next field's entry
    /// camera. Both leave the current template selected. Other values select
    /// a template by their low byte and return the previous index.
    pub enum CameraSelector: i32 {
    ScriptPath = -2, NextFieldEntry = -1, Template0 = 0, Template1 = 1,
    Template2 = 2, Template3 = 3, Template4 = 4, Template5 = 5,
    Template6 = 6, Template7 = 7,
    }
}

// A track starts paused for any nonzero start value. Only a repeat value
// of exactly 1 enables looping at startup.
ids! { pub enum CameraTrackStart: i32 { Playing = 0, Paused = 1 } }
ids! { pub enum CameraTrackRepeat: u8 { Once = 0, Loop = 1 } }
// SetRatePercent divides the rate by 200, so 100 advances half a frame per tick.
// ReadFrameStep truncates that step to an integer. SetRepeat and ReadRepeat
// use the low byte of the repeat value.
ids! { pub enum CameraTrackCommand: i32 {
    Resume = 0, Pause = 1, Rewind = 2, SeekFrame = 3, SetRatePercent = 4,
    SetRepeat = 5, ReadFrame = 6, ReadDuration = 7, ReadFrameStep = 8,
    ReadRepeat = 9, ReadCompleted = 10, SetTargetActor = 11,
    SetTargetOffsetX = 12, SetTargetOffsetY = 13, SetTargetOffsetZ = 14,
} }

// Destinations of 3000 or higher request world travel. Both encodings use
// the X argument to choose the landmark. Neither selects a particular world.
ids! { pub enum WorldTransferId: u16 { Standard = 3000, Alternate = 3001 } }

ids! { pub enum CameraPathCommand: u8 {
    SetMode = 0, GetMode = 1,
    /// Returns the previous mode in slot 0 and switches between actor and angle tracking.
    ToggleMode = 2,
    MovePosition = 3, ReadPosition = 6,
    ChangeFov = 7, ReadFov = 8, SetActor = 9, ReadActor = 10,
    MoveOffset = 11, ReadOffset = 12, Rotate = 14, ReadAngles = 18,
    /// Takes an actor and XYZ offset. Writes the angles from the camera path
    /// position to that point into result slots 0, 1 and 2. Use Rotate to apply them.
    ReadAnglesToActor = 19,
} }

ids! { pub enum TransitionMode: u8 {
    FadeFromBlack = 0, FadeToBlack = 1, FadeFromWhite = 2,
    FadeToWhite = 3, Dissolve = 4, NextSceneClearShade = 5,
} }

ids! { pub enum HeadingOperation: u8 {
    SetTarget = 0, AddTarget = 1, SetImmediate = 2, AddImmediate = 3,
    SetTurnSpeed = 4,
} }

// Any nonzero value preserves the actor's current heading during movement.
ids! { pub enum MovementFacing: u8 { FollowMovement = 0, KeepHeading = 1 } }

ids! { pub enum AnimationProperty: u8 {
    RatePercent = 0, DurationFrames = 1, SeekFrame = 2, ReadRatePercent = 3,
    ReadFrame = 4, ReadDuration = 5, LoopStartFrame = 6,
} }

ids! { pub enum AnimationSlot: u16 {
    // Values below Idle select the default clip.
    Default = 0,
    Idle = 12, Talk = 24, Walk = 36, Run = 40, TurnRight = 44, TurnLeft = 48,
    TalkFallback = 52, Stagger = 76, EventTalk = 112, EventIdle = 116,
    EventWalk = 120, EventRun = 124,
} }

// Animations start unpaused and looping. Default restores that behavior,
// while Resume unpauses without clearing Once.
ids! { pub enum AnimationFlag: u8 {
    None = 0, Default = 1, Paused = 2, Once = 8,
} }
impl AnimationFlag {
    pub const PLAYBACK_MASK: i32 = Self::Default as i32 | Self::Paused as i32 | Self::Once as i32;
}
ids! { pub enum AnimationControl: u8 { Resume = 0 } }
ids! { pub enum AnimationSource: i32 { CurrentModel = -1, Automatic = 0 } }
// Scenery animation setup accepts layer numbers and actor keys. Edits use
// the main layer unless the layer number is 2 or 3.
ids! { pub enum SceneryLayer: i32 {
    Default = 0, Main = 1, Second = 2, Third = 3, Fourth = 4,
    FourthActor = 999980, MainActor = 999996, SecondActor = 999997, ThirdActor = 999998,
} }
// Each layer has a base track and four additional animation slots.
ids! { pub enum SceneryAnimationChannel: i32 { Base = -1, Slot0 = 0, Slot1 = 1, Slot2 = 2, Slot3 = 3 } }
// Mode 1 and out-of-range modes leave the party unchanged.
ids! { pub enum PartyVitalsMode: i32 {
    Rest = 0,
    RestoreHp100Percent = 2, RestoreHp50Percent = 3, RestoreHp10Percent = 4,
    RestoreHp5Percent = 5, RestoreHp1Percent = 6,
    RestoreTp100Percent = 7, RestoreTp50Percent = 8, RestoreTp10Percent = 9,
    RestoreTp5Percent = 10, RestoreTp1Percent = 11,
    DamageHp100Percent = 12, DamageHp50Percent = 13, DamageHp10Percent = 14,
    DamageHp5Percent = 15, DamageHp1Percent = 16,
    DrainTp100Percent = 17, DrainTp50Percent = 18, DrainTp10Percent = 19,
    DrainTp5Percent = 20, DrainTp1Percent = 21,
    DamageHp20Percent = 22, ReviveIncapacitated = 23,
} }
ids! {
    /// Fixed menu commands. Shops and crafting vendors use resource bindings.
    pub enum MenuCommand: i32 {
        Main = 9995, GradeShop = 9996, ClearSave = 9997,
    }
}
pub const NATIVE_SHOP_COUNT: usize = 52;
pub const NATIVE_CRAFTING_VENDOR_COUNT: usize = 22;
pub const CRAFTING_VENDOR_BASE: i32 = 9999;

ids! { pub enum SessionCommand: i32 {
    EventVoiceover = 2, Rumble = 3, SkitNotifications = 4, Stereo = 5,
    RecordGameClear = 10, GameClearCount = 11, LeaderLocked = 12,
    ReturnToTitle = 13, GameOver = 14, MenuDisabled = 15,
    StartNewGamePlus = 16, Credits = 18, Casino = 19, ReplayMovie = 20,
} }
// Only toggle commands interpret -1 as a query and store other values' low bit.
ids! { pub enum SessionToggle: i32 { Query = -1, Disabled = 0, Enabled = 1 } }
// Negative values query the current title or party selection.
ids! { pub enum TitleSelection: i32 { Query = -1 } }
ids! { pub enum TitleLookup: u8 { Equipped = 0 } }
ids! { pub enum PartySelection: i32 { Query = -1, RestoreFieldLeader = 999999 } }
ids! {
    /// A slot query returns the character in a zero-based formation slot,
    /// or zero for an empty or out-of-range slot. A nonzero high word selects
    /// a slot query and the low word gives the slot number.
    /// A zero high word requests the character's one-based formation position.
    /// Zero returns zero. Other values use the low byte as the character ID
    /// and search all eight slots, including empty ones.
    pub enum FormationSlotSelector: i32 {
    Slot0 = -65536, Slot1 = -65535, Slot2 = -65534, Slot3 = -65533,
    Slot4 = -65532, Slot5 = -65531, Slot6 = -65530, Slot7 = -65529,
    }
}
ids! { pub enum SorcerersRingMode: i32 {
    Query = -1, Disabled = 0, Fire = 1, FireAlternate = 2, Shrink = 3,
    Mana = 4, SylvarantElectricOrb = 5, Radar = 6, Water = 7, Wind = 8,
    LongRangeFire = 9, Sunlight = 10, TetheAllaElectricOrb = 11,
    Bomb = 12, Lightning = 13, Ice = 14, Earthquake = 15, Darkness = 16,
    Sound = 17, AnimalCall = 18, Bubble = 19,
} }
ids! { pub enum RingLightningColor: u8 { Blue = 0, Yellow = 1, Red = 2 } }
ids! { pub enum RingCallColor: u8 { Pink = 0, White = 1, Blue = 2 } }
ids! { pub enum RingBubblePhase: u8 { Release = 0, Float = 1 } }
ids! {
    /// Only positive levels assign a skill. Both special level values below
    /// ignore the supplied skill.
    pub enum ExGemUpdate: i32 {
        /// Read the gem level and skill into result registers 0 and 1.
        Query = -1,
        /// Remove both the gem and its skill.
        Clear = 0,
    }
}
ids! { pub enum MusicControl: i32 { Stop = -1, Suspend = -2, Resume = -3 } }
// StopSlot stops and clears a bound sound. It has no effect on unbound sounds.
ids! { pub enum SoundControl: i32 { StopSlot = -1 } }
// Disable silences the actor's ambient sound without stopping a sound slot.
ids! { pub enum AmbientSoundControl: i32 { Disable = -1 } }
// FieldDefault uses the current field sound level for playback and slot
// volume changes. Stopping a slot ignores the volume argument.
ids! { pub enum SoundVolume: u8 { FieldDefault = 255 } }
// An unbound sound plays without occupying a slot.
ids! { pub enum SoundBinding: u8 { Unbound = 255 } }
// Spatial sounds use the field sound level when the volume byte is 255.
ids! { pub enum SpatialSoundVolume: u8 { Default = 255 } }
// Volume and pan adjust the current sound in a slot. Unknown operations do nothing.
ids! { pub enum SoundSlotOperation: u8 { Volume = 100, Pan = 101, Stop = 102 } }

ids! { pub enum DialogueFlag: u16 {
    // TimedClose sets a 300-tick timer. At message end, persistence,
    // automatic paging and choices take priority over the timer.
    None = 0, TimedClose = 1, Persistent = 2, Frameless = 4, Red = 8, Green = 16,
    AutoPages = 32, AutoSide = 64, Above = 128, Below = 256,
    // Green and red take priority over yellow. The window theme still
    // shades the selected frame color.
    Yellow = 512, Pointer = 1024, NonModal = 2048, Instant = 4096,
} }
ids! { pub enum DialogueAnchor: i32 {
    GridBottomRight = -18, GridBottomCenter = -17, GridBottomLeft = -16,
    GridMiddleRight = -15, GridCenter = -14, GridMiddleLeft = -13,
    GridTopRight = -12, GridTopCenter = -11, GridTopLeft = -10,
    ScreenGrid = -2, Actor = -1,
} }
// Message expansion evaluates the expression following the control marker
// before formatting the result. The purpose of Control7 remains unknown.
ids! { pub enum MessageControl: u8 {
    CharacterName = 1, Delay = 2, Color = 3, ItemName = 4, Number = 5,
    Evaluate = 6, Control7 = 7, NumberInput = 8, Voice = 9,
    TitleName = 17, TechniqueName = 18, InputGlyph = 19,
} }

ids! {
    /// Dialogue has three windows. Waits for slots 3 and above use Main.
    /// Only slots 0 through 2 can be configured.
    pub enum DialogueSlot: u8 {
        Main = 0, Secondary = 1, Auxiliary = 2,
        /// The Hot Spring scene waits for the main window to finish displaying text.
        MainFallback8 = 8,
        /// The Iselia Human Ranch scene waits for the main window to close.
        MainFallback20 = 20,
    }
}
// ScreenGrid is a three-by-three grid, numbered from top left to bottom right.
ids! { pub enum DialogueGrid: u8 {
    TopLeft = 0, TopCenter = 1, TopRight = 2,
    MiddleLeft = 3, Center = 4, MiddleRight = 5,
    BottomLeft = 6, BottomCenter = 7, BottomRight = 8,
    /// Meltokio uses the fallback position (320, 240). The center grid
    /// position is slightly to the left at (318, 240).
    DefaultCenter200 = 200,
} }
ids! { pub enum DialogueFlagOperation: u8 { Persistent = 0, AutoPages = 1 } }
ids! { pub enum DialogueStatus: u8 {
    Closed = 0, Waiting = 1, Opening = 2, Revealing = 3, PageReady = 4,
    Finished = 5, Closing = 6,
} }

// NoDecision13 and NoDecision90 leave the current selection unchanged.
// A forced actor state still takes priority.
ids! { pub enum ActorBehavior: u8 {
    Stationary = 0, Wander = 1, WanderNearHome = 2, FollowPath = 3,
    WatchPlayer = 4, ApproachPlayer = 5, Player = 10, RandomPath = 11,
    ChasePlayer = 12, NoDecision13 = 13, NoDecision90 = 90, AnchoredToPlayer = 127,
} }
ids! { pub enum EmoteId: u8 {
    Ellipsis = 0, Distress = 1, ColorBurst = 2, Steam = 3, Blush = 4,
    Exclamation = 5, Question = 6, Music = 7, Heart = 8, Hidden = 9,
    Sweat = 10, SweatDrops = 11, Sleep = 12, Hearts = 13, Surprise = 14, Anger = 15,
} }

ids! { pub enum GeometryQuery: u8 { Bearing = 0, DistanceXY = 1, HeightDifference = 2, DistanceXYZ = 3 } }
ids! {
    /// Each event has six result registers. Coordinates use slots 0, 1 and 2
    /// for X, Y and Z. EX Gem queries use slots 0 and 1 for level and skill.
    /// Ring commands use those slots for the previous mode and variant.
    pub enum ResultRegister: u8 {
        Slot0 = 0, Slot1 = 1, Slot2 = 2, Slot3 = 3, Slot4 = 4, Slot5 = 5,
    }
}
ids! { pub enum EventKind: u8 { ActorInteraction = 0, Region = 1, Spawned = 2 } }
// Trigger queries distinguish touch, automatic and confirmed activation.
ids! { pub enum TriggerKind: i16 { Touch = 1, Automatic = 2, Confirmed = 3 } }
ids! { pub enum EventControl: u8 { Resume = 0, Pause = 1, ReleaseControlGate = 50, HoldControlGate = 51 } }
ids! { pub enum ActorSelector: i32 {
    FourthScenery = 999980, MainScenery = 999996, SecondScenery = 999997,
    ThirdScenery = 999998, Controlled = 999999,
} }
// Location captions use a dedicated overlay, independent of the displayed image.
ids! { pub enum OverlayActorId: i32 { LocationCaption = 999989 } }
// Controller slots are independent of each model's bone indices.
ids! { pub enum BoneControllerSlot: i32 { Slot0 = 0, Slot1 = 1, Slot2 = 2, Slot3 = 3, Slot4 = 4, Slot5 = 5, Slot6 = 6, Slot7 = 7 } }
ids! { pub enum BodyPartId: u8 {
    Neck = 0, Head = 1, Spine1 = 2, Spine2 = 3, Spine3 = 4,
    LeftArm1 = 5, LeftArm2 = 6, RightArm1 = 7, RightArm2 = 8,
    LeftLeg1 = 9, LeftLeg2 = 10, LeftLeg3 = 11, LeftLeg4 = 12,
    RightLeg1 = 13, RightLeg2 = 14, RightLeg3 = 15, RightLeg4 = 16,
} }

ids! { pub enum EffectProperty: u16 {
    PositionX = 120, PositionY = 121, PositionZ = 122, Width = 123, Height = 124,
    Red = 125, Green = 126, Blue = 127, Alpha = 128, VelocityXPercent = 129,
    VelocityYPercent = 130, VelocityZPercent = 131, SpinX = 132, SpinY = 133,
    SpinZ = 134, Growth = 135, Speed = 136, NormalizeVelocity = 137,
    VelocityX = 138, VelocityY = 139, VelocityZ = 140, RotationX = 141,
    RotationY = 142, RotationZ = 143, Orientation = 144, Blend = 145,
    Fade = 146, Anchor = 147, Fog = 148, RotationOrder = 149,
} }
ids! { pub enum ModelParticleProperty: u16 {
    PositionX = 420, PositionY = 421, PositionZ = 422, VelocityXPercent = 423,
    VelocityYPercent = 424, VelocityZPercent = 425, RotationX = 426,
    RotationY = 427, RotationZ = 428, SpinX = 429, SpinY = 430, SpinZ = 431,
    ScaleX = 432, ScaleY = 433, ScaleZ = 434, GrowthX = 435, GrowthY = 436,
    GrowthZ = 437, Red = 438, Green = 439, Blue = 440, Alpha = 441,
    Speed = 442, Motion = 443, VelocityX = 444, VelocityY = 445,
    VelocityZ = 446, Blend = 447, GravityAndFade = 448, Shading = 449, Lifetime = 450,
} }

// Billboard particle types used by both particles and effect objects.
ids! { pub enum ParticleRecipe: u16 {
    Glow = 0, Smoke = 1, RedGlow = 2, StationGlow = 4,
    CameraDisc = 5, WorldGlow = 6, Star = 7, SpinningStar = 8,
    AirRefraction = 9, Orb = 10, Flame = 11, TrailGlow = 12,
    Burst = 13, ElectricArc = 14, Swirl = 18, SparkleCluster = 21,
    StationHalo = 22, Streak = 23, FallingLeaf = 25, RisingLeaf = 26,
    CameraRipple = 27, WorldRipple = 28,
    TextureSlot0 = 32, TextureSlot7 = 39, CameraRing = 40, Ring = 41,
    ElectricSpark = 42, FallingSpark = 43, ImpactFlare = 49,
    SealSpark = 69, SquareGlow = 70, LightningBolt = 74, FlamePlume = 80,
} }

// The emitter recipe controls how an actor produces particles.
ids! { pub enum EmitterRecipe: u16 {
    Fire = 0, FireWithSmoke = 1, Awakening = 4, Splash = 9,
    VioletProjectile = 10, Gathering = 11, Glow = 12, Scatter = 13,
    Portal = 14, RisingOrbs = 15, Crown = 16, Rain = 17, Mote = 18,
    Charge = 19, ConvergingShafts = 20, Spiral = 21, Quake = 22,
    Column = 23, Smoke = 24, Flame = 25, Shafts = 26, Convergence = 27,
    Aura = 28, Burst = 29, DriftingOrbs = 30, Contract = 31,
    Ray = 32, TwinTrail = 33, Bloom = 34, TargetedStars = 36,
    PaletteProjectile = 37, Inward = 38, Lightning = 39,
    WhiteProjectile = 40, RisingSmoke = 41, TwinGlow = 42,
    Explosion = 43, FilledStars = 44, RadialSpray = 45,
    TravelWithAfterimages = 46, Travel = 47, Rising = 48, Seal = 49,
    ModelTrail = 50, Fireball = 51, SparkFlash = 52, Flash = 53,
    Stars = 54, AttachedTrail = 55, LinearTrail = 56, PlanarLights = 57,
    ChargedTrail = 58, Cloud = 59, Cardinal = 60,
    ColorChangingProjectile = 61, Embers = 62, ExpandingColumn = 63,
    RisingCircle = 64, Orbiting = 65, ColorChangingProjectileWithImpact = 66,
    ChargedRay = 67, ExpandingOrbit = 68, Cylinder = 70, Sheet = 71,
    BurstSheet = 72, DestinationOrbs = 73, SoftBurst = 74, FilledSplash = 75,
} }

// Changing a persistent battle rule returns its old value. Attack, defense
// and intelligence adjustments are signed percentages.
ids! { pub enum BattleRule: u8 {
    Modifiers = 0, DisabledCommands = 1, Coliseum = 2,
    AttackPercent = 3, DefensePercent = 4, IntelligencePercent = 5,
} }

// Capturing or clearing the eight-slot formation snapshot leaves the
// current party order unchanged.
ids! { pub enum PartySnapshotOperation: u8 { Capture = 0, Clear = 1 } }

// The eight rendering settings have field-specific meanings.
ids! { pub enum RenderingCommand: u8 {
    Setting0 = 0, Setting1 = 1, Setting2 = 2, Setting3 = 3,
    Setting4 = 4, Setting5 = 5, Setting6 = 6, Setting7 = 7,
    Enabled = 128, Reinitialize = 129,
} }
ids! { pub enum RenderingToggle: u8 { Disabled = 0, Enabled = 1 } }
// The two screen copies have independent depths measured in hundredths.
// Reading or resetting a depth still evaluates the second argument.
ids! { pub enum ScreenCopyCommand: u8 {
    SetPass0Depth = 0, SetPass1Depth = 1, ReadPass0Depth = 2,
    ReadPass1Depth = 3, ResetPass0Depth = 4, ResetPass1Depth = 5,
} }

// Voice preloading uses the secondary slot for any nonzero selector.
ids! { pub enum VoiceBankSlot: u8 { Primary = 0, Secondary = 1 } }

// These values control dialogue playback only. Voice preloading takes a bank slot.
ids! { pub enum VoiceControl: i32 { None = 0, Stop = -1 } }
