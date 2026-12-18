//! Meanings of shared flag bits in particular original field resources.
//! These are aliases for the same session bits, not separate scene storage.
//! `FieldNNNNFlag` is also the opt-in naming convention for cooked definitions.

/// Enumerate each field's aliases in their original script publication order.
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
    /// These exploration callbacks mark their indexed slot immediately before
    /// transferring to Nova's room 247. No reader of the marks is recovered in
    /// that room, and both exits always return to landmark 54. The names describe
    /// observed transfer provenance, not return selection, item receipt or event
    /// completion. Only the original observed slot writes are declared here.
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
    /// World events 94 (Sylvarant Sand Worm) and 337 (Tethealla item) share
    /// slot 31's mark. Both original callbacks transfer to room 247; this is
    /// neither proof of a won encounter nor an awarded item.
    Exploration31Caravan0247TransferMarked = 191,
    /// World event 53 sets this before entering Nova's caravan in room 243.
    /// Both exits use it to return to landmark 53.
    NovasCaravan53ReturnSelected = 192,
    /// World event 54 (the Triet caravan point) writes this before entering
    /// room 247. That room has no recovered reader and its two exits
    /// always return to landmark 54. This names the entry callback's write,
    /// without claiming a consumed return selector or permanent visit.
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
    /// The first return trigger calls Genis's Want to go back now scene only while this
    /// is clear; both taking the boat and staying longer set it. Reading sign actor 202
    /// (Up ahead: Thoda Geyser) also sets it without that question. When set the trigger
    /// instead creates the regular return record to dock 82. The name describes question
    /// suppression, not a completed boat trip or proof that the conversation played.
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
    /// Room 9's upper jug puzzle sets and reverses shared bit 152. Room 8 entry restores
    /// a scenery Z offset of 250 while clear; while set it chooses the offset/collision
    /// arrangement using the separate locked-block mark 154. Keep the jug state distinct
    /// from a permanent Water Seal milestone and retain the original independent
    /// restoration logic.
    UpperWaterJugTipped = 152,
    /// Room 9 marks this after movable block 6000 reaches its X-only right-socket
    /// condition. Room 8 entry, after the upper-jug branch, uses clear for Z offset 0
    /// with collision actors 200/201, or set for Z offset 200. This is the same shared
    /// block placement mark, not a second jug or a newly completed seal. Preserve its
    /// original dependency on the preceding 152 test.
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
    /// layout. Preserve the original X-only condition.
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
    /// restores the lower offset when set. The outbound handler to room 24 also sets it
    /// before leaving. This is the selected landing, not an enabled/permanently repaired
    /// lift; preserve all original motion and attachment calls.
    ElevatorLowerLandingSelected = 150,
}

[Field0013Flag] {
    /// Altamira 13's ELB elevator sets this when raising the platform and clears it when
    /// lowering; its debug UP/DOWN menu uses the same polarity. Entry restores Z offset
    /// 15 when set or -299+15 when clear, while the raising sequence targets offset 2.
    /// Keep that original restore-versus-motion offset difference and the independent
    /// actor-300/controlled-character positions.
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
    /// (-1968,3009,-60). There is no recovered literal reader in these Altamira rooms,
    /// so the name records the departure write rather than asserting a completed trip or
    /// an elevator setting.
    RailwayToEntranceDepartureMarked = 151,
}

[
    /// Altamira 16 records beach participants from either preselected companion
    /// word (0x0828/0x082c) or the direct beach-choice helper. The reward helper
    /// reads the selection and field 14 enables the corresponding beach actors.
    /// Participation alone does not establish title ownership.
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
    /// The bridge approach from room 75 selects this before entering shared crossing 77.
    /// Crossing entry independently restores that side's plank/scenery arrangement and
    /// initializes its progress counter to 4 and the opposite counter to 0. The
    /// crossing's two outward handlers clear both selectors on their actual field-exit
    /// branches; their internal repositioning branches retain them. This is a current
    /// crossing layout, separate from the permanent Bridge0076Entered flag. The room-78
    /// approach also selects the 0075-side layout while entering at Y 0, so the name
    /// does not assert arrival exclusively from room 75. Room 75's selected jump to 76
    /// also clears both bits. Keep its original choice fallthrough and subsequent calls.
    Bridge0075SideLayoutSelected = 150,
    /// The bridge approach from room 76 selects this before entering shared crossing 77.
    /// Crossing entry independently restores that side's plank/scenery arrangement and
    /// initializes its progress counter to 4 and the opposite counter to 0. The
    /// crossing's two outward handlers clear both selectors on their actual field-exit
    /// branches; their internal repositioning branches retain them. This is a current
    /// crossing layout, separate from the permanent Bridge0076Entered flag. Room 75's
    /// selected jump to 76 also clears both bits. Keep its original choice fallthrough
    /// and subsequent calls.
    Bridge0076SideLayoutSelected = 151,
    /// After Kate's bridge rescue, sub_659B sets the separate KateRescuedAtBridge story
    /// flag, then selects the left upstairs room layout before changing to Meltokio 400.
    /// That shared room tests bit 181 for its scenery/return door and the later
    /// Kate/Zelos conversation, and clears it on return to Meltokio 399 at
    /// (-287,396,425). This destination-layout alias is not a permanent rescue-complete
    /// flag.
    UpstairsLeftRoomSelected = 181,
}

[Field0076Flag] {
    /// The bridge approach from room 76 selects this before entering shared crossing 77.
    /// Crossing entry independently restores that side's plank/scenery arrangement and
    /// initializes its progress counter to 4 and the opposite counter to 0. The
    /// crossing's two outward handlers clear both selectors on their actual field-exit
    /// branches; their internal repositioning branches retain them. This is a current
    /// crossing layout, separate from the permanent Bridge0076Entered flag.
    Bridge0076SideLayoutSelected = 151,
}

[Field0077Flag] {
    /// The bridge approach from room 75 selects this before entering shared crossing 77.
    /// Crossing entry independently restores that side's plank/scenery arrangement and
    /// initializes its progress counter to 4 and the opposite counter to 0. The
    /// crossing's two outward handlers clear both selectors on their actual field-exit
    /// branches; their internal repositioning branches retain them. This is a current
    /// crossing layout, separate from the permanent Bridge0076Entered flag. The room-78
    /// approach also selects the 0075-side layout while entering at Y 0, so the name
    /// does not assert arrival exclusively from room 75.
    Bridge0075SideLayoutSelected = 150,
    /// The bridge approach from room 76 selects this before entering shared crossing 77.
    /// Crossing entry independently restores that side's plank/scenery arrangement and
    /// initializes its progress counter to 4 and the opposite counter to 0. The
    /// crossing's two outward handlers clear both selectors on their actual field-exit
    /// branches; their internal repositioning branches retain them. This is a current
    /// crossing layout, separate from the permanent Bridge0076Entered flag.
    Bridge0076SideLayoutSelected = 151,
}

[Field0078Flag] {
    /// The bridge approach from room 75 selects this before entering shared crossing 77.
    /// Crossing entry independently restores that side's plank/scenery arrangement and
    /// initializes its progress counter to 4 and the opposite counter to 0. The
    /// crossing's two outward handlers clear both selectors on their actual field-exit
    /// branches; their internal repositioning branches retain them. This is a current
    /// crossing layout, separate from the permanent Bridge0076Entered flag. The room-78
    /// approach also selects the 0075-side layout while entering at Y 0, so the name
    /// does not assert arrival exclusively from room 75.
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
    /// Dock 97's accepted boat choices set this before entering dock 82; the early paid
    /// branch separately checks and removes 200 Gald, while recognized-Chosen branches
    /// are free. Dock 82 entry tests it to run the departure helper, which clears it
    /// before cinematic 514 to Thoda Geyser room 6. This is a pending departure,
    /// separate from the fare/recognition flags and from returning from the island.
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
    /// Dock 97's accepted boat choices set this before entering dock 82; the early paid
    /// branch separately checks and removes 200 Gald, while recognized-Chosen branches
    /// are free. Dock 82 entry tests it to run the departure helper, which clears it
    /// before cinematic 514 to Thoda Geyser room 6. This is a pending departure,
    /// separate from the fare/recognition flags and from returning from the island.
    SightseeingBoatDeparturePending = 156,
}

[Field0111Flag, Field0112Flag] {
    /// Guidance 111/112 set bit 150 before their connecting passage transfer.
    /// Destination entry uses temporary actor 3000 while walking the controlled actor
    /// in; the helper clears the bit, restores the entrance trigger and returns control.
    /// Exterior-variant selectors 196/197/199 remain separate.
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
    /// Abbey 115/116 transfer helpers set this; entry walks clear it, restore the
    /// entrance touch trigger, and return control from temporary actor 3000.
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
    /// Field 125 sets this before entering 126; the destination selects Lloyd as leader
    /// and clears it. Party snapshot/removal is separate script code.
    LloydLeaderSelectionPending = 150,
}

[
    /// Darkness-mode contact with any light 2101..2105 calls sub_53D5 to restore
    /// all five and clear bits 151..155. It then sets the target bit, changes
    /// scenery and disables that ring contact. Nearby baby Shadows stop there only
    /// while the bit is clear. Extinguishing the light clears their matching
    /// obstacle reference. Entry restores the current selection.
    /// Darkness-mode contact with either linked block calls sub_5538 to reset all
    /// four pairs, marks the pair movable (156..159), replaces it with movable
    /// scenery and starts its monitor. The monitor records discrete positions and
    /// updates the coupled actor. Entry restores the pair's mode and applies its
    /// stored displacement only when movable. Each pair uses two consecutive bits
    /// with weights 150 and 300 for offsets 0,150,300,450.
    Field0126Flag
] {
    LloydLeaderSelectionPending = 150,
    Light2101Extinguished = 151,
    Light2102Extinguished = 152,
    Light2103Extinguished = 153,
    Light2104Extinguished = 154,
    Light2105Extinguished = 155,
    /// Monitor 4000. Introductory push helper sub_4607 also sets this before
    /// demonstrating the first pair.
    LinkedBlocks3101And3102Movable = 156,
    /// Monitor 4001.
    LinkedBlocks3103And3104Movable = 157,
    /// Monitor 4002.
    LinkedBlocks3105And3106Movable = 158,
    /// Monitor 4003. The 3107 branch sets this bit twice consecutively.
    LinkedBlocks3107And3108Movable = 159,
    /// Bits 160/161 restore 3101 at Y -45 + displacement and 3102 at Y -1715 -
    /// displacement. The monitor records all four offsets.
    LinkedBlocks3101And3102OffsetBit150 = 160,
    LinkedBlocks3101And3102OffsetBit300 = 161,
    /// Bits 162/163 restore 3103 at X -1125 - displacement and 3104 at X 2150 -
    /// displacement. Only the controlled Y -925 branch writes them.
    LinkedBlocks3103And3104OffsetBit150 = 162,
    LinkedBlocks3103And3104OffsetBit300 = 163,
    /// For bits 164/165, the first writer tests controlled X -1520 while 3105
    /// restores at X -2000. It tests Y -1715 last, but restoration gives -1245 -
    /// 450 = -1695. The other side tests actor 3106 at X -875.
    LinkedBlocks3105And3106OffsetBit150 = 164,
    LinkedBlocks3105And3106OffsetBit300 = 165,
    /// For bits 166/167, the first writer tests controlled X -1670 while 3107
    /// restores at X -1610. It records only 0,150,300. Restoration still handles
    /// both bits set as 450.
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
    /// Hub, corridor and room-135 passages set the layout before entering 133.
    /// Outward handlers clear it. Room 133 tests both layouts independently, each
    /// with its own scenery, collision, enemies and corridor exits. Chest save
    /// flags are separate.
    /// In Derris, bits 161..163 select landings at Z 0/1004/2010 in rooms 131/132
    /// and corresponding scenery and camera bounds in hub 130. Return handlers
    /// usually clear the other two bits. Some hub and portal entries set only one,
    /// so the script tests them independently. They track the current layout only.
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
    /// The hub's future-door transfer at X 1125 sets this; its past-door transfer at X
    /// -1125 clears it, alongside marking the transferred block by index at 164..171.
    /// Room 135 places a marked block at X 1282 when set or -1282 when clear, then
    /// clears the consumed block mark. The future branch also clears 172 inside that
    /// loop, so multiple queued blocks retain the original ordering-dependent behavior.
    /// It is a transfer-side selector, not a stone acquired or block permanently placed.
    FutureSideBlockTransferSelected = 172,
    /// Accepting the Sacred Stone return-to-destroyed-seal-room prompt clears this route
    /// selector, alongside the reused 150..199 bits. Bit 1749 selects the 0530 corridor
    /// connections: set means the north portal leads to Salvation 502 and south to
    /// Derris 129; clear means north to Derris 130 and south to Salvation 502. These are
    /// alternate routes, not disabled portals.
    DerrisKharlan0530RouteVia0129Selected = 1749,
}

