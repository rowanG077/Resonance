//! Field-specific names for shared session bits. Each alias refers to the same bit
//! across scenes.
//! `FieldNNNNFlag` is also the opt-in naming convention for cooked definitions.

/// Enumerate each field's aliases in script publication order.
pub trait SceneFlagVisitor {
    fn visit<T: crate::KnownId>(&mut self);
}

// Rooms that implement exactly the same protocol can share a declaration.
// Each room still has a distinct Rust and script type. The declaration itself
// drives script publication, so adding a room requires no parallel registry.
macro_rules! scene_flags {
    ($visit:ident; $( [ $($(#[$attr:meta])* $name:ident),+ $(,)? ] $members:tt )+) => {
        $($(ids! { $(#[$attr])* pub enum $name: u16 $members })+)+

        pub fn $visit(visitor: &mut impl SceneFlagVisitor) {
            $($(visitor.visit::<$name>();)+)+
        }
    };
}

scene_flags! { visit_scene_flags;
[WorldFlag] {
    /// Landmark 45, Triet Desert.
    TrietDesertStoneMarkerSelected = 151,
    /// Landmark 46, Ossa Mountains and Izoold.
    OssaIzooldStoneMarkerSelected = 152,
    /// Landmark 47, Thoda and eastern Palmacosta.
    ThodaPalmacostaEastStoneMarkerSelected = 153,
    /// Landmark 48, Hakonesia Peak and northeastern Palmacosta.
    HakonesiaPalmacostaNortheastStoneMarkerSelected = 154,
    /// Landmark 49, Luin and Asgard.
    LuinAsgardStoneMarkerSelected = 155,
    /// Landmark 50, Katz Island.
    KatzIslandStoneMarkerSelected = 156,
    /// Landmark 51, Hima and western Luin.
    HimaLuinWestStoneMarkerSelected = 157,
    /// Landmark 52 return only. The stone has no unlock branch for this bit.
    Landmark52ReturnSelected = 158,
    /// Landmark 62 return only. The stone has no unlock branch for this bit.
    ExSkillTutorialReturnSelected = 159,
    /// Each exploration event marks its slot just before entering Nova's caravan in
    /// room 247. Both exits always return to landmark 54. The marks identify the point
    /// of entry and imply nothing about rewards or event completion.
    /// World event 306: TetheallaExploration00Item.
    Exploration00Caravan0247TransferMarked = 160,
    /// World event 64: SylvarantExploration01Item1.
    Exploration01Caravan0247TransferMarked = 161,
    /// World event 308: TetheallaExploration02Item.
    Exploration02Caravan0247TransferMarked = 162,
    /// World event 309: TetheallaExploration03Item.
    Exploration03Caravan0247TransferMarked = 163,
    /// World event 68: SylvarantExploration05Item2.
    Exploration05Caravan0247TransferMarked = 165,
    /// World events 70 and 313: exploration slot 07 in the two worlds.
    Exploration07Caravan0247TransferMarked = 167,
    /// World event 74: SylvarantExploration11Item4.
    Exploration11Caravan0247TransferMarked = 171,
    /// World event 75: SylvarantExploration12Item5.
    Exploration12Caravan0247TransferMarked = 172,
    /// World event 76: SylvarantExploration13Item6.
    Exploration13Caravan0247TransferMarked = 173,
    /// World event 78: SylvarantExploration15Item7.
    Exploration15Caravan0247TransferMarked = 175,
    /// World event 323: TetheallaExploration17Item.
    Exploration17Caravan0247TransferMarked = 177,
    /// World event 81: SylvarantExploration18Item8.
    Exploration18Caravan0247TransferMarked = 178,
    /// World event 83: SylvarantExploration20Item9.
    Exploration20Caravan0247TransferMarked = 180,
    /// World event 328: TetheallaExploration22Item.
    Exploration22Caravan0247TransferMarked = 182,
    /// World events 88 and 331: exploration slot 25 in the two worlds.
    Exploration25Caravan0247TransferMarked = 185,
    /// World event 333: TetheallaExploration27Item.
    Exploration27Caravan0247TransferMarked = 187,
    /// World event 91: SylvarantExploration28Item11.
    Exploration28Caravan0247TransferMarked = 188,
    /// World event 335: TetheallaExploration29Item.
    Exploration29Caravan0247TransferMarked = 189,
    /// World events 94 (Sylvarant Sand Worm) and 337 (Tethealla item) both mark slot 31
    /// before entering room 247. The mark alone establishes neither victory nor item
    /// receipt.
    Exploration31Caravan0247TransferMarked = 191,
    /// World event 53 sets this before entering Nova's caravan in room 243.
    /// Both exits use it to return to landmark 53.
    NovasCaravan53ReturnSelected = 192,
    /// World event 54 marks the Triet caravan stop before entering room 247. Both exits
    /// always return to landmark 54 regardless of this bit.
    TrietCaravan0247TransferMarked = 193,
    /// World event 55 selects the Hima stop before entering Nova's caravan
    /// in room 239. Both exits use it to return to landmark 55.
    HimaCaravanReturnSelected = 194,
    /// World event 57 selects the Lake Umacy stop before entering Nova's
    /// caravan in room 239. Both exits use it to return to landmark 57.
    LakeUmacyCaravanReturnSelected = 196,
    /// World event 58 selects the Asgard stop before entering Nova's caravan
    /// in room 239. Both exits use it to return to landmark 58.
    AsgardCaravanReturnSelected = 197,
    /// World region event 3 sets bit 1749 immediately before changing to Triet 485. That
    /// entry consumes it for the optional early Raine title scene and clears it. This
    /// overworld alias does not imply a Derris route or title completion.
    TrietEntranceArrivalPending = 1749,
}

[Field0006Flag] {
    /// Genis asks about returning only while this bit is clear. Taking the boat,
    /// staying longer and reading sign 202 for Thoda Geyser all set it. Once set, the
    /// return trigger offers the regular trip to dock 82 without the question.
    ReturnTripQuestionSuppressed = 170,
}

[Field0007Flag] {
    /// The passage from Thoda room 7 to room 9 sets this; the corresponding return
    /// passage clears it. Room 9 entry uses it to play sound 386 on channel 60. Entry
    /// does not consume the bit, so this describes an enabled passage sound rather than
    /// a one-shot arrival or camera flag.
    UpperPassageSoundEnabled = 160,
}

[Field0008Flag] {
    /// Tipping and righting the upper jug in room 9 toggles bit 152. When clear, room 8
    /// restores the scenery at Z offset 250. When set, the locked block flag (154)
    /// determines the scenery and collision layout. Water Seal progress is separate.
    UpperWaterJugTipped = 152,
    /// Room 9 sets this when block 6000 reaches the right socket's X coordinate. If the
    /// upper jug is tipped (152), room 8 restores Z offset 200 when this bit is set or
    /// Z offset 0 with collision actors 200 and 201 when clear.
    Block6000LockedAtRightSocket = 154,
    /// The passage from Thoda room 8 to room 9 sets this; the corresponding return
    /// passage clears it. Room 9 entry uses it to play sound 386 on channel 80. Entry
    /// does not consume the bit, so this describes an enabled passage sound rather than
    /// a one-shot arrival or camera flag.
    LowerPassageSoundEnabled = 161,
}

[Field0009Flag] {
    /// Inspection explicitly says torch lit/unlit. Ring contact with target 102 outside
    /// Water mode creates flame emitter 300 and records this; Water contact removes the
    /// flame and clears it. If the upper water jug was tipped, extinguishing either
    /// torch also reverses that jug and clears 152.
    Torch102Lit = 150,
    /// Inspection explicitly says torch lit/unlit. Ring contact with target 103 outside
    /// Water mode creates flame emitter 301 and records this; Water contact removes the
    /// flame and clears it. If the upper water jug was tipped, extinguishing either
    /// torch also reverses that jug and clears 152.
    Torch103Lit = 151,
    /// With both torch flags set, Water-mode contact with upper target 100 animates jug
    /// actor 6002 and sets this. Inspection says the water weight causes it to lean. The
    /// lower jug requires this bit. Extinguishing either torch reverses actor 6002 and
    /// clears it; do not treat it as permanent completion.
    UpperWaterJugTipped = 152,
    /// Water-mode contact with lower target 101 requires the upper jug tipped, animates
    /// jug actor 6003 and sets this before raising three scenery nodes by 600.
    /// Inspection confirms the water-weight leaning state. The distinct Water Seal
    /// guardian flag also restores an accessible layout independently.
    LowerWaterJugTipped = 153,
    /// Monitor 4000 checks only movable actor 6000's X coordinate for 525, then sets
    /// this, replaces it with fixed collision actor 6001 at (525,-1925,-605) and stops
    /// monitoring. Entry restores the fixed actor and adjusts the upper-jug mechanism
    /// layout.
    Block6000LockedAtRightSocket = 154,
    /// Lighting the second of the two torches while this bit is clear makes the
    /// controlled actor react and turn toward upper jug target 100, then sets it. Either
    /// lighting order shares the same marker. It gates that reaction, not the lower jug
    /// or Water Seal completion.
    BothTorchesReactionSeen = 155,
    /// The passage from Thoda room 7 to room 9 sets this; the corresponding return
    /// passage clears it. Room 9 entry uses it to play sound 386 on channel 60. Entry
    /// does not consume the bit, so this describes an enabled passage sound rather than
    /// a one-shot arrival or camera flag.
    UpperPassageSoundEnabled = 160,
    /// The passage from Thoda room 8 to room 9 sets this; the corresponding return
    /// passage clears it. Room 9 entry uses it to play sound 386 on channel 80. Entry
    /// does not consume the bit, so this describes an enabled passage sound rather than
    /// a one-shot arrival or camera flag.
    LowerPassageSoundEnabled = 161,
}

[Field0011Flag] {
    /// Altamira 11's ELB elevator clears this for its upper landing and sets it while
    /// lowering the scenery node by 270 and moving collision actor 300 down. Entry
    /// restores the lower offset when set. Leaving for room 24 also selects the lower
    /// landing. This bit tracks the landing independently of lift availability.
    ElevatorLowerLandingSelected = 150,
}

[Field0013Flag] {
    /// Altamira 13's ELB elevator sets this when raising the platform and clears it
    /// when lowering. The debug UP/DOWN menu does the same. Entry restores Z offset 15
    /// when set or -299 + 15 when clear, while the raising sequence targets offset 2.
    /// Actor 300 and the controlled character have independent positions.
    ElevatorUpperLandingSelected = 152,
}

[Field0014Flag] {
    /// These switches enable each companion's beach actor before outing completion; they
    /// do not independently prove costume/title ownership.
    ColetteBeachActorEnabled = 1700,
    GenisBeachActorEnabled = 1701,
    RaineBeachActorEnabled = 1702,
    SheenaBeachActorEnabled = 1703,
    ZelosBeachActorEnabled = 1704,
    PreseaBeachActorEnabled = 1705,
    RegalBeachActorEnabled = 1706,
    KratosBeachActorEnabled = 1707,
    /// Each first conversation increments one shared counter; its third distinct
    /// companion conversation completes the outing. Repeat dialogue still runs.
    ColetteBeachConversationSeen = 1710,
    GenisBeachConversationSeen = 1711,
    RaineBeachConversationSeen = 1712,
    SheenaBeachConversationSeen = 1713,
    ZelosBeachConversationSeen = 1714,
    PreseaBeachConversationSeen = 1715,
    RegalBeachConversationSeen = 1716,
    KratosBeachConversationSeen = 1717,
}

[Field0015Flag] {
    /// The elemental-railway choice explicitly offers Altamira Entrance. Choosing Yes
    /// attaches the controlled actor and attendant to railway actor 300, sets this mark
    /// before its departure animation, and finally changes to room 11 at
    /// (-1968,3009,-60). The mark records departure only.
    RailwayToEntranceDepartureMarked = 151,
}

[Field0016Flag] {
    ColetteBeachParticipantSelected = 1700,
    GenisBeachParticipantSelected = 1701,
    RaineBeachParticipantSelected = 1702,
    SheenaBeachParticipantSelected = 1703,
    ZelosBeachParticipantSelected = 1704,
    PreseaBeachParticipantSelected = 1705,
    RegalBeachParticipantSelected = 1706,
    /// Kratos has dialogue but receives no swimwear title.
    KratosBeachParticipantSelected = 1707,
}

[Field0033Flag] {
    /// Asgard 33/34 set this before their connecting stair transfer; the destination's
    /// entry walk clears it after positioning the controlled actor.
    StairTransferPending = 150,
}

[Field0034Flag] {
    StairTransferPending = 150,
}

[Field0068Flag] {
    /// Palmacosta 68/71 share the corresponding stair-transfer/entry-walk latch.
    StairTransferPending = 150,
}

[Field0071Flag] {
    StairTransferPending = 150,
}

[Field0075Flag] {
    /// Room 75 selects this layout before entering crossing 77. Entry restores this
    /// side's planks and scenery, sets its progress counter to 4 and resets the
    /// opposite counter to 0. Both exits clear the two selectors when leaving the
    /// crossing and retain them when moving within it. Bridge0076Entered tracks
    /// permanent progress separately. Room 78 also selects this side when entering at Y
    /// 0. Jumping from room 75 to room 76 also clears both bits.
    Bridge0075SideLayoutSelected = 150,
    /// Room 76 selects this layout before entering crossing 77. Entry restores this
    /// side's planks and scenery, sets its progress counter to 4 and resets the
    /// opposite counter to 0. Both exits clear the two selectors when leaving the
    /// crossing and retain them when moving within it. Bridge0076Entered tracks
    /// permanent progress separately. Jumping from room 75 to room 76 also clears both
    /// bits.
    Bridge0076SideLayoutSelected = 151,
    /// Kate's bridge rescue sets the separate KateRescuedAtBridge story flag, then
    /// selects the left upstairs room before entering Meltokio 400. Bit 181 controls
    /// the scenery, return door and later Kate/Zelos conversation. Returning to
    /// Meltokio 399 at (-287,396,425) clears it.
    UpstairsLeftRoomSelected = 181,
}

[Field0076Flag] {
    /// Room 76 selects this layout before entering crossing 77. Entry restores this
    /// side's planks and scenery, sets its progress counter to 4 and resets the
    /// opposite counter to 0. Both exits clear the two selectors when leaving the
    /// crossing and retain them when moving within it. Bridge0076Entered tracks
    /// permanent progress separately.
    Bridge0076SideLayoutSelected = 151,
}

[Field0077Flag] {
    /// Room 75 selects this layout before entering crossing 77. Entry restores this
    /// side's planks and scenery, sets its progress counter to 4 and resets the
    /// opposite counter to 0. Both exits clear the two selectors when leaving the
    /// crossing and retain them when moving within it. Bridge0076Entered tracks
    /// permanent progress separately. Room 78 also selects this side when entering at Y
    /// 0.
    Bridge0075SideLayoutSelected = 150,
    /// Room 76 selects this layout before entering crossing 77. Entry restores this
    /// side's planks and scenery, sets its progress counter to 4 and resets the
    /// opposite counter to 0. Both exits clear the two selectors when leaving the
    /// crossing and retain them when moving within it. Bridge0076Entered tracks
    /// permanent progress separately.
    Bridge0076SideLayoutSelected = 151,
}

[Field0078Flag] {
    /// Room 75 selects this layout before entering crossing 77. Entry restores this
    /// side's planks and scenery, sets its progress counter to 4 and resets the
    /// opposite counter to 0. Both exits clear the two selectors when leaving the
    /// crossing and retain them when moving within it. Bridge0076Entered tracks
    /// permanent progress separately. Room 78 also selects this side when entering at Y
    /// 0.
    Bridge0075SideLayoutSelected = 150,
}

[Field0081Flag] {
    /// Selector for HouseOfSalvation0081 in the shared exterior/interior/caravan group;
    /// entering another exterior clears it.
    ExteriorHouseOfSalvation0081Selected = 192,
    /// Selector for ThodaDock0082 in the shared exterior/interior/caravan group;
    /// entering another exterior clears it.
    ExteriorThodaDock0082Selected = 193,
    /// Selector for HouseOfSalvation0083 in the shared exterior/interior/caravan group;
    /// entering another exterior clears it.
    ExteriorHouseOfSalvation0083Selected = 194,
    /// Selector for HouseOfSalvation0084 in the shared exterior/interior/caravan group;
    /// entering another exterior clears it.
    ExteriorHouseOfSalvation0084Selected = 195,
    /// Selector for HotSpring0089 in the shared exterior/interior/caravan group;
    /// entering another exterior clears it.
    ExteriorHotSpring0089Selected = 196,
    /// Selector for HouseOfGuidance0091 in the shared exterior/interior/caravan group;
    /// entering another exterior clears it.
    ExteriorHouseOfGuidance0091Selected = 197,
    /// Selector for SeAbbey0092 in the shared exterior/interior/caravan group; entering
    /// another exterior clears it.
    ExteriorSeAbbey0092Selected = 198,
    /// Selector for HouseOfGuidance0093 in the shared exterior/interior/caravan group;
    /// entering another exterior clears it.
    ExteriorHouseOfGuidance0093Selected = 199,
}

[Field0082Flag] {
    /// Accepting the boat trip at dock 97 sets this before entering dock 82. The early
    /// trip requires and deducts 200 Gald. The trip is free once the Chosen is
    /// recognized. Dock 82 clears this on departure before cinematic 514 to Thoda
    /// Geyser room 6. The fare, recognition and return flags are separate.
    SightseeingBoatDeparturePending = 156,
    /// Selector for HouseOfSalvation0081 in the shared exterior/interior/caravan group;
    /// entering another exterior clears it.
    ExteriorHouseOfSalvation0081Selected = 192,
    /// Selector for ThodaDock0082 in the shared exterior/interior/caravan group;
    /// entering another exterior clears it.
    ExteriorThodaDock0082Selected = 193,
    /// Selector for HouseOfSalvation0083 in the shared exterior/interior/caravan group;
    /// entering another exterior clears it.
    ExteriorHouseOfSalvation0083Selected = 194,
    /// Selector for HouseOfSalvation0084 in the shared exterior/interior/caravan group;
    /// entering another exterior clears it.
    ExteriorHouseOfSalvation0084Selected = 195,
    /// Selector for HotSpring0089 in the shared exterior/interior/caravan group;
    /// entering another exterior clears it.
    ExteriorHotSpring0089Selected = 196,
    /// Selector for HouseOfGuidance0091 in the shared exterior/interior/caravan group;
    /// entering another exterior clears it.
    ExteriorHouseOfGuidance0091Selected = 197,
    /// Selector for SeAbbey0092 in the shared exterior/interior/caravan group; entering
    /// another exterior clears it.
    ExteriorSeAbbey0092Selected = 198,
    /// Selector for HouseOfGuidance0093 in the shared exterior/interior/caravan group;
    /// entering another exterior clears it.
    ExteriorHouseOfGuidance0093Selected = 199,
}

[
    Field0083Flag,
    Field0084Flag,
    Field0089Flag,
    Field0091Flag,
    Field0092Flag,
    Field0093Flag,
] {
    /// Selector for HouseOfSalvation0081 in the shared exterior/interior/caravan group;
    /// entering another exterior clears it.
    ExteriorHouseOfSalvation0081Selected = 192,
    /// Selector for ThodaDock0082 in the shared exterior/interior/caravan group;
    /// entering another exterior clears it.
    ExteriorThodaDock0082Selected = 193,
    /// Selector for HouseOfSalvation0083 in the shared exterior/interior/caravan group;
    /// entering another exterior clears it.
    ExteriorHouseOfSalvation0083Selected = 194,
    /// Selector for HouseOfSalvation0084 in the shared exterior/interior/caravan group;
    /// entering another exterior clears it.
    ExteriorHouseOfSalvation0084Selected = 195,
    /// Selector for HotSpring0089 in the shared exterior/interior/caravan group;
    /// entering another exterior clears it.
    ExteriorHotSpring0089Selected = 196,
    /// Selector for HouseOfGuidance0091 in the shared exterior/interior/caravan group;
    /// entering another exterior clears it.
    ExteriorHouseOfGuidance0091Selected = 197,
    /// Selector for SeAbbey0092 in the shared exterior/interior/caravan group; entering
    /// another exterior clears it.
    ExteriorSeAbbey0092Selected = 198,
    /// Selector for HouseOfGuidance0093 in the shared exterior/interior/caravan group;
    /// entering another exterior clears it.
    ExteriorHouseOfGuidance0093Selected = 199,
}

[Field0095Flag, Field0096Flag] {
    /// Selector for HouseOfSalvation0081 in the shared exterior/interior/caravan group;
    /// entering another exterior clears it.
    ExteriorHouseOfSalvation0081Selected = 192,
    /// Selector for HouseOfSalvation0083 in the shared exterior/interior/caravan group;
    /// entering another exterior clears it.
    ExteriorHouseOfSalvation0083Selected = 194,
    /// Selector for HouseOfSalvation0084 in the shared exterior/interior/caravan group;
    /// entering another exterior clears it.
    ExteriorHouseOfSalvation0084Selected = 195,
}

[Field0097Flag] {
    /// Accepting the boat trip at dock 97 sets this before entering dock 82. The early
    /// trip requires and deducts 200 Gald. The trip is free once the Chosen is
    /// recognized. Dock 82 clears this on departure before cinematic 514 to Thoda
    /// Geyser room 6. The fare, recognition and return flags are separate.
    SightseeingBoatDeparturePending = 156,
}

[Field0111Flag, Field0112Flag] {
    /// Guidance 111 and 112 set bit 150 before using the connecting passage. On
    /// arrival, temporary actor 3000 takes control during the entrance walk. The walk
    /// clears this bit, restores the entrance trigger and returns control. Bits 196,
    /// 197 and 199 select exterior variants separately.
    EntranceWalkPending = 150,
    /// Selector for HotSpring0089 in the shared exterior/interior/caravan group;
    /// entering another exterior clears it.
    ExteriorHotSpring0089Selected = 196,
    /// Selector for HouseOfGuidance0091 in the shared exterior/interior/caravan group;
    /// entering another exterior clears it.
    ExteriorHouseOfGuidance0091Selected = 197,
    /// Selector for HouseOfGuidance0093 in the shared exterior/interior/caravan group;
    /// entering another exterior clears it.
    ExteriorHouseOfGuidance0093Selected = 199,
}

[Field0115Flag] {
    /// Moving between Abbey 115 and 116 sets this. The entrance walk clears it,
    /// restores the entrance touch trigger and returns control from temporary actor
    /// 3000.
    EntranceWalkPending = 150,
}

[Field0116Flag] {
    EntranceWalkPending = 150,
}

[Field0117Flag] {
    /// Abbey 117/118 use the same entrance-walk protocol in separate resources.
    EntranceWalkPending = 150,
}

[Field0118Flag] {
    EntranceWalkPending = 150,
}

[Field0125Flag] {
    /// Field 125 sets this before entering 126. Field 126 selects Lloyd as leader and
    /// clears it. Saving and removing the party happen separately.
    LloydLeaderSelectionPending = 150,
}

[Field0126Flag] {
    LloydLeaderSelectionPending = 150,
    Light2101Extinguished = 151,
    Light2102Extinguished = 152,
    Light2103Extinguished = 153,
    Light2104Extinguished = 154,
    Light2105Extinguished = 155,
    /// Monitor 4000 tracks this pair. The introductory push also sets this before
    /// demonstrating the first pair.
    LinkedBlocks3101And3102Movable = 156,
    /// Monitor 4001.
    LinkedBlocks3103And3104Movable = 157,
    /// Monitor 4002.
    LinkedBlocks3105And3106Movable = 158,
    /// Monitor 4003. Activating block 3107 sets this bit twice.
    LinkedBlocks3107And3108Movable = 159,
    /// Bits 160/161 restore 3101 at Y -45 + displacement and 3102 at Y -1715 -
    /// displacement. The monitor records all four offsets.
    LinkedBlocks3101And3102OffsetBit150 = 160,
    LinkedBlocks3101And3102OffsetBit300 = 161,
    /// Bits 162/163 restore 3103 at X -1125 - displacement and 3104 at X 2150 -
    /// displacement. The position is saved only when the controlled actor is at Y -925.
    LinkedBlocks3103And3104OffsetBit150 = 162,
    LinkedBlocks3103And3104OffsetBit300 = 163,
    /// For bits 164/165, movement checks the controlled actor at X -1520 while actor
    /// 3105 restores at X -2000. The final Y check uses -1715, but restoration gives
    /// -1245 - 450 = -1695. The other side checks actor 3106 at X -875.
    LinkedBlocks3105And3106OffsetBit150 = 164,
    LinkedBlocks3105And3106OffsetBit300 = 165,
    /// For bits 166/167, movement checks the controlled actor at X -1670 while actor
    /// 3107 restores at X -1610. Movement records only 0, 150 and 300. Both bits set
    /// still restore a displacement of 450.
    LinkedBlocks3107And3108OffsetBit150 = 166,
    LinkedBlocks3107And3108OffsetBit300 = 167,
    /// Region 5003 removes its own trigger and sets this before the controlled character
    /// points out the Shadow fragment and suggests moving the rock with red eyes
    /// forward. Entry requires it clear before recreating the trigger, along with the
    /// separate progression and fully-shifted-once conditions. It records the hint
    /// starting, not the block being moved or a Shadow gathered.
    RedEyedRockHintStarted = 179,
}

[Field0128Flag] {
    /// Entry in Derris 128 sets this route selector; confirming the teleport back to
    /// Salvation 152 clears it. Bit 1749 selects the 0530 corridor connections: set
    /// means the north portal leads to Salvation 502 and south to Derris 129; clear
    /// means north to Derris 130 and south to Salvation 502. These are alternate routes,
    /// not disabled portals.
    DerrisKharlan0530RouteVia0129Selected = 1749,
}

[Field0129Flag] {
    /// Entry in Derris 129 sets this route selector. Bit 1749 selects the 0530 corridor
    /// connections: set means the north portal leads to Salvation 502 and south to
    /// Derris 129; clear means north to Derris 130 and south to Salvation 502. These are
    /// alternate routes, not disabled portals.
    DerrisKharlan0530RouteVia0129Selected = 1749,
}

[Field0130Flag] {
    /// EXGemLv4 chest at (-1246,1202,5).
    Room0133EXGemLv4LayoutSelected = 159,
    /// BlueShield chest at (-1246,1202,5).
    Room0133BlueShieldLayoutSelected = 160,
    /// The lower layout enables hub event 3000. The Sacred Stone portal from
    /// Salvation 152, the applicable Salvation 502/0530 route and the return from
    /// 136 select it.
    HubLowerLevelLayoutSelected = 161,
    HubMiddleLevelLayoutSelected = 162,
    HubUpperLevelLayoutSelected = 163,
    /// The hub's future door at X 1125 sets this and the past door at X -1125 clears
    /// it. Both mark the transferred block by index in 164..171. Room 135 places the
    /// block at X 1282 when set or -1282 when clear, then clears the block mark.
    /// Placing the first block on the future side also clears bit 172, so later queued
    /// blocks appear on the past side. Permanent block placement and stone acquisition
    /// are separate.
    FutureSideBlockTransferSelected = 172,
    /// Accepting the Sacred Stone return-to-destroyed-seal-room prompt clears this route
    /// selector, alongside the reused 150..199 bits. Bit 1749 selects the 0530 corridor
    /// connections: set means the north portal leads to Salvation 502 and south to
    /// Derris 129; clear means north to Derris 130 and south to Salvation 502. These are
    /// alternate routes, not disabled portals.
    DerrisKharlan0530RouteVia0129Selected = 1749,
}

[Field0131Flag] {
    /// Return to room 131's middle landing at (-1418,814,1004). Exposes ShieldRing.
    CorridorTo0131MiddleSelected = 150,
    /// Return to room 131's upper landing at (-1418,814,2010). Exposes DemonSSeal.
    CorridorTo0131UpperSelected = 151,
    /// The lower layout enables hub event 3000. The Sacred Stone portal from
    /// Salvation 152, the applicable Salvation 502/0530 route and the return from
    /// 136 select it.
    HubLowerLevelLayoutSelected = 161,
    HubMiddleLevelLayoutSelected = 162,
    HubUpperLevelLayoutSelected = 163,
}

[Field0132Flag] {
    /// Return to room 132's lower landing at (1344,811,0). Exposes EnergyTablets.
    CorridorTo0132LowerSelected = 157,
    /// Return to room 132's middle landing at (1344,811,1004). Exposes PrismGuard.
    CorridorTo0132MiddleSelected = 158,
    /// The lower layout enables hub event 3000. The Sacred Stone portal from
    /// Salvation 152, the applicable Salvation 502/0530 route and the return from
    /// 136 select it.
    HubLowerLevelLayoutSelected = 161,
    HubMiddleLevelLayoutSelected = 162,
    HubUpperLevelLayoutSelected = 163,
}

[Field0133Flag] {
    /// Return to room 133 at (71,67,1005). Restore room 133's BlueShield layout
    /// using bit 160.
    CorridorBlueShieldEastSelected = 152,
    /// Return to room 133 at (-2411,74,3505). Restore room 133's BlueShield layout
    /// using bit 160.
    CorridorBlueShieldWestSelected = 153,
    /// Return to room 133 at (-1172,1323,2005). Restore room 133's BlueShield
    /// layout using bit 160. Exposes Elixir.
    CorridorBlueShieldNorthSelected = 154,
    /// Return to room 133 at (-2395,68,504). Restore room 133's EXGemLv4 layout
    /// using bit 159.
    CorridorEXGemWestSelected = 155,
    /// Return to room 133 at (-1170,1298,2005). Restore room 133's EXGemLv4 layout
    /// using bit 159. Exposes SpiritBottle and MortalityCloak.
    CorridorEXGemNorthSelected = 156,
    /// EXGemLv4 chest at (-1246,1202,5).
    Room0133EXGemLv4LayoutSelected = 159,
    /// BlueShield chest at (-1246,1202,5).
    Room0133BlueShieldLayoutSelected = 160,
    /// The lower layout enables hub event 3000. The Sacred Stone portal from
    /// Salvation 152, the applicable Salvation 502/0530 route and the return from
    /// 136 select it.
    HubLowerLevelLayoutSelected = 161,
    HubMiddleLevelLayoutSelected = 162,
}

[Field0134Flag] {
    /// Return to room 131's middle landing at (-1418,814,1004). Exposes ShieldRing.
    CorridorTo0131MiddleSelected = 150,
    /// Return to room 131's upper landing at (-1418,814,2010). Exposes DemonSSeal.
    CorridorTo0131UpperSelected = 151,
    /// Return to room 133 at (71,67,1005). Restore room 133's BlueShield layout
    /// using bit 160.
    CorridorBlueShieldEastSelected = 152,
    /// Return to room 133 at (-2411,74,3505). Restore room 133's BlueShield layout
    /// using bit 160.
    CorridorBlueShieldWestSelected = 153,
    /// Return to room 133 at (-1172,1323,2005). Restore room 133's BlueShield
    /// layout using bit 160. Exposes Elixir.
    CorridorBlueShieldNorthSelected = 154,
    /// Return to room 133 at (-2395,68,504). Restore room 133's EXGemLv4 layout
    /// using bit 159.
    CorridorEXGemWestSelected = 155,
    /// Return to room 133 at (-1170,1298,2005). Restore room 133's EXGemLv4 layout
    /// using bit 159. Exposes SpiritBottle and MortalityCloak.
    CorridorEXGemNorthSelected = 156,
    /// Return to room 132's lower landing at (1344,811,0). Exposes EnergyTablets.
    CorridorTo0132LowerSelected = 157,
    /// Return to room 132's middle landing at (1344,811,1004). Exposes PrismGuard.
    CorridorTo0132MiddleSelected = 158,
    /// EXGemLv4 chest at (-1246,1202,5).
    Room0133EXGemLv4LayoutSelected = 159,
    /// BlueShield chest at (-1246,1202,5).
    Room0133BlueShieldLayoutSelected = 160,
}

[Field0135Flag] {
    /// EXGemLv4 chest at (-1246,1202,5).
    Room0133EXGemLv4LayoutSelected = 159,
    /// BlueShield chest at (-1246,1202,5).
    Room0133BlueShieldLayoutSelected = 160,
    /// The hub's future door at X 1125 sets this and the past door at X -1125 clears
    /// it. Both mark the transferred block by index in 164..171. Room 135 places the
    /// block at X 1282 when set or -1282 when clear, then clears the block mark.
    /// Placing the first block on the future side also clears bit 172, so later queued
    /// blocks appear on the past side. Permanent block placement and stone acquisition
    /// are separate.
    FutureSideBlockTransferSelected = 172,
}

[Field0136Flag] {
    /// This bit selects the lower level in Derris. Rooms 131 and 132 have landings at Z
    /// 0/1004/2010, and hub 130 has corresponding scenery and camera bounds. Returning
    /// usually clears the other two bits. Some hub and portal entries set only this
    /// bit, so each level is checked independently. The lower level enables hub event
    /// 3000. The Sacred Stone portal from Salvation 152, the applicable Salvation
    /// 502/0530 route and the return from room 136 all select it.
    HubLowerLevelLayoutSelected = 161,
}

[
    /// Known uses of shared session bits in Altessa's House 0138.
    /// Departing for Ozette Cold clears bit 199. Its meaning when set is unknown.
    Field0138Flag,
    /// Known uses of shared session bits in Altessa's House 0139.
    /// The recovery conversation clears bit 198. Its meaning when set is unknown.
    Field0139Flag,
] {
    /// The Alicia/Bryant discussion at Altessa's house ends at story stage 13601000 and
    /// sets this. Only at that stage, room 138 places Mithos at (-645,1480,103) and
    /// room 139 skips his ordinary position at (-92,23,-3).
    MithosRoom0138PlacementSelected = 180,
}

[Field0143Flag] {
    /// At story stage 21904000 after the attack on Altessa's house, speaking to Yuan
    /// (messages 177..214) sets this bit to prevent that scene from repeating. Each
    /// conversation advances the story to 21904100 if all three are complete. On
    /// re-entry, Yuan disappears after his conversation, while Altessa and Tabatha give
    /// shorter repeat replies.
    YuanAttackAftermathConversationSeen = 150,
    /// At story stage 21904000 after the attack on Altessa's house, speaking to Altessa
    /// (messages 215..224) sets this bit to prevent that scene from repeating. Each
    /// conversation advances the story to 21904100 if all three are complete. On
    /// re-entry, Yuan disappears after his conversation, while Altessa and Tabatha give
    /// shorter repeat replies.
    AltessaAttackAftermathConversationSeen = 151,
    /// At story stage 21904000 after the attack on Altessa's house, speaking to Tabatha
    /// (messages 225..230) sets this bit to prevent that scene from repeating. Each
    /// conversation advances the story to 21904100 if all three are complete. On
    /// re-entry, Yuan disappears after his conversation, while Altessa and Tabatha give
    /// shorter repeat replies.
    TabathaAttackAftermathConversationSeen = 152,
}

[Field0152Flag] {
    /// This bit selects the lower level in Derris. Rooms 131 and 132 have landings at Z
    /// 0/1004/2010, and hub 130 has corresponding scenery and camera bounds. Returning
    /// usually clears the other two bits. Some hub and portal entries set only this
    /// bit, so each level is checked independently. The lower level enables hub event
    /// 3000. The Sacred Stone portal from Salvation 152, the applicable Salvation
    /// 502/0530 route and the return from room 136 all select it.
    HubLowerLevelLayoutSelected = 161,
}

[Field0155Flag] {
    /// Field 155 sets this before entering 156; the destination walks the actor from
    /// (27,-80,-1) to (27,80,-1), clears the bit and restores input.
    Salvation0156EntranceWalkPending = 150,
}

[Field0156Flag] {
    EntranceWalkPending = 150,
}

[Field0168Flag] {
    /// Interaction 100 toggles the two door-panel translations between zero and
    /// +140/-140 Y, removes/recreates passage collision actor 101 and sets/clears this.
    /// Entry restores the panel layout and blocker. It is a reversible door position,
    /// not a permanent dungeon milestone.
    Door101Open = 150,
    /// Hitting a barrier target in 200..210 shrinks visual actor 102 to zero width
    /// along X over 120 ticks, removes collision actor 103 and the targets, then sets
    /// this bit. The passage opens even if the visual actor remains. Entry skips the
    /// barrier while the bit is set.
    Barrier102Cleared = 151,
}

[Field0169Flag] {
    /// Hitting a barrier target in 200..221 shrinks visual actor 102 to zero width
    /// along X over 120 ticks, removes collision actor 103 and the targets, then sets
    /// this bit. The passage opens even if the visual actor remains. Entry skips the
    /// barrier while the bit is set.
    Barrier102Cleared = 152,
    /// Hitting a barrier target in 300..310 shrinks visual actor 104 to zero width
    /// along X over 120 ticks, removes collision actor 105 and the targets, then sets
    /// this bit. The passage opens even if the visual actor remains. Entry skips the
    /// barrier while the bit is set.
    Barrier104Cleared = 153,
    /// The first hit on targets 400..419 sets this bit. Each hit advances just one
    /// stage. A hit after the second mark clears the barrier and sets bit 156, leaving
    /// both earlier marks set.
    Barrier106And108Hit1Marked = 154,
    /// The second hit on targets 400..419 sets this bit. Each hit advances just one
    /// stage. A hit after the second mark clears the barrier and sets bit 156, leaving
    /// both earlier marks set.
    Barrier106And108Hit2Marked = 155,
    /// A hit on target group 400..419 while the second-hit marker 155 is set scales
    /// visual actors 106 and 108 to zero X, removes passage collider 107 and the hit
    /// targets, then sets this. Entry restores the absent barrier from 156; hit-history
    /// bits 154/155 remain distinct.
    Barrier106And108Cleared = 156,
}

[Field0170Flag] {
    /// Hitting a barrier target in 200..210 shrinks visual actor 100 to zero width
    /// along X over 120 ticks, removes collision actor 101 and the targets, then sets
    /// this bit. The passage opens even if the visual actor remains. Entry skips the
    /// barrier while the bit is set.
    Barrier100Cleared = 160,
    /// Hitting a barrier target in 300..310 shrinks visual actor 102 to zero width
    /// along X over 120 ticks, removes collision actor 103 and the targets, then sets
    /// this bit. The passage opens even if the visual actor remains. Entry skips the
    /// barrier while the bit is set.
    Barrier102Cleared = 161,
    /// Hitting a barrier target in 400..410 shrinks visual actor 104 to zero width
    /// along X over 120 ticks, removes collision actor 105 and the targets, then sets
    /// this bit. The passage opens even if the visual actor remains. Entry skips the
    /// barrier while the bit is set.
    Barrier104Cleared = 162,
}

[Field0171Flag] {
    /// The first hit on controller target 101 sets this bit, changes the corresponding
    /// nodes on actor 100 and starts its feedback event. Each contact advances one
    /// stage. The third hit changes the bridge mode via bit 165 and leaves this mark
    /// set.
    Controller101Hit1Marked = 163,
    /// The second hit on controller target 101 sets this bit, changes the corresponding
    /// nodes on actor 100 and starts its feedback event. Each contact advances one
    /// stage. The third hit changes the bridge mode via bit 165 and leaves this mark
    /// set.
    Controller101Hit2Marked = 164,
    /// The third contact with controller 101 lowers scene node 0 by 690 Z, removes
    /// visual actor 100, restores the alternate scenery and creates its collision
    /// layout, then sets this bit. Entry, tilting and passage triggers all use this
    /// bridge mode. The two tilt bits remain independent.
    BridgeLoweredModeEnabled = 165,
    /// This bit contributes 1 to the bridge tilt in 166/167. Before the bridge is
    /// lowered, state 0 uses the current X rotation value, which can differ from zero.
    /// States 1 and 2 restore -35 and +35 degrees. Once lowered, states 0/1/2 restore
    /// paired X rotations of +35/0/+35 degrees, with different collision and passage
    /// triggers. Tilting normally sets one bit and resetting clears both.
    BridgeTiltStateBit1 = 166,
    /// This bit contributes 2 to the bridge tilt in 166/167. Before the bridge is
    /// lowered, state 0 uses the current X rotation value, which can differ from zero.
    /// States 1 and 2 restore -35 and +35 degrees. Once lowered, states 0/1/2 restore
    /// paired X rotations of +35/0/+35 degrees, with different collision and passage
    /// triggers. Tilting normally sets one bit and resetting clears both.
    BridgeTiltStateBit2 = 167,
}

[Field0193Flag, Field0197Flag] {
    /// Iselia room 194 stores each character's assignment at 150 + ID * 3. The first
    /// bit selects Reactor Team when clear and Rescue Team when set (messages 164 and
    /// 166). The next two bits encode slot 0..3 with weights 2 and 1. Team selection
    /// skips Sheena (ID 5). Rooms 193 and 197 use the assignments to filter affinity
    /// candidates and stage the party and dialogue. Assignments alone establish neither
    /// affinity nor presence nor a completed rescue.
    /// Colette (ID 2).
    ColetteRescueTeamSelected = 156,
    /// Genis (ID 3).
    GenisRescueTeamSelected = 159,
    /// Raine (ID 4).
    RaineRescueTeamSelected = 162,
    /// Zelos (ID 6).
    ZelosRescueTeamSelected = 168,
    /// Presea (ID 7).
    PreseaRescueTeamSelected = 171,
    /// Regal (ID 8).
    RegalRescueTeamSelected = 174,
    /// Kratos (ID 9).
    KratosRescueTeamSelected = 177,
}

[Field0198Flag] {
    /// Trigger 600 sets this before the meeting with Neil. The meeting positions Lloyd
    /// and his companions for that approach, clears this bit, removes all three
    /// approach triggers and takes the party to room 200.
    NeilMeetingApproach600Pending = 150,
    /// Trigger 601 sets this before the meeting with Neil. The meeting positions Lloyd
    /// and his companions for that approach, clears this bit, removes all three
    /// approach triggers and takes the party to room 200.
    NeilMeetingApproach601Pending = 151,
    /// Trigger 602 sets this before the meeting with Neil. The meeting positions Lloyd
    /// and his companions for that approach, clears this bit, removes all three
    /// approach triggers and takes the party to room 200.
    NeilMeetingApproach602Pending = 152,
    /// Room 200's assault choice sets bit 153. Entry in 198 consumes it for Neil asking
    /// to join, advances the assault route to 1100 and clears the bit. The Dorr route
    /// has a separate marker/global counter.
    NeilAssaultJoinConversationPending = 153,
}

[Field0200Flag] {
    /// The attack-the-ranch choice sets the assault-route global to 1000 and bit 153;
    /// room 198 consumes this for Neil's request to accompany the party. It is a pending
    /// follow-up, not a won battle or completed assault.
    NeilAssaultJoinConversationPending = 153,
    /// After the party agrees to question Dorr and leave Neil watching the ranch,
    /// choosing to return to Palmacosta sets the Dorr route to 1000 and marks this
    /// choice.
    DorrReturnChoiceMarked = 154,
}

[Field0201Flag] {
    /// The Radar ring station plays the introduction only while this bit is clear. It
    /// sets the bit before Lloyd notices the changed surroundings and Raine explains
    /// seeing otherwise invisible things. Radar activation is separate.
    RadarIntroductionStarted = 176,
}

[Field0202Flag] {
    /// Path actor 1010.
    Path1010Enabled = 172,
    /// Path actor 1011.
    Path1011Enabled = 173,
    /// Path actor 1012.
    Path1012Enabled = 174,
    /// Block 1000 locks at (-900,150,0) as actor 1004.
    Block1000UpperSocketLocked = 177,
    /// Block 1000 locks at (-1050,0,0) as actor 1004.
    Block1000LeftSocketLocked = 178,
    /// Block 1000 locks at (-750,0,0) as actor 1004.
    Block1000RightSocketLocked = 179,
    /// Block 1000 locks at (-900,-150,0) as actor 1004.
    Block1000LowerSocketLocked = 180,
    /// Block 1001 locks at (-900,150,0) as actor 1005.
    Block1001UpperSocketLocked = 181,
    /// Block 1001 locks at (-1050,0,0) as actor 1005.
    Block1001LeftSocketLocked = 182,
    /// Block 1001 locks at (-750,0,0) as actor 1005.
    Block1001RightSocketLocked = 183,
    /// Block 1001 locks at (-900,-150,0) as actor 1005.
    Block1001LowerSocketLocked = 184,
    /// Block 1002 locks at (-900,150,0) as actor 1006.
    Block1002UpperSocketLocked = 185,
    /// Block 1002 locks at (-1050,0,0) as actor 1006.
    Block1002LeftSocketLocked = 186,
    /// Block 1002 locks at (-750,0,0) as actor 1006.
    Block1002RightSocketLocked = 187,
    /// Block 1002 locks at (-900,-150,0) as actor 1006.
    Block1002LowerSocketLocked = 188,
    /// Block 1003 locks at (-900,150,0) as actor 1007.
    Block1003UpperSocketLocked = 189,
    /// Block 1003 locks at (-1050,0,0) as actor 1007.
    Block1003LeftSocketLocked = 190,
    /// Block 1003 locks at (-750,0,0) as actor 1007.
    Block1003RightSocketLocked = 191,
    /// Block 1003 locks at (-900,-150,0) as actor 1007.
    Block1003LowerSocketLocked = 192,
}

[Field0203Flag] {
    /// The radar setup recreates hidden pickup actor 2000 only while this session mark
    /// is clear. Its reward event checks the separate permanent treasure flag
    /// PalmacostaRanch0203AppleGel and the AppleGel stack limit, then sets this mark,
    /// grants one item, removes the target and marks the treasure opened. A full stack
    /// or already-opened treasure does not set this mark. Keep the radar target
    /// suppression separate from inventory and the permanent treasure state.
    AppleGelRadarPickupSuppressed = 164,
    /// The radar setup recreates hidden pickup actor 2001 only while this session mark
    /// is clear. Its reward event checks the separate permanent treasure flag
    /// PalmacostaRanch0203OrangeGelChest235 and the OrangeGel stack limit, then sets
    /// this mark, grants one item, removes the target and marks the treasure opened. A
    /// full stack or already-opened treasure does not set this mark. Keep the radar
    /// target suppression separate from inventory and the permanent treasure state.
    OrangeGel235RadarPickupSuppressed = 165,
    /// The radar setup recreates hidden pickup actor 2002 only while this session mark
    /// is clear. Its reward event checks the separate permanent treasure flag
    /// PalmacostaRanch0203LifeBottle and the LifeBottle stack limit, then sets this
    /// mark, grants one item, removes the target and marks the treasure opened. A full
    /// stack or already-opened treasure does not set this mark. Keep the radar target
    /// suppression separate from inventory and the permanent treasure state.
    LifeBottleRadarPickupSuppressed = 166,
    /// The radar setup recreates hidden pickup actor 2003 only while this session mark
    /// is clear. Its reward event checks the separate permanent treasure flag
    /// PalmacostaRanch0203OrangeGelChest237 and the OrangeGel stack limit, then sets
    /// this mark, grants one item, removes the target and marks the treasure opened. A
    /// full stack or already-opened treasure does not set this mark. Keep the radar
    /// target suppression separate from inventory and the permanent treasure state.
    OrangeGel237RadarPickupSuppressed = 167,
}

[Field0205Flag] {
    /// The passage interaction sets this after all three Purple/Red/Blue card
    /// prerequisites are met. Entry and subsequent interactions use it to restore/bypass
    /// the opened passage; missing-card prompts leave it unset. The individual
    /// card-acquired flags remain separate.
    CardLockedPassageOpened = 157,
    /// A dummy target (actor 2000, event 5010) can appear only while this bit is clear.
    /// Interacting with the target removes it without awarding an item. Whether the
    /// target appears in normal play is unknown.
    Target2000Suppressed = 163,
}

[Field0206Flag] {
    AmbushTarget2000Suppressed = 168,
    /// Suppresses radar target 2001.
    LifeBottleRadarTargetSuppressed = 169,
    /// Suppresses radar target 2002.
    AppleGelRadarTargetSuppressed = 170,
    AmbushTarget2003Suppressed = 171,
    /// Suppresses radar target 2004.
    OrangeGelRadarTargetSuppressed = 193,
    AmbushTarget2005Suppressed = 194,
    /// Suppresses radar target 2006.
    MelangeGelRadarTargetSuppressed = 195,
    AmbushTarget2007Suppressed = 196,
}

[Field0208Flag] {
    /// Entry in 215 at Asgard progress 3200 marks this. Room 208 uses it with progress
    /// <=3200 to switch from its initial four scenery blocks to the alternate
    /// three-block layout plus movable block 213; later progress also selects the
    /// alternate layout independently. This is a layout selector, not a permanent visit
    /// flag.
    EntranceAlternateBlockLayoutSelected = 185,
}

[Field0210Flag] {
    /// Once the unlock message has played in room 215, room 210 omits blocker
    /// 201 and allows ordinary passage back to 215. The approach triggers
    /// also depend on this bit and leave it set.
    PassageTo0210UnlockMessageShown = 189,
}

[Field0211Flag] {
    LloydTeamBit = 153,
    LloydSlotBit2 = 154,
    LloydSlotBit1 = 155,
    ColetteTeamBit = 156,
    ColetteSlotBit2 = 157,
    GenisSlotBit2 = 160,
    RaineTeamBit = 162,
    RaineSlotBit1 = 164,
    SheenaTeamBit = 165,
    SheenaSlotBit2 = 166,
    SheenaSlotBit1 = 167,
    /// This bit contributes weight 8 to the field leader restored in room 215.
    /// Team selection skips IDs 6, 7 and 8. Only the triplets for IDs 6 and 7
    /// overlap the saved leader in bits 168–171.
    RestoredFieldLeaderBit8 = 168,
    /// This bit contributes weight 1 to the field leader restored in room 215.
    /// Team selection skips IDs 6, 7 and 8. Only the triplets for IDs 6 and 7
    /// overlap the saved leader in bits 168–171.
    RestoredFieldLeaderBit1 = 171,
    /// The debug preset for actor 100 sets bit 174, Regal's team bit at 150 + 8 * 3.
    /// Room 215 skips ID 8 when restoring team assignments.
    RegalTeamBit = 174,
    KratosSlotBit2 = 178,
    KratosSlotBit1 = 179,
}

[Field0213Flag] {
    /// When this bit is set, entry offsets door panels 42 and 43 by +100 and -100. Each
    /// of the three exits restores both offsets to zero and clears the bit.
    DoorPanels42And43Open = 182,
    /// The ring changer plays the introduction only while this bit is clear. It sets
    /// the bit before Lloyd explains that the stronger fire can reach farther. The
    /// current ring mode and six target flags are separate.
    LongRangeFireIntroductionStarted = 186,
    /// Long-range fire hitting target 400 hides the corresponding scenery node, disables
    /// ring contact, removes emitter 9100, and sets bit 190. Entry restores the cleared
    /// state. Once all six target bits are set, the remaining blockers disappear and
    /// Asgard progress advances to 3020.
    LongRangeFireTarget400Cleared = 190,
    /// Long-range fire hitting target 401 hides the corresponding scenery node, disables
    /// ring contact, removes emitter 9101, and sets bit 191. Entry restores the cleared
    /// state. Once all six target bits are set, the remaining blockers disappear and
    /// Asgard progress advances to 3020.
    LongRangeFireTarget401Cleared = 191,
    /// Long-range fire hitting target 402 hides the corresponding scenery node, disables
    /// ring contact, removes emitter 9102, and sets bit 192. Entry restores the cleared
    /// state. Once all six target bits are set, the remaining blockers disappear and
    /// Asgard progress advances to 3020.
    LongRangeFireTarget402Cleared = 192,
    /// Long-range fire hitting target 403 hides the corresponding scenery node, disables
    /// ring contact, removes emitter 9103, and sets bit 193. Entry restores the cleared
    /// state. Once all six target bits are set, the remaining blockers disappear and
    /// Asgard progress advances to 3020.
    LongRangeFireTarget403Cleared = 193,
    /// Long-range fire hitting target 404 hides the corresponding scenery node, disables
    /// ring contact, removes emitter 9104, and sets bit 194. Entry restores the cleared
    /// state. Once all six target bits are set, the remaining blockers disappear and
    /// Asgard progress advances to 3020.
    LongRangeFireTarget404Cleared = 194,
    /// Long-range fire hitting target 405 hides the corresponding scenery node, disables
    /// ring contact, removes emitter 9105, and sets bit 195. Entry restores the cleared
    /// state. Once all six target bits are set, the remaining blockers disappear and
    /// Asgard progress advances to 3020.
    LongRangeFireTarget405Cleared = 195,
}

[Field0214Flag] {
    /// Asgard room 215 restores the saved field leader from bits 168..171 with weights
    /// 8/4/2/1. This bit contributes 8. When saving the low bit, room 214 sets bit 172
    /// for odd IDs and clears bit 170 for even IDs, leaving bit 171 unchanged.
    RestoredFieldLeaderBit8 = 168,
    /// Asgard room 215 restores the saved field leader from bits 168..171 with weights
    /// 8/4/2/1. This bit contributes 4. When saving the low bit, room 214 sets bit 172
    /// for odd IDs and clears bit 170 for even IDs, leaving bit 171 unchanged.
    RestoredFieldLeaderBit4 = 169,
    /// Asgard room 215 restores the saved field leader from bits 168..171 with weights
    /// 8/4/2/1. This bit contributes 2. When saving the low bit, room 214 sets bit 172
    /// for odd IDs and clears bit 170 for even IDs, leaving bit 171 unchanged.
    RestoredFieldLeaderBit2 = 170,
    /// Room 214 sets bit 172 for odd leader IDs and clears bit 170 for even IDs. Room
    /// 215 still restores the low bit from 171. This save error leaves bit 172 unused
    /// when restoring the leader.
    LeaderLowBitSaveMiswrite = 172,
}

[Field0215Flag] {
    /// This bit contributes weight 8 to the field leader restored in room 215.
    /// Team selection skips IDs 6, 7 and 8. Only the triplets for IDs 6 and 7
    /// overlap the saved leader in bits 168–171.
    RestoredFieldLeaderBit8 = 168,
    /// This bit contributes weight 4 to the field leader restored in room 215.
    /// Team selection skips IDs 6, 7 and 8. Only the triplets for IDs 6 and 7
    /// overlap the saved leader in bits 168–171.
    RestoredFieldLeaderBit4 = 169,
    /// This bit contributes weight 2 to the field leader restored in room 215.
    /// Team selection skips IDs 6, 7 and 8. Only the triplets for IDs 6 and 7
    /// overlap the saved leader in bits 168–171.
    RestoredFieldLeaderBit2 = 170,
    /// This bit contributes weight 1 to the field leader restored in room 215.
    /// Team selection skips IDs 6, 7 and 8. Only the triplets for IDs 6 and 7
    /// overlap the saved leader in bits 168–171.
    RestoredFieldLeaderBit1 = 171,
    /// Sliding the left section toggles the bit and scenery layout. Entry restores
    /// collision actor 3000 at X -607 when set or X -1247 when clear. Inward means
    /// toward the middle of the room.
    LeftSlidingSectionInward = 183,
    /// Sliding the right section toggles the bit and scenery layout. Entry restores
    /// collision actor 3001 at X 2840 when set or X 3480 when clear. Inward means
    /// toward the middle of the room.
    RightSlidingSectionInward = 184,
    /// Entry in 215 at Asgard progress 3200 marks this. Room 208 uses it with progress
    /// <=3200 to switch from its initial four scenery blocks to the alternate
    /// three-block layout plus movable block 213; later progress also selects the
    /// alternate layout independently. This is a layout selector, not a permanent visit
    /// flag.
    EntranceAlternateBlockLayoutSelected = 185,
    /// The support team marks switch 4000 and checks the opposite switch. Dialogue
    /// identifies the remaining switch. Entry restores its scenery and trigger. With
    /// both marked at the applicable stage, the teams reunite and the saved leader
    /// returns.
    LeftSupportSwitchActivated = 187,
    /// The support team marks switch 4003 and checks the opposite switch. Dialogue
    /// identifies the remaining switch. Entry restores its scenery and trigger. With
    /// both marked at the applicable stage, the teams reunite and the saved leader
    /// returns.
    RightSupportSwitchActivated = 188,
    /// On the first passage from room 215 to 210, event 6006 shows the unlock
    /// notice and sets this bit before changing fields. Later trips skip the notice.
    PassageTo0210UnlockMessageShown = 189,
}
}
