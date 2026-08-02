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
[
    /// Before entering shared field 238, each overworld landmark sets its selector
    /// (151..159). Both exit events registered under key 1000 test selectors
    /// independently and return to the corresponding landmark. Entry and exit leave
    /// the selectors set. The stone tests bits 151..157 before announcing
    /// Long-range Mode and setting separate permanent region flags.
    WorldFlag
] {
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

[
    /// Altamira 16 records beach participants from either of the two preselected
    /// companions or from a direct choice. The selection determines rewards and which
    /// beach actors appear in field 14. Participation alone does not establish title
    /// ownership.
    Field0016Flag
] {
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

[
    /// Using Darkness on any light 2101..2105 restores all five and clears bits
    /// 151..155. It then sets the target bit, changes the scenery and disables ring
    /// contact with that light. Nearby baby Shadows stop there only while the bit is
    /// clear. Extinguishing the light removes it as their obstacle. Entry restores the
    /// current selection.
    /// Using Darkness on either linked block resets all four pairs, marks that pair
    /// movable (156..159), replaces it with movable scenery and starts its monitor. The
    /// monitor records discrete positions and updates the coupled actor. Entry restores
    /// the pair's mode and applies its stored displacement only when movable. Each pair
    /// uses two consecutive bits with weights 150 and 300 for offsets 0, 150, 300 and
    /// 450.
    Field0126Flag
] {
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
    /// points out the Shadow fragment and suggests moving the red-eyed rock to the
    /// front. Entry requires it clear before recreating the trigger, along with the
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

[
    /// Passages from the hub, corridor and room 135 set the layout before entering 133.
    /// Leaving clears it. Room 133 checks both layouts independently, each with its own
    /// scenery, collision, enemies and corridor exits. Chest flags are separate.
    /// In Derris, bits 161..163 select landings at Z 0/1004/2010 in rooms 131/132 and
    /// corresponding scenery and camera bounds in hub 130. Returning usually clears the
    /// other two bits. Some hub and portal entries set only one, so each bit is checked
    /// independently. They track the current layout only.
    Field0130Flag
] {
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

[
    /// Before entering corridor 134, each passage selects a layout for the scenery,
    /// collision and return route. Corridor 134 checks each selector independently.
    /// Returning clears the bit. Each treasure has a separate opened flag.
    /// In Derris, bits 161..163 select landings at Z 0/1004/2010 in rooms 131/132 and
    /// corresponding scenery and camera bounds in hub 130. Returning usually clears the
    /// other two bits. Some hub and portal entries set only one, so each bit is checked
    /// independently. They track the current layout only.
    Field0131Flag
] {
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

[
    /// Before entering corridor 134, each passage selects a layout for the scenery,
    /// collision and return route. Corridor 134 checks each selector independently.
    /// Returning clears the bit. Each treasure has a separate opened flag.
    /// In Derris, bits 161..163 select landings at Z 0/1004/2010 in rooms 131/132 and
    /// corresponding scenery and camera bounds in hub 130. Returning usually clears the
    /// other two bits. Some hub and portal entries set only one, so each bit is checked
    /// independently. They track the current layout only.
    Field0132Flag
] {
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

[
    /// Before entering corridor 134, each passage selects a layout for the scenery,
    /// collision and return route. Corridor 134 checks each selector independently.
    /// Returning clears the bit. Each treasure has a separate opened flag.
    /// Passages from the hub, corridor and room 135 set the layout before entering 133.
    /// Leaving clears it. Room 133 checks both layouts independently, each with its own
    /// scenery, collision, enemies and corridor exits. Chest flags are separate.
    /// In Derris, bits 161..163 select landings at Z 0/1004/2010 in rooms 131/132 and
    /// corresponding scenery and camera bounds in hub 130. Returning usually clears the
    /// other two bits. Some hub and portal entries set only one, so each bit is checked
    /// independently. They track the current layout only.
    Field0133Flag
] {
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

[
    /// Before entering corridor 134, each passage selects a layout for the scenery,
    /// collision and return route. Corridor 134 checks each selector independently.
    /// Returning clears the bit. Each treasure has a separate opened flag.
    /// Passages from the hub, corridor and room 135 set the layout before entering 133.
    /// Leaving clears it. Room 133 checks both layouts independently, each with its own
    /// scenery, collision, enemies and corridor exits. Chest flags are separate.
    Field0134Flag
] {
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

[
    /// Passages from the hub, corridor and room 135 set the layout before entering 133.
    /// Leaving clears it. Room 133 checks both layouts independently, each with its own
    /// scenery, collision, enemies and corridor exits. Chest flags are separate.
    Field0135Flag
] {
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

[
    /// Entry restores paths and locked blocks in room 202. Enabling a path creates
    /// its scene actor, removes the blocking collision actors and sets its bit.
    /// Reversing the path removes the scene actor, restores collision and clears
    /// the bit. Actor 1013 handles the all-paths-off layout separately.
    /// Monitor 5100 replaces each block at a socket with its fixed collision actor
    /// and sets the corresponding bit. Each block and socket is checked independently.
    /// Socket directions refer to the local coordinate cross.
    Field0202Flag
] {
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

[
    /// Radar in room 206 creates an ambush only if its bit is clear and the local
    /// selector matches. Each starts formation 20 in arena 79. The bit alone does not
    /// establish victory.
    /// Successful pickups set separate radar suppression and permanent treasure
    /// flags. A full inventory leaves suppression clear. The radar checks the flag
    /// independently of current inventory.
    Field0206Flag
] {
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

[
    /// Asgard stores each team assignment at 150 + character ID * 3. The first
    /// bit selects team A when clear or B when set. The next two bits have
    /// weights 2 and 1 for slots 1 through 3. Setup and debug presets assign
    /// teams. Room 215 skips IDs 6, 7 and 8 when restoring teams, including
    /// Regal's debug assignment.
    Field0211Flag,
] {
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
    /// On the first passage from room 215 to 210, event 6006 displays
    /// “Lock disengaged.” and sets this bit before changing field.
    /// Subsequent traversals skip the message.
    PassageTo0210UnlockMessageShown = 189,
}

[
    /// Asgard stores each team assignment at 150 + character ID * 3. The first
    /// bit selects team A when clear or B when set. The next two bits have
    /// weights 2 and 1 for slots 1 through 3. Setup and debug presets assign
    /// teams. Room 215 skips IDs 6, 7 and 8 when restoring teams, including
    /// Regal's debug assignment.
    Field0217Flag,
] {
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

[Field0218Flag] {
    /// Colette's oracle-stone entrance scene sets this alongside the separate slab mark
    /// 151. Before story 1302000, entry creates collision blocker 200 only while this is
    /// clear. From story 1302000 the entry instead uses its open-layout override. This
    /// flag suppresses the entrance blocker; it does not replace the independent
    /// slab/exit state or the permanent story stage.
    SealEntranceBlockerSuppressed = 150,
    /// The oracle-stone scene translates scenery part 84 to Y offset -250, creates
    /// passage 6001 to room 219 and sets this alongside blocker mark 150. Before story
    /// 1302000, entry restores offset 0 when clear or -250 plus the passage when set.
    /// Later stages restore the open layout independently.
    SealEntranceSlabRetracted = 151,
}

[Field0220Flag] {
    /// Crossing boundary 5051 sets this bit and replaces the trigger with boundary 5050
    /// at a different location. Crossing 5050 clears the bit and restores 5051. Ring
    /// contact has no further effect on either side.
    Boundary5051SideMarked = 152,
}

[Field0226Flag] {
    /// Island Ranch 227 restores lower elevator actor 300 at Z 3530 when this bit alone
    /// is selected among 150..152. Its first ascent sets it; returning from 228 sets it
    /// and clears 151/152. The zero selection restores the bottom landing. This is
    /// platform position, not a floor-unlocked milestone.
    LowerElevatorMiddleLandingSelected = 150,
    /// When this is the only bit set among 150..152, Island Ranch 227 restores lower
    /// elevator actor 300 at Z 7870. The passage is at Z 7970. The ascent after the
    /// revolt and the return from room 229 both set this bit and clear 150.
    LowerElevatorUpperLandingSelected = 151,
}

[Field0227Flag] {
    /// Island Ranch 227 restores lower elevator actor 300 at Z 3530 when this bit alone
    /// is selected among 150..152. Its first ascent sets it; returning from 228 sets it
    /// and clears 151/152. The zero selection restores the bottom landing. This is
    /// platform position, not a floor-unlocked milestone.
    LowerElevatorMiddleLandingSelected = 150,
    /// When this is the only bit set among 150..152, Island Ranch 227 restores lower
    /// elevator actor 300 at Z 7870. The passage is at Z 7970. The ascent after the
    /// revolt and the return from room 229 both set this bit and clear 150.
    LowerElevatorUpperLandingSelected = 151,
    /// This bit prevents restoration of the lower elevator at all three landings in
    /// Island Ranch 227. Both the debug down-reset and the return from room 228 clear
    /// it.
    LowerElevatorRestoreSuppressed = 152,
    /// Island Ranch 227 restores upper elevator actor 301 at Z 10330 minus 100 when this
    /// bit alone is selected among 153..155. Returns from 229/230 select this lower
    /// landing; the ascent clears it in favor of 154. Debug upper reset clears all
    /// three, while its jump preset sets 153.
    UpperElevatorLowerLandingSelected = 153,
    /// Island Ranch 227 restores upper elevator actor 301 at Z 12830 minus 100 when this
    /// bit alone is selected among 153..155. Moving from either adjacent landing selects
    /// it. Room 230 selects it only after all three distinct lock flags are set, before
    /// returning through the middle passage.
    UpperElevatorMiddleLandingSelected = 154,
    /// Island Ranch 227 restores upper elevator actor 301 at Z 23360 minus 100 when this
    /// bit alone is selected among 153..155. The ascent and return from room 232 select
    /// it; descending clears it in favor of 154. It records a landing, not ranch
    /// completion.
    UpperElevatorUpperLandingSelected = 155,
    /// The first lower-elevator ascent records this immediately before the conversation
    /// in which Raine proposes a captive revolt to make the Desians move the elevator
    /// higher. It suppresses repeating that introduction; the actual revolt marker is
    /// 157.
    ElevatorRevoltPlanIntroduced = 156,
    /// After all four switches in room 228 are pressed, the prisoner escape and Desian
    /// distraction scene sets this as it begins. Room 228 restores the open layout and
    /// room 227 allows the lower elevator to reach its upper landing.
    PrisonerRevoltStarted = 157,
    /// The first change to Sound ring mode sets this before Lloyd, Raine and Genis
    /// discuss using the ring's resonance as a key to the machinery. The introduction
    /// and current ring mode are separate.
    SoundRingIntroductionStarted = 170,
}

[Field0228Flag] {
    /// Island Ranch 227 restores lower elevator actor 300 at Z 3530 when this bit alone
    /// is selected among 150..152. Its first ascent sets it; returning from 228 sets it
    /// and clears 151/152. The zero selection restores the bottom landing. This is
    /// platform position, not a floor-unlocked milestone.
    LowerElevatorMiddleLandingSelected = 150,
    /// When this is the only bit set among 150..152, Island Ranch 227 restores lower
    /// elevator actor 300 at Z 7870. The passage is at Z 7970. The ascent after the
    /// revolt and the return from room 229 both set this bit and clear 150.
    LowerElevatorUpperLandingSelected = 151,
    /// This bit prevents restoration of the lower elevator at all three landings in
    /// Island Ranch 227. Both the debug down-reset and the return from room 228 clear
    /// it.
    LowerElevatorRestoreSuppressed = 152,
    /// After all four switches in room 228 are pressed, the prisoner escape and Desian
    /// distraction scene sets this as it begins. Room 228 restores the open layout and
    /// room 227 allows the lower elevator to reach its upper landing.
    PrisonerRevoltStarted = 157,
    /// Accepting the Push the switch prompt for actor 300 sets bit 160, changes that
    /// actor's node visibility and reduces its radius from 100 to 30. Entry restores it.
    /// Each interaction checks all four switch bits and starts the prisoner revolt only
    /// after all are set; declining leaves the bit clear.
    Switch300Pressed = 160,
    /// Accepting the Push the switch prompt for actor 301 sets bit 161, changes that
    /// actor's node visibility and reduces its radius from 100 to 30. Entry restores it.
    /// Each interaction checks all four switch bits and starts the prisoner revolt only
    /// after all are set; declining leaves the bit clear.
    Switch301Pressed = 161,
    /// Accepting the Push the switch prompt for actor 302 sets bit 162, changes that
    /// actor's node visibility and reduces its radius from 100 to 30. Entry restores it.
    /// Each interaction checks all four switch bits and starts the prisoner revolt only
    /// after all are set; declining leaves the bit clear.
    Switch302Pressed = 162,
    /// Accepting the Push the switch prompt for actor 303 sets bit 163, changes that
    /// actor's node visibility and reduces its radius from 100 to 30. Entry restores it.
    /// Each interaction checks all four switch bits and starts the prisoner revolt only
    /// after all are set; declining leaves the bit clear.
    Switch303Pressed = 163,
}

[Field0229Flag] {
    /// Island Ranch 227 restores lower elevator actor 300 at Z 3530 when this bit alone
    /// is selected among 150..152. Its first ascent sets it; returning from 228 sets it
    /// and clears 151/152. The zero selection restores the bottom landing. This is
    /// platform position, not a floor-unlocked milestone.
    LowerElevatorMiddleLandingSelected = 150,
    /// When this is the only bit set among 150..152, Island Ranch 227 restores lower
    /// elevator actor 300 at Z 7870. The passage is at Z 7970. The ascent after the
    /// revolt and the return from room 229 both set this bit and clear 150.
    LowerElevatorUpperLandingSelected = 151,
    /// Island Ranch 227 restores upper elevator actor 301 at Z 10330 minus 100 when this
    /// bit alone is selected among 153..155. Returns from 229/230 select this lower
    /// landing; the ascent clears it in favor of 154. Debug upper reset clears all
    /// three, while its jump preset sets 153.
    UpperElevatorLowerLandingSelected = 153,
    /// Island Ranch 227 restores upper elevator actor 301 at Z 12830 minus 100 when this
    /// bit alone is selected among 153..155. Moving from either adjacent landing selects
    /// it. Room 230 selects it only after all three distinct lock flags are set, before
    /// returning through the middle passage.
    UpperElevatorMiddleLandingSelected = 154,
    /// Island Ranch 227 restores upper elevator actor 301 at Z 23360 minus 100 when this
    /// bit alone is selected among 153..155. The ascent and return from room 232 select
    /// it; descending clears it in favor of 154. It records a landing, not ranch
    /// completion.
    UpperElevatorUpperLandingSelected = 155,
}

[Field0230Flag, Field0232Flag] {
    /// Island Ranch 227 restores upper elevator actor 301 at Z 10330 minus 100 when this
    /// bit alone is selected among 153..155. Returns from 229/230 select this lower
    /// landing; the ascent clears it in favor of 154. Debug upper reset clears all
    /// three, while its jump preset sets 153.
    UpperElevatorLowerLandingSelected = 153,
    /// Island Ranch 227 restores upper elevator actor 301 at Z 12830 minus 100 when this
    /// bit alone is selected among 153..155. Moving from either adjacent landing selects
    /// it. Room 230 selects it only after all three distinct lock flags are set, before
    /// returning through the middle passage.
    UpperElevatorMiddleLandingSelected = 154,
    /// Island Ranch 227 restores upper elevator actor 301 at Z 23360 minus 100 when this
    /// bit alone is selected among 153..155. The ascent and return from room 232 select
    /// it; descending clears it in favor of 154. It records a landing, not ranch
    /// completion.
    UpperElevatorUpperLandingSelected = 155,
}

[Field0236Flag] {
    /// Earth room 237's blocked-path scene has Lloyd say they cannot get past and Raine
    /// suggest another way around, then sets this and removes trigger 1501. Entry
    /// recreates that trigger only while clear and before quest step 22000. Room 236's
    /// Gnomelette-3 dialogue tests the same mark for its chasm-specific reply. It
    /// records noticing the detour, not collapsing the path or reaching Gnome.
    ChasmDetourNoticed = 150,
}

[Field0237Flag] {
    /// Earth room 237's blocked-path scene has Lloyd say they cannot get past and Raine
    /// suggest another way around, then sets this and removes trigger 1501. Entry
    /// recreates that trigger only while clear and before quest step 22000. Room 236's
    /// Gnomelette-3 dialogue tests the same mark for its chasm-specific reply. It
    /// records noticing the detour, not collapsing the path or reaching Gnome.
    ChasmDetourNoticed = 150,
    /// Gnomelette 3's synchronized earthquake challenge sets this before checking the
    /// ring mode. With Earthquake selected, retries require this bit and a quest step
    /// other than 24000. A successful collapse or declining to continue clears the bit.
    /// Using the wrong ring mode leaves it set.
    GnomeletteEarthquakeRetryEnabled = 199,
}

[
    /// Before entering shared field 238, each overworld landmark sets its selector
    /// (151..159). Both exit events registered under key 1000 test selectors
    /// independently and return to the corresponding landmark. Entry and exit leave
    /// the selectors set. The stone tests bits 151..157 before announcing
    /// Long-range Mode and setting separate permanent region flags.
    Field0238Flag
] {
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
}

[Field0239Flag] {
    /// Selects actor placement on entry and the return to Hima caravan landmark 55.
    HimaCaravanReturnSelected = 194,
    /// Selects actor placement on entry and the return to Lake Umacy caravan landmark 57.
    LakeUmacyCaravanReturnSelected = 196,
    /// Selects actor placement on entry and the return to Asgard caravan landmark 58.
    AsgardCaravanReturnSelected = 197,
}

[Field0243Flag] {
    /// Both exits test this to return to Nova's caravan at landmark 53.
    NovasCaravan53ReturnSelected = 192,
    /// World event 60 sets this before entry. Both exits use it to return to
    /// Palmacosta caravan landmark 60. Hima's inn reminder reuses bit 199.
    PalmacostaCaravanReturnSelected = 199,
}

[Field0250Flag] {
    /// At story 1304000 the camp interaction with Colette plays its first conversation
    /// about the broken birthday present and her loss of appetite only while this is
    /// clear, then marks it. Entry clears all four conversation marks at that stage,
    /// without clearing the shared affinity latch 164. Colette's repeat starts the next
    /// scene and advances the story; the other companions retain shorter repeat replies.
    /// This is the current camp conversation state, not a global story-completion flag.
    ColetteBirthdayGiftConversationSeen = 160,
    /// At story 1304000 the camp interaction with Genis plays its first conversation
    /// about the tofu curry and Raine's cooking only while this is clear, then marks it.
    /// Entry clears all four conversation marks at that stage, without clearing the
    /// shared affinity latch 164. Colette's repeat starts the next scene and advances
    /// the story; the other companions retain shorter repeat replies. This is the
    /// current camp conversation state, not a global story-completion flag.
    GenisTofuCurryConversationSeen = 161,
    /// At story 1304000 the camp interaction with Kratos plays its first conversation
    /// about Exspheres and Lloyd's parents only while this is clear, then marks it.
    /// Entry clears all four conversation marks at that stage, without clearing the
    /// shared affinity latch 164. Colette's repeat starts the next scene and advances
    /// the story; the other companions retain shorter repeat replies. This is the
    /// current camp conversation state, not a global story-completion flag.
    KratosExsphereAndParentsConversationSeen = 162,
    /// At story 1304000 the camp interaction with Raine plays its first conversation
    /// about Colette's transformation into an angel only while this is clear, then marks
    /// it. Entry clears all four conversation marks at that stage, without clearing the
    /// shared affinity latch 164. Colette's repeat starts the next scene and advances
    /// the story; the other companions retain shorter repeat replies. This is the
    /// current camp conversation state, not a global story-completion flag.
    RaineAngelTransformationConversationSeen = 163,
    /// One shared latch gates the camp's first affinity adjustment: Colette +60; Genis
    /// choice 1 +60 or choice 2 -60; Kratos choice 1 +60 or choice 2 +120; Raine choice
    /// 1 +60. Raine choice 2 neither adjusts affinity nor claims the latch. The four
    /// individual conversation marks are independent, and entry clears those at story
    /// 1304000 without clearing this latch. Preserve the negative adjustment and the
    /// branch that leaves eligibility available; this is not an unconditional
    /// first-conversation bonus.
    CampConversationAffinityAdjustmentClaimed = 164,
}

[Field0252Flag, Field0253Flag] {
    /// The three pass-code guards choose their phrases from the groups already
    /// acquired, so the password depends on defeat order. Orochi in 252 repeats the
    /// phrase recorded in bits 170..178. Terminal 220 in room 254 compares these
    /// with separate selection bits 180..188. Acquiring a phrase leaves the door
    /// locked.
    /// Defeating the room 261 guard 1st gives “THE POWER OF”.
    PassCodePowerOfAcquired = 170,
    /// Defeating the room 261 guard 2nd gives “MANA IS”.
    PassCodeManaIsAcquired = 171,
    /// Defeating the room 261 guard 3rd gives “THE WHISPERING OF THE GIANT TREE”.
    PassCodeWhisperingOfGiantTreeAcquired = 172,
    /// Defeating the room 264 guard 1st gives “THE LIFE OF”.
    PassCodeLifeOfAcquired = 173,
    /// Defeating the room 264 guard 2nd gives “THE SEED IS”.
    PassCodeSeedIsAcquired = 174,
    /// Defeating the room 264 guard 3rd gives “THE RADIANCE OF LIFE”.
    PassCodeRadianceOfLifeAcquired = 175,
    /// Defeating the room 253 guard 1st gives “THE LIGHT OF”.
    PassCodeLightOfAcquired = 176,
    /// Defeating the room 253 guard 2nd gives “THE STAR IS”.
    PassCodeStarIsAcquired = 177,
    /// Defeating the room 253 guard 3rd gives “THE FOUNDATION OF THE WORLD”.
    PassCodeFoundationOfWorldAcquired = 178,
}

[
    /// Known uses of shared session bits in Tethe'alla Base 0254.
    /// The All flags ON/OFF debug choices include bits 152 and 153. Their gameplay
    /// effects are unknown.
    /// Each lift saves its landing before moving. Entry restores the
    /// corresponding scenery translation and collision 100 below the passenger
    /// level. Set selects the upper landing and clear the lower, except on lift
    /// 151.
    /// The three pass-code guards choose their phrases from the groups already
    /// acquired, so the password depends on defeat order. Orochi in 252 repeats the
    /// phrase recorded in bits 170..178. Terminal 220 in room 254 compares these
    /// with separate selection bits 180..188. Acquiring a phrase leaves the door
    /// locked.
    /// Terminal 220 records each choice and checks the corresponding acquired bit
    /// independently. Success, incorrect code and cancellation all clear bits
    /// 180..188.
    Field0254Flag,
] {
    /// Passenger levels Z 2560 and 5860.
    Lift150UpperLandingSelected = 160,
    /// Passenger levels Z 460 and 2560. Set selects the lower landing, clear the
    /// upper. Operation also requires the orb-target-45 flag.
    Lift151LowerLandingSelected = 161,
    /// Passenger levels are Z 10 and 460. Entry translates the scenery by 460 and
    /// raising the lift translates it by 450. Both place collision at Z 360. Operation
    /// also depends on story stage 12203100.
    Lift152UpperLandingSelected = 162,
    /// Passenger levels are Z 10 and 2560. Operation also depends on story stage
    /// 12203200.
    Lift153UpperLandingSelected = 163,
    /// Defeating the room 261 guard 1st gives “THE POWER OF”.
    PassCodePowerOfAcquired = 170,
    /// Defeating the room 261 guard 2nd gives “MANA IS”.
    PassCodeManaIsAcquired = 171,
    /// Defeating the room 261 guard 3rd gives “THE WHISPERING OF THE GIANT TREE”.
    PassCodeWhisperingOfGiantTreeAcquired = 172,
    /// Defeating the room 264 guard 1st gives “THE LIFE OF”.
    PassCodeLifeOfAcquired = 173,
    /// Defeating the room 264 guard 2nd gives “THE SEED IS”.
    PassCodeSeedIsAcquired = 174,
    /// Defeating the room 264 guard 3rd gives “THE RADIANCE OF LIFE”.
    PassCodeRadianceOfLifeAcquired = 175,
    /// Defeating the room 253 guard 1st gives “THE LIGHT OF”.
    PassCodeLightOfAcquired = 176,
    /// Defeating the room 253 guard 2nd gives “THE STAR IS”.
    PassCodeStarIsAcquired = 177,
    /// Defeating the room 253 guard 3rd gives “THE FOUNDATION OF THE WORLD”.
    PassCodeFoundationOfWorldAcquired = 178,
    /// 1st prompt, “THE POWER OF” (acquired bit 170).
    PassCodePowerOfSelected = 180,
    /// 1st prompt, “THE LIFE OF” (acquired bit 173).
    PassCodeLifeOfSelected = 181,
    /// 1st prompt, “THE LIGHT OF” (acquired bit 176).
    PassCodeLightOfSelected = 182,
    /// 2nd prompt, “MANA IS” (acquired bit 171).
    PassCodeManaIsSelected = 183,
    /// 2nd prompt, “THE SEED IS” (acquired bit 174).
    PassCodeSeedIsSelected = 184,
    /// 2nd prompt, “THE STAR IS” (acquired bit 177).
    PassCodeStarIsSelected = 185,
    /// 3rd prompt, “THE WHISPERING OF THE GIANT TREE” (acquired bit 172).
    PassCodeWhisperingOfGiantTreeSelected = 186,
    /// 3rd prompt, “THE RADIANCE OF LIFE” (acquired bit 175).
    PassCodeRadianceOfLifeSelected = 187,
    /// 3rd prompt, “THE FOUNDATION OF THE WORLD” (acquired bit 178).
    PassCodeFoundationOfWorldSelected = 188,
    /// The terminal sets this only on the successful pass-code path, after clearing the
    /// nine current-selection bits and immediately before removing blocker 230 and
    /// sliding the two door panels by -100/+100 X. Entry restores the opened panels and
    /// omits the blocker. It is distinct from merely acquiring all three code phrases.
    PassCodeDoorUnlockStarted = 189,
}

[Field0257Flag] {
    /// The passage from room 257 sets this immediately before entering block room 265.
    /// Both room-265 exits clear it along with the other entry marker. Room 265 reads it
    /// to restore block actor 200 at (975,20,0) when set, versus (-975,920,0) when
    /// clear.
    BlockRoomEntryFrom0257Marked = 155,
}

[Field0260Flag] {
    /// The passage from room 260 sets this just before entering block room 265. Both
    /// exits from room 265 clear it along with the other entry marker. Any effect
    /// beyond marking the entrance is unknown.
    BlockRoomEntryFrom0260Marked = 156,
}

[Field0261Flag, Field0264Flag] {
    /// The three pass-code guards choose their phrases from the groups already
    /// acquired, so the password depends on defeat order. Orochi in 252 repeats the
    /// phrase recorded in bits 170..178. Terminal 220 in room 254 compares these
    /// with separate selection bits 180..188. Acquiring a phrase leaves the door
    /// locked.
    /// Defeating the room 261 guard 1st gives “THE POWER OF”.
    PassCodePowerOfAcquired = 170,
    /// Defeating the room 261 guard 2nd gives “MANA IS”.
    PassCodeManaIsAcquired = 171,
    /// Defeating the room 261 guard 3rd gives “THE WHISPERING OF THE GIANT TREE”.
    PassCodeWhisperingOfGiantTreeAcquired = 172,
    /// Defeating the room 264 guard 1st gives “THE LIFE OF”.
    PassCodeLifeOfAcquired = 173,
    /// Defeating the room 264 guard 2nd gives “THE SEED IS”.
    PassCodeSeedIsAcquired = 174,
    /// Defeating the room 264 guard 3rd gives “THE RADIANCE OF LIFE”.
    PassCodeRadianceOfLifeAcquired = 175,
    /// Defeating the room 253 guard 1st gives “THE LIGHT OF”.
    PassCodeLightOfAcquired = 176,
    /// Defeating the room 253 guard 2nd gives “THE STAR IS”.
    PassCodeStarIsAcquired = 177,
    /// Defeating the room 253 guard 3rd gives “THE FOUNDATION OF THE WORLD”.
    PassCodeFoundationOfWorldAcquired = 178,
}

[Field0265Flag] {
    /// The passage from room 257 sets this immediately before entering block room 265.
    /// Both room-265 exits clear it along with the other entry marker. Room 265 reads it
    /// to restore block actor 200 at (975,20,0) when set, versus (-975,920,0) when
    /// clear.
    BlockRoomEntryFrom0257Marked = 155,
    /// The passage from room 260 sets this just before entering block room 265. Both
    /// exits from room 265 clear it along with the other entry marker. Any effect
    /// beyond marking the entrance is unknown.
    BlockRoomEntryFrom0260Marked = 156,
}

[Field0267Flag] {
    /// Before the electric-orb passage opens, battle result 1 in room 268 sets this and
    /// returns Lloyd to room 267 at (2252,1082,0). On arrival Lloyd reminds himself to
    /// avoid fighting alone, then the request clears. Result 3 triggers a separate
    /// recapture that resets the story and cell door.
    AvoidFightingAloneReminderPending = 153,
    /// Room 268's guard puzzle requires both pad counters above 2 with the Electric Orb
    /// ring. Its solution sets this before the opening animation, disables the guards
    /// temporarily, removes blocker 200 and creates passage 7010 to room 269. While set
    /// it also selects ordinary battle handling instead of solo recapture logic and
    /// enables that passage/camera layout before story 1105200. Entries in 267/269
    /// consume it only at story 1105100, advancing to 1105200; later layout access
    /// follows story progression independently.
    ElectricOrbPassageEnabled = 154,
    /// Prison room 267 restores cell-door scenery track 0 when this is set; while clear
    /// it creates interaction 300 and collision blocker 200. That interaction opens the
    /// cell, sets this mark and removes the interaction/blocker. The three doors remain
    /// independent. Hitting the guard during Lloyd's escape opens this first door too.
    /// Room 268's result-3 recapture resets the story to 1101000, restores the Fire ring
    /// and clears only this cell-door mark before returning Lloyd to his cell.
    Cell300Open = 173,
    /// Prison room 267 restores cell-door scenery track 1 when this is set; while clear
    /// it creates interaction 301 and collision blocker 202. That interaction opens the
    /// cell, sets this mark and removes the interaction/blocker. The three doors remain
    /// independent.
    Cell301Open = 174,
    /// Prison room 267 restores cell-door scenery track 2 when this is set; while clear
    /// it creates interaction 302 and collision blocker 204. That interaction opens the
    /// cell, sets this mark and removes the interaction/blocker. The three doors remain
    /// independent.
    Cell302Open = 175,
}

[Field0268Flag] {
    /// Before the electric-orb passage opens, battle result 1 in room 268 sets this and
    /// returns Lloyd to room 267 at (2252,1082,0). On arrival Lloyd reminds himself to
    /// avoid fighting alone, then the request clears. Result 3 triggers a separate
    /// recapture that resets the story and cell door.
    AvoidFightingAloneReminderPending = 153,
    /// Room 268's guard puzzle requires both pad counters above 2 with the Electric Orb
    /// ring. Its solution sets this before the opening animation, disables the guards
    /// temporarily, removes blocker 200 and creates passage 7010 to room 269. While set
    /// it also selects ordinary battle handling instead of solo recapture logic and
    /// enables that passage/camera layout before story 1105200. Entries in 267/269
    /// consume it only at story 1105100, advancing to 1105200; later layout access
    /// follows story progression independently.
    ElectricOrbPassageEnabled = 154,
    /// Changing the ring to SylvarantElectricOrb plays the introduction only while this
    /// bit is clear. It sets the bit before Lloyd explains that the fire became
    /// electricity and may stop the machines (messages 195..200). Other rooms use the
    /// same bit for a 45-degree component of the Cycle Lock rotation.
    ElectricOrbIntroductionStarted = 160,
    /// Prison room 267 restores cell-door scenery track 0 when this is set; while clear
    /// it creates interaction 300 and collision blocker 200. That interaction opens the
    /// cell, sets this mark and removes the interaction/blocker. The three doors remain
    /// independent. Hitting the guard during Lloyd's escape opens this first door too.
    /// Room 268's result-3 recapture resets the story to 1101000, restores the Fire ring
    /// and clears only this cell-door mark before returning Lloyd to his cell.
    Cell300Open = 173,
}

[Field0269Flag] {
    /// Room 268's guard puzzle requires both pad counters above 2 with the Electric Orb
    /// ring. Its solution sets this before the opening animation, disables the guards
    /// temporarily, removes blocker 200 and creates passage 7010 to room 269. While set
    /// it also selects ordinary battle handling instead of solo recapture logic and
    /// enables that passage/camera layout before story 1105200. Entries in 267/269
    /// consume it only at story 1105100, advancing to 1105200; later layout access
    /// follows story progression independently.
    ElectricOrbPassageEnabled = 154,
    /// Room 270 encodes the Cycle Lock rotation in bits 160..162. Before entry,
    /// room 269 sets [0,1,0] (-90 degrees) and room 275 sets [1,1,1] (-315
    /// degrees). Side rooms 271/272/273 test this orientation, including branches
    /// with empty bodies. Room 271 creates its 1500-Gald chest for [1,0,0] (-45
    /// degrees). The room-268 Electric Orb introduction and passage unlocks are
    /// separate.
    /// Contributes -45 degrees.
    CycleLockRotationBit45 = 160,
    /// Contributes -90 degrees.
    CycleLockRotationBit90 = 161,
    /// Contributes -180 degrees.
    CycleLockRotationBit180 = 162,
    /// At story 2404000 the exit from room 269 to room 278 sets this. Room 278 entry at
    /// that same story stage tests it before the Rheaird departure scene: Lloyd
    /// identifies the craft, Sheena urges haste, and the scene advances to 2405000 and
    /// sets the separate RheairdsAvailable flag. The mark itself is not cleared there;
    /// preserve the story-stage guard rather than converting it into a permanently
    /// acquired-craft flag.
    RheairdDepartureFrom0269Marked = 190,
}

[Field0270Flag] {
    /// Three signed contributions give the Cycle Lock eight rotations from 0 to -315
    /// degrees in 45-degree steps. Entry attaches scenery at that angle, which also
    /// determines the exits.
    /// Contributes -45 degrees.
    CycleLockRotationBit45 = 160,
    /// Contributes -90 degrees.
    CycleLockRotationBit90 = 161,
    /// Contributes -180 degrees.
    CycleLockRotationBit180 = 162,
}

[Field0271Flag, Field0272Flag, Field0273Flag, Field0275Flag] {
    /// Room 270 encodes the Cycle Lock rotation in bits 160..162. Before entry,
    /// room 269 sets [0,1,0] (-90 degrees) and room 275 sets [1,1,1] (-315
    /// degrees). Side rooms 271/272/273 test this orientation, including branches
    /// with empty bodies. Room 271 creates its 1500-Gald chest for [1,0,0] (-45
    /// degrees). The room-268 Electric Orb introduction and passage unlocks are
    /// separate.
    /// Contributes -45 degrees.
    CycleLockRotationBit45 = 160,
    /// Contributes -90 degrees.
    CycleLockRotationBit90 = 161,
    /// Contributes -180 degrees.
    CycleLockRotationBit180 = 162,
}

[
    /// The Yuan/Botta scene in room 276 initializes the shared block-300 position
    /// to 101 (164 set,165 clear,166 set) before story 2402000/2403000. Rooms
    /// 279/280 decode position validity, lower local row and right local column
    /// respectively. With the platform raised, the preset maps to (-675,150) in 279
    /// or (-680,1655,850) in 280. Platform height has a separate flag.
    Field0276Flag
] {
    Block300TransferPositionRecorded = 164,
    Block300TransferLowerRow = 165,
    Block300TransferRightColumn = 166,
}

[Field0278Flag] {
    /// At story 2404000 the exit from room 269 to room 278 sets this. Room 278 entry at
    /// that same story stage tests it before the Rheaird departure scene: Lloyd
    /// identifies the craft, Sheena urges haste, and the scene advances to 2405000 and
    /// sets the separate RheairdsAvailable flag. The mark itself is not cleared there;
    /// preserve the story-stage guard rather than converting it into a permanently
    /// acquired-craft flag.
    RheairdDepartureFrom0269Marked = 190,
}

[
    /// Room 279 snapshots each existing block independently. A missing actor leaves
    /// its three bits untouched. For each present actor, room 279 clears the triplet
    /// and marks the XY position valid only at (-825,150), (-675,150), (-825,0) or
    /// (-675,0). Room 280 restores that position from the same three bits.
    /// The second and third bits encode local row and column only. A clear row bit
    /// means Y 150 in room 279 and 1655 in 280. Set means 0 and 1505. A clear
    /// column bit means X -825 and -830 respectively. Set means -675 and -680.
    Field0279Flag
] {
    /// Powered switch 200 in room 280 sets this to lower the transfer platform node from
    /// Z offset 400 to -600, moving any transferred blocks and their collision actors
    /// down by 1000. Reversing clears it. Entry restores that height; room 279 omits its
    /// platform collision and transferred blocks while lowered. The ring timer remains
    /// a separate prerequisite.
    BlockTransferPlatformLowered = 163,
    Block300TransferPositionRecorded = 164,
    Block300TransferLowerRow = 165,
    Block300TransferRightColumn = 166,
    Block301TransferPositionRecorded = 167,
    Block301TransferLowerRow = 168,
    Block301TransferRightColumn = 169,
}

[
    /// Room 279 snapshots each existing block independently. A missing actor leaves
    /// its three bits untouched. For each present actor, room 279 clears the triplet
    /// and marks the XY position valid only at (-825,150), (-675,150), (-825,0) or
    /// (-675,0). Room 280 restores that position from the same three bits.
    /// The second and third bits encode local row and column only. A clear row bit
    /// means Y 150 in room 279 and 1655 in 280. Set means 0 and 1505. A clear
    /// column bit means X -825 and -830 respectively. Set means -675 and -680.
    Field0280Flag
] {
    /// Powered switch 200 in room 280 sets this to lower the transfer platform node from
    /// Z offset 400 to -600, moving any transferred blocks and their collision actors
    /// down by 1000. Reversing clears it. Entry restores that height; room 279 omits its
    /// platform collision and transferred blocks while lowered. The ring timer remains
    /// a separate prerequisite.
    BlockTransferPlatformLowered = 163,
    Block300TransferPositionRecorded = 164,
    Block300TransferLowerRow = 165,
    Block300TransferRightColumn = 166,
    Block301TransferPositionRecorded = 167,
    Block301TransferLowerRow = 168,
    Block301TransferRightColumn = 169,
    /// Powered switch 201 requires a positive field countdown before offering its
    /// toggle. Set lowers its scenery node by 250 and removes passage blocker actor 315;
    /// clear restores zero translation and blocker 315 at (210,1325,0). Entry restores
    /// that state. This is separate from the block-transfer platform and its ring-timer
    /// prerequisite.
    Barrier315Lowered = 181,
}

[Field0282Flag, Field0284Flag] {
    /// The passage from Heimdall room 282 and both rest and departure routes from room
    /// 284 set this just before entering room 285 at (326,-217,0). The routes use
    /// different headings. No additional effect is known.
    Room0285ArrivalMarked = 150,
}

[Field0300Flag] {
    /// Before the Tower, the first qualifying conversation in Hima with Colette, Genis,
    /// Raine, Sheena or Kratos awards +60 affinity and sets this shared bit. Later
    /// conversations can still play. Agreeing to talk with Colette also advances the
    /// story to 2202000.
    PreTowerConversationAffinityBonusClaimed = 150,
    /// The overworld Hima entry and the Luin escort-arrival branch mark this.
    /// Inn-approach event 3000 uses it with SophiaBoltzmanBookQuestExplained and not
    /// PietroHealed to select the Pietro/book/horn reminders, then clears it at the end
    /// of the event regardless of which branch ran. Accepting the return escort to Luin
    /// also clears it before leaving. This is a current reminder switch, not healing
    /// Pietro or completing the book quest; the equal-valued caravan selector remains a
    /// separate world use.
    PietroInnReminderEnabled = 199,
}

[Field0309Flag] {
    /// One shared +60 affinity opportunity across the Colette, Genis and Kratos
    /// conversations after the oracle. Dialogue repeats; only the bonus is gated.
    OracleConversationAffinityBonusClaimed = 150,
}

[
    /// Known uses of shared session bits in Flanoir 0317.
    /// The debug refresh clears bit 171. Its role in invitations is unknown.
    /// Visitors arrive in affinity order, skipping declined companions. Each attempt is
    /// marked before the visitor arrives so the next invitation can follow a rejection.
    /// A debug reset clears the marks. An attempt alone establishes neither acceptance
    /// nor a completed conversation.
    /// Each rejection is recorded before advancing. At the end, each declined character
    /// loses 3 * 60 affinity and all eight decline bits clear. Acceptance adds 3 * 60
    /// affinity and selects FlanoirCompanion. Rank 4 forces selection before the
    /// decline prompt.
    Field0317Flag,
] {
    /// Invitation attempted for affinity rank 2.
    NightInvitationRank2Dispatched = 172,
    /// Invitation attempted for affinity rank 3.
    NightInvitationRank3Dispatched = 173,
    /// Invitation attempted for affinity rank 4.
    NightInvitationRank4Dispatched = 174,
    ColetteNightInvitationDeclined = 181,
    GenisNightInvitationDeclined = 182,
    RaineNightInvitationDeclined = 183,
    SheenaNightInvitationDeclined = 184,
    ZelosNightInvitationDeclined = 185,
    PreseaNightInvitationDeclined = 186,
    RegalNightInvitationDeclined = 187,
    KratosNightInvitationDeclined = 188,
}

[
    /// The doctor-departure scene stages companions ranked 7,6,5,4 by affinity
    /// among IDs 2..8, excluding Kratos. Although the dialogue requests three
    /// escorts, all four rank groups appear. After the party snapshot, each staging
    /// branch marks the companion and removes them from the party, with the Genis
    /// exception below.
    Field0322Flag
] {
    PreseaDoctorEscortMarked = 161,
    ZelosDoctorEscortMarked = 162,
    RaineDoctorEscortMarked = 163,
    RegalDoctorEscortMarked = 164,
    SheenaDoctorEscortMarked = 165,
    /// Ranks 7,6,4 mark Genis. Rank 5 removes him without setting this bit.
    GenisDoctorEscortMarked = 166,
    ColetteDoctorEscortMarked = 167,
}

[Field0323Flag] {
    /// Ice-ring contact with droplet actor 500 (suiteki) sets this before the droplet
    /// disappears and ice block 502 (koori_block) forms at Z 1050. Event 4501 checks
    /// for landing at 744/745/750. Re-entry with this bit set restores the block
    /// directly at Z 900, even if formation had only just begun.
    IceBlock502FormationStarted = 158,
}

[Field0324Flag] {
    /// Statue angles of 270, 0 or 360, 90 and 270 degrees shift the door by -200 X,
    /// remove blocker 5012, disable all four statue interactions and set this bit.
    /// Entry restores both the open door and solved angles. The clue conversation uses
    /// a separate flag.
    StatuePuzzleDoorOpened = 150,
    /// Ice-mode ring contact with target 5010 sets this before removing its blocker and
    /// forming ice actor 5002 at Z -150. The corresponding oscillating target task stops
    /// while it is set. All four normal room exits clear both temporary block bits;
    /// these are separate from the permanently frozen lake flag.
    IceBlock5002FormationStarted = 154,
    /// Ice-mode ring contact with target 5011 sets this before removing its blocker and
    /// forming ice actor 5001 at Z 600. The corresponding oscillating target task stops
    /// while it is set. All four normal room exits clear both temporary block bits;
    /// these are separate from the permanently frozen lake flag.
    IceBlock5001FormationStarted = 155,
    /// The first interaction with actor 204 discusses The answer lies in the place with
    /// a view, then sets this. Later interactions still show the clue text. It records
    /// the introductory conversation, not the statue puzzle solution or door opening.
    DoorRiddleConversationSeen = 165,
}

[Field0326Flag] {
    /// The village entrance sequence from Mizuho 326 attaches and hides the controlled
    /// actor, sets this and changes to room 327 at (458,-64,2). Room 327 entry uses it
    /// to start scenery track 0 with duration 250; after returning field control it
    /// waits 5 ticks and clears the request. Preserve that early clear rather than
    /// interpreting it as animation completion or a permanent door-open flag.
    VillageEntranceArrivalAnimationPending = 150,
    /// At local stage 20001, the seven companion conversations share one +60 affinity
    /// opportunity using this single bit. Dialogue repeats; it is not one bonus per
    /// character. Accepting Orochi's duel-departure prompt clears the latch before
    /// changing to 0329.
    KuchinawaDuelConversationAffinityBonusClaimed = 1700,
}

[Field0327Flag] {
    /// The village entrance sequence from Mizuho 326 attaches and hides the controlled
    /// actor, sets this and changes to room 327 at (458,-64,2). Room 327 entry uses it
    /// to start scenery track 0 with duration 250; after returning field control it
    /// waits 5 ticks and clears the request. Preserve that early clear rather than
    /// interpreting it as animation completion or a permanent door-open flag.
    VillageEntranceArrivalAnimationPending = 150,
}

[Field0361Flag] {
    /// Sheena's encounter in room 363 sets Light Seal progress to 11500, marks this
    /// approach and redirects to room 361. Room 361 clears the mark while staging the
    /// meeting and advances progress to 12000. The encounter requires Sheena to be
    /// absent and no earlier Balacruf encounter. Battle completion and recruitment are
    /// separate.
    SheenaEncounterFrom0363Pending = 182,
    /// Sheena's encounter in room 364 sets Light Seal progress to 11500, marks this
    /// approach and redirects to room 361. Room 361 clears the mark while staging the
    /// meeting and advances progress to 12000. The encounter requires Sheena to be
    /// absent and no earlier Balacruf encounter. Battle completion and recruitment are
    /// separate.
    SheenaEncounterFrom0364Pending = 183,
    /// The first room-362 entry sets this before sampling Sheena's party presence into
    /// bit 185. Room 361 tests it before restoring the saved party during the applicable
    /// Light Seal stages. Setup can begin before every team slot and leader
    /// has been assigned.
    SplitPartySetupMarked = 184,
    /// Only the first room-362 setup samples whether Sheena is present and sets this.
    /// Set allows team A's third member and the selectable three-plus-three layout;
    /// clear uses the initial two-person Lloyd/Colette exploration team with three
    /// companions on the circles. The value is a setup snapshot, not a live Sheena
    /// party-membership check. Room 361 uses it when restoring the six-member saved
    /// party.
    ThreeMemberTeamAEnabled = 185,
    /// The room-362 companion interactions allow team selection when Light Seal progress
    /// is below 11000 or this bit is clear. Confirming a choice sets it; entry also sets
    /// it in fixed story/staging modes. With the applicable progress and set bit, entry
    /// restores the existing split rather than reopening selection. Room 361 clears it
    /// on entry. The early-stage override remains explicit.
    TeamSelectionLocked = 186,
    /// Switching teams restores the chosen team's saved leader and sets this bit for
    /// team B or clears it for team A. The bit controls entry layouts and passages.
    /// Entering room 361 or canceling communication in room 366 also clears it, so it
    /// can differ from the current party.
    TeamBSelected = 187,
    /// The normal descent from room 362 sets this before returning to 361. Room 361
    /// requires it clear for the conditional Aska/Linkite/Nova reminder chain. The other
    /// quest prerequisites and stages remain independent; this marker suppresses that
    /// entrance reminder rather than proving Aska was found or a pact formed.
    AskaEntranceReminderSuppressed = 195,
}

[
    /// The tower stores each team assignment at 150 + character ID * 3. The
    /// first bit selects team A when clear or B when set. The next two bits
    /// have weights 2 and 1 for slots 1 through 3. Lloyd and Colette initially
    /// explore with team A while team B holds the three entrance circles.
    /// Rooms 361, 362 and 366 skip IDs 6, 7 and 8 when restoring teams because their
    /// bits overlap the two saved leaders.
    ///
    /// The tower stores the leaders of teams A and B in bits 168–171 and 172–175
    /// respectively, with weights 8, 4, 2 and 1. These bits overlap character IDs 6, 7
    /// and 8. When saving team A's leader, room 362 sets bit 172 for an odd ID,
    /// affecting team B, or clears bit 170 for an even ID. Room 366 saves the low bit
    /// in 171.
    Field0362Flag,
] {
    LloydTeamBit = 153,
    LloydSlotBit2 = 154,
    LloydSlotBit1 = 155,
    ColetteTeamBit = 156,
    ColetteSlotBit2 = 157,
    ColetteSlotBit1 = 158,
    GenisTeamBit = 159,
    GenisSlotBit2 = 160,
    GenisSlotBit1 = 161,
    RaineTeamBit = 162,
    RaineSlotBit2 = 163,
    RaineSlotBit1 = 164,
    /// Weight 8 in team A's saved leader.
    TeamALeaderBit8 = 168,
    /// Weight 4 in team A's saved leader.
    TeamALeaderBit4 = 169,
    /// Weight 2 in team A's saved leader.
    TeamALeaderBit2 = 170,
    /// Weight 1 in team A's saved leader.
    TeamALeaderBit1 = 171,
    /// Weight 8 in team B's saved leader.
    TeamBLeaderBit8 = 172,
    /// Weight 4 in team B's saved leader.
    TeamBLeaderBit4 = 173,
    /// Weight 2 in team B's saved leader.
    TeamBLeaderBit2 = 174,
    /// Weight 1 in team B's saved leader.
    TeamBLeaderBit1 = 175,
    KratosTeamBit = 177,
    KratosSlotBit2 = 178,
    KratosSlotBit1 = 179,
    /// The first room-362 entry sets this before sampling Sheena's party presence into
    /// bit 185. Room 361 tests it before restoring the saved party during the applicable
    /// Light Seal stages. Setup can begin before every team slot and leader
    /// has been assigned.
    SplitPartySetupMarked = 184,
    /// Only the first room-362 setup samples whether Sheena is present and sets this.
    /// Set allows team A's third member and the selectable three-plus-three layout;
    /// clear uses the initial two-person Lloyd/Colette exploration team with three
    /// companions on the circles. The value is a setup snapshot, not a live Sheena
    /// party-membership check. Room 361 uses it when restoring the six-member saved
    /// party.
    ThreeMemberTeamAEnabled = 185,
    /// The room-362 companion interactions allow team selection when Light Seal progress
    /// is below 11000 or this bit is clear. Confirming a choice sets it; entry also sets
    /// it in fixed story/staging modes. With the applicable progress and set bit, entry
    /// restores the existing split rather than reopening selection. Room 361 clears it
    /// on entry. The early-stage override remains explicit.
    TeamSelectionLocked = 186,
    /// Switching teams restores the chosen team's saved leader and sets this bit for
    /// team B or clears it for team A. The bit controls entry layouts and passages.
    /// Entering room 361 or canceling communication in room 366 also clears it, so it
    /// can differ from the current party.
    TeamBSelected = 187,
    /// Both the normal room-362 passage and its split-party departure scene set this
    /// before entering 364 at (-59,700,-2). Room 364 suppresses the immediate
    /// transition, walks the controlled actor to (-59,108,-2) and clears the marker. It
    /// records arrival staging, not an opened shortcut.
    Room0364EntranceWalkPending = 190,
    /// The normal descent from room 362 sets this before returning to 361. Room 361
    /// requires it clear for the conditional Aska/Linkite/Nova reminder chain. The other
    /// quest prerequisites and stages remain independent; this marker suppresses that
    /// entrance reminder rather than proving Aska was found or a pact formed.
    AskaEntranceReminderSuppressed = 195,
}

[Field0363Flag] {
    /// Below Light Seal progress 13100, contact with target 400 shrinks its scenery
    /// node to zero, plays the removal effect, advances progress to 13100 and sets this
    /// bit. Completing the Light Seal is a separate milestone.
    Target400RemovalMarked = 180,
    /// Sheena's encounter in room 363 sets Light Seal progress to 11500, marks this
    /// approach and redirects to room 361. Room 361 clears the mark while staging the
    /// meeting and advances progress to 12000. The encounter requires Sheena to be
    /// absent and no earlier Balacruf encounter. Battle completion and recruitment are
    /// separate.
    SheenaEncounterFrom0363Pending = 182,
    /// Switching teams restores the chosen team's saved leader and sets this bit for
    /// team B or clears it for team A. The bit controls entry layouts and passages.
    /// Entering room 361 or canceling communication in room 366 also clears it, so it
    /// can differ from the current party.
    TeamBSelected = 187,
}

[Field0364Flag] {
    /// Sheena's encounter in room 364 sets Light Seal progress to 11500, marks this
    /// approach and redirects to room 361. Room 361 clears the mark while staging the
    /// meeting and advances progress to 12000. The encounter requires Sheena to be
    /// absent and no earlier Balacruf encounter. Battle completion and recruitment are
    /// separate.
    SheenaEncounterFrom0364Pending = 183,
    /// Only the first room-362 setup samples whether Sheena is present and sets this.
    /// Set allows team A's third member and the selectable three-plus-three layout;
    /// clear uses the initial two-person Lloyd/Colette exploration team with three
    /// companions on the circles. The value is a setup snapshot, not a live Sheena
    /// party-membership check. Room 361 uses it when restoring the six-member saved
    /// party.
    ThreeMemberTeamAEnabled = 185,
    /// Switching teams restores the chosen team's saved leader and sets this bit for
    /// team B or clears it for team A. The bit controls entry layouts and passages.
    /// Entering room 361 or canceling communication in room 366 also clears it, so it
    /// can differ from the current party.
    TeamBSelected = 187,
    /// Both the normal room-362 passage and its split-party departure scene set this
    /// before entering 364 at (-59,700,-2). Room 364 suppresses the immediate
    /// transition, walks the controlled actor to (-59,108,-2) and clears the marker. It
    /// records arrival staging, not an opened shortcut.
    Room0364EntranceWalkPending = 190,
}

[
    /// The tower stores the leaders of teams A and B in bits 168–171 and 172–175
    /// respectively, with weights 8, 4, 2 and 1. These bits overlap character IDs 6, 7
    /// and 8. When saving team A's leader, room 362 sets bit 172 for an odd ID,
    /// affecting team B, or clears bit 170 for an even ID. Room 366 saves the low bit
    /// in 171.
    Field0366Flag,
] {
    /// At bit 150 + character ID * 3, clear selects team A and set selects
    /// team B. Room 366 explicitly tests Raine's ID-4 bit to stage her in the first
    /// remote-team communication scene. This is team membership, separately from either
    /// saved leader and from Raine's affinity.
    RaineTeamBit = 162,
    /// Weight 8 in team A's saved leader.
    TeamALeaderBit8 = 168,
    /// Weight 4 in team A's saved leader.
    TeamALeaderBit4 = 169,
    /// Weight 2 in team A's saved leader.
    TeamALeaderBit2 = 170,
    /// Weight 1 in team A's saved leader.
    TeamALeaderBit1 = 171,
    /// Weight 8 in team B's saved leader.
    TeamBLeaderBit8 = 172,
    /// Weight 4 in team B's saved leader.
    TeamBLeaderBit4 = 173,
    /// Weight 2 in team B's saved leader.
    TeamBLeaderBit2 = 174,
    /// Weight 1 in team B's saved leader.
    TeamBLeaderBit1 = 175,
    /// Only the first room-362 setup samples whether Sheena is present and sets this.
    /// Set allows team A's third member and the selectable three-plus-three layout;
    /// clear uses the initial two-person Lloyd/Colette exploration team with three
    /// companions on the circles. The value is a setup snapshot, not a live Sheena
    /// party-membership check. Room 361 uses it when restoring the six-member saved
    /// party.
    ThreeMemberTeamAEnabled = 185,
    /// Switching teams restores the chosen team's saved leader and sets this bit for
    /// team B or clears it for team A. The bit controls entry layouts and passages.
    /// Entering room 361 or canceling communication in room 366 also clears it, so it
    /// can differ from the current party.
    TeamBSelected = 187,
    /// This marks an arrival at the lower landing of room 368. Room 366 leads to the
    /// lower landing near Z 0 and room 367 to the middle landing at Z 2989. Both lead
    /// to the upper landing at Z 5965 and 5985 respectively. Room 368 checks each mark
    /// independently, selects its scenery and clears the mark.
    LowerLandingArrivalPending = 197,
    /// This marks an arrival at the upper landing of room 368. Room 366 leads to the
    /// lower landing near Z 0 and room 367 to the middle landing at Z 2989. Both lead
    /// to the upper landing at Z 5965 and 5985 respectively. Room 368 checks each mark
    /// independently, selects its scenery and clears the mark.
    UpperLandingArrivalPending = 199,
}

[Field0367Flag] {
    /// This marks an arrival at the middle landing of room 368. Room 366 leads to the
    /// lower landing near Z 0 and room 367 to the middle landing at Z 2989. Both lead
    /// to the upper landing at Z 5965 and 5985 respectively. Room 368 checks each mark
    /// independently, selects its scenery and clears the mark.
    MiddleLandingArrivalPending = 198,
    /// This marks an arrival at the upper landing of room 368. Room 366 leads to the
    /// lower landing near Z 0 and room 367 to the middle landing at Z 2989. Both lead
    /// to the upper landing at Z 5965 and 5985 respectively. Room 368 checks each mark
    /// independently, selects its scenery and clears the mark.
    UpperLandingArrivalPending = 199,
}

[Field0368Flag] {
    /// This marks an arrival at the lower landing of room 368. Room 366 leads to the
    /// lower landing near Z 0 and room 367 to the middle landing at Z 2989. Both lead
    /// to the upper landing at Z 5965 and 5985 respectively. Room 368 checks each mark
    /// independently, selects its scenery and clears the mark.
    LowerLandingArrivalPending = 197,
    /// This marks an arrival at the middle landing of room 368. Room 366 leads to the
    /// lower landing near Z 0 and room 367 to the middle landing at Z 2989. Both lead
    /// to the upper landing at Z 5965 and 5985 respectively. Room 368 checks each mark
    /// independently, selects its scenery and clears the mark.
    MiddleLandingArrivalPending = 198,
    /// This marks an arrival at the upper landing of room 368. Room 366 leads to the
    /// lower landing near Z 0 and room 367 to the middle landing at Z 2989. Both lead
    /// to the upper landing at Z 5965 and 5985 respectively. Room 368 checks each mark
    /// independently, selects its scenery and clears the mark.
    UpperLandingArrivalPending = 199,
}

[Field0380Flag] {
    /// Solo beginner and intermediate results in Meltokio 392 set this before returning
    /// to town. Room 380 checks coliseum, Zelos and story requirements for the Tokunaga
    /// and Seles follow-ups, then clears the bit even if no scene plays. Permanent
    /// class-clear flags are separate.
    ColiseumSoloResultEntryCheckPending = 1700,
}

[Field0390Flag, Field0391Flag] {
    /// Solo registration clears bits 161..168 and records the companion with the
    /// highest affinity among those present (IDs 2..9), independently of bonuses and
    /// the entrant. The encouragement scene pairs Lloyd with that companion and a
    /// matching non-Lloyd entrant with Lloyd. Cancellation and the end of the scene
    /// clear the bits. The scene may be unreachable in normal play.
    /// Affinity pick Colette (ID 2).
    ColetteColiseumAffinityPick = 161,
    /// Affinity pick Genis (ID 3).
    GenisColiseumAffinityPick = 162,
    /// Affinity pick Raine (ID 4).
    RaineColiseumAffinityPick = 163,
    /// Affinity pick Sheena (ID 5).
    SheenaColiseumAffinityPick = 164,
    /// Affinity pick Zelos (ID 6).
    ZelosColiseumAffinityPick = 165,
    /// Affinity pick Presea (ID 7).
    PreseaColiseumAffinityPick = 166,
    /// Affinity pick Regal (ID 8).
    RegalColiseumAffinityPick = 167,
    /// Affinity pick Kratos (ID 9).
    KratosColiseumAffinityPick = 168,
    /// Bits 170..177 record the debut entrant only. Room 390 selects the entrant,
    /// snapshots the party, removes the others and sets the bit, with the Zelos
    /// exception below. It sets coliseum progress to 3000 and transfers to 391. At
    /// 5000, room 391 restores that entrant and shows the need to save Kate before
    /// returning to 390. Regal precedes Presea in this group.
    LloydColiseumDebutEntrantSelected = 170,
    ColetteColiseumDebutEntrantSelected = 171,
    GenisColiseumDebutEntrantSelected = 172,
    RaineColiseumDebutEntrantSelected = 173,
    SheenaColiseumDebutEntrantSelected = 174,
    /// Zelos sets this bit before the party snapshot.
    ZelosColiseumDebutEntrantSelected = 175,
    RegalColiseumDebutEntrantSelected = 176,
    PreseaColiseumDebutEntrantSelected = 177,
}

[Field0392Flag] {
    /// Solo beginner and intermediate results in Meltokio 392 set this before returning
    /// to town. Room 380 checks coliseum, Zelos and story requirements for the Tokunaga
    /// and Seles follow-ups, then clears the bit even if no scene plays. Permanent
    /// class-clear flags are separate.
    ColiseumSoloResultEntryCheckPending = 1700,
}

[
    /// Meltokio 401/402 choose a banquet terrace companion explicitly or by highest
    /// affinity. Bits 1700..1706 select the terrace scene. Room 402 omits that
    /// companion from ordinary hall actors. The eighth selection branch also awards
    /// Kratos affinity.
    /// The first outfit conversation awards a title and sets its bit (1707..1713)
    /// for repeat dialogue. The aftermath in 399 clears both groups independently
    /// of permanent title ownership.
    Field0399Flag
] {
    /// The right upstairs door in Meltokio 399 sets this before entering room 400.
    /// Entry selects the scenery and exit. Leaving clears the mark and returns to 399
    /// at (292,396,425). Right and left follow local X. Each door's flag is checked
    /// independently.
    UpstairsRightRoomSelected = 180,
    /// The left upstairs door in Meltokio 399 sets this before entering room 400. Entry
    /// selects the scenery and exit. Leaving clears the mark and returns to 399 at
    /// (-287,396,425). Right and left follow local X. Each door's flag is checked
    /// independently. The Kate/Zelos prejudice conversation also requires this mark
    /// along with its quest and party conditions. That scene and an unused return path
    /// both clear it before returning. The permanent conversation mark is separate.
    UpstairsLeftRoomSelected = 181,
    ColetteBanquetTerraceCompanionSelected = 1700,
    GenisBanquetTerraceCompanionSelected = 1701,
    RaineBanquetTerraceCompanionSelected = 1702,
    SheenaBanquetTerraceCompanionSelected = 1703,
    ZelosBanquetTerraceCompanionSelected = 1704,
    PreseaBanquetTerraceCompanionSelected = 1705,
    RegalBanquetTerraceCompanionSelected = 1706,
    /// Awards FairLady.
    ColetteBanquetTitleConversationSeen = 1707,
    /// Awards EasterSunday.
    GenisBanquetTitleConversationSeen = 1708,
    /// Awards GlamorousBeauty.
    RaineBanquetTitleConversationSeen = 1709,
    /// Awards YouLookGreat.
    SheenaBanquetTitleConversationSeen = 1710,
    /// Awards Narcissist.
    ZelosBanquetTitleConversationSeen = 1711,
    /// Awards LittleMadam.
    PreseaBanquetTitleConversationSeen = 1712,
    /// Awards Dandy.
    RegalBanquetTitleConversationSeen = 1713,
}

[Field0400Flag] {
    /// The right upstairs door in Meltokio 399 sets this before entering room 400.
    /// Entry selects the scenery and exit. Leaving clears the mark and returns to 399
    /// at (292,396,425). Right and left follow local X. Each door's flag is checked
    /// independently.
    UpstairsRightRoomSelected = 180,
    /// The left upstairs door in Meltokio 399 sets this before entering room 400. Entry
    /// selects the scenery and exit. Leaving clears the mark and returns to 399 at
    /// (-287,396,425). Right and left follow local X. Each door's flag is checked
    /// independently. The Kate/Zelos prejudice conversation also requires this mark
    /// along with its quest and party conditions. That scene and an unused return path
    /// both clear it before returning. The permanent conversation mark is separate.
    UpstairsLeftRoomSelected = 181,
}

[Field0401Flag, Field0402Flag] {
    /// Meltokio 401/402 choose a banquet terrace companion explicitly or by highest
    /// affinity. Bits 1700..1706 select the terrace scene. Room 402 omits that
    /// companion from ordinary hall actors. The eighth selection branch also awards
    /// Kratos affinity.
    ColetteBanquetTerraceCompanionSelected = 1700,
    GenisBanquetTerraceCompanionSelected = 1701,
    RaineBanquetTerraceCompanionSelected = 1702,
    SheenaBanquetTerraceCompanionSelected = 1703,
    ZelosBanquetTerraceCompanionSelected = 1704,
    PreseaBanquetTerraceCompanionSelected = 1705,
    RegalBanquetTerraceCompanionSelected = 1706,
    /// The first outfit conversation awards a title and sets its bit (1707..1713)
    /// for repeat dialogue. The aftermath in 399 clears both groups independently
    /// of permanent title ownership.
    /// Awards FairLady.
    ColetteBanquetTitleConversationSeen = 1707,
    /// Awards EasterSunday.
    GenisBanquetTitleConversationSeen = 1708,
    /// Awards GlamorousBeauty.
    RaineBanquetTitleConversationSeen = 1709,
    /// Awards YouLookGreat.
    SheenaBanquetTitleConversationSeen = 1710,
    /// Awards Narcissist.
    ZelosBanquetTitleConversationSeen = 1711,
    /// Awards LittleMadam.
    PreseaBanquetTitleConversationSeen = 1712,
    /// Awards Dandy.
    RegalBanquetTitleConversationSeen = 1713,
}

[
    /// Room 411 tests the debut entrant bits from rooms 390/391 independently for
    /// Kate's rescue dialogue, with Regal at 176 and Presea at 177. Each set bit
    /// temporarily selects that character, then restores the saved party and
    /// leader. No branch clears the selection, so multiple bits repeat the staging.
    Field0411Flag
] {
    /// Room 411's event-test choice also sets this bit and sets KateRescueRoute to
    /// 5000, leaving the other entrant bits unchanged.
    LloydColiseumDebutEntrantSelected = 170,
    ColetteColiseumDebutEntrantSelected = 171,
    GenisColiseumDebutEntrantSelected = 172,
    RaineColiseumDebutEntrantSelected = 173,
    SheenaColiseumDebutEntrantSelected = 174,
    ZelosColiseumDebutEntrantSelected = 175,
    RegalColiseumDebutEntrantSelected = 176,
    PreseaColiseumDebutEntrantSelected = 177,
}

[Field0412Flag] {
    /// Ring-contact actor 200 toggles this cable-switch state and separately sets the
    /// permanent ToizeMineCartSwitchDiscovered flag. Entry restores the switch pose.
    /// When set, lift actor 101 takes the extra curved branch to (3004,3450,-150) and
    /// back before continuing its normal loop; when clear that detour is skipped.
    /// Dialogue 31/35/40 describes the split lift cable, old tunnel and lever. This is
    /// the current route setting, not discovery or a permanently opened route.
    Lift101BranchDetourEnabled = 150,
    /// Interaction with control actor 202 toggles this, light node moa_d00_light00 and
    /// rotating actor 203. Entry and the toggle both restore the same lift-101 duration
    /// table: clear uses 325/60/60/162/162/60/60/275/275/325, set uses
    /// 108/20/20/54/54/20/20/91/91/108. Preserve these exact rounded durations rather
    /// than deriving them by division. The route bit 150 is independent.
    Lift101FastModeEnabled = 151,
}

[Field0413Flag] {
    /// Room 413 entry sets scenery node moa_d01_light00 visible exactly when this bit is
    /// set and pauses control actor 105 while clear. Its interaction toggles the same
    /// node, actor animation and bit. This is that tunnel light/control state; the
    /// boulder trap, bombed obstacles and treasure milestones use separate flags.
    TunnelLight00Enabled = 152,
    /// Room 413 entry sets scenery node moa_d01_light01 visible exactly when this bit is
    /// set and pauses control actor 106 while clear. Its interaction toggles the same
    /// node, actor animation and bit. This is that tunnel light/control state; the
    /// boulder trap, bombed obstacles and treasure milestones use separate flags.
    TunnelLight01Enabled = 153,
}

[Field0425Flag] {
    /// The two story-11806000 approach triggers select the same Papal Knight
    /// confrontation. Record 5999 at Z 626/627 sets this for the lower staging with
    /// Lloyd at Z 628; record 5998 at Z 807 clears it for the upper staging with Lloyd
    /// at Z 807. This bit controls the camera and party placement. Battle victory and
    /// Presea's awakening are separate.
    PapalKnightSceneLowerApproachSelected = 170,
}

[Field0434Flag] {
    /// Record 301 denies knowing the child. On first inquiry it sets
    /// the side event counter to 130001 even if the counter was higher.
    LostChildDenialAtRecord301Heard = 1701,
    /// Record 302 objects to the child approaching the merchandise.
    /// Only the first inquiry increments the side event counter.
    LostChildProductsComplaintHeard = 1702,
    /// Record 203 asks the party to leave. Only the first inquiry
    /// increments the side event counter.
    LostChildDismissalAtRecord203Heard = 1703,
    /// Record 20 remarks on the child's appearance. Only the first
    /// inquiry increments the side event counter.
    LostChildDirtyChildRemarkHeard = 1704,
    /// Record 21 asks whether the child has ever bathed. Only the first
    /// inquiry increments the side event counter.
    LostChildBathComplaintHeard = 1705,
    /// Record 22 questions the child's permission to enter. Only the first
    /// inquiry increments the side event counter.
    LostChildEntryPermissionQuestionHeard = 1706,
    /// Record 23 complains about the smell. Only the first inquiry
    /// increments the side event counter.
    LostChildOdorComplaintHeard = 1707,
    /// Record 24 denies knowing the child's mother. Only the first
    /// inquiry increments the side event counter.
    LostChildMotherInquiryHeard = 1708,
    /// Record 25 warns the child against entering the Academy. Only
    /// the first inquiry increments the side event counter.
    LostChildAcademyEntryWarningHeard = 1709,
}

[Field0436Flag] {
    /// Records 58 and 59 share this response demanding the party take
    /// the child away. Only the first inquiry increments the side event counter.
    LostChildTakeHimAwayRemarkHeard = 1710,
    /// Record 20 suggests asking someone poor. Only the first inquiry
    /// increments the side event counter.
    LostChildAskSomeonePoorRemarkHeard = 1711,
    /// Record 21 increments the side event counter for its Meltokio-slums remark while
    /// bit 1712 is clear. It then sets 1713, leaving 1712 clear so the remark can count
    /// again.
    LostChildSlumsRemarkCountSuppressed = 1712,
    /// Record 21 sets 1713 after testing 1712. This suppresses the
    /// increment for the library-entry refusal in room 445.
    LibraryInquiryCountSuppressionMarked = 1713,
}

[Field0437Flag] {
    /// Sybak uses shared hall resource 438 for different layouts. This mode selects the
    /// lower entrance to room 437 at (-476,-347,2), room-439 door variants, and the
    /// passage to the hall selected by 163. Hall entry restores its own scenery, NPC
    /// group and passage records without consuming the selector. The relevant outer exit
    /// clears it; transitions between the 161/163 halls set one and clear the other. The
    /// 6003 transition is blocked at early story stages 10406000/10406500, so retain
    /// those guards and all independent mode tests.
    HallTo0437LowerSelected = 161,
    /// Sybak uses shared hall resource 438 for different layouts. This mode selects the
    /// upper entrance to room 437 at (-482,367,525) and room-440 door variants. Hall
    /// entry restores its own scenery, NPC group and passage records without consuming
    /// the selector. The relevant outer exit clears it; transitions between the 161/163
    /// halls set one and clear the other. The 6003 transition is blocked at early story
    /// stages 10406000/10406500, so retain those guards and all independent mode tests.
    HallTo0437UpperSelected = 162,
    /// Door event 6011 in hall 438 sets this before entering room 439. Each door
    /// independently selects scenery, collision and NPCs. Leaving clears the selector
    /// and returns to hall 438 at (85,65,2). Right, center and left follow the hall's
    /// local X. Hall layout bits are separate. The initial scholar-guided Key Crest
    /// visit from room 437 selects this variant together with hall bit 161. Room 439
    /// also checks it before playing its story scene.
    Room0439CenterDoorSelected = 172,
}

[
    /// Sybak hall 438 independently tests layout bits 161..163. Entry restores
    /// scenery, NPCs and passages without consuming the selection. Outer exits
    /// clear it. Transfers between halls 161 and 163 set one bit and clear the
    /// other. Stages 10406000/10406500 block transition 6003.
    /// Door events set separate selectors before entering rooms 439..441. Each room
    /// independently tests its scenery, collision and NPC variants. Exits clear the
    /// selector and return to 438. Left, center and right follow local X.
    Field0438Flag
] {
    /// Selects the lower entrance to room 437 at (-476,-347,2), room-439 door
    /// variants, and the passage to the hall selected by 163.
    HallTo0437LowerSelected = 161,
    /// Selects the upper entrance to room 437 at (-482,367,525) and room-440 door
    /// variants.
    HallTo0437UpperSelected = 162,
    /// Selects room 442 at (1065,9,400), room-441 door variants, and the passage to
    /// the hall selected by 161.
    HallTo0442Selected = 163,
    /// Event 6010 enters 439 and returns to (956,65,2). This variant also contains
    /// the Zircon storage pickup, gated by its separate story/unlock and inventory
    /// checks.
    Room0439RightDoorSelected = 171,
    /// Event 6011 enters 439 and returns to (85,65,2). The initial scholar-guided
    /// Key Crest visit from room 437 directly selects this variant together with
    /// hall bit 161; room 439 also tests it before its story-stage scene dispatch.
    Room0439CenterDoorSelected = 172,
    /// Event 6012 enters 439 and returns to (-736,65,2).
    Room0439LeftDoorSelected = 173,
    /// Event 6013 enters 440 and returns to (956,65,2).
    Room0440RightDoorSelected = 174,
    /// Event 6014 enters 440 and returns to (85,65,2).
    Room0440CenterDoorSelected = 175,
    /// Event 6015 enters 440 and returns to (-736,65,2).
    Room0440LeftDoorSelected = 176,
    /// Event 6016 enters 441 and returns to (956,65,2).
    Room0441RightDoorSelected = 177,
    /// Event 6017 enters 441 and returns to (85,65,2).
    Room0441CenterDoorSelected = 178,
    /// Event 6018 enters 441 and returns to (-736,65,2).
    Room0441LeftDoorSelected = 179,
}

[Field0439Flag] {
    /// Door event 6010 in hall 438 sets this before entering room 439. Each door
    /// independently selects scenery, collision and NPCs. Leaving clears the selector
    /// and returns to hall 438 at (956,65,2). Right, center and left follow the hall's
    /// local X. Hall layout bits are separate. This variant includes the Zircon storage
    /// pickup with its own story, unlock and inventory requirements.
    Room0439RightDoorSelected = 171,
    /// Door event 6011 in hall 438 sets this before entering room 439. Each door
    /// independently selects scenery, collision and NPCs. Leaving clears the selector
    /// and returns to hall 438 at (85,65,2). Right, center and left follow the hall's
    /// local X. Hall layout bits are separate. The initial scholar-guided Key Crest
    /// visit from room 437 selects this variant together with hall bit 161. Room 439
    /// also checks it before playing its story scene.
    Room0439CenterDoorSelected = 172,
    /// Door event 6012 in hall 438 sets this before entering room 439. Each door
    /// independently selects scenery, collision and NPCs. Leaving clears the selector
    /// and returns to hall 438 at (-736,65,2). Right, center and left follow the hall's
    /// local X. Hall layout bits are separate.
    Room0439LeftDoorSelected = 173,
}

[Field0440Flag] {
    /// Door event 6013 in hall 438 sets this before entering room 440. Each door
    /// independently selects scenery, collision and NPCs. Leaving clears the selector
    /// and returns to hall 438 at (956,65,2). Right, center and left follow the hall's
    /// local X. Hall layout bits are separate.
    Room0440RightDoorSelected = 174,
    /// Door event 6014 in hall 438 sets this before entering room 440. Each door
    /// independently selects scenery, collision and NPCs. Leaving clears the selector
    /// and returns to hall 438 at (85,65,2). Right, center and left follow the hall's
    /// local X. Hall layout bits are separate.
    Room0440CenterDoorSelected = 175,
    /// Door event 6015 in hall 438 sets this before entering room 440. Each door
    /// independently selects scenery, collision and NPCs. Leaving clears the selector
    /// and returns to hall 438 at (-736,65,2). Right, center and left follow the hall's
    /// local X. Hall layout bits are separate.
    Room0440LeftDoorSelected = 176,
}

[Field0441Flag] {
    /// Door event 6016 in hall 438 sets this before entering room 441. Each door
    /// independently selects scenery, collision and NPCs. Leaving clears the selector
    /// and returns to hall 438 at (956,65,2). Right, center and left follow the hall's
    /// local X. Hall layout bits are separate.
    Room0441RightDoorSelected = 177,
    /// Door event 6017 in hall 438 sets this before entering room 441. Each door
    /// independently selects scenery, collision and NPCs. Leaving clears the selector
    /// and returns to hall 438 at (85,65,2). Right, center and left follow the hall's
    /// local X. Hall layout bits are separate.
    Room0441CenterDoorSelected = 178,
    /// Door event 6018 in hall 438 sets this before entering room 441. Each door
    /// independently selects scenery, collision and NPCs. Leaving clears the selector
    /// and returns to hall 438 at (-736,65,2). Right, center and left follow the hall's
    /// local X. Hall layout bits are separate.
    Room0441LeftDoorSelected = 179,
}

[Field0442Flag] {
    /// Sybak uses shared hall resource 438 for different layouts. This mode selects room
    /// 442 at (1065,9,400), room-441 door variants, and the passage to the hall selected
    /// by 161. Hall entry restores its own scenery, NPC group and passage records
    /// without consuming the selector. The relevant outer exit clears it; transitions
    /// between the 161/163 halls set one and clear the other. The 6003 transition is
    /// blocked at early story stages 10406000/10406500, so retain those guards and all
    /// independent mode tests.
    HallTo0442Selected = 163,
}

[Field0445Flag] {
    /// The library-entry refusal increments the side event counter while 1713 is clear,
    /// then sets it. Room 436's record-21 remark also writes 1713 while testing 1712, so
    /// this bit does not prove the library conversation has already occurred.
    LostChildLibraryInquiryCountSuppressed = 1713,
}

[
    Field0447Flag,
    Field0448Flag,
    Field0449Flag,
    Field0450Flag,
    Field0452Flag,
] {
    /// Reaching a donation target in Luin rooms 447/449/452/455 sets this
    /// alongside LuinDonationGoalReached. Town exit event 1000 checks
    /// this request and advances the current LuinRebuilding stage once through
    /// 1600,2000,3000,10000,11000,12000,13000,100000,200000,300000,400000,500000,600000.
    /// The exit uses the current stage and leaves 199 set. At stage 600000 this
    /// exit does nothing. Only exits 455 and 456 can add a statue.
    RebuildingUpdateOnExitRequested = 199,
}

[Field0453Flag] {
    /// Reaching a donation target in Luin rooms 447/449/452/455 sets this
    /// alongside LuinDonationGoalReached. Town exit event 1000 checks
    /// this request and advances the current LuinRebuilding stage once through
    /// 1600,2000,3000,10000,11000,12000,13000,100000,200000,300000,400000,500000,600000.
    /// The exit uses the current stage and leaves 199 set. At stage 600000 this
    /// exit does nothing. Only exits 455 and 456 can add a statue.
    RebuildingUpdateOnExitRequested = 199,
    /// The Aifread actor-67 interaction sets this before dispatching any of its
    /// lease/errand/refusal branches. Entry in both Luin variants requires it clear to
    /// spawn Aifread alongside the other quest, inventory and Gald prerequisites. It
    /// suppresses reentry spawning until reset, without proving a successful errand.
    AifreadReentrySpawnSuppressed = 1701,
}

[Field0455Flag] {
    /// Reaching a donation target in Luin rooms 447/449/452/455 sets this
    /// alongside LuinDonationGoalReached. Town exit event 1000 checks
    /// this request and advances the current LuinRebuilding stage once through
    /// 1600,2000,3000,10000,11000,12000,13000,100000,200000,300000,400000,500000,600000.
    /// The exit uses the current stage and leaves 199 set. At stage 600000 it
    /// marks just the first missing statue in Sheena/Lloyd/Raine order.
    RebuildingUpdateOnExitRequested = 199,
}

[Field0456Flag] {
    /// Reaching a donation target in Luin rooms 447/449/452/455 sets this
    /// alongside LuinDonationGoalReached. Town exit event 1000 checks
    /// this request and advances the current LuinRebuilding stage once through
    /// 1600,2000,3000,10000,11000,12000,13000,100000,200000,300000,400000,500000,600000.
    /// The exit uses the current stage and leaves 199 set. At stage 600000 it
    /// marks just the first missing statue in Sheena/Lloyd/Raine order.
    RebuildingUpdateOnExitRequested = 199,
    /// The Aifread actor-67 interaction sets this before dispatching any of its
    /// lease/errand/refusal branches. Entry in both Luin variants requires it clear to
    /// spawn Aifread alongside the other quest, inventory and Gald prerequisites. It
    /// suppresses reentry spawning until reset, without proving a successful errand.
    AifreadReentrySpawnSuppressed = 1701,
}

[Field0466Flag] {
    /// The 466 low exit sets this before entering 467 at Z 0; its upper exit clears it
    /// before entering at Z 775. Room 468 also sets it before entering 467 at Z 345.
    /// Room 467 hides scenery nodes 40/41 when selected. Preserve the explicit latch
    /// rather than recomputing it from a modded position.
    Sewer0467LowerEntryLayoutSelected = 150,
    /// Using the Shrink ring in the Meltokio sewers sets bit 151, resets the transition
    /// counter and selects radius 14 and session mode 12. Exits and areas that restore
    /// normal size clear it and restore the usual radius and session state. Movement
    /// and passages use this bit independently of the ring setting and animation
    /// progress.
    PlayerShrinkEnabled = 151,
    /// Riding actor 3001 while shrunken in room 467 sets this before entering 466. Room
    /// 466 clears the request while attaching the player to actor 3705 for the rest of
    /// the ride. The arrival depends on which of two scene states is active.
    RideArrivalFrom0467Pending = 152,
    /// Sewer 466 sets bit 153 on the shrunken-player passage transfer to shared room
    /// 469. That entry selects the EXGemLv2 treasure passage (separate treasure flag
    /// 89), its treasure actor and its return trigger. Leaving clears the selector and
    /// returns to room 466. This is a passage variant, not an opened-treasure flag.
    EXGemLv2PassageSelected = 153,
    /// Sewer 466 sets bit 154 on the shrunken-player passage transfer to shared room
    /// 469. That entry selects the GreatAx treasure passage (separate treasure flag 93),
    /// its treasure actor and its return trigger. Leaving clears the selector and
    /// returns to room 466. This is a passage variant, not an opened-treasure flag.
    GreatAxPassageSelected = 154,
}

[Field0467Flag] {
    /// The 466 low exit sets this before entering 467 at Z 0; its upper exit clears it
    /// before entering at Z 775. Room 468 also sets it before entering 467 at Z 345.
    /// Room 467 hides scenery nodes 40/41 when selected. Preserve the explicit latch
    /// rather than recomputing it from a modded position.
    Sewer0467LowerEntryLayoutSelected = 150,
    /// Using the Shrink ring in the Meltokio sewers sets bit 151, resets the transition
    /// counter and selects radius 14 and session mode 12. Exits and areas that restore
    /// normal size clear it and restore the usual radius and session state. Movement
    /// and passages use this bit independently of the ring setting and animation
    /// progress.
    PlayerShrinkEnabled = 151,
    /// The shrunken-player ride on actor 3001 sets this before changing to 466. The
    /// destination consumes it for the continued ride and clears it; no material or
    /// object identity for the moving prop is inferred from its numeric resource slot.
    Sewer0466RideArrivalPending = 152,
    /// Sewer 467 sets bit 155 on the shrunken-player passage transfer to shared room
    /// 469. That entry selects the EXGemLv1 treasure passage (separate treasure flag
    /// 87), its treasure actor and its return trigger. Leaving clears the selector and
    /// returns to room 467. This is a passage variant, not an opened-treasure flag.
    EXGemLv1PassageSelected = 155,
}

[Field0468Flag] {
    /// The 466 low exit sets this before entering 467 at Z 0; its upper exit clears it
    /// before entering at Z 775. Room 468 also sets it before entering 467 at Z 345.
    /// Room 467 hides scenery nodes 40/41 when selected. Preserve the explicit latch
    /// rather than recomputing it from a modded position.
    Sewer0467LowerEntryLayoutSelected = 150,
    /// Using the Shrink ring in the Meltokio sewers sets bit 151, resets the transition
    /// counter and selects radius 14 and session mode 12. Exits and areas that restore
    /// normal size clear it and restore the usual radius and session state. Movement
    /// and passages use this bit independently of the ring setting and animation
    /// progress.
    PlayerShrinkEnabled = 151,
    /// Sewer 468 sets bit 156 on the shrunken-player passage transfer to shared room
    /// 469. That entry selects the Thunderbolt treasure passage (separate treasure flag
    /// 91), its treasure actor and its return trigger. Leaving clears the selector and
    /// returns to room 468. This is a passage variant, not an opened-treasure flag.
    ThunderboltPassageSelected = 156,
    /// Sewer 468 sets bit 157 on the shrunken-player passage transfer to shared room
    /// 469. That entry selects the CardOfLightning treasure passage (separate treasure
    /// flag 92), its treasure actor and its return trigger. Leaving clears the selector
    /// and returns to room 468. This is a passage variant, not an opened-treasure flag.
    CardOfLightningPassageSelected = 157,
}

[Field0469Flag] {
    /// Using the Shrink ring in the Meltokio sewers sets bit 151, resets the transition
    /// counter and selects radius 14 and session mode 12. Exits and areas that restore
    /// normal size clear it and restore the usual radius and session state. Movement
    /// and passages use this bit independently of the ring setting and animation
    /// progress.
    PlayerShrinkEnabled = 151,
    /// Sewer 466 sets bit 153 on the shrunken-player passage transfer to shared room
    /// 469. That entry selects the EXGemLv2 treasure passage (separate treasure flag
    /// 89), its treasure actor and its return trigger. Leaving clears the selector and
    /// returns to room 466. This is a passage variant, not an opened-treasure flag.
    EXGemLv2PassageSelected = 153,
    /// Sewer 466 sets bit 154 on the shrunken-player passage transfer to shared room
    /// 469. That entry selects the GreatAx treasure passage (separate treasure flag 93),
    /// its treasure actor and its return trigger. Leaving clears the selector and
    /// returns to room 466. This is a passage variant, not an opened-treasure flag.
    GreatAxPassageSelected = 154,
    /// Sewer 467 sets bit 155 on the shrunken-player passage transfer to shared room
    /// 469. That entry selects the EXGemLv1 treasure passage (separate treasure flag
    /// 87), its treasure actor and its return trigger. Leaving clears the selector and
    /// returns to room 467. This is a passage variant, not an opened-treasure flag.
    EXGemLv1PassageSelected = 155,
    /// Sewer 468 sets bit 156 on the shrunken-player passage transfer to shared room
    /// 469. That entry selects the Thunderbolt treasure passage (separate treasure flag
    /// 91), its treasure actor and its return trigger. Leaving clears the selector and
    /// returns to room 468. This is a passage variant, not an opened-treasure flag.
    ThunderboltPassageSelected = 156,
    /// Sewer 468 sets bit 157 on the shrunken-player passage transfer to shared room
    /// 469. That entry selects the CardOfLightning treasure passage (separate treasure
    /// flag 92), its treasure actor and its return trigger. Leaving clears the selector
    /// and returns to room 468. This is a passage variant, not an opened-treasure flag.
    CardOfLightningPassageSelected = 157,
}

[
    /// Lightning ring changers select one electricity color (150..152) and clear
    /// the others. Fire clears all three. Ring targets check the color
    /// independently of changer-used milestones. The debug menu can force
    /// Yellow/Red.
    /// Matching electricity removes the block and its separate collision actor when
    /// present. These scratch flags are independent of permanent stacked-block and
    /// approach flags.
    /// Dark-path transfers set exactly one of bits 196..199 and clear the others to
    /// select a passage in shared room 478. Directions name local coordinate
    /// groups. Either end admits entry. Ordinary exits clear all selectors. Falls
    /// retain one for the return layout and cinematic in room 475.
    Field0475Flag
] {
    BlueElectricitySelected = 150,
    YellowElectricitySelected = 151,
    RedElectricitySelected = 152,
    /// Blue electricity.
    Block301Destroyed = 157,
    /// Blue electricity.
    Block302Destroyed = 158,
    /// Blue electricity. Whether this affects actor 304 on re-entry is unknown.
    Block304Destroyed = 160,
    /// Yellow electricity.
    Block311Destroyed = 162,
    /// Yellow electricity.
    Block312Destroyed = 163,
    /// Red electricity.
    Block321Destroyed = 167,
    /// Red electricity.
    Block322Destroyed = 168,
    /// The debug menu option “Set necessary NPC talk ON” sets this bit along with the
    /// raised flag for rod 4112. Its effect in normal play is unknown.
    DebugNecessaryNpcTalkMarked = 170,
    /// On returning from any of the four dark-path falls, this bit skips the descending
    /// camera motion, rumble and release of actor 4301's temporary animation. What
    /// enables it is unknown.
    DarkPathFallCinematicSuppressed = 194,
    /// Passage near X 700, Y -3750.
    DarkPathLowerRightPassageSelected = 196,
    /// Passage near X -700, Y -3750.
    DarkPathLowerLeftPassageSelected = 197,
    /// Passage near X -700, Y 2160.
    DarkPathUpperLeftPassageSelected = 198,
    /// Passage near X 700, Y 2160.
    DarkPathUpperRightPassageSelected = 199,
}

[
    /// Lightning ring changers select one electricity color (150..152) and clear
    /// the others. Fire clears all three. Ring targets check the color
    /// independently of changer-used milestones. The debug menu can force
    /// Yellow/Red.
    /// One-time interactions reset the rod bone offset to zero, set the bit and
    /// install collision. Entry restores this raised layout. Clear bits start the
    /// bone at -230. Rods 101/102/106 have separate permanent flags.
    /// Matching electricity removes the block and sets the scratch bit. Entry omits
    /// it and restores associated collision state independently of machinery power
    /// and the rod-106 landing milestone.
    /// Dark-path transfers set exactly one of bits 196..199 and clear the others to
    /// select a passage in shared room 478. Directions name local coordinate
    /// groups. Either end admits entry. Ordinary exits clear all selectors. Falls
    /// retain one for the return layout and cinematic in room 475.
    Field0476Flag
] {
    BlueElectricitySelected = 150,
    YellowElectricitySelected = 151,
    RedElectricitySelected = 152,
    /// Installs collision actor 123.
    Rod103Raised = 172,
    /// Installs collision actor 124.
    Rod104Raised = 173,
    /// Installs collision actor 125.
    Rod105Raised = 174,
    /// Water electrified by raised rod 101 runs the controlled character's
    /// electric-shock response and records this bit. Attempting that dangerous rod later
    /// also reads it before the warning/response branches. The party's explanation uses
    /// a separate permanent flag.
    ElectrifiedWaterShockReactionSeen = 176,
    /// Blue electricity.
    Block301Destroyed = 177,
    /// Blue electricity.
    Block303Destroyed = 179,
    /// Blue electricity.
    Block304Destroyed = 180,
    /// Blue electricity.
    Block305Destroyed = 181,
    /// Blue electricity.
    Block306Destroyed = 182,
    /// Red electricity.
    Block321Destroyed = 184,
    /// Red electricity.
    Block322Destroyed = 185,
    /// After the water shock, inspecting rod 101 can prompt Genis and Raine to explain
    /// that raising the rod electrifies the water. Their conversation sets this bit so
    /// later attempts can use a shorter warning.
    Rod101WaterWarningHeard = 187,
    /// Passage near X 700, Y -3750.
    DarkPathLowerRightPassageSelected = 196,
    /// Passage near X -700, Y -3750.
    DarkPathLowerLeftPassageSelected = 197,
    /// Passage near X -700, Y 2160.
    DarkPathUpperLeftPassageSelected = 198,
    /// Passage near X 700, Y 2160.
    DarkPathUpperRightPassageSelected = 199,
}

[
    /// Dark-path transfers set exactly one of bits 196..199 and clear the others to
    /// select a passage in shared room 478. Directions name local coordinate
    /// groups. Either end admits entry. Ordinary exits clear all selectors. Falls
    /// retain one for the return layout and cinematic in room 475.
    Field0477Flag
] {
    /// The shared Lightning ring changers in 475/476 set bit 151 for Yellow electricity
    /// and clear it for the other settings. Room 477 tests it during Lightning-ring
    /// target handling; this is a current color selector, not a permanent ring-upgrade
    /// flag.
    YellowElectricitySelected = 151,
    /// With machinery-power flag clear, Lloyd, Genis and Raine discuss the huge inactive
    /// machine and a possible remote control apparatus, then set this bit. Later
    /// unpowered interactions show only the short not-on response; the powered-machine
    /// introduction is separate.
    UnpoweredMachineDiscussionSeen = 189,
    /// The machine result branch with local result 1 runs the first
    /// look-around/head-turn/exclamation sequence around the result-1 prop animation and
    /// sets this bit. Repeats still perform the result behavior and dialogue but omit
    /// those first reaction gestures. This does not mark the machinery puzzle solved.
    MachineResultReactionIntroduced = 191,
    /// Passage near X 700, Y -3750.
    DarkPathLowerRightPassageSelected = 196,
    /// Passage near X -700, Y -3750.
    DarkPathLowerLeftPassageSelected = 197,
    /// Passage near X -700, Y 2160.
    DarkPathUpperLeftPassageSelected = 198,
    /// Passage near X 700, Y 2160.
    DarkPathUpperRightPassageSelected = 199,
}

[
    /// Dark-path transfers set exactly one of bits 196..199 and clear the others to
    /// select a passage in shared room 478. Directions name local coordinate
    /// groups. Either end admits entry. Ordinary exits clear all selectors. Falls
    /// retain one for the return layout and cinematic in room 475.
    Field0478Flag
] {
    /// Passage near X 700, Y -3750.
    DarkPathLowerRightPassageSelected = 196,
    /// Passage near X -700, Y -3750.
    DarkPathLowerLeftPassageSelected = 197,
    /// Passage near X -700, Y 2160.
    DarkPathUpperLeftPassageSelected = 198,
    /// Passage near X 700, Y 2160.
    DarkPathUpperRightPassageSelected = 199,
}

[Field0479Flag] {
    /// The forest entry omits the bush-baby actor 201 and its introduction trigger after
    /// this latch is set. Trigger 6100 sets it at the start of the movement/emote
    /// sequence and removes the trigger. The model resource is shared with the later
    /// forest chase; this does not mark successful tracking or a permanent quest
    /// completion.
    BushBabyIntroductionTriggered = 199,
}

[Field0481Flag] {
    /// When forest 482 clears bit 190 during cleanup, it sets this request. Entering
    /// room 481 clears the request and displays “Lost sight of the bush baby.” This
    /// sequence may be unreachable in normal play.
    BushBabyLostNoticePending = 197,
}

[
    /// Known uses of shared session bits in Heimdall 0482.
    /// Cleanup clears bits 191, 192 and 193 with no other known effect. Whether this
    /// sequence occurs in normal play is unknown.
    Field0482Flag,
] {
    /// Unless bit 196 suppresses cleanup, this mark clears and enables the pending
    /// notice at 197. Room 481 clears 197 and displays “Lost sight of the bush baby.”
    /// What enables this mark is unknown.
    BushBabyLostNoticeEnabled = 190,
    /// With both 195 and 196 clear, this mark allows cleanup to remove touch triggers
    /// 6100 and actor 201, clearing the mark. A later check can also clear the mark
    /// without removing the actor.
    RetainedActor201CleanupEnabled = 194,
    /// This skips only removal of actor 201 and trigger 6100. With 196 clear, the later
    /// notice and state cleanup still run and clear 195.
    RetainedActor201CleanupSuppressed = 195,
    /// This preserves the current state by skipping both actor cleanup and the request
    /// to display the lost notice. What enables it is unknown.
    RetainedCleanupSuppressed = 196,
    /// When forest 482 clears bit 190 during cleanup, it sets this request. Entering
    /// room 481 clears the request and displays “Lost sight of the bush baby.” This
    /// sequence may be unreachable in normal play.
    BushBabyLostNoticePending = 197,
}

[Field0485Flag] {
    /// World region event 3 sets this before entering Triet 485. Triet entry checks it
    /// among the early Raine Sisterly Love prerequisites, then always clears it before
    /// returning control. It does not mean that the title event completed. Later Derris
    /// routes reuse this same session bit.
    WorldEntranceArrivalPending = 1749,
}

[Field0495Flag] {
    /// Latheon 497 sets this before returning to 495; the hidden-cave discussion in 495
    /// also sets it before reloading that room. Entry 495 uses auxiliary camera end
    /// distance 7500 instead of 5000 and transition value 3450 instead of 2300, then
    /// clears the bit. No additional waterfall/puzzle-completion state is implied.
    WideEntryCameraPending = 168,
}

[Field0497Flag] {
    /// Latheon 497 sets this before returning to 495; the hidden-cave discussion in 495
    /// also sets it before reloading that room. Entry 495 uses auxiliary camera end
    /// distance 7500 instead of 5000 and transition value 3450 instead of 2300, then
    /// clears the bit. No additional waterfall/puzzle-completion state is implied.
    Latheon0495WideEntryCameraPending = 168,
}

[
    /// Known uses of shared session bits in Tower of Salvation 0502.
    /// Both Derris-Kharlan exits clear bit 155. Its meaning here when set is unknown
    /// and may differ from other fields.
    Field0502Flag,
] {
    /// This bit selects the lower level in Derris. Rooms 131 and 132 have landings at Z
    /// 0/1004/2010, and hub 130 has corresponding scenery and camera bounds. Returning
    /// usually clears the other two bits. Some hub and portal entries set only this
    /// bit, so each level is checked independently. The lower level enables hub event
    /// 3000. The Sacred Stone portal from Salvation 152, the applicable Salvation
    /// 502/0530 route and the return from room 136 all select it.
    HubLowerLevelLayoutSelected = 161,
    /// Region 522 in room 502 stages Genis pointing out a giant transporter, Raine
    /// identifying it and Lloyd wondering whether it returns to the ground, then sets
    /// this and removes the trigger. Entry requires the bit clear before restoring the
    /// hint trigger. At story stage 21605000, leaving room 503 for 153 clears it so the
    /// hint can play again.
    GiantTransporterHintShown = 180,
    /// The 502 event entering the north end of 0530 sets this; the event entering its
    /// south end clears it. Bit 1749 selects the 0530 corridor connections: set means
    /// the north portal leads to Salvation 502 and south to Derris 129; clear means
    /// north to Derris 130 and south to Salvation 502. These are alternate routes, not
    /// disabled portals.
    DerrisKharlan0530RouteVia0129Selected = 1749,
}

[Field0503Flag] {
    /// Region 522 in room 502 stages Genis pointing out a giant transporter, Raine
    /// identifying it and Lloyd wondering whether it returns to the ground, then sets
    /// this and removes the trigger. Entry requires the bit clear before restoring the
    /// hint trigger. At story stage 21605000, leaving room 503 for 153 clears it so the
    /// hint can play again.
    GiantTransporterHintShown = 180,
}

[
    /// Room 505's Choose a floor menu maps bits 150..154 to 1F..5F. Selecting a
    /// marked floor fails. Success clears the other four bits, sets the chosen bit
    /// and swaps that floor's angels. Entry and menu changes use different
    /// story-stage limits for the angels. Each floor is checked independently.
    /// Floor 1 removes exit blocker 410 and floors 2..5 restore it.
    Field0505Flag
] {
    /// Entry at (-6,-273) also selects floor 1 without clearing other floor bits.
    /// The normal exit clears 150.
    ElevatorFloor1Selected = 150,
    ElevatorFloor2Selected = 151,
    ElevatorFloor3Selected = 152,
    ElevatorFloor4Selected = 153,
    ElevatorFloor5Selected = 154,
    /// Room 505's left passage 401 sets this before entering shared side room 506; its
    /// right passage 402 clears it. Room 506 returns to X -676 when set or +676 when
    /// clear. Floor 1 plus the left entrance enables the Apocalypse book. This is an
    /// entrance selector, separately from which elevator floor is selected and from the
    /// acquired Devil's Arm flag.
    SideRoomLeftEntranceSelected = 155,
}

[Field0506Flag] {
    /// Room 505's Choose a floor menu maps this bit to 1F. Selecting a marked floor
    /// fails. A successful choice clears the other four bits, sets the chosen bit and
    /// swaps that floor's angels. Each floor is checked independently. Entering at
    /// (-6,-273) also selects floor 1 without clearing other floor bits. The normal
    /// exit clears 150. Floor 1 removes exit blocker 410. Room 506 combines this with
    /// its left-side entrance marker to show the Apocalypse book.
    ElevatorFloor1Selected = 150,
    /// Room 505's left passage 401 sets this before entering shared side room 506; its
    /// right passage 402 clears it. Room 506 returns to X -676 when set or +676 when
    /// clear. Floor 1 plus the left entrance enables the Apocalypse book. This is an
    /// entrance selector, separately from which elevator floor is selected and from the
    /// acquired Devil's Arm flag.
    SideRoomLeftEntranceSelected = 155,
}

[
    /// Fire-mode contact lights the torch, creates its flame emitter and switches
    /// scenery nodes. Wind contact extinguishes it. Entry restores the recorded
    /// state. The inscription is readable only while lit. Set means lit and clear
    /// means extinguished except for the two inverted flags.
    Field0508Flag
] {
    /// Emitter 5700 records lighting only while obstruction actor 5000 is absent. A
    /// temporary flame can appear without setting this bit.
    Torch3000Lit = 150,
    /// Emitter 5701 records lighting only while obstruction actor 5001 is absent. A
    /// temporary flame can appear without setting this bit.
    Torch3001Lit = 151,
    /// Emitter 5702.
    Torch3002Lit = 152,
    /// Emitter 5703.
    Torch3003Lit = 153,
    /// Emitter 5704.
    Torch3004Lit = 154,
    /// Emitter 5705. Inverted, clear when lit and set when extinguished.
    Torch3005Extinguished = 155,
    /// Emitter 5708. Inverted, clear when lit and set when extinguished.
    Torch3008Extinguished = 158,
}

[Field0509Flag] {
    /// The five-windmill order 1,4,2,3,5 with the permanent seal-door flag clear spawns
    /// event 2001 and sets this request. Other checks clear it. Event 2000 tests it
    /// before opening the passage to field 510 and setting the distinct permanent
    /// door-open flag. A valid sequence leaves the request set.
    SealRoomDoorOpeningRequested = 165,
}

[
    /// Passages set their selectors before entering shared room 518. The return event
    /// checks each selector independently and clears it before returning. The default
    /// destination is room 518 itself. Upper and lower follow local Y.
    /// Gaoracchia passages set bits before entering shared room 514. Upper, middle
    /// and lower refer to local Y on the approach side. Room 514 independently
    /// tests each request, creates its blocker and collision layout, then clears
    /// the bit. The layout remains in place independently of permanent
    /// light-cleared barriers.
    Field0513Flag
] {
    /// Return to room 513 at (2825, 3906, -110).
    ReturnTo0513UpperPassageSelected = 150,
    /// Return to room 513 at (1371, -5195, -114).
    ReturnTo0513LowerPassageSelected = 151,
    /// Enter from 513 at (101, 3682, -35). This branch creates actor 711 and scales
    /// actor 710 without creating it.
    EntryFrom0513UpperPassagePending = 160,
    /// Enter from 513 at (63, 47, 30).
    EntryFrom0513MiddlePassagePending = 161,
    /// Enter from 513 at (71, -2809, 0).
    EntryFrom0513LowerPassagePending = 162,
}

[
    /// Gaoracchia passages set bits before entering shared room 514. Upper, middle
    /// and lower refer to local Y on the approach side. Room 514 independently
    /// tests each request, creates its blocker and collision layout, then clears
    /// the bit. The layout remains in place independently of permanent
    /// light-cleared barriers.
    Field0514Flag
] {
    /// Enter from 513 at (101, 3682, -35). This branch creates actor 711 and scales
    /// actor 710 without creating it.
    EntryFrom0513UpperPassagePending = 160,
    /// Enter from 513 at (63, 47, 30).
    EntryFrom0513MiddlePassagePending = 161,
    /// Enter from 513 at (71, -2809, 0).
    EntryFrom0513LowerPassagePending = 162,
    /// Enter from 515 at (3870, 2369, 181).
    EntryFrom0515UpperPassagePending = 163,
    /// Enter from 515 at (3900, -857, 122).
    EntryFrom0515MiddlePassagePending = 164,
    /// Enter from 515 at (3900, -3860, 73).
    EntryFrom0515LowerPassagePending = 165,
}

[
    /// Passages set their selectors before entering shared room 518. The return event
    /// checks each selector independently and clears it before returning. The default
    /// destination is room 518 itself. Upper and lower follow local Y.
    /// Gaoracchia passages set bits before entering shared room 514. Upper, middle
    /// and lower refer to local Y on the approach side. Room 514 independently
    /// tests each request, creates its blocker and collision layout, then clears
    /// the bit. The layout remains in place independently of permanent
    /// light-cleared barriers.
    Field0515Flag
] {
    /// Return to room 515 at (3341, 3092, 72).
    ReturnTo0515UpperPassageSelected = 152,
    /// Enter from 515 at (3870, 2369, 181).
    EntryFrom0515UpperPassagePending = 163,
    /// Enter from 515 at (3900, -857, 122).
    EntryFrom0515MiddlePassagePending = 164,
    /// Enter from 515 at (3900, -3860, 73).
    EntryFrom0515LowerPassagePending = 165,
}

[
    /// Passages set their selectors before entering shared room 518. The return event
    /// checks each selector independently and clears it before returning. The default
    /// destination is room 518 itself. Upper and lower follow local Y.
    Field0518Flag
] {
    /// Return to room 513 at (2825, 3906, -110).
    ReturnTo0513UpperPassageSelected = 150,
    /// Return to room 513 at (1371, -5195, -114).
    ReturnTo0513LowerPassageSelected = 151,
    /// Return to room 515 at (3341, 3092, 72).
    ReturnTo0515UpperPassageSelected = 152,
}

[
    /// The room checks each enemy's suppression bit before spawning actors 8200..8203.
    /// Contact records the actor ID and starts a battle. Only result 2 removes the
    /// actor, but every outcome sets the mark to prevent a spawn on next entry.
    /// Carrier 3002 sets the transfer request before crossing. Each destination
    /// consumes its own request and chooses the controller and camera states for that
    /// direction. A separate bit skips approach, attachment, motion and fade while
    /// still requesting and completing the transfer. It does not establish a previous
    /// ride.
    /// Room 521 marks the side in local X before calling an animal. One hit cracks
    /// the boulder. Both independent marks shatter blocker 3500 and let the little
    /// fish pass. Messages 201/203/205 distinguish blocking/shattered/cracked.
    /// Entry in 519/521 restores water-path scenery. Quest step 2000 or later
    /// bypasses the obstruction independently.
    Field0519Flag
] {
    Enemy8200RespawnSuppressed = 150,
    Enemy8201RespawnSuppressed = 151,
    Enemy8202RespawnSuppressed = 152,
    Enemy8203RespawnSuppressed = 153,
    /// Call from local X 2689 and move to X 1636 against the boulder.
    BoulderHitFromPositiveXMarked = 173,
    /// Call from local X -1191 and move to X 985 against the boulder.
    BoulderHitFromNegativeXMarked = 174,
    /// Carrier transfer between rooms 519 and 520.
    CarrierTransferBetween0519And0520Pending = 175,
    /// Carrier transfer between rooms 519 and 521.
    CarrierTransferBetween0519And0521Pending = 177,
    /// Using the ordinary passage between rooms 519 and 521 sets this before departure.
    /// Entry clears it and selects controller state 8 in room 519 or state 6 in room
    /// 521. Carrier travel between these rooms has a separate request.
    PassageTransferBetween0519And0521Pending = 178,
    /// Room 521 exit 2000 sets this at quest step 1900 before returning to 519 at
    /// (-2078,1544,316). Room 519 entry at that step consumes it to start event 4800.
    /// When set, the same bit skips the carrier departure animation from 519 to 520.
    /// The transfer request and trip still take place.
    FruitRouteArrivalFrom0521Marked = 180,
    /// Skip carrier departure animation from 519 to 521.
    CarrierDepartureTo0521Suppressed = 184,
    /// Rooms 519 and 521 hide the blue flower (actor 3201) while this bit is set. Room
    /// 521 clears it on entry, moves camera actor 90020 along the path, grows the
    /// flower from scale zero and returns to 519 at (-451,-227,0). Planting and
    /// possession of Blue Seed are separate.
    BlueFlowerCameraTourPending = 188,
}

[
    /// The room checks each enemy's suppression bit before spawning actors 8200..8203.
    /// Contact records the actor ID and starts a battle. Only result 2 removes the
    /// actor, but every outcome sets the mark to prevent a spawn on next entry.
    /// Carrier 3002 sets the transfer request before crossing. Each destination
    /// consumes its own request and chooses the controller and camera states for that
    /// direction. A separate bit skips approach, attachment, motion and fade while
    /// still requesting and completing the transfer. It does not establish a previous
    /// ride.
    Field0520Flag
] {
    Enemy8200RespawnSuppressed = 154,
    Enemy8201RespawnSuppressed = 155,
    Enemy8202RespawnSuppressed = 156,
    /// Also requires Ymir quest step 1100 or later.
    Enemy8203RespawnSuppressed = 157,
    /// Room 521 event 2011 sets this immediately before entering room 520 at
    /// (-2571,748,0). Room 520 clears it in each of four ordinary exits and in regions
    /// 1030/1031/1032. Any camera or collision effect is unknown.
    WestPassageArrivalFrom0521Marked = 170,
    /// At Ymir quest step 1600 the animal-call sequence knocks actor 3601 from
    /// (2259,626,762) down to Z -70, sets this mark and advances the step to 1700. Its
    /// dialogue identifies the unreachable Ymir Fruit and suggests help from the little
    /// fish. A separate flag tracks whether the party received the fruit.
    FruitKnockdownMarked = 171,
    /// Room 520 at quest step 1700 drops EncounterWorm actor 3900, waits for its event,
    /// moves the dangerous fish actor 3003 to (345,311,-50), starts event 4600, sets
    /// this mark and advances to 1710. Room 521 explicitly clears the same shared mark
    /// when its White Seed chest sequence advances to 1400. The lure mark alone
    /// establishes neither lasting distraction nor fruit delivery.
    WormLureMarked = 172,
    /// Carrier transfer between rooms 519 and 520.
    CarrierTransferBetween0519And0520Pending = 175,
    /// Carrier transfer between rooms 520 and 521.
    CarrierTransferBetween0520And0521Pending = 176,
    /// Room 520 exits 2021/2023 set this before entering 521 only at Ymir steps 1725 or
    /// 1800. Room 521 at 1725 tests it to run the fish-interception failure sequence,
    /// which resets the quest step to 1600; that branch does not clear the bit. At 1800
    /// entry instead unconditionally clears it and starts event 4103. Preserve this
    /// step-dependent protocol rather than treating the mark as successful fruit
    /// delivery or an always-consumed arrival request.
    FruitRouteArrivalFrom0520Marked = 179,
    /// Skip carrier departure animation from 520 to 519.
    CarrierDepartureTo0519Suppressed = 181,
    /// Skip carrier departure animation from 520 to 521.
    CarrierDepartureTo0521Suppressed = 182,
}

[
    /// The room checks each enemy's suppression bit before spawning actors 8200..8203.
    /// Contact records the actor ID and starts a battle. Only result 2 removes the
    /// actor, but every outcome sets the mark to prevent a spawn on next entry.
    /// Carrier 3002 sets the transfer request before crossing. Each destination
    /// consumes its own request and chooses the controller and camera states for that
    /// direction. A separate bit skips approach, attachment, motion and fade while
    /// still requesting and completing the transfer. It does not establish a previous
    /// ride.
    /// Room 521 marks the side in local X before calling an animal. One hit cracks
    /// the boulder. Both independent marks shatter blocker 3500 and let the little
    /// fish pass. Messages 201/203/205 distinguish blocking/shattered/cracked.
    /// Entry in 519/521 restores water-path scenery. Quest step 2000 or later
    /// bypasses the obstruction independently.
    Field0521Flag
] {
    Enemy8200RespawnSuppressed = 158,
    Enemy8201RespawnSuppressed = 159,
    Enemy8202RespawnSuppressed = 160,
    Enemy8203RespawnSuppressed = 161,
    /// Room 521 event 2011 sets this immediately before entering room 520 at
    /// (-2571,748,0). Room 520 clears it in each of four ordinary exits and in regions
    /// 1030/1031/1032. Any camera or collision effect is unknown.
    WestPassageArrivalFrom0521Marked = 170,
    /// Room 520 at quest step 1700 drops EncounterWorm actor 3900, waits for its event,
    /// moves the dangerous fish actor 3003 to (345,311,-50), starts event 4600, sets
    /// this mark and advances to 1710. Room 521 explicitly clears the same shared mark
    /// when its White Seed chest sequence advances to 1400. The lure mark alone
    /// establishes neither lasting distraction nor fruit delivery.
    WormLureMarked = 172,
    /// Call from local X 2689 and move to X 1636 against the boulder.
    BoulderHitFromPositiveXMarked = 173,
    /// Call from local X -1191 and move to X 985 against the boulder.
    BoulderHitFromNegativeXMarked = 174,
    /// Carrier transfer between rooms 520 and 521.
    CarrierTransferBetween0520And0521Pending = 176,
    /// Carrier transfer between rooms 519 and 521.
    CarrierTransferBetween0519And0521Pending = 177,
    /// Using the ordinary passage between rooms 519 and 521 sets this before departure.
    /// Entry clears it and selects controller state 8 in room 519 or state 6 in room
    /// 521. Carrier travel between these rooms has a separate request.
    PassageTransferBetween0519And0521Pending = 178,
    /// Room 520 exits 2021/2023 set this before entering 521 only at Ymir steps 1725 or
    /// 1800. Room 521 at 1725 tests it to run the fish-interception failure sequence,
    /// which resets the quest step to 1600; that branch does not clear the bit. At 1800
    /// entry instead unconditionally clears it and starts event 4103. Preserve this
    /// step-dependent protocol rather than treating the mark as successful fruit
    /// delivery or an always-consumed arrival request.
    FruitRouteArrivalFrom0520Marked = 179,
    /// Room 521 exit 2000 sets this at quest step 1900 before returning to 519 at
    /// (-2078,1544,316). Room 519 entry at that step consumes it to start event 4800.
    /// When set, the same bit skips the carrier departure animation from 519 to 520.
    /// The transfer request and trip still take place.
    FruitRouteArrivalFrom0521Marked = 180,
    /// Skip carrier departure animation from 521 to 520.
    CarrierDepartureTo0520Suppressed = 183,
    /// Skip carrier departure animation from 521 to 519.
    CarrierDepartureTo0519Suppressed = 185,
    /// From quest step 1500 onward, the room 521 passage sets this bit if clear before
    /// returning to 519 at (0,-436,0). It records passage use separately from pending
    /// transfer bit 178 and has no other known effect.
    PassageFrom0521To0519Marked = 187,
    /// Rooms 519 and 521 hide the blue flower (actor 3201) while this bit is set. Room
    /// 521 clears it on entry, moves camera actor 90020 along the path, grows the
    /// flower from scale zero and returns to 519 at (-451,-227,0). Planting and
    /// possession of Blue Seed are separate.
    BlueFlowerCameraTourPending = 188,
}

[
    /// After the Igaguri astral-body scene, each of seven companions increments
    /// the shared counter once while their conversation bit is clear. Repeat
    /// dialogue remains available. The third distinct conversation clears bits
    /// 1700..1707 and returns to Mizuho 326.
    Field0522Flag
] {
    /// When Wind, Light or Water Seal progress is 30000, entering camp room 522
    /// disables input, stops the music, heals the party, selects Lloyd and sets this
    /// bit. ColetteAngelProgress then determines the scene about insomnia after the
    /// first seal, loss of pain on the second night or Sheena's explanation of the two
    /// worlds. The bit marks the start of the sequence. Progress changes and return
    /// trips occur later.
    AngelNightCampSequenceStarted = 195,
    /// The first conversation with any of the seven sets this shared bit and awards
    /// the only +60 affinity bonus.
    IgaguriAftermathFirstConversationAffinityBonusClaimed = 1700,
    ColetteIgaguriAftermathConversationCounted = 1701,
    GenisIgaguriAftermathConversationCounted = 1702,
    RaineIgaguriAftermathConversationCounted = 1703,
    ZelosIgaguriAftermathConversationCounted = 1704,
    PreseaIgaguriAftermathConversationCounted = 1705,
    RegalIgaguriAftermathConversationCounted = 1706,
    KratosIgaguriAftermathConversationCounted = 1707,
}

[Field0530Flag] {
    /// This bit selects the lower level in Derris. Rooms 131 and 132 have landings at Z
    /// 0/1004/2010, and hub 130 has corresponding scenery and camera bounds. Returning
    /// usually clears the other two bits. Some hub and portal entries set only this
    /// bit, so each level is checked independently. The lower level enables hub event
    /// 3000. The Sacred Stone portal from Salvation 152, the applicable Salvation
    /// 502/0530 route and the return from room 136 all select it.
    HubLowerLevelLayoutSelected = 161,
    /// Entry chooses both end portals from this selector. Bit 1749 selects the 0530
    /// corridor connections: set means the north portal leads to Salvation 502 and south
    /// to Derris 129; clear means north to Derris 130 and south to Salvation 502. These
    /// are alternate routes, not disabled portals.
    RouteVia0129Selected = 1749,
}
}

scene_flags! { visit_scene_flag_bases;
[
    /// Dynamic block-transfer marks shared by hub 0130 and receiving room 0135.
    Field0130FlagBase,
] {
    /// Add block index 0..7 (hub actor 1000+index, receiver actor 3000+index). The hub
    /// marks the block at either inscription door. Room 0135 spawns the marked block
    /// and clears that request. Bit 172 selects the transfer side and clears after
    /// placing a block on the future side. Permanent block placement flags are
    /// separate.
    BlockTransferPending = 164,
}

[
    /// Dynamic block-transfer marks shared by hub 0130 and receiving room 0135.
    Field0135FlagBase,
] {
    /// Add block index 0..7. Entry spawns actor 3000+index for each marked block at X
    /// -1282 or 1282, then clears its mark. Placing a block on the future side clears
    /// transfer-side bit 172, so later queued blocks appear on the past side.
    BlockTransferPending = 164,
}

[
    /// Field-local flags for splitting the party into teams.
    Field0193FlagBase,
    /// Field-local flags for splitting the party into teams.
    Field0194FlagBase,
    /// Field-local flags for splitting the party into teams.
    Field0195FlagBase,
    /// Field-local flags for splitting the party into teams.
    Field0197FlagBase,
] {
    /// Iselia Ranch assignment bank. At 150 + character ID*3, clear/set of the first bit
    /// selects Reactor/Rescue Team. The next two bits encode slot 0..3 with weights 2/1.
    /// Team selection skips Sheena (ID 5). Affinity and rescue completion are separate.
    PartyAssignmentBank = 150,
}

[
    /// Field-local flags for splitting the party into teams.
    Field0210FlagBase,
    /// Field-local flags for splitting the party into teams.
    Field0211FlagBase,
    /// Field-local flags for splitting the party into teams.
    Field0214FlagBase,
    /// Field-local flags for splitting the party into teams.
    Field0215FlagBase,
    /// Field-local flags for splitting the party into teams.
    Field0216FlagBase,
    /// Field-local flags for splitting the party into teams.
    Field0217FlagBase,
] {
    /// At 150 + character ID * 3, clear selects team A and set selects team B.
    /// The next two bits encode slots 1–3 with weights 2 and 1. Asgard Ranch
    /// skips IDs 6, 7 and 8. Only IDs 6 and 7 overlap the saved
    /// leader in bits 168–171. Room 214 miswrites the low bit to 172.
    PartyAssignmentBank = 150,
}

[
    /// Field-local flags for splitting the party into teams.
    Field0361FlagBase,
    /// Field-local flags for splitting the party into teams.
    Field0362FlagBase,
    /// Field-local flags for splitting the party into teams.
    Field0366FlagBase,
] {
    /// Tower of Mana assignments start at 150 + character ID * 3. The first bit selects
    /// team A when clear or team B when set. The next two bits encode slots 1..3 with
    /// weights 2 and 1. Team selection skips IDs 6, 7 and 8 because their bits overlap
    /// the two saved leaders. Room 361 resets flags 150..179, including bits without
    /// character assignments.
    PartyAssignmentBank = 150,
}
}