[
    /// Passages set a selector before entering shared corridor 134. Its independent
    /// tests select scenery, collision and the return route. The return helper
    /// clears the bit. Each treasure has a separate opened flag.
    /// In Derris, bits 161..163 select landings at Z 0/1004/2010 in rooms 131/132
    /// and corresponding scenery and camera bounds in hub 130. Return handlers
    /// usually clear the other two bits. Some hub and portal entries set only one,
    /// so the script tests them independently. They track the current layout only.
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
    /// Passages set a selector before entering shared corridor 134. Its independent
    /// tests select scenery, collision and the return route. The return helper
    /// clears the bit. Each treasure has a separate opened flag.
    /// In Derris, bits 161..163 select landings at Z 0/1004/2010 in rooms 131/132
    /// and corresponding scenery and camera bounds in hub 130. Return handlers
    /// usually clear the other two bits. Some hub and portal entries set only one,
    /// so the script tests them independently. They track the current layout only.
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
    /// Passages set a selector before entering shared corridor 134. Its independent
    /// tests select scenery, collision and the return route. The return helper
    /// clears the bit. Each treasure has a separate opened flag.
    /// Hub, corridor and room-135 passages set the layout before entering 133.
    /// Outward handlers clear it. Room 133 tests both layouts independently, each
    /// with its own scenery, collision, enemies and corridor exits. Chest save
    /// flags are separate.
    /// In Derris, bits 161..163 select landings at Z 0/1004/2010 in rooms 131/132
    /// and corresponding scenery and camera bounds in hub 130. Return handlers
    /// usually clear the other two bits. Some hub and portal entries set only one,
    /// so the script tests them independently. They track the current layout only.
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
    /// Passages set a selector before entering shared corridor 134. Its independent
    /// tests select scenery, collision and the return route. The return helper
    /// clears the bit. Each treasure has a separate opened flag.
    /// Hub, corridor and room-135 passages set the layout before entering 133.
    /// Outward handlers clear it. Room 133 tests both layouts independently, each
    /// with its own scenery, collision, enemies and corridor exits. Chest save
    /// flags are separate.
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
    /// Hub, corridor and room-135 passages set the layout before entering 133.
    /// Outward handlers clear it. Room 133 tests both layouts independently, each
    /// with its own scenery, collision, enemies and corridor exits. Chest save
    /// flags are separate.
    Field0135Flag
] {
    /// EXGemLv4 chest at (-1246,1202,5).
    Room0133EXGemLv4LayoutSelected = 159,
    /// BlueShield chest at (-1246,1202,5).
    Room0133BlueShieldLayoutSelected = 160,
    /// The hub's future-door transfer at X 1125 sets this; its past-door transfer at X
    /// -1125 clears it, alongside marking the transferred block by index at 164..171.
    /// Room 135 places a marked block at X 1282 when set or -1282 when clear, then
    /// clears the consumed block mark. The future branch also clears 172 inside that
    /// loop, so multiple queued blocks retain the original ordering-dependent behavior.
    /// It is a transfer-side selector, not a stone acquired or block permanently placed.
    FutureSideBlockTransferSelected = 172,
}

[Field0136Flag] {
    /// The Derris hub/side-corridor protocol records the lower level layout in this bit.
    /// Side rooms 131/132 use landings at Z 0/1004/2010, while hub 130 uses
    /// corresponding lower/middle/upper scenery and camera bounds. Their return handlers
    /// usually clear the other two bits; several hub and portal entries set only this
    /// bit, so all original independent tests remain. The lower layout also enables hub
    /// event 3000 and is selected by the Sacred Stone portal from Salvation 152, the
    /// applicable Salvation 502/0530 route and the return from room 136.
    HubLowerLevelLayoutSelected = 161,
}

[
    /// Known uses of shared session bits in Altessa's House 0138.
    /// Unidentified bit 199 is cleared by the retained Ozette Cold departure at
    /// word PC 0x5E93. Its set-state meaning has not been recovered; it remains numeric.
    Field0138Flag,
    /// Known uses of shared session bits in Altessa's House 0139.
    /// Unidentified bit 198 is cleared by the retained recovery conversation at
    /// word PC 0x72CB. Its set-state meaning has not been recovered; it remains numeric.
    Field0139Flag,
] {
    /// The Alicia/Bryant discussion at Altessa's house ends at story 13601000 and sets
    /// this. At that story stage room 138 creates Mithos at (-645,1480,103) while room
    /// 139 skips his ordinary (-92,23,-3) placement. Those readers explicitly retain
    /// their story-stage guards; the mark is a temporary placement selector, not
    /// permanent absence or a completed Mithos quest.
    MithosRoom0138PlacementSelected = 180,
}

[Field0143Flag] {
    /// At Altessa attack-aftermath story stage 21904000, the Yuan conversation (messages
    /// 177..214) sets this after its dialogue. Its interaction handler uses this to
    /// avoid repeating that scene; the other aftermath conversations have independent
    /// marks. Each completion tests all three marks and advances to 21904100 only when
    /// all are set. Yuan's mark also suppresses his actor on re-entry, while the other
    /// two retain shorter repeat replies.
    YuanAttackAftermathConversationSeen = 150,
    /// At Altessa attack-aftermath story stage 21904000, the Altessa conversation
    /// (messages 215..224) sets this after its dialogue. Its interaction handler uses
    /// this to avoid repeating that scene; the other aftermath conversations have
    /// independent marks. Each completion tests all three marks and advances to 21904100
    /// only when all are set. Yuan's mark also suppresses his actor on re-entry, while
    /// the other two retain shorter repeat replies.
    AltessaAttackAftermathConversationSeen = 151,
    /// At Altessa attack-aftermath story stage 21904000, the Tabatha conversation
    /// (messages 225..230) sets this after its dialogue. Its interaction handler uses
    /// this to avoid repeating that scene; the other aftermath conversations have
    /// independent marks. Each completion tests all three marks and advances to 21904100
    /// only when all are set. Yuan's mark also suppresses his actor on re-entry, while
    /// the other two retain shorter repeat replies.
    TabathaAttackAftermathConversationSeen = 152,
}

[Field0152Flag] {
    /// The Derris hub/side-corridor protocol records the lower level layout in this bit.
    /// Side rooms 131/132 use landings at Z 0/1004/2010, while hub 130 uses
    /// corresponding lower/middle/upper scenery and camera bounds. Their return handlers
    /// usually clear the other two bits; several hub and portal entries set only this
    /// bit, so all original independent tests remain. The lower layout also enables hub
    /// event 3000 and is selected by the Sacred Stone portal from Salvation 152, the
    /// applicable Salvation 502/0530 route and the return from room 136.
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
    /// Contact on the barrier hit-target group 200..210 calls the removal helper: it
    /// scales visual actor 102 to zero X over 120 ticks, removes collision actor 103 and
    /// the hit-target actors, then sets this bit. Entry omits that barrier while set.
    /// The visual actor need not be despawned for the passage to be clear.
    Barrier102Cleared = 151,
}

[Field0169Flag] {
    /// Contact on the barrier hit-target group 200..221 calls the removal helper: it
    /// scales visual actor 102 to zero X over 120 ticks, removes collision actor 103 and
    /// the hit-target actors, then sets this bit. Entry omits that barrier while set.
    /// The visual actor need not be despawned for the passage to be clear.
    Barrier102Cleared = 152,
    /// Contact on the barrier hit-target group 300..310 calls the removal helper: it
    /// scales visual actor 104 to zero X over 120 ticks, removes collision actor 105 and
    /// the hit-target actors, then sets this bit. Entry omits that barrier while set.
    /// The visual actor need not be despawned for the passage to be clear.
    Barrier104Cleared = 153,
    /// The shared 400..419 contact helper sub_0E10 records this on hit 1. It returns
    /// through its common exit after marking a stage, so one contact does not fall
    /// through all stages. A subsequent hit while the second mark is set clears the
    /// barrier and records separate bit 156; the original marks remain set.
    Barrier106And108Hit1Marked = 154,
    /// The shared 400..419 contact helper sub_0E10 records this on hit 2. It returns
    /// through its common exit after marking a stage, so one contact does not fall
    /// through all stages. A subsequent hit while the second mark is set clears the
    /// barrier and records separate bit 156; the original marks remain set.
    Barrier106And108Hit2Marked = 155,
    /// A hit on target group 400..419 while the second-hit marker 155 is set scales
    /// visual actors 106 and 108 to zero X, removes passage collider 107 and the hit
    /// targets, then sets this. Entry restores the absent barrier from 156; hit-history
    /// bits 154/155 remain distinct.
    Barrier106And108Cleared = 156,
}

[Field0170Flag] {
    /// Contact on the barrier hit-target group 200..210 calls the removal helper: it
    /// scales visual actor 100 to zero X over 120 ticks, removes collision actor 101 and
    /// the hit-target actors, then sets this bit. Entry omits that barrier while set.
    /// The visual actor need not be despawned for the passage to be clear.
    Barrier100Cleared = 160,
    /// Contact on the barrier hit-target group 300..310 calls the removal helper: it
    /// scales visual actor 102 to zero X over 120 ticks, removes collision actor 103 and
    /// the hit-target actors, then sets this bit. Entry omits that barrier while set.
    /// The visual actor need not be despawned for the passage to be clear.
    Barrier102Cleared = 161,
    /// Contact on the barrier hit-target group 400..410 calls the removal helper: it
    /// scales visual actor 104 to zero X over 120 ticks, removes collision actor 105 and
    /// the hit-target actors, then sets this bit. Entry omits that barrier while set.
    /// The visual actor need not be despawned for the passage to be clear.
    Barrier104Cleared = 162,
}

[Field0171Flag] {
    /// Contact with controller target 101 records hit 1, changes the corresponding nodes
    /// on actor 100 and starts its feedback event. Each stage jumps to the common exit
    /// before testing the next, so separate contacts advance the sequence. A third
    /// contact changes the bridge mode via bit 165 rather than overwriting this history.
    Controller101Hit1Marked = 163,
    /// Contact with controller target 101 records hit 2, changes the corresponding nodes
    /// on actor 100 and starts its feedback event. Each stage jumps to the common exit
    /// before testing the next, so separate contacts advance the sequence. A third
    /// contact changes the bridge mode via bit 165 rather than overwriting this history.
    Controller101Hit2Marked = 164,
    /// The third controller-101 contact lowers scene node 0 by 690 Z, removes controller
    /// visual actor 100, restores the alternate scenery and creates its collision
    /// arrangement, then sets this. Entry, tilt helpers and passage-trigger monitors
    /// branch on this persistent bridge mode; the two tilt-state bits remain
    /// independent.
    BridgeLoweredModeEnabled = 165,
    /// This bit contributes 1 to the bridge tilt selector held in 166/167. Before
    /// lowered mode, state 0 reads the original working word at 0x081C for its X
    /// rotation; states 1/2 restore -35/+35 degrees. Keep that working-word read rather
    /// than substituting a literal zero. In lowered mode, states 0/1/2 restore
    /// paired-node X rotations +35/0/+35, with different collision and passage triggers.
    /// Thus the bit is a selector component, not an unconditional positive/negative
    /// angle. Normal tilt/reset helpers set one bit or clear both; retained helper
    /// unused_2B05 also writes this state.
    BridgeTiltStateBit1 = 166,
    /// This bit contributes 2 to the bridge tilt selector held in 166/167. Before
    /// lowered mode, state 0 reads the original working word at 0x081C for its X
    /// rotation; states 1/2 restore -35/+35 degrees. Keep that working-word read rather
    /// than substituting a literal zero. In lowered mode, states 0/1/2 restore
    /// paired-node X rotations +35/0/+35, with different collision and passage triggers.
    /// Thus the bit is a selector component, not an unconditional positive/negative
    /// angle. Normal tilt/reset helpers set one bit or clear both; retained helper
    /// unused_2B05 also writes this state.
    BridgeTiltStateBit2 = 167,
}

[Field0193Flag, Field0197Flag] {
    /// Iselia room 194 encodes each character at 150 + ID*3. Its UI labels arrays
    /// 0x0880 and 0x0888 Reactor Team and Rescue Team (messages 164/166). The
    /// encoder clears the first bit for reactor and sets it for rescue. The next
    /// two bits encode slot 0..3 with weights 2/1. The decoder skips Sheena (ID 5).
    /// Rooms 193/197 use team selection to mask affinity candidates and stage the
    /// party and dialogue. These bits alone establish neither affinity nor presence
    /// nor a completed rescue.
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
    /// Approach trigger 600 sets this immediately before the shared Neil meeting. Helper
    /// sub_0649 reads it to position Lloyd and companions for that approach, clears it,
    /// removes all three approach triggers and enters room 200. It selects scene staging
    /// rather than quest completion.
    NeilMeetingApproach600Pending = 150,
    /// Approach trigger 601 sets this immediately before the shared Neil meeting. Helper
    /// sub_0649 reads it to position Lloyd and companions for that approach, clears it,
    /// removes all three approach triggers and enters room 200. It selects scene staging
    /// rather than quest completion.
    NeilMeetingApproach601Pending = 151,
    /// Approach trigger 602 sets this immediately before the shared Neil meeting. Helper
    /// sub_0649 reads it to position Lloyd and companions for that approach, clears it,
    /// removes all three approach triggers and enters room 200. It selects scene staging
    /// rather than quest completion.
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
    /// The return-to-Palmacosta choice sets the Dorr-route global to 1000 and this bit
    /// after the party agrees to question Dorr and leave Neil watching the ranch. No
    /// literal reader in room 200 establishes a later completion meaning.
    DorrReturnChoiceMarked = 154,
}

[Field0201Flag] {
    /// The Radar ring-station handler tests this latch and calls the introduction only
    /// while clear. The helper sets it before Lloyd notices the changed surroundings and
    /// Raine explains seeing otherwise invisible things. It marks the introduction being
    /// started, not current radar activation or a persistent visited state.
    RadarIntroductionStarted = 176,
}

[
    /// Entry restores paths and locked blocks in room 202. Enabling a path creates
    /// its scene actor, removes the blocking collision actors and sets its bit.
    /// Reversing the path removes the scene actor, restores collision and clears
    /// the bit. Actor 1013 handles the all-paths-off layout separately.
    /// Monitor 5100 replaces each block at a socket with its fixed collision actor
    /// and sets the corresponding bit. The script tests each block and socket
    /// independently. Socket directions refer to the local coordinate cross.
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
    /// Retained unused_13C3 creates dummy target actor 2000 and event 5010 only while
    /// this bit is clear. Its interaction removes the actor without a normal item grant.
    /// No literal setter here establishes that a treasure was collected or that this
    /// unused helper runs in normal play.
    Target2000Suppressed = 163,
}

[
    /// The room-206 radar helper creates an ambush actor only if its bit is clear
    /// and the local selector matches. Each starts formation 20 in arena 79. No
    /// literal setter records ambush defeat here.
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
    /// also depend on this bit. None of these readers clear it.
    PassageTo0210UnlockMessageShown = 189,
}

[
    /// Asgard stores each team assignment at 150 + character ID * 3. The first
    /// bit selects team A when clear or B when set. The next two bits have
    /// weights 2 and 1 for slots 1 through 3. Initializers and debug presets
    /// write the bits. Room 215 decodes the team arrays, skipping IDs 6, 7
    /// and 8, including Regal's debug assignment.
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
    /// The decoder skips IDs 6, 7 and 8. Only the triplets for IDs 6 and 7
    /// overlap the saved leader in bits 168–171.
    RestoredFieldLeaderBit8 = 168,
    /// This bit contributes weight 1 to the field leader restored in room 215.
    /// The decoder skips IDs 6, 7 and 8. Only the triplets for IDs 6 and 7
    /// overlap the saved leader in bits 168–171.
    RestoredFieldLeaderBit1 = 171,
    /// The actor_100 debug preset sets 174, the team bit for Regal at
    /// 150 + 8 * 3. Room 215 skips ID 8 when decoding team assignments.
    RegalTeamBit = 174,
    KratosSlotBit2 = 178,
    KratosSlotBit1 = 179,
}

[Field0213Flag] {
    /// Entry offsets scenery door panels 42/43 by +100/-100 when this bit is set. The
    /// three outward passage handlers restore both offsets to zero and clear it. No
    /// literal setter here establishes a separate quest milestone.
    DoorPanels42And43Open = 182,
    /// The ring changer calls the introduction while this bit is clear. The helper sets
    /// it before Lloyd explains that the increased fire can reach farther; it is
    /// separate from the current ring mode and the six target flags.
    LongRangeFireIntroductionStarted = 186,
    /// Long-range fire hitting target 400 hides the corresponding scenery node, disables
    /// ring contact, removes emitter 9100, and sets bit 190. Entry restores the cleared
    /// state. When all six target bits are set, the shared helper removes the remaining
    /// blockers and advances Asgard progress to 3020.
    LongRangeFireTarget400Cleared = 190,
    /// Long-range fire hitting target 401 hides the corresponding scenery node, disables
    /// ring contact, removes emitter 9101, and sets bit 191. Entry restores the cleared
    /// state. When all six target bits are set, the shared helper removes the remaining
    /// blockers and advances Asgard progress to 3020.
    LongRangeFireTarget401Cleared = 191,
    /// Long-range fire hitting target 402 hides the corresponding scenery node, disables
    /// ring contact, removes emitter 9102, and sets bit 192. Entry restores the cleared
    /// state. When all six target bits are set, the shared helper removes the remaining
    /// blockers and advances Asgard progress to 3020.
    LongRangeFireTarget402Cleared = 192,
    /// Long-range fire hitting target 403 hides the corresponding scenery node, disables
    /// ring contact, removes emitter 9103, and sets bit 193. Entry restores the cleared
    /// state. When all six target bits are set, the shared helper removes the remaining
    /// blockers and advances Asgard progress to 3020.
    LongRangeFireTarget403Cleared = 193,
    /// Long-range fire hitting target 404 hides the corresponding scenery node, disables
    /// ring contact, removes emitter 9104, and sets bit 194. Entry restores the cleared
    /// state. When all six target bits are set, the shared helper removes the remaining
    /// blockers and advances Asgard progress to 3020.
    LongRangeFireTarget404Cleared = 194,
    /// Long-range fire hitting target 405 hides the corresponding scenery node, disables
    /// ring contact, removes emitter 9105, and sets bit 195. Entry restores the cleared
    /// state. When all six target bits are set, the shared helper removes the remaining
    /// blockers and advances Asgard progress to 3020.
    LongRangeFireTarget405Cleared = 195,
}

[Field0214Flag] {
    /// Asgard room 215 restores the saved field leader from 168..171 with weights
    /// 8/4/2/1. Room 214 saves the selected leader into those shared bits; this bit
    /// contributes 8. Its original low-bit branch sets 172 rather than 171, or clears
    /// 170 rather than 171. Retain that mismatch and the decoder's unchanged use of 171.
    /// The lone write to 172 is named separately for its misdirected save operation;
    /// it is not the decoder's low bit and these names do not repair the save.
    RestoredFieldLeaderBit8 = 168,
    /// Asgard room 215 restores the saved field leader from 168..171 with weights
    /// 8/4/2/1. Room 214 saves the selected leader into those shared bits; this bit
    /// contributes 4. Its original low-bit branch sets 172 rather than 171, or clears
    /// 170 rather than 171. Retain that mismatch and the decoder's unchanged use of 171.
    /// The lone write to 172 is named separately for its misdirected save operation;
    /// it is not the decoder's low bit and these names do not repair the save.
    RestoredFieldLeaderBit4 = 169,
    /// Asgard room 215 restores the saved field leader from 168..171 with weights
    /// 8/4/2/1. Room 214 saves the selected leader into those shared bits; this bit
    /// contributes 2. Its original low-bit branch sets 172 rather than 171, or clears
    /// 170 rather than 171. Retain that mismatch and the decoder's unchanged use of 171.
    /// The lone write to 172 is named separately for its misdirected save operation;
    /// it is not the decoder's low bit and these names do not repair the save.
    RestoredFieldLeaderBit2 = 170,
    /// Room 214 event_2_1771_r3 tests the captured leader ID modulo 2, then sets
    /// 172 on the true path. The false path clears 170 instead, and room 215
    /// restores weight 1 from 171. This alias describes only the observed
    /// misdirected write, not a working low-bit encoding or a corrected address.
    /// No reader or matching clear of 172 is recovered in this team protocol.
    LeaderLowBitSaveMiswrite = 172,
}

[Field0215Flag] {
    /// This bit contributes weight 8 to the field leader restored in room 215.
    /// The decoder skips IDs 6, 7 and 8. Only the triplets for IDs 6 and 7
    /// overlap the saved leader in bits 168–171.
    RestoredFieldLeaderBit8 = 168,
    /// This bit contributes weight 4 to the field leader restored in room 215.
    /// The decoder skips IDs 6, 7 and 8. Only the triplets for IDs 6 and 7
    /// overlap the saved leader in bits 168–171.
    RestoredFieldLeaderBit4 = 169,
    /// This bit contributes weight 2 to the field leader restored in room 215.
    /// The decoder skips IDs 6, 7 and 8. Only the triplets for IDs 6 and 7
    /// overlap the saved leader in bits 168–171.
    RestoredFieldLeaderBit2 = 170,
    /// This bit contributes weight 1 to the field leader restored in room 215.
    /// The decoder skips IDs 6, 7 and 8. Only the triplets for IDs 6 and 7
    /// overlap the saved leader in bits 168–171.
    RestoredFieldLeaderBit1 = 171,
    /// The left sliding-section helper toggles this bit and its scenery layout. Set
    /// places collision/section actor 3000 at X -607; clear places it at X -1247. Entry
    /// restores the matching position. Inward describes local movement toward the middle
    /// without inferring a world-map direction or treating either position as
    /// completion.
    LeftSlidingSectionInward = 183,
    /// The right sliding-section helper toggles this bit and its scenery layout. Set
    /// places collision/section actor 3001 at X 2840; clear places it at X 3480. Entry
    /// restores the matching position. Inward describes local movement toward the middle
    /// without inferring a world-map direction or treating either position as
    /// completion.
    RightSlidingSectionInward = 184,
    /// Entry in 215 at Asgard progress 3200 marks this. Room 208 uses it with progress
    /// <=3200 to switch from its initial four scenery blocks to the alternate
    /// three-block layout plus movable block 213; later progress also selects the
    /// alternate layout independently. This is a layout selector, not a permanent visit
    /// flag.
    EntranceAlternateBlockLayoutSelected = 185,
    /// The support-team helper for switch record 4000 marks this and checks the other
    /// switch. Dialogue identifies the remaining opposite-side switch; entry restores
    /// its scenery/trigger state. Once both are marked at the applicable stage, the
    /// helpers rejoin the teams and restore the encoded leader.
    LeftSupportSwitchActivated = 187,
    /// The support-team helper for switch record 4003 marks this and checks the other
    /// switch. Dialogue identifies the remaining opposite-side switch; entry restores
    /// its scenery/trigger state. Once both are marked at the applicable stage, the
    /// helpers rejoin the teams and restore the encoded leader.
    RightSupportSwitchActivated = 188,
    /// On the first passage from room 215 to 210, event 6006 displays
    /// “Lock disengaged.” and sets this bit before changing field.
    /// Subsequent traversals skip the message.
    PassageTo0210UnlockMessageShown = 189,
}

[
    /// Asgard stores each team assignment at 150 + character ID * 3. The first
    /// bit selects team A when clear or B when set. The next two bits have
    /// weights 2 and 1 for slots 1 through 3. Initializers and debug presets
    /// write the bits. Room 215 decodes the team arrays, skipping IDs 6, 7
    /// and 8, including Regal's debug assignment.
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
    /// The decoder skips IDs 6, 7 and 8. Only the triplets for IDs 6 and 7
    /// overlap the saved leader in bits 168–171.
    RestoredFieldLeaderBit8 = 168,
    /// This bit contributes weight 1 to the field leader restored in room 215.
    /// The decoder skips IDs 6, 7 and 8. Only the triplets for IDs 6 and 7
    /// overlap the saved leader in bits 168–171.
    RestoredFieldLeaderBit1 = 171,
    /// The actor_100 debug preset sets 174, the team bit for Regal at
    /// 150 + 8 * 3. Room 215 skips ID 8 when decoding team assignments.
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
    /// 1302000 entry restores offset 0 while clear or -250 plus the passage while set;
    /// later story stages independently restore the open layout. Preserve the two
    /// separate bits and their original horizontal translation.
    SealEntranceSlabRetracted = 151,
}

[Field0220Flag] {
    /// Retained region event 5051 sets this, removes its own trigger and installs
    /// boundary 5050; crossing 5050 clears it and reinstalls 5051. The two original
    /// boundaries use their distinct coordinates. The retained ring-contact handler
    /// initializes word 0x08B0 and tests this but has no further game action on either
    /// path. This names the observed boundary latch only, without inventing a live
    /// puzzle effect.
    Boundary5051SideMarked = 152,
}

[Field0226Flag] {
    /// Island Ranch 227 restores lower elevator actor 300 at Z 3530 when this bit alone
    /// is selected among 150..152. Its first ascent sets it; returning from 228 sets it
    /// and clears 151/152. The zero selection restores the bottom landing. This is
    /// platform position, not a floor-unlocked milestone.
    LowerElevatorMiddleLandingSelected = 150,
    /// Island Ranch 227 restores lower elevator actor 300 at Z 7870 when this bit alone
    /// is selected among 150..152; the passage level is Z 7970. The ascent after the
    /// revolt and return from room 229 set it and clear 150. The original differing
    /// platform/passage heights remain unchanged.
    LowerElevatorUpperLandingSelected = 151,
}

[Field0227Flag] {
    /// Island Ranch 227 restores lower elevator actor 300 at Z 3530 when this bit alone
    /// is selected among 150..152. Its first ascent sets it; returning from 228 sets it
    /// and clears 151/152. The zero selection restores the bottom landing. This is
    /// platform position, not a floor-unlocked milestone.
    LowerElevatorMiddleLandingSelected = 150,
    /// Island Ranch 227 restores lower elevator actor 300 at Z 7870 when this bit alone
    /// is selected among 150..152; the passage level is Z 7970. The ascent after the
    /// revolt and return from room 229 set it and clear 150. The original differing
    /// platform/passage heights remain unchanged.
    LowerElevatorUpperLandingSelected = 151,
    /// All three lower-elevator restoration branches in Island Ranch 227 require this
    /// bit clear. No recovered normal setter establishes a fourth landing; the debug
    /// down-reset and return from room 228 clear it. The alias names only suppression of
    /// actor/layout restoration, not a puzzle completion or reserved floor.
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
    /// After all four room-228 switches are pressed, helper sub_0678 sets this at the
    /// start of the prisoner escape/Desian distraction scene. Room 228 restores the
    /// opened scene layout; room 227 allows the lower elevator ascent to its upper
    /// landing. The bit is set before the cinematic finishes.
    PrisonerRevoltStarted = 157,
    /// The first change to Sound ring mode calls sub_116F, which sets this before Lloyd,
    /// Raine and Genis discuss the machinery resonating with the ring as a key. It gates
    /// the introduction, separately from the actual ring mode.
    SoundRingIntroductionStarted = 170,
}

[Field0228Flag] {
    /// Island Ranch 227 restores lower elevator actor 300 at Z 3530 when this bit alone
    /// is selected among 150..152. Its first ascent sets it; returning from 228 sets it
    /// and clears 151/152. The zero selection restores the bottom landing. This is
    /// platform position, not a floor-unlocked milestone.
    LowerElevatorMiddleLandingSelected = 150,
    /// Island Ranch 227 restores lower elevator actor 300 at Z 7870 when this bit alone
    /// is selected among 150..152; the passage level is Z 7970. The ascent after the
    /// revolt and return from room 229 set it and clear 150. The original differing
    /// platform/passage heights remain unchanged.
    LowerElevatorUpperLandingSelected = 151,
    /// All three lower-elevator restoration branches in Island Ranch 227 require this
    /// bit clear. No recovered normal setter establishes a fourth landing; the debug
    /// down-reset and return from room 228 clear it. The alias names only suppression of
    /// actor/layout restoration, not a puzzle completion or reserved floor.
    LowerElevatorRestoreSuppressed = 152,
    /// After all four room-228 switches are pressed, helper sub_0678 sets this at the
    /// start of the prisoner escape/Desian distraction scene. Room 228 restores the
    /// opened scene layout; room 227 allows the lower elevator ascent to its upper
    /// landing. The bit is set before the cinematic finishes.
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
    /// Island Ranch 227 restores lower elevator actor 300 at Z 7870 when this bit alone
    /// is selected among 150..152; the passage level is Z 7970. The ascent after the
    /// revolt and return from room 229 set it and clear 150. The original differing
    /// platform/passage heights remain unchanged.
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
    /// Gnomelette 3's synchronized-earthquake helper sets this before checking the ring
    /// mode. With Earthquake selected, its retry loop requires the quest step not 24000
    /// and this bit set. The successful collapse aftermath and declining Want to keep
    /// going clear it. The wrong-ring branch returns without clearing it, so this is
    /// permission for the challenge loop rather than proof that a timed attempt is
    /// currently running or completed.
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
    /// Unidentified bits 152 and 153 occur in the All flags ON/OFF debug choices.
    /// No gameplay reader has been recovered in this image; they remain numeric.
    /// Each lift helper saves the landing before moving. Entry restores the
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
    /// Passenger levels Z 10 and 460. Entry translates the scenery by 460, the
    /// raising helper by 450. Both place collision at Z 360. The helper also checks
    /// story stage 12203100 before operation.
    Lift152UpperLandingSelected = 162,
    /// Passenger levels Z 10 and 2560. The helper checks story stage 12203200
    /// before operation.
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
    /// The passage from room 260 sets this immediately before entering block room 265.
    /// Both room-265 exits clear it along with the other entry marker. No recovered
    /// reader uses bit 156 to select a second layout; the alias records only its
    /// explicit entry provenance, not an unproven camera or puzzle effect.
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
    /// The passage from room 260 sets this immediately before entering block room 265.
    /// Both room-265 exits clear it along with the other entry marker. No recovered
    /// reader uses bit 156 to select a second layout; the alias records only its
    /// explicit entry provenance, not an unproven camera or puzzle effect.
    BlockRoomEntryFrom0260Marked = 156,
}

[Field0267Flag] {
    /// Before the electric-orb passage is enabled, room 268's battle handler on result 1
    /// sets this and returns Lloyd to room 267 at (2252,1082,0). Room 267 entry calls
    /// the dialogue I'd better avoid fighting alone, then clears the request. This is a
    /// pending reminder, separate from the result-3 recapture that resets the story and
    /// cell door.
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
    /// Before the electric-orb passage is enabled, room 268's battle handler on result 1
    /// sets this and returns Lloyd to room 267 at (2252,1082,0). Room 267 entry calls
    /// the dialogue I'd better avoid fighting alone, then clears the request. This is a
    /// pending reminder, separate from the result-3 recapture that resets the story and
    /// cell door.
    AvoidFightingAloneReminderPending = 153,
    /// Room 268's guard puzzle requires both pad counters above 2 with the Electric Orb
    /// ring. Its solution sets this before the opening animation, disables the guards
    /// temporarily, removes blocker 200 and creates passage 7010 to room 269. While set
    /// it also selects ordinary battle handling instead of solo recapture logic and
    /// enables that passage/camera layout before story 1105200. Entries in 267/269
    /// consume it only at story 1105100, advancing to 1105200; later layout access
    /// follows story progression independently.
    ElectricOrbPassageEnabled = 154,
    /// Changing the ring to SylvarantElectricOrb calls the introduction only while this
    /// is clear; the helper sets it before Lloyd explains that the fire changed into
    /// electricity and may stop the machines (messages 195..200). The same shared bit is
    /// subsequently used as Cycle Lock rotation component 45 in other rooms; this
    /// field-local alias describes the introduction switch and must not leak to those
    /// rotation reads.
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
    /// Cycle Lock encoder sub_2191 and decoder sub_226F combine the three signed
    /// contributions into eight rotations from 0 to -315 in 45-degree steps. Entry
    /// attaches scenery at the decoded angle. Exits depend on the same angle.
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
    /// its three bits untouched. For a present actor, the script clears the triplet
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
    /// platform collision and transferred blocks while lowered. The original ring-timer
    /// prerequisite remains separate.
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
    /// its three bits untouched. For a present actor, the script clears the triplet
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
    /// platform collision and transferred blocks while lowered. The original ring-timer
    /// prerequisite remains separate.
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
    /// Heimdall room 282's passage and room 284's two rest/departure helpers set this
    /// immediately before entering room 285 at (326,-217,0), using their original
    /// differing headings. No recovered literal reader in room 285 assigns an extra
    /// scene or reward to the mark. The alias records this common arrival write without
    /// claiming an effect, inn milestone or consumed request.
    Room0285ArrivalMarked = 150,
}

[Field0300Flag] {
    /// Hima's five pre-Tower conversation helpers pass Colette/Genis/Raine/Sheena/Kratos
    /// IDs to sub_439B. It awards +60 only while this shared latch is clear, then sets
    /// it. Colette's accept-to-talk branch also advances the story to 2202000. The latch
    /// gates one shared bonus, not all conversation dialogue, a chosen companion or five
    /// independent rewards.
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
    /// Unidentified bit 171 is cleared by the debug refresh at word PC 0x44B3.
    /// No matching invitation reader or writer has been recovered; it remains numeric.
    /// Helpers mark attempted dispatches before calling visitors in affinity order.
    /// They skip declined companions. Invitation handlers check these markers to
    /// advance after a rejection. Debug reset clears them. A dispatch alone
    /// establishes neither acceptance nor a completed conversation.
    /// Each visitor's helper records a rejection before advancing. Cleanup sub_27DC
    /// applies -3*60 affinity to each declined character, then clears all eight
    /// decline bits. Acceptance adds +3*60 and selects FlanoirCompanion. Rank 4
    /// forces selection before the decline prompt.
    Field0317Flag,
] {
    /// Helper sub_213A attempts rank 2.
    NightInvitationRank2Dispatched = 172,
    /// Helper sub_2370 attempts rank 3.
    NightInvitationRank3Dispatched = 173,
    /// Helper sub_25A6 attempts rank 4.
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
    /// Ice-ring contact with droplet actor 500 sets this before sub_29EF removes that
    /// actor and forms ice block 502; the supplied model nodes identify suiteki and
    /// koori_block. Formation creates the block at Z 1050 and starts event 4501, whose
    /// landing monitor retains its exact 744/745/750 checks. Re-entry with this bit set
    /// instead restores the block directly at Z 900. Do not normalize those different
    /// heights or turn this start mark into a requirement that the animation has
    /// finished.
    IceBlock502FormationStarted = 158,
}

[Field0324Flag] {
    /// Helper sub_41F2 requires statue angles 270, 0-or-360, 90 and 270, shifts the door
    /// node by -200 X, removes blocker 5012, disables all four statue interactions and
    /// sets this bit. Entry restores both the open door and the solved angles. The clue
    /// conversation uses a separate flag.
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
    /// Room 363's conditional Sheena encounter helper sets Light Seal progress 11500,
    /// records this and redirects to room 361. Its staging helper sub_392A
    /// consumes/clears this approach selector and advances to 12000. Encounter
    /// prerequisites include no earlier Balacruf encounter and Sheena absent; the bit
    /// does not itself record a completed battle or recruitment.
    SheenaEncounterFrom0363Pending = 182,
    /// Room 364's conditional Sheena encounter helper sets Light Seal progress 11500,
    /// records this and redirects to room 361. Its staging helper sub_392A
    /// consumes/clears this approach selector and advances to 12000. Encounter
    /// prerequisites include no earlier Balacruf encounter and Sheena absent; the bit
    /// does not itself record a completed battle or recruitment.
    SheenaEncounterFrom0364Pending = 183,
    /// The first room-362 entry sets this before sampling Sheena's party presence into
    /// bit 185. Room 361 tests it before restoring the saved party during the applicable
    /// Light Seal stages. It marks split-party setup; it does not prove that every team
    /// slot or leader word has been initialized.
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
    /// The two team-switch helpers set this when selecting team B and clear it when
    /// selecting team A, restoring each team's saved leader. Room-entry layouts and
    /// passages test this selector. Room 361 also clears it on entry, and room 366
    /// clears it on a canceled communication choice; keep those independent writes
    /// instead of asserting that the flag always matches the current party array.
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
    /// Decoders in rooms 361, 362 and 366 skip IDs 6, 7 and 8 because their
    /// bits overlap the two saved leaders. Preserve the original initializers
    /// and dynamically indexed updates.
    ///
    /// The tower decodes the leaders of teams A and B from bits 168–171 and
    /// 172–175 respectively, with weights 8, 4, 2 and 1. These bits overlap
    /// character IDs 6, 7 and 8. In room 362, sub_37DD sets bit 172 for an odd
    /// team A leader and clears bit 170 otherwise. Room 366's sub_3226 writes
    /// bit 171 correctly. The names follow the decoder. Keep both writers and
    /// the effect of room 362's write on team B.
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
    /// Light Seal stages. It marks split-party setup; it does not prove that every team
    /// slot or leader word has been initialized.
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
    /// The two team-switch helpers set this when selecting team B and clear it when
    /// selecting team A, restoring each team's saved leader. Room-entry layouts and
    /// passages test this selector. Room 361 also clears it on entry, and room 366
    /// clears it on a canceled communication choice; keep those independent writes
    /// instead of asserting that the flag always matches the current party array.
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
    /// The contact handler for target actor 400, while Light Seal progress is below
    /// 13100, scales its scenery node to zero, runs the removal/effect helper, advances
    /// progress to 13100 and sets this. No recovered literal reader uses bit 180 to
    /// restore a separate layout; the alias records the explicit target-removal mark,
    /// not completion of the Light Seal.
    Target400RemovalMarked = 180,
    /// Room 363's conditional Sheena encounter helper sets Light Seal progress 11500,
    /// records this and redirects to room 361. Its staging helper sub_392A
    /// consumes/clears this approach selector and advances to 12000. Encounter
    /// prerequisites include no earlier Balacruf encounter and Sheena absent; the bit
    /// does not itself record a completed battle or recruitment.
    SheenaEncounterFrom0363Pending = 182,
    /// The two team-switch helpers set this when selecting team B and clear it when
    /// selecting team A, restoring each team's saved leader. Room-entry layouts and
    /// passages test this selector. Room 361 also clears it on entry, and room 366
    /// clears it on a canceled communication choice; keep those independent writes
    /// instead of asserting that the flag always matches the current party array.
    TeamBSelected = 187,
}

[Field0364Flag] {
    /// Room 364's conditional Sheena encounter helper sets Light Seal progress 11500,
    /// records this and redirects to room 361. Its staging helper sub_392A
    /// consumes/clears this approach selector and advances to 12000. Encounter
    /// prerequisites include no earlier Balacruf encounter and Sheena absent; the bit
    /// does not itself record a completed battle or recruitment.
    SheenaEncounterFrom0364Pending = 183,
    /// Only the first room-362 setup samples whether Sheena is present and sets this.
    /// Set allows team A's third member and the selectable three-plus-three layout;
    /// clear uses the initial two-person Lloyd/Colette exploration team with three
    /// companions on the circles. The value is a setup snapshot, not a live Sheena
    /// party-membership check. Room 361 uses it when restoring the six-member saved
    /// party.
    ThreeMemberTeamAEnabled = 185,
    /// The two team-switch helpers set this when selecting team B and clear it when
    /// selecting team A, restoring each team's saved leader. Room-entry layouts and
    /// passages test this selector. Room 361 also clears it on entry, and room 366
    /// clears it on a canceled communication choice; keep those independent writes
    /// instead of asserting that the flag always matches the current party array.
    TeamBSelected = 187,
    /// Both the normal room-362 passage and its split-party departure scene set this
    /// before entering 364 at (-59,700,-2). Room 364 suppresses the immediate
    /// transition, walks the controlled actor to (-59,108,-2) and clears the marker. It
    /// records arrival staging, not an opened shortcut.
    Room0364EntranceWalkPending = 190,
}

[
    /// The tower decodes the leaders of teams A and B from bits 168–171 and
    /// 172–175 respectively, with weights 8, 4, 2 and 1. These bits overlap
    /// character IDs 6, 7 and 8. In room 362, sub_37DD sets bit 172 for an odd
    /// team A leader and clears bit 170 otherwise. Room 366's sub_3226 writes
    /// bit 171 correctly. The names follow the decoder. Keep both writers and
    /// the effect of room 362's write on team B.
    Field0366Flag,
] {
    /// The team decoder uses bit 150 + character ID*3, with clear for team A and set for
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
    /// The two team-switch helpers set this when selecting team B and clear it when
    /// selecting team A, restoring each team's saved leader. Room-entry layouts and
    /// passages test this selector. Room 361 also clears it on entry, and room 366
    /// clears it on a canceled communication choice; keep those independent writes
    /// instead of asserting that the flag always matches the current party array.
    TeamBSelected = 187,
    /// The passage into room 368 at the lower landing records this: lower Z about 0 from
    /// 366, middle Z 2989 from 367, or upper Z 5965/5985 from 366/367. Room 368 selects
    /// the corresponding one-of-three scenery visibility layout and clears the marker.
    /// The three original tests are independent, so simultaneous marked arrivals are not
    /// normalized into an exclusive enum.
    LowerLandingArrivalPending = 197,
    /// The passage into room 368 at the upper landing records this: lower Z about 0 from
    /// 366, middle Z 2989 from 367, or upper Z 5965/5985 from 366/367. Room 368 selects
    /// the corresponding one-of-three scenery visibility layout and clears the marker.
    /// The three original tests are independent, so simultaneous marked arrivals are not
    /// normalized into an exclusive enum.
    UpperLandingArrivalPending = 199,
}

[Field0367Flag] {
    /// The passage into room 368 at the middle landing records this: lower Z about 0
    /// from 366, middle Z 2989 from 367, or upper Z 5965/5985 from 366/367. Room 368
    /// selects the corresponding one-of-three scenery visibility layout and clears the
    /// marker. The three original tests are independent, so simultaneous marked arrivals
    /// are not normalized into an exclusive enum.
    MiddleLandingArrivalPending = 198,
    /// The passage into room 368 at the upper landing records this: lower Z about 0 from
    /// 366, middle Z 2989 from 367, or upper Z 5965/5985 from 366/367. Room 368 selects
    /// the corresponding one-of-three scenery visibility layout and clears the marker.
    /// The three original tests are independent, so simultaneous marked arrivals are not
    /// normalized into an exclusive enum.
    UpperLandingArrivalPending = 199,
}

[Field0368Flag] {
    /// The passage into room 368 at the lower landing records this: lower Z about 0 from
    /// 366, middle Z 2989 from 367, or upper Z 5965/5985 from 366/367. Room 368 selects
    /// the corresponding one-of-three scenery visibility layout and clears the marker.
    /// The three original tests are independent, so simultaneous marked arrivals are not
    /// normalized into an exclusive enum.
    LowerLandingArrivalPending = 197,
    /// The passage into room 368 at the middle landing records this: lower Z about 0
    /// from 366, middle Z 2989 from 367, or upper Z 5965/5985 from 366/367. Room 368
    /// selects the corresponding one-of-three scenery visibility layout and clears the
    /// marker. The three original tests are independent, so simultaneous marked arrivals
    /// are not normalized into an exclusive enum.
    MiddleLandingArrivalPending = 198,
    /// The passage into room 368 at the upper landing records this: lower Z about 0 from
    /// 366, middle Z 2989 from 367, or upper Z 5965/5985 from 366/367. Room 368 selects
    /// the corresponding one-of-three scenery visibility layout and clears the marker.
    /// The three original tests are independent, so simultaneous marked arrivals are not
    /// normalized into an exclusive enum.
    UpperLandingArrivalPending = 199,
}

[Field0380Flag] {
    /// Solo beginner/intermediate result helpers in Meltokio 392 set this before
    /// returning to town. Entry in 380 uses it, with the current coliseum/Zelos/story
    /// prerequisites, to check the Tokunaga/Seles follow-ups, then clears it even when
    /// those prerequisites prevent a scene. It is separate from permanent class-clear
    /// flags.
    ColiseumSoloResultEntryCheckPending = 1700,
}

[Field0390Flag, Field0391Flag] {
    /// Solo registration clears bits 161..168 and records the companion ranked
    /// first by affinity among those present (IDs 2..9). These bits capture that
    /// choice independently of bonuses and the entrant. The retained encouragement
    /// helper pairs Lloyd with the chosen companion and a matching non-Lloyd
    /// entrant with Lloyd. Cancellation and the encouragement exit clear the bits.
    /// The visible call follows an unconditional return, so normal play may never
    /// reach it.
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
    /// Solo beginner/intermediate result helpers in Meltokio 392 set this before
    /// returning to town. Entry in 380 uses it, with the current coliseum/Zelos/story
    /// prerequisites, to check the Tokunaga/Seles follow-ups, then clears it even when
    /// those prerequisites prevent a scene. It is separate from permanent class-clear
    /// flags.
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
    /// The corresponding upstairs doorway in Meltokio 399 sets this before entering
    /// shared room 400. Entry selects its scenery and exit record, whose handler clears
    /// the mark and returns to 399 at (292,396,425). Right/left refer to local-X door
    /// positions. The two flags retain independent tests and are not replaced with an
    /// exclusive selector.
    UpstairsRightRoomSelected = 180,
    /// The corresponding upstairs doorway in Meltokio 399 sets this before entering
    /// shared room 400. Entry selects its scenery and exit record, whose handler clears
    /// the mark and returns to 399 at (-287,396,425). Right/left refer to local-X door
    /// positions. The two flags retain independent tests and are not replaced with an
    /// exclusive selector. This left-room selection also gates the Kate/Zelos prejudice
    /// conversation under its other quest/party conditions; that scene and retained
    /// unused_25FF clear it before returning. The conversation's permanent story mark
    /// remains separate.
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
    /// The corresponding upstairs doorway in Meltokio 399 sets this before entering
    /// shared room 400. Entry selects its scenery and exit record, whose handler clears
    /// the mark and returns to 399 at (292,396,425). Right/left refer to local-X door
    /// positions. The two flags retain independent tests and are not replaced with an
    /// exclusive selector.
    UpstairsRightRoomSelected = 180,
    /// The corresponding upstairs doorway in Meltokio 399 sets this before entering
    /// shared room 400. Entry selects its scenery and exit record, whose handler clears
    /// the mark and returns to 399 at (-287,396,425). Right/left refer to local-X door
    /// positions. The two flags retain independent tests and are not replaced with an
    /// exclusive selector. This left-room selection also gates the Kate/Zelos prejudice
    /// conversation under its other quest/party conditions; that scene and retained
    /// unused_25FF clear it before returning. The conversation's permanent story mark
    /// remains separate.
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
    /// Room 411's event-test choice also sets this and writes 5000 to quest word
    /// 0x0128 without clearing the other entrant bits.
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
    /// at Z 807. The helper reads it for camera/party placement, not battle victory or
    /// Presea awakening.
    PapalKnightSceneLowerApproachSelected = 170,
}

[Field0434Flag] {
    /// Record 301 denies knowing the child. On first inquiry it sets
    /// `GlobalId::SideEvent` to 130001 even if the counter was higher.
    LostChildDenialAtRecord301Heard = 1701,
    /// Record 302 objects to the child approaching the merchandise.
    /// Only the first inquiry increments `GlobalId::SideEvent`.
    LostChildProductsComplaintHeard = 1702,
    /// Record 203 asks the party to leave. Only the first inquiry
    /// increments `GlobalId::SideEvent`.
    LostChildDismissalAtRecord203Heard = 1703,
    /// Record 20 remarks on the child's appearance. Only the first
    /// inquiry increments `GlobalId::SideEvent`.
    LostChildDirtyChildRemarkHeard = 1704,
    /// Record 21 asks whether the child has ever bathed. Only the first
    /// inquiry increments `GlobalId::SideEvent`.
    LostChildBathComplaintHeard = 1705,
    /// Record 22 questions the child's permission to enter. Only the first
    /// inquiry increments `GlobalId::SideEvent`.
    LostChildEntryPermissionQuestionHeard = 1706,
    /// Record 23 complains about the smell. Only the first inquiry
    /// increments `GlobalId::SideEvent`.
    LostChildOdorComplaintHeard = 1707,
    /// Record 24 denies knowing the child's mother. Only the first
    /// inquiry increments `GlobalId::SideEvent`.
    LostChildMotherInquiryHeard = 1708,
    /// Record 25 warns the child against entering the Academy. Only
    /// the first inquiry increments `GlobalId::SideEvent`.
    LostChildAcademyEntryWarningHeard = 1709,
}

[Field0436Flag] {
    /// Records 58 and 59 share this response demanding the party take
    /// the child away. Only the first inquiry increments `GlobalId::SideEvent`.
    LostChildTakeHimAwayRemarkHeard = 1710,
    /// Record 20 suggests asking someone poor. Only the first inquiry
    /// increments `GlobalId::SideEvent`.
    LostChildAskSomeonePoorRemarkHeard = 1711,
    /// Record 21 increments `GlobalId::SideEvent` for its Meltokio-slums
    /// remark while 1712 is clear. It then sets 1713. This scene has no
    /// literal setter for 1712, so the remark can count again.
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
    /// Room-438 door event 6011 sets this before entering shared room 439. That room
    /// independently selects the corresponding scenery/collision and NPC variant; its
    /// exit clears the selector and returns to hall 438 at (85,65,2). Right/center/left
    /// follow the hall's local X. The hall-layout bits remain separate, and the original
    /// independent tests are not replaced by an exclusive room enumeration. The initial
    /// scholar-guided Key Crest visit from room 437 directly selects this variant
    /// together with hall bit 161; room 439 also tests it before its story-stage scene
    /// dispatch.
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
    /// Room-438 door event 6010 sets this before entering shared room 439. That room
    /// independently selects the corresponding scenery/collision and NPC variant; its
    /// exit clears the selector and returns to hall 438 at (956,65,2). Right/center/left
    /// follow the hall's local X. The hall-layout bits remain separate, and the original
    /// independent tests are not replaced by an exclusive room enumeration. This variant
    /// also contains the Zircon storage pickup, gated by its separate story/unlock and
    /// inventory checks.
    Room0439RightDoorSelected = 171,
    /// Room-438 door event 6011 sets this before entering shared room 439. That room
    /// independently selects the corresponding scenery/collision and NPC variant; its
    /// exit clears the selector and returns to hall 438 at (85,65,2). Right/center/left
    /// follow the hall's local X. The hall-layout bits remain separate, and the original
    /// independent tests are not replaced by an exclusive room enumeration. The initial
    /// scholar-guided Key Crest visit from room 437 directly selects this variant
    /// together with hall bit 161; room 439 also tests it before its story-stage scene
    /// dispatch.
    Room0439CenterDoorSelected = 172,
    /// Room-438 door event 6012 sets this before entering shared room 439. That room
    /// independently selects the corresponding scenery/collision and NPC variant; its
    /// exit clears the selector and returns to hall 438 at (-736,65,2).
    /// Right/center/left follow the hall's local X. The hall-layout bits remain
    /// separate, and the original independent tests are not replaced by an exclusive
    /// room enumeration.
    Room0439LeftDoorSelected = 173,
}

[Field0440Flag] {
    /// Room-438 door event 6013 sets this before entering shared room 440. That room
    /// independently selects the corresponding scenery/collision and NPC variant; its
    /// exit clears the selector and returns to hall 438 at (956,65,2). Right/center/left
    /// follow the hall's local X. The hall-layout bits remain separate, and the original
    /// independent tests are not replaced by an exclusive room enumeration.
    Room0440RightDoorSelected = 174,
    /// Room-438 door event 6014 sets this before entering shared room 440. That room
    /// independently selects the corresponding scenery/collision and NPC variant; its
    /// exit clears the selector and returns to hall 438 at (85,65,2). Right/center/left
    /// follow the hall's local X. The hall-layout bits remain separate, and the original
    /// independent tests are not replaced by an exclusive room enumeration.
    Room0440CenterDoorSelected = 175,
    /// Room-438 door event 6015 sets this before entering shared room 440. That room
    /// independently selects the corresponding scenery/collision and NPC variant; its
    /// exit clears the selector and returns to hall 438 at (-736,65,2).
    /// Right/center/left follow the hall's local X. The hall-layout bits remain
    /// separate, and the original independent tests are not replaced by an exclusive
    /// room enumeration.
    Room0440LeftDoorSelected = 176,
}

[Field0441Flag] {
    /// Room-438 door event 6016 sets this before entering shared room 441. That room
    /// independently selects the corresponding scenery/collision and NPC variant; its
    /// exit clears the selector and returns to hall 438 at (956,65,2). Right/center/left
    /// follow the hall's local X. The hall-layout bits remain separate, and the original
    /// independent tests are not replaced by an exclusive room enumeration.
    Room0441RightDoorSelected = 177,
    /// Room-438 door event 6017 sets this before entering shared room 441. That room
    /// independently selects the corresponding scenery/collision and NPC variant; its
    /// exit clears the selector and returns to hall 438 at (85,65,2). Right/center/left
    /// follow the hall's local X. The hall-layout bits remain separate, and the original
    /// independent tests are not replaced by an exclusive room enumeration.
    Room0441CenterDoorSelected = 178,
    /// Room-438 door event 6018 sets this before entering shared room 441. That room
    /// independently selects the corresponding scenery/collision and NPC variant; its
    /// exit clears the selector and returns to hall 438 at (-736,65,2).
    /// Right/center/left follow the hall's local X. The hall-layout bits remain
    /// separate, and the original independent tests are not replaced by an exclusive
    /// room enumeration.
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
    /// The library-entry refusal increments `GlobalId::SideEvent` while 1713 is clear,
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
    /// The Luin donation helpers in rooms 447/449/452/455 set this at each reached
    /// donation target alongside LuinDonationGoalReached. Town exit event 1000 tests
    /// this request and advances the current LuinRebuilding stage once through
    /// 1600,2000,3000,10000,11000,12000,13000,100000,200000,300000,400000,500000,600000.
    /// It reads the stage before dispatch and does not explicitly clear 199. At final
    /// stage 600000 this exit does nothing; only exits 455/456 contain the extra
    /// statue-setting branches. Do not unify the eight exit implementations or treat
    /// this request as completion of all rebuilding.
    RebuildingUpdateOnExitRequested = 199,
}

[Field0453Flag] {
    /// The Luin donation helpers in rooms 447/449/452/455 set this at each reached
    /// donation target alongside LuinDonationGoalReached. Town exit event 1000 tests
    /// this request and advances the current LuinRebuilding stage once through
    /// 1600,2000,3000,10000,11000,12000,13000,100000,200000,300000,400000,500000,600000.
    /// It reads the stage before dispatch and does not explicitly clear 199. At final
    /// stage 600000 this exit does nothing; only exits 455/456 contain the extra
    /// statue-setting branches. Do not unify the eight exit implementations or treat
    /// this request as completion of all rebuilding.
    RebuildingUpdateOnExitRequested = 199,
    /// The Aifread actor-67 interaction sets this before dispatching any of its
    /// lease/errand/refusal branches. Entry in both Luin variants requires it clear to
    /// spawn Aifread alongside the other quest, inventory and Gald prerequisites. It
    /// suppresses reentry spawning until reset, without proving a successful errand.
    AifreadReentrySpawnSuppressed = 1701,
}

[Field0455Flag] {
    /// The Luin donation helpers in rooms 447/449/452/455 set this at each reached
    /// donation target alongside LuinDonationGoalReached. Town exit event 1000 tests
    /// this request and advances the current LuinRebuilding stage once through
    /// 1600,2000,3000,10000,11000,12000,13000,100000,200000,300000,400000,500000,600000.
    /// It reads the stage before dispatch and does not explicitly clear 199. At final
    /// stage 600000 this exit instead marks the first missing statue in
    /// Sheena/Lloyd/Raine order, stopping after one; preserve that conditional behavior
    /// and the donation thresholds.
    RebuildingUpdateOnExitRequested = 199,
}

[Field0456Flag] {
    /// The Luin donation helpers in rooms 447/449/452/455 set this at each reached
    /// donation target alongside LuinDonationGoalReached. Town exit event 1000 tests
    /// this request and advances the current LuinRebuilding stage once through
    /// 1600,2000,3000,10000,11000,12000,13000,100000,200000,300000,400000,500000,600000.
    /// It reads the stage before dispatch and does not explicitly clear 199. At final
    /// stage 600000 this exit instead marks the first missing statue in
    /// Sheena/Lloyd/Raine order, stopping after one; preserve that conditional behavior
    /// and the donation thresholds.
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
    /// Meltokio sewer bit 151 is the player-shrink state/request latch. Ring-use
    /// handlers set it, reset the transition counter and use radius 14/session mode 12;
    /// normalizing exits and areas clear it and restore normal size/radius/session
    /// state. Passage and movement handlers read it. It is distinct from the ring itself
    /// being configured for Shrink and does not prove the size animation has finished.
    PlayerShrinkEnabled = 151,
    /// The shrunken-player ride on actor 3001 in room 467 sets this before changing to
    /// 466. Room 466 entry consumes and clears it in sub_3878 while attaching the player
    /// to continuation actor 3705; the helper has two scene-state branches. It is a
    /// transition request, not a completed puzzle.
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
    /// Meltokio sewer bit 151 is the player-shrink state/request latch. Ring-use
    /// handlers set it, reset the transition counter and use radius 14/session mode 12;
    /// normalizing exits and areas clear it and restore normal size/radius/session
    /// state. Passage and movement handlers read it. It is distinct from the ring itself
    /// being configured for Shrink and does not prove the size animation has finished.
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
    /// Meltokio sewer bit 151 is the player-shrink state/request latch. Ring-use
    /// handlers set it, reset the transition counter and use radius 14/session mode 12;
    /// normalizing exits and areas clear it and restore normal size/radius/session
    /// state. Passage and movement handlers read it. It is distinct from the ring itself
    /// being configured for Shrink and does not prove the size animation has finished.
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
    /// Meltokio sewer bit 151 is the player-shrink state/request latch. Ring-use
    /// handlers set it, reset the transition counter and use radius 14/session mode 12;
    /// normalizing exits and areas clear it and restore normal size/radius/session
    /// state. Passage and movement handlers read it. It is distinct from the ring itself
    /// being configured for Shrink and does not prove the size animation has finished.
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
    /// Blue electricity. No literal restoration reader for actor 304 was found.
    Block304Destroyed = 160,
    /// Yellow electricity.
    Block311Destroyed = 162,
    /// Yellow electricity.
    Block312Destroyed = 163,
    /// Red electricity.
    Block321Destroyed = 167,
    /// Red electricity.
    Block322Destroyed = 168,
    /// The retail debug menu's Set necessary NPC talk ON option sets this bit alongside
    /// the rod-4112 raised flag. No literal reader in this field establishes an
    /// additional normal-play milestone; preserve the explicit debug operation.
    DebugNecessaryNpcTalkMarked = 170,
    /// The four dark-path fall-return camera helpers test this bit before their
    /// descending camera motion, rumble and release of the temporary actor-4301
    /// animation. A set bit suppresses those cinematic portions. No literal writer here
    /// establishes how this switch is enabled.
    DarkPathFallCinematicSuppressed = 194,
    /// Passage helpers near X 700, Y -3750.
    DarkPathLowerRightPassageSelected = 196,
    /// Passage helpers near X -700, Y -3750.
    DarkPathLowerLeftPassageSelected = 197,
    /// Passage helpers near X -700, Y 2160.
    DarkPathUpperLeftPassageSelected = 198,
    /// Passage helpers near X 700, Y 2160.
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
    /// After the water-shock state, the rod-101 helper can run Genis and Raine's
    /// explanation that this rod electrifies the water and should not be raised. The
    /// helper sets this bit after the conversation; later attempts can use the shorter
    /// warning.
    Rod101WaterWarningHeard = 187,
    /// Passage helpers near X 700, Y -3750.
    DarkPathLowerRightPassageSelected = 196,
    /// Passage helpers near X -700, Y -3750.
    DarkPathLowerLeftPassageSelected = 197,
    /// Passage helpers near X -700, Y 2160.
    DarkPathUpperLeftPassageSelected = 198,
    /// Passage helpers near X 700, Y 2160.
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
    /// Passage helpers near X 700, Y -3750.
    DarkPathLowerRightPassageSelected = 196,
    /// Passage helpers near X -700, Y -3750.
    DarkPathLowerLeftPassageSelected = 197,
    /// Passage helpers near X -700, Y 2160.
    DarkPathUpperLeftPassageSelected = 198,
    /// Passage helpers near X 700, Y 2160.
    DarkPathUpperRightPassageSelected = 199,
}

[
    /// Dark-path transfers set exactly one of bits 196..199 and clear the others to
    /// select a passage in shared room 478. Directions name local coordinate
    /// groups. Either end admits entry. Ordinary exits clear all selectors. Falls
    /// retain one for the return layout and cinematic in room 475.
    Field0478Flag
] {
    /// Passage helpers near X 700, Y -3750.
    DarkPathLowerRightPassageSelected = 196,
    /// Passage helpers near X -700, Y -3750.
    DarkPathLowerLeftPassageSelected = 197,
    /// Passage helpers near X -700, Y 2160.
    DarkPathUpperLeftPassageSelected = 198,
    /// Passage helpers near X 700, Y 2160.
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
    /// The retained unused_046F helper in forest 482 sets this when clearing its
    /// route-190 state. Entry in 481 clears the bit and displays Lost sight of the bush
    /// baby. The alias records the pending notice without claiming the unused helper is
    /// reached in normal play.
    BushBabyLostNoticePending = 197,
}

[
    /// Known uses of shared session bits in Heimdall 0482.
    /// Unidentified bits 191, 192 and 193 are tested and cleared by retained helper
    /// unused_046F. Those branches have no other effects and do not establish the
    /// bits' set-state meanings; they remain numeric.
    Field0482Flag,
] {
    /// Retained unused_046F consumes this mark before setting the separate pending
    /// notice at 197. Room 481 consumes 197 and displays Lost sight of the bush baby.
    /// This names that reader's eligibility role, not an unrecovered producer state
    /// or proof that the retained helper is reached in normal play. The outer 196
    /// guard can suppress the whole helper independently.
    BushBabyLostNoticeEnabled = 190,
    /// With both suppression bits 195/196 clear, unused_046F tests this mark,
    /// clears it, removes touch triggers 6100 and despawns actor 201. A later test
    /// can also clear it without removing the actor. This names the cleanup gate;
    /// no setter, actor identity or completed-chase state is inferred.
    RetainedActor201CleanupEnabled = 194,
    /// A set mark skips only the actor-201/trigger-6100 removal block. With 196
    /// clear, the later notice and state cleanup still run and consume 195.
    /// This is a reader role in unused_046F, not a recovered producer milestone.
    RetainedActor201CleanupSuppressed = 195,
    /// A set mark bypasses the entire retained unused_046F helper, preserving its
    /// state and suppressing both actor cleanup and the lost-notice handoff.
    /// No original setter or normal-play reachability is established.
    RetainedCleanupSuppressed = 196,
    /// The retained unused_046F helper in forest 482 sets this when clearing its
    /// route-190 state. Entry in 481 clears the bit and displays Lost sight of the bush
    /// baby. The alias records the pending notice without claiming the unused helper is
    /// reached in normal play.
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
    /// Unidentified bit 155 is cleared by both Derris-Kharlan exit handlers at
    /// word PCs 0xF47 and 0xF79. No set-state meaning has been recovered here.
    /// Equal bits in other fields have separate meanings; this operand remains numeric.
    Field0502Flag,
] {
    /// The Derris hub/side-corridor protocol records the lower level layout in this bit.
    /// Side rooms 131/132 use landings at Z 0/1004/2010, while hub 130 uses
    /// corresponding lower/middle/upper scenery and camera bounds. Their return handlers
    /// usually clear the other two bits; several hub and portal entries set only this
    /// bit, so all original independent tests remain. The lower layout also enables hub
    /// event 3000 and is selected by the Sacred Stone portal from Salvation 152, the
    /// applicable Salvation 502/0530 route and the return from room 136.
    HubLowerLevelLayoutSelected = 161,
    /// Region 522 in room 502 stages Genis pointing out a giant transporter, Raine
    /// identifying it and Lloyd wondering whether it returns to the ground, then sets
    /// this and removes the trigger. Entry requires the bit clear before restoring the
    /// hint trigger. Room 503 helper sub_5927 clears it at story stage 21605000 before
    /// changing to room 153; it is a repeatable hint marker, not a permanent discovery
    /// flag.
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
    /// hint trigger. Room 503 helper sub_5927 clears it at story stage 21605000 before
    /// changing to room 153; it is a repeatable hint marker, not a permanent discovery
    /// flag.
    GiantTransporterHintShown = 180,
}

[
    /// Room 505's Choose a floor menu maps bits 150..154 to 1F..5F. Selecting a
    /// marked floor fails. Success clears the other four bits, sets the chosen bit
    /// and swaps that floor's angels. Entry and menu changes use different
    /// story-stage limits for the angels. The script tests floors independently.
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
    /// Room 505's Choose a floor menu maps this bit to 1F. A successful selection clears
    /// the other four floor bits, sets this and swaps the floor-specific angel
    /// population; selecting the already marked floor is rejected. The five floor tests
    /// remain independent in the original code. Entry at (-6,-273) also sets floor 1
    /// without clearing other floor bits, and the normal exit clears 150. Floor 1
    /// removes exit blocker 410. Room 506 combines this with its left-side entrance
    /// marker to show the Apocalypse book.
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
    /// Emitter 5700. The helper records lighting only while obstruction actor 5000
    /// is absent. A temporary flame can appear without setting this bit.
    Torch3000Lit = 150,
    /// Emitter 5701. The helper records lighting only while obstruction actor 5001
    /// is absent. A temporary flame can appear without setting this bit.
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
    /// door-open flag. The original branch skips the clear after a valid sequence;
    /// retain that control flow.
    SealRoomDoorOpeningRequested = 165,
}

[
    /// Passages set their selectors before entering shared room 518. The return
    /// event tests them independently and clears them before returning. Original
    /// call order and default self-transfer branches apply. Upper and lower follow
    /// local Y.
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
    /// Passages set their selectors before entering shared room 518. The return
    /// event tests them independently and clears them before returning. Original
    /// call order and default self-transfer branches apply. Upper and lower follow
    /// local Y.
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
    /// Passages set their selectors before entering shared room 518. The return
    /// event tests them independently and clears them before returning. Original
    /// call order and default self-transfer branches apply. Upper and lower follow
    /// local Y.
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
    /// Before spawning each enemy (8200..8203), the room tests its suppression bit.
    /// The battle event saves the contacted actor ID, calls start_enemy_battle,
    /// then sets the actor's mark outside the result-2 despawn condition. This
    /// suppresses the next entry spawn regardless of victory.
    /// Carrier 3002 departure helpers set the transfer request before crossing.
    /// Each destination tests and consumes its request independently, selecting
    /// different controller and camera states by direction. A separate suppression
    /// bit skips approach, attachment, motion and fade but still sets the request
    /// and changes field. No recovered literal setter establishes an earlier ride.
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
    /// The ordinary passage helpers between rooms 519 and 521 set this before
    /// change_field. Both entries clear it and choose their passage arrival controller
    /// state (519 state 8; 521 state 6). This request is separate from the carrier
    /// transfer between the same rooms and does not assert a completed animal ride.
    PassageTransferBetween0519And0521Pending = 178,
    /// Room 521 exit 2000 sets this at quest step 1900 before returning to 519 at
    /// (-2078,1544,316). Room 519 entry at that step consumes it to start event 4800.
    /// The same bit also gates the carrier departure animation from 519 to 520: when set
    /// that animation is skipped, while the transfer bit and change_field still execute.
    /// Keep that cross-use and the conditional clear; this is not an independent
    /// carrier-completion flag.
    FruitRouteArrivalFrom0521Marked = 180,
    /// Skip carrier departure animation from 519 to 521.
    CarrierDepartureTo0521Suppressed = 184,
    /// The blue-flower setup helpers in 519/521 hide flower actor 3201 while this switch
    /// is set. Room 521 entry clears it before sub_508B moves camera actor 90020 along
    /// the path, grows flower 3201 back from scale zero and returns to 519 at
    /// (-451,-227,0). There is no recovered literal setter; this names the pending
    /// tour/restoration branch, not planting or possession of Blue Seed.
    BlueFlowerCameraTourPending = 188,
}

[
    /// Before spawning each enemy (8200..8203), the room tests its suppression bit.
    /// The battle event saves the contacted actor ID, calls start_enemy_battle,
    /// then sets the actor's mark outside the result-2 despawn condition. This
    /// suppresses the next entry spawn regardless of victory.
    /// Carrier 3002 departure helpers set the transfer request before crossing.
    /// Each destination tests and consumes its request independently, selecting
    /// different controller and camera states by direction. A separate suppression
    /// bit skips approach, attachment, motion and fade but still sets the request
    /// and changes field. No recovered literal setter establishes an earlier ride.
    Field0520Flag
] {
    Enemy8200RespawnSuppressed = 154,
    Enemy8201RespawnSuppressed = 155,
    Enemy8202RespawnSuppressed = 156,
    /// Also requires Ymir quest step 1100 or later.
    Enemy8203RespawnSuppressed = 157,
    /// Room 521 event 2011 sets this immediately before entering room 520 at
    /// (-2571,748,0). Room 520 clears it in each of four ordinary exits and in regions
    /// 1030/1031/1032. There is no recovered literal reader, so this name records the
    /// marked route without asserting an active camera or collision effect.
    WestPassageArrivalFrom0521Marked = 170,
    /// At Ymir quest step 1600 the animal-call sequence knocks actor 3601 from
    /// (2259,626,762) down to Z -70, sets this mark and advances the step to 1700. Its
    /// dialogue identifies the unreachable Ymir Fruit and suggests help from the little
    /// fish. No recovered literal reader makes this mark an inventory or permanently
    /// obtained-fruit flag; StoryFlag::YmirFruitObtained remains separate.
    FruitKnockdownMarked = 171,
    /// Room 520 at quest step 1700 drops EncounterWorm actor 3900, waits for its event,
    /// moves the dangerous fish actor 3003 to (345,311,-50), starts event 4600, sets
    /// this mark and advances to 1710. Room 521 explicitly clears the same shared mark
    /// when its White Seed chest sequence advances to 1400. There is no recovered
    /// literal reader, so it records that lure sequence rather than guaranteeing the
    /// fish remains distracted or the fruit has arrived.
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
    /// Before spawning each enemy (8200..8203), the room tests its suppression bit.
    /// The battle event saves the contacted actor ID, calls start_enemy_battle,
    /// then sets the actor's mark outside the result-2 despawn condition. This
    /// suppresses the next entry spawn regardless of victory.
    /// Carrier 3002 departure helpers set the transfer request before crossing.
    /// Each destination tests and consumes its request independently, selecting
    /// different controller and camera states by direction. A separate suppression
    /// bit skips approach, attachment, motion and fade but still sets the request
    /// and changes field. No recovered literal setter establishes an earlier ride.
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
    /// 1030/1031/1032. There is no recovered literal reader, so this name records the
    /// marked route without asserting an active camera or collision effect.
    WestPassageArrivalFrom0521Marked = 170,
    /// Room 520 at quest step 1700 drops EncounterWorm actor 3900, waits for its event,
    /// moves the dangerous fish actor 3003 to (345,311,-50), starts event 4600, sets
    /// this mark and advances to 1710. Room 521 explicitly clears the same shared mark
    /// when its White Seed chest sequence advances to 1400. There is no recovered
    /// literal reader, so it records that lure sequence rather than guaranteeing the
    /// fish remains distracted or the fruit has arrived.
    WormLureMarked = 172,
    /// Call from local X 2689 and move to X 1636 against the boulder.
    BoulderHitFromPositiveXMarked = 173,
    /// Call from local X -1191 and move to X 985 against the boulder.
    BoulderHitFromNegativeXMarked = 174,
    /// Carrier transfer between rooms 520 and 521.
    CarrierTransferBetween0520And0521Pending = 176,
    /// Carrier transfer between rooms 519 and 521.
    CarrierTransferBetween0519And0521Pending = 177,
    /// The ordinary passage helpers between rooms 519 and 521 set this before
    /// change_field. Both entries clear it and choose their passage arrival controller
    /// state (519 state 8; 521 state 6). This request is separate from the carrier
    /// transfer between the same rooms and does not assert a completed animal ride.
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
    /// The same bit also gates the carrier departure animation from 519 to 520: when set
    /// that animation is skipped, while the transfer bit and change_field still execute.
    /// Keep that cross-use and the conditional clear; this is not an independent
    /// carrier-completion flag.
    FruitRouteArrivalFrom0521Marked = 180,
    /// Skip carrier departure animation from 521 to 520.
    CarrierDepartureTo0520Suppressed = 183,
    /// Skip carrier departure animation from 521 to 519.
    CarrierDepartureTo0519Suppressed = 185,
    /// The room-521 passage helper at quest step at least 1500 tests this and sets it if
    /// clear immediately before returning to 519 at (0,-436,0). That branch has no other
    /// side effect, and no other literal reader establishes a reward, new route or
    /// completed puzzle; it records this particular passage use separately from pending
    /// transfer bit 178.
    PassageFrom0521To0519Marked = 187,
    /// The blue-flower setup helpers in 519/521 hide flower actor 3201 while this switch
    /// is set. Room 521 entry clears it before sub_508B moves camera actor 90020 along
    /// the path, grows flower 3201 back from scale zero and returns to 519 at
    /// (-451,-227,0). There is no recovered literal setter; this names the pending
    /// tour/restoration branch, not planting or possession of Blue Seed.
    BlueFlowerCameraTourPending = 188,
}

[
    /// After the Igaguri astral-body scene, each of seven companions increments
    /// shared counter 0x0884 once while their conversation bit is clear. Repeat
    /// dialogue remains available. The third distinct conversation clears bits
    /// 1700..1707 and returns to Mizuho 326.
    Field0522Flag
] {
    /// Camp room 0522 entry calls sub_065F when a Wind, Light or Water seal-progress
    /// word is 30000. The helper disables input, stops music, heals the party, selects
    /// Lloyd and sets this before the first-seal insomnia, second-night loss-of-pain, or
    /// Sheena two-world explanation branch selected by ColetteAngelProgress. The later
    /// stage increments and return transfers remain separate. No literal reader is
    /// recovered; the name records the common sequence-start write, not completion of an
    /// angel night.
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
    /// The Derris hub/side-corridor protocol records the lower level layout in this bit.
    /// Side rooms 131/132 use landings at Z 0/1004/2010, while hub 130 uses
    /// corresponding lower/middle/upper scenery and camera bounds. Their return handlers
    /// usually clear the other two bits; several hub and portal entries set only this
    /// bit, so all original independent tests remain. The lower layout also enables hub
    /// event 3000 and is selected by the Sacred Stone portal from Salvation 152, the
    /// applicable Salvation 502/0530 route and the return from room 136.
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
    /// Add block index 0..7 (hub actor 1000+index, receiver actor 3000+index).
    /// The hub sets a mark at either inscription door; room 0135 spawns the
    /// marked block and clears that mark. Bit 172 separately chooses the
    /// transfer side, including its original clear inside the future-side loop.
    /// These marks are requests, separate from permanent block placement flags.
    BlockTransferPending = 164,
}

[
    /// Dynamic block-transfer marks shared by hub 0130 and receiving room 0135.
    Field0135FlagBase,
] {
    /// Add block index 0..7. Entry consumes the hub's marks into actors
    /// 3000+index at X -1282 or 1282, then clears each consumed mark.
    /// Transfer-side bit 172 is independent and is cleared inside the
    /// future-side branch, preserving the original ordering for queued blocks.
    BlockTransferPending = 164,
}

[
    /// Field-local bank for the original party-split protocol.
    Field0193FlagBase,
    /// Field-local bank for the original party-split protocol.
    Field0194FlagBase,
    /// Field-local bank for the original party-split protocol.
    Field0195FlagBase,
    /// Field-local bank for the original party-split protocol.
    Field0197FlagBase,
] {
    /// Iselia Ranch assignment bank. At 150 + character ID*3, clear/set of the first bit
    /// selects Reactor/Rescue Team. The next two bits encode slot 0..3 with weights 2/1.
    /// The original decoder skips Sheena (ID 5). These are packed selections, not
    /// affinity or rescue completion.
    PartyAssignmentBank = 150,
}

[
    /// Field-local bank for the original party-split protocol.
    Field0210FlagBase,
    /// Field-local bank for the original party-split protocol.
    Field0211FlagBase,
    /// Field-local bank for the original party-split protocol.
    Field0214FlagBase,
    /// Field-local bank for the original party-split protocol.
    Field0215FlagBase,
    /// Field-local bank for the original party-split protocol.
    Field0216FlagBase,
    /// Field-local bank for the original party-split protocol.
    Field0217FlagBase,
] {
    /// At 150 + character ID * 3, clear selects team A and set selects team B.
    /// The next two bits encode slots 1–3 with weights 2 and 1. Asgard Ranch
    /// decoders skip IDs 6, 7 and 8. Only IDs 6 and 7 overlap the saved
    /// leader in bits 168–171. Room 214 miswrites the low bit to 172.
    PartyAssignmentBank = 150,
}

[
    /// Field-local bank for the original party-split protocol.
    Field0361FlagBase,
    /// Field-local bank for the original party-split protocol.
    Field0362FlagBase,
    /// Field-local bank for the original party-split protocol.
    Field0366FlagBase,
] {
    /// Tower of Mana assignment bank. At 150 + character ID*3, clear/set of the first bit
    /// selects team A/B; the next two bits encode slots 1..3 with weights 2/1. Decoders
    /// skip IDs 6,7,8 whose triplets overlap two saved-leader words. Room0361 resets
    /// offsets0..29; the bank alias does not assign a character meaning to every bit.
    PartyAssignmentBank = 150,
}
}
