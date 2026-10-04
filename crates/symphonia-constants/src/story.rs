ids! {
    pub enum GlobalId: u16 {
        Story = 0,
        /// Word 0x44 requests Colette's automatic wing actor. The original
        /// native reader checks Colette actor 2 and a nonzero word before
        /// creating accessory actor 90021; its update retires the accessory
        /// when the request clears or its Colette owner is no longer present.
        /// This request is separate from angel progression, animation, shadow
        /// and collision settings, and does not guarantee immediate visibility.
        ColetteWingsRequested = 1,
        /// Also consulted by the Hima/unicorn route. Character appearance reads
        /// this same word at 0x4c as Colette's angel/crystal progression.
        ColetteAngelProgress = 3,
        WorldMusicBank = 4,
        /// Word 0x54 is the base of the indexed Katz expedition status array.
        /// Receptionists read 0 as idle, 1 as returned and values above 1 as
        /// still away. Starting an expedition writes 36000; collecting its
        /// result or cancelling clears the selected cell. Indexing and the
        /// separate result bytes at 0xa4 remain explicit script operations.
        KatzExpeditionStatusBase = 5,
        PalmacostaRanchAssaultRoute = 30,
        PalmacostaRanchDorrRoute = 31,
        /// The retail field debug menu names these words explicitly (messages
        /// 224-230, 240-246); normal script writes confirm the same quest scopes.
        FireSealProgress = 32,
        WaterSealProgress = 33,
        WindSealProgress = 34,
        LightSealProgress = 35,
        /// BoltzmanTowerKeyStage: early Sophia invitation and Piccaring/key search.
        BoltzmansBookRouteA = 36,
        /// PietroInfiltrationStage: Sophia's death report and the later ranch bargain.
        BoltzmansBookRouteB = 37,
        /// Initial Luin reaction before PalmacostaFirstArrivalComplete selects this route.
        AsgardRanchFirstPartRouteA = 38,
        /// Initial Luin reaction at/after that cutoff selects the later route.
        AsgardRanchFirstPartRouteB = 39,
        AsgardRanch = 40,
        BookOfRegeneration = 41,
        /// Word 0xe8, displayed as t_ice by the original debug menu. The
        /// gloves/lake/Celsius route shares this physical storage with an earlier
        /// Palmacosta 0206 battle counter; that counter's 0/20 are not pact phases.
        CelsiusPactRoute = 42,
        /// Word 0xec, displayed as t_earth. Tracks Gnomelette prerequisites,
        /// escort/chasm attempts, Gnome's pact and the later five-Gnomelette gate.
        GnomePactRoute = 43,
        /// Word 0xf0, displayed as t_shadow by the original debug menu.
        /// Includes the Blue Candle/Kate rescue prerequisite as well as the
        /// five-fragment temple puzzle and Shadow pact. Kate's separate route
        /// word and the individual fragment flags retain their own meanings.
        ShadowPactRoute = 44,
        LuinRebuilding = 46,
        LuinDonationProgress = 47,
        /// Word 0x100, displayed as t_spike in the original debug menu.
        /// Volt's aftermath sets 1 for the Undine/Volt link; completing the
        /// Sylph/Gnome and Efreet/Celsius pairs increments this count. The
        /// scripts use its value to select earthquake scenes and dialogue;
        /// Linkite Tree also checks 3 alongside the separate Shadow pact flag.
        /// This is a count, not a particular spirit's quest stage.
        SeveredManaLinkCount = 48,
        /// Words 0x104/0x108, displayed as s_lig_0x/s_lig_0y. Tower of Mana
        /// 0366 saves actor 480's X/Y positions and reuses them for spawning,
        /// beam geometry and puzzle checks. Values remain ordinary coordinates.
        /// The debug menu reuses 0x104/0x108/0x10c/0x110/0x114 for a saved
        /// return field, X, Y, Z and heading. These are shared storage cells.
        TowerOfManaLightPuzzle0X = 49,
        TowerOfManaLightPuzzle0Y = 50,
        /// Words 0x10c/0x110, s_lig_1x/s_lig_1y: actor 481's saved X/Y.
        TowerOfManaLightPuzzle1X = 51,
        TowerOfManaLightPuzzle1Y = 52,
        /// Words 0x114/0x118, s_lig_2x/s_lig_2y: actor 482's saved X/Y.
        TowerOfManaLightPuzzle2X = 53,
        TowerOfManaLightPuzzle2Y = 54,
        /// Words 0x11c/0x120, s_lig_3x/s_lig_3y: actor 483's saved X/Y.
        TowerOfManaLightPuzzle3X = 55,
        TowerOfManaLightPuzzle3Y = 56,
        /// Flanoir 317 assigns a party character ID; Heimdall 484 reads it.
        FlanoirCompanion = 57,
        /// Word 0x128, displayed as t_kate in the original debug menu.
        /// Tracks the Coliseum/prison/Ozette rescue route separately from the
        /// Blue Candle word. An earlier Seles gossip scene also writes input2000.
        KateRescueRoute = 58,
        /// Word 0x12c, labelled s_leaf / Valley of the medicinal herb in the
        /// original debug menu. Tracks the Ymir fruit, Heimdall admission and
        /// Latheon Mana Leaf Herb route. Earlier Palmacosta scripts reuse this
        /// storage as warp-room state; its room inputs are not quest stages.
        ManaLeafHerbRoute = 59,
        LinkiteTree = 60,
        /// Word 0x138: Palmacosta orienteering's selected-checkpoint bit mask.
        /// The selector rejects an already selected bit before setting it.
        /// The count and current checkpoint are separate halfwords at
        /// 0x134/0x136; retain the original count>=4 and checkpoint-5 exits.
        PalmacostaOrienteeringCheckpointMask = 62,
        /// Word 0x13c, displayed as sub_no. A shared side-event selector/state,
        /// including arena modes and encoded conversation/search counters.
        /// Clearing it does not itself cancel tasks or clear their saved flags.
        SideEvent = 63,
        /// Words 0x15c..0x178 save the eight formation members' costume
        /// indices across the Altamira beach and Meltokio banquet scenes.
        /// Cell 0 also serves as single-character costume scratch for Raine,
        /// Sheena and Colette in other scenes. Querying costume -1 returns the
        /// previous index; the saved values and formation bytes stay separate.
        SavedCostume0 = 71,
        SavedCostume1 = 72,
        SavedCostume2 = 73,
        SavedCostume3 = 74,
        SavedCostume4 = 75,
        SavedCostume5 = 76,
        SavedCostume6 = 77,
        SavedCostume7 = 78,
        /// Word 0x17c saves Lloyd's equipped-title query result for restoration
        /// after the Altamira beach and Meltokio banquet costume changes.
        SavedLloydEquippedTitle = 79,
        /// Word 0x188: Sea-Katz's Red Light/Green Light highest cleared level,
        /// displayed as such in bridge 0077 message 143. Retained game code
        /// raises it to the number of completed levels, up to three.
        SeaKatzHighestClearedLevel = 82,
        /// Word 0x18c starts three indexed per-level Red Light/Green Light
        /// records. A successful round saves its play-loop tick count if the
        /// old record is zero or greater. Message 143 formats these as times.
        SeaKatzBestTimeBase = 83,
        /// Word 0x19c holds the opaque result of loading LloydNeutral in the
        /// test skit. The original loader returns a resource-slot handle,
        /// consumed by the resource wait and portrait creation calls.
        TestSkitLloydNeutralHandle = 87,
        /// Word 0x1a0: Uncle Game's highest cleared-stage count in Triet 0485.
        /// Five unlocks high-speed mode; that mode adds five to its record.
        /// The test skit reuses this physical word as a Lloyd portrait handle.
        /// Its values therefore retain their original scalar expressions.
        UncleGameBestClearedStage = 88,
        /// Word 0x1a4 accumulates correct Uncle Game selections. The retained
        /// correct-answer helper increments it; the display and Midlife Crisis
        /// title gate read it independently of the best-stage record.
        UncleGameCorrectSelections = 89,
        /// Word 0x1a8 starts two Emotional Balloon round records in retained
        /// Izoold 0354 code: mode 4 (Non-stop) and mode 5 (Endless), indexed by
        /// mode minus four. Each keeps a maximum. The test skit also writes 1
        /// into this physical word; it has no quest-stage value domain.
        EmotionalBalloonBestRoundsBase = 90,
        /// Word 0x1b0 keeps the largest cafeteria Gald reward in Palmacosta
        /// 0070. Zero accepts the first result; the same result is paid as Gald.
        PalmacostaCafeteriaBestGaldReward = 92,
        /// Word 0x1b4 keeps the smallest completed orienteering field-tick
        /// time in Palmacosta 0056. Zero accepts the first result. This is
        /// independent of the checkpoint mask and the in-progress flag.
        PalmacostaOrienteeringBestTimeTicks = 93,
        /// Words 0x308/0x30c/0x310 hold the common battle event's initial eye
        /// position (0,1000,4000). SetPose passes these three signed coordinates
        /// to the original camera initializer before pitch and heading.
        /// They are coordinate storage, with no quest-stage value domain.
        BattleCameraEyeX = 178,
        BattleCameraEyeY = 179,
        BattleCameraEyeZ = 180,
    }
}

ids! {
    /// Alternate global indices at verified original Palmacosta instructions.
    /// These share storage with later quest routes; field-wide replacement
    /// would incorrectly rename the retained quest-debug routines.
    pub enum PalmacostaGlobalId: u16 {
        /// Word0xe8 counts returns from the warp-room enemy battle handler.
        /// Increment is outside its victory-only despawn branch. At20 it can
        /// display a hint while the two ranch routes are still early. This is
        /// the later Celsius route's storage, not a count of victories.
        WarpBattleCount = 42,
        /// Word0x12c is copied to halfword0x0818 to select warp-room layouts
        /// 0..8. Portal handlers update it; the card-door entries write7.
        /// It is not a card-bit mask or later Mana Leaf Herb quest progress.
        WarpRoomState = 59,
    }
}

ids! {
    /// Optional names for signed-byte memory addresses, not their stored values.
    /// These retain the original shared storage, indexing and signed narrowing.
    pub enum ByteOffset: u16 {
        /// Indexed Katz expedition result bytes, separate from status words.
        /// Keep the original payload, 0x80 flag and signed-byte operations.
        KatzExpeditionResultBase = 0xa4,
        /// Eight saved formation character bytes. The normal setters query
        /// formation slots 0..7; restoration reads these bytes independently
        /// of the saved costume words. These are physical shared cells.
        SavedFormation0 = 0x150,
        SavedFormation1 = 0x151,
        SavedFormation2 = 0x152,
        SavedFormation3 = 0x153,
        /// The debug menu also writes a truncated copy of its return heading
        /// here; its actual return warp uses a separate full-word heading.
        /// Preserve this original signed-byte store.
        SavedFormation4 = 0x154,
        SavedFormation5 = 0x155,
        SavedFormation6 = 0x156,
        SavedFormation7 = 0x157,
        /// Saved FieldLeader query byte used with the formation snapshots.
        SavedFieldLeader = 0x158,
        /// Separate indexed formation backup in Hima 0300 and Meltokio 0399.
        /// Hima restores and clears its cells; retain the original indexing.
        SecondarySavedFormationBase = 0x180,
    }
}

ids! {
    /// Optional names for signed-halfword addresses, not quest value domains.
    pub enum HalfwordOffset: u16 {
        /// Palmacosta orienteering selector count, distinct from its bit mask.
        /// The original count>=4 early exit and increment remain unchanged.
        PalmacostaOrienteeringCheckpointCount = 0x134,
        /// Current orienteering checkpoint; the selector's checkpoint5 early
        /// exit writes14, while its count>=4 exit writes15. Keep these values.
        PalmacostaOrienteeringCurrentCheckpoint = 0x136,
        /// Heimdall 0284 maps the selected Flanoir companion to actor IDs2..8
        /// and uses this halfword to query that actor's X/Y/Z positions.
        HeimdallCompanionActor = 0x146,
    }
}

ids! {
    /// GlobalId::KateRescueRoute, word 0x128. Separate from ShadowPactRoute's
    /// Blue Candle prerequisite and from the individual rescue/affinity flags.
    pub enum KateRescueStage: u32 {
        /// Meltokio 0399's Sebastian entry gate tests zero before his report.
        ExecutionReportNotHeardInput = 0,
        /// Meltokio 0399 sub_0A9F reports Kate's planned execution and suggests
        /// the Coliseum passage, but asks the party to visit the laboratory first.
        /// Retained Meltokio test choices can also select this phase directly.
        KateExecutionReportHeard = 1000,
        /// Rescue-registration dispatch input. Laboratory 0394's conversation
        /// writes it from1000, and Coliseum0390's test menu also selects it.
        /// Meltokio0376's earlier Seles/new-Chosen gossip writes the same input;
        /// this number alone does not prove that the rescue plan was heard.
        ColiseumRescueRegistrationInput = 2000,
        /// All eight entrant branches of Meltokio0390 sub_0354 write this after
        /// accepted registration, before transfer to the waiting room.
        ColiseumRescueRegistrationAccepted = 3000,
        /// Waiting-room0391's readiness scene writes this before entering the
        /// arena. It is not the result of the subsequent rescue bout.
        ColiseumRescueBoutReady = 4000,
        /// Arena0392 sub_02DA is called on the non-Defeat branch, writes this,
        /// restores10percent HP/TP and returns to the waiting room's prison exit.
        ColiseumRescueBoutCleared = 5000,
        /// Prison0411 sub_02D3 finishes Kate's escape scene and party restoration,
        /// removes her cell actor and transfers to Zelos's house0380.
        KatePrisonEscapeComplete = 6000,
        /// House0380 sub_0F4C: Kate requests escort to her ruined birthplace,
        /// Ozette, and Lloyd agrees. The family discussion there remains later.
        KateOzetteEscortAgreed = 7000,
        /// Tower of Mana0361's retained Kate-flag-set-to10000 choice writes it.
        /// No normal writer or literal reader establishes a separate milestone.
        RetainedKate10000Preset = 10000,
        /// Ozette0433 and retained0425 finish Kate's Pope/half-elf discussion.
        /// The shared Shadow route also advances separately in that scene.
        KateOzetteFamilyDiscussionComplete = 11000,
    }
}

ids! {
    /// GlobalId::SideEvent, word0x13c. These identify selectors and encoded
    /// states, not global story milestones. Some ranges also count conversations
    /// or search contacts; increments retain their original arithmetic.
    pub enum SideEventState: u32 {
        /// No side-event state selected. Scripts clear this at many handoffs;
        /// this store alone does not cancel tasks or reset quest flags.
        Idle = 0,
        /// Mizuho0326's retained exit scene uses >=2000, not20000. This is
        /// the original inclusive reader bound, not a duel-permission milestone.
        MizuhoExitSceneLowerBound = 2000,
        /// Zelos's house0399 accepts the noble-party invitations, snapshots
        /// the party and starts the formal-costume/banquet route.
        NoblePartyInvitationsAccepted = 10100,
        /// Castle0405 finishes the audience/hall-entry scene and transfers0401.
        NoblePartyHallEntry = 10101,
        /// Hall0401 records its terrace invitation and starts the conversation
        /// counter here. Individual companion conversations increment the word.
        NoblePartyConversationBase = 10102,
        NoblePartyOneConversation = 10103,
        NoblePartyTwoConversations = 10104,
        NoblePartyThreeConversations = 10105,
        /// Four conversations from10102 reach this threshold. The hall/terrace
        /// departure helpers also select it before returning to Zelos's house;
        /// it is both a counter target and a return-dispatch input.
        NoblePartyConversationTarget = 10106,
        /// Mizuho0326 reports Kuchinawa's duel request and begins its permission
        /// route. The duel, result flags and Corrine's bell remain separate.
        KuchinawaDuelReported = 20000,
        /// Mizuho0327 and the retained0326 conversation accept Lloyd as observer
        /// and direct the party to tell Orochi when ready.
        KuchinawaObserverPermissionGranted = 20001,
        /// Orochi's ready choice in0326 selects this before the isle transfer.
        KuchinawaDuelDeparture = 20003,
        /// Waiting-room0391 uses >=80000 for its Coliseum dispatch. Preserve
        /// the unbounded comparison; this boundary is not itself an entry mode.
        ColiseumDispatchLowerBound = 80000,
        /// Solo Coliseum admission modes; original prices5000/10000/30000.
        ColiseumSingleBeginner = 80101,
        ColiseumSingleIntermediate = 80102,
        ColiseumSingleAdvanced = 80103,
        /// Three-member team modes; the original menus offer Beginner15000 and
        /// Advanced40000, with no intermediate team selector in these writers.
        ColiseumTeamBeginner = 80111,
        ColiseumTeamAdvanced = 80112,
        /// Toize mine0415's Tabatha/Presea scene, also selected by retained0414.
        PreseaExsphereVoicesVisit = 120200,
        /// Sybak0434 accepts the lost-child search. Subsequent contacts count
        /// above this base; saved per-person information flags remain separate.
        SybakLostChildSearchBase = 130000,
        /// Record301's first denial assigns130000+1, even if other contacts
        /// already changed the counter; other contacts increment. Preserve that
        /// assignment rather than repairing it into an increment. This value
        /// can also be reached through other inquiry sequences.
        SybakLostChildCounterOne = 130001,
        /// Search counter base+3. Reunion entry requires this value together
        /// with the relevant story, party and not-yet-reunited checks. It does
        /// not identify three particular people or prove the reunion occurred.
        SybakLostChildCounterTarget = 130003,
        /// Palmacosta academy0068/0069 and retained0072/0073 prepare the study
        /// session for Genis's examination, clearing the selector afterward.
        PalmacostaAcademyStudySession = 140100,
        /// Helpful study responses increment140100. These are preparation
        /// points, not the examination's displayed score or a title award.
        PalmacostaStudyOnePreparationPoint = 140101,
        PalmacostaStudyTwoPreparationPoints = 140102,
        PalmacostaStudyThreePreparationPoints = 140103,
        /// The study scene adds100, retaining its0..3 preparation points for
        /// the examination results. Zero shows Mighty400/Genis398; one/two
        /// show398/398; three show Mighty398/Genis400. The arithmetic and both
        /// inclusive tie-input comparisons are retained.
        PalmacostaExamZeroPreparationPoints = 140200,
        PalmacostaExamOnePreparationPoint = 140201,
        PalmacostaExamTwoPreparationPoints = 140202,
        PalmacostaExamThreePreparationPoints = 140203,
        KratosPalmacostaSwordLesson = 160100,
        KratosAsgardSwordLesson = 160200,
        KratosLuinSwordLesson = 160300,
        KratosHimaFinalSwordLesson = 160400,
        /// Altamira0027 starts Presea's mascot-debut sequence with George.
        PreseaMascotDebut = 220100,
        /// Castle0402 selects the return from Regal's cooking challenge; its
        /// good/bad dish ending flags retain which outcome was chosen.
        RegalCookingChallengeReturn = 230000,
        /// Castle0404's maid substitution and its later return to the entrance.
        ColetteMaidSubstitution = 240000,
        ColetteMaidJobReturn = 240001,
        /// Reader-only input at Martel0307's exit: Colette says she must do
        /// her best alone and is moved back inside. No literal writer recovered.
        ColetteSoloTempleExitBlockedInput = 270100,
        /// Janet0398's repeat response before the separate Horace conversation.
        PreseaJanetRepeatVisit = 390100,
        /// Janet's first conversation has been recorded, without the later
        /// Horace-conditioned followup. This does not complete the whole quest.
        PreseaJanetFirstVisit = 390101,
        /// Horace's flag is already set; Janet's followup is selected for the
        /// automatic exit scene, which advances390103 and marks the second visit.
        PreseaJanetHoraceFollowupPending = 390102,
        PreseaJanetSecondVisitReturn = 390103,
        /// Altamira's mother accepts help finding Mary, Jo, Beth and Diana.
        AltamiraLostDaughtersSearch = 470100,
        /// All daughters have reunited; the hotel reward handoff is pending.
        AltamiraLostDaughtersHotelReward = 470101,
        /// Retained Triet0487 inn branch transfers to0525 for the Kratos war
        /// discussion. This is a side-scene selector, not a main story stage.
        TrietKratosWarDiscussion = 520000,
    }
}

ids! {
    /// GlobalId::CelsiusPactRoute, word 0xe8. Gloves and CelsiusTear inventory,
    /// the frozen-lake geometry and pact flags remain separate from this word.
    /// No zero/20 variants: earlier Palmacosta code uses them as counter values.
    pub enum CelsiusPactStage: u32 {
        /// Ice 0324 entry advances zero here without an introductory dialogue.
        TempleEntryHandled = 100,
        /// Flanoir 0320 tells a visitor with one or two PenguinistQuills to
        /// bring three; Ice 0324 sub_4BE0 discusses the unfrozen lake, CelsiusTear
        /// and protective gloves. Both can write this information phase, which
        /// does not establish glove possession. The seal-test menu also writes it.
        PenguinistGlovesRequirementExplained = 1000,
        /// Ice 0324 event 2001's three successful freeze branches write this.
        /// The retained ICE=2000 test also selects the phase directly.
        LakeFrozen = 2000,
        /// Ice 0325's retained ICE=3000 seal-test choice writes this number.
        /// No normal event or literal reader establishes a further milestone.
        RetainedSealTest3000 = 3000,
        /// Ice 0325 entry uses <40000 for the initial Celsius encounter.
        /// This is an exclusive dispatch limit, with no recovered literal writer.
        InitialBattleInputLimit = 40000,
        /// Ice 0325 sub_075E: Defeat(3) revives the party, restores 10 percent
        /// HP/TP and selects the Celsius retry encounter.
        CelsiusBattleRetryAvailable = 41000,
        /// Ice 0325 sub_075E: Sapphire, summon techniques, pact flag and
        /// the relevant departure dialogue precede this write.
        CelsiusPactRewardsComplete = 50000,
        /// Ice 0323 sub_244B handles the post-pact exit earthquake and party
        /// discussion before writing this, just before the return fade.
        ExitEarthquakeHandled = 51000,
    }
}

ids! {
    /// GlobalId::GnomePactRoute, word 0xec. Individual Gnomelette/potion,
    /// curry ownership, escort retry and exit-earthquake flags remain separate.
    pub enum GnomePactStage: u32 {
        /// Earth 0235's initial entry input; Toize 0413's Gnomelette response
        /// also reads zero. The entry helper advances it to 100.
        InitialTempleEntryInput = 0,
        /// Earth 0235 sub_0B96 advances the first entry without a dialogue.
        TempleEntryHandled = 100,
        /// Earth 0235's Gnomelette 5 refuses passage while Big Brother is away
        /// and directs the party to the mine. His separate returned flag is read.
        MissingGnomeletteSearchRequested = 1000,
        /// Earth 0235's gate conversation permits passage after Big Brother
        /// returns. The mine's potion and return flag are separate prerequisites.
        GnomeletteGatePassageGranted = 2000,
        /// Earth 0236 event 3100 introduces the spicy-food request and writes
        /// this before testing Curry recipe/ingredients. The recipe is not granted.
        SpicyFoodRequested = 11000,
        /// Earth 0236 event 3100 completes a curry scene and removes its trigger
        /// before this write; ingredient decrements follow it separately.
        GnomeletteCurryServed = 12000,
        /// Earth 0236 event 3200: Gnomelette 3 offers help at the chasm and
        /// says to meet at the secret passage. The escort is not yet completed.
        GnomeletteChasmHelpAgreed = 22000,
        /// Earth 0236 event 3300 introduces Big Brother's shortcut. Earth 0235
        /// also restores this escort-ready phase when re-entering from 23100;
        /// its retained reset event selects the same input.
        GnomeletteEscortReady = 23000,
        /// Earth 0235 sub_1759 starts the escort; sub_1C0C resumes it after
        /// the potion interruption. Area re-entry can reset it to 23000.
        GnomeletteEscortActive = 23100,
        /// Earth 0235 event 1406 stops Gnomelette 3 after enemy contact,
        /// displays his distress and restores his interaction label.
        EscortStoppedAfterEnemyContact = 23200,
        /// Earth 0235 sub_1887 finds at least one of PalmaPotion, FlanoirPotion
        /// or MizuhoPotion before opening the potion choice. None is consumed yet.
        EscortPotionChoiceAvailable = 23300,
        /// The other sub_1887 branch has none of those three potions. This is
        /// the unavailable-potion state, not proof that a potion was handed over.
        EscortPotionUnavailable = 23400,
        /// Earth 0235's escort reaches its final waypoint and removes actor1204.
        /// Earth 0237's retained test event also writes this phase directly.
        GnomeletteEscortDestinationReached = 23500,
        /// Earth 0237 sub_0DA6 says Do it right, records this failed earthquake
        /// attempt and then offers retry/leave choices. The chasm is still open.
        JointEarthquakeAttemptFailed = 23600,
        /// Earth 0237 sub_0A7C completes the falling-path/landing sequence,
        /// removes the Gnomelette and clears its earthquake-retry flag.
        ChasmPathDropped = 24000,
        /// Earth 0237 entry uses <40000 for the initial Gnome encounter.
        /// This is an exclusive dispatch limit, not a recovered event at 40000.
        InitialBattleInputLimit = 40000,
        /// Earth 0237 sub_21EE's defeat branch selects this retry phase and
        /// marks TempleOfEarthArenaReloadPending before restoring the field view.
        GnomeBattleRetryAvailable = 41000,
        /// Earth 0237 sub_21EE: pact flag, Ruby, summon techniques and the
        /// relevant departure conversation precede this write.
        GnomePactRewardsComplete = 50000,
        /// Earth 0235 event 1400 finishes the post-pact exit earthquake
        /// discussion and camera restoration before the return fade.
        ExitEarthquakeHandled = 55000,
        /// Earth 0236 event 3400 reunites the five Gnomelettes, removes actors
        /// 601..605 and the blocking trigger, then writes this opened-gate phase.
        AllGnomelettesPassageOpened = 60000,
    }
}

ids! {
    /// GlobalId::ShadowPactRoute, word 0xf0. These are route phases and
    /// explicitly identified dispatch inputs, separate from pact/fragment bits.
    pub enum ShadowPactStage: u32 {
        /// Darkness 0125's entrance dispatch selects the first darkness
        /// explanation at zero. This names the observed initial input.
        InitialTempleVisitInput = 0,
        /// Darkness 0125 sub_057A: the party cannot proceed in the darkness
        /// and Sheena proposes consulting the Elemental Research Laboratory.
        /// Meltokio 0380's retained Shadow-1000 test also selects this phase.
        LaboratoryHelpForDarknessProposed = 1000,
        /// Meltokio 0380 sub_1371: Lloyd proposes going to the laboratory and
        /// Raine warns that they are wanted. This precedes the laboratory visit.
        FirstLaboratoryVisitPlanned = 2000,
        /// Meltokio 0380's retained Shadow-3000 debug preset writes this.
        /// Its exit dispatch selects the laboratory-revisit conversation only
        /// alongside main-story RegalAltamiraVisitRequested. No normal writer
        /// for this input is recovered; do not invent an expedition milestone.
        LaboratoryRevisitDispatchInput = 3000,
        /// Meltokio 0380 sub_14B0: Lloyd and Sheena hope the laboratory's
        /// expedition has returned. Its door can still use the locked response.
        LaboratoryRevisitPlanned = 4000,
        /// Meltokio 0394 sub_1613: staff discuss the Blue Candle and Kate's
        /// execution; the party agrees to use the Coliseum passage to rescue her.
        BlueCandleKateRescuePlanAgreed = 10000,
        /// Ozette 0433 sub_115D: Kate explains her relationship to the Pope
        /// and the party discusses half-elves before returning for the candle.
        /// This is later than the separate prison-rescue flag and route word.
        KateOzetteDiscussionComplete = 20000,
        /// Meltokio 0394 sub_1CA5 thanks the party and awards BlueCandle.
        BlueCandleObtained = 30000,
        /// Darkness 0125 sub_0C30: the Blue Candle lights the entrance and
        /// the party remarks that the Summon Spirit's mana feels unstable.
        BlueCandleUsedAtEntrance = 31000,
        /// Darkness 0126 sub_3E4B explains the five physical fragments, their
        /// aversion to light and the need to lead them back to the seal.
        ShadowFragmentsExplained = 32000,
        /// Darkness 0125 sub_114A: the controlled character agrees to inspect
        /// the passage alone. This does not assert that the passage is traversed.
        SoloPassageEntryAgreed = 32100,
        /// Darkness 0126 sub_4607: the first changed-ring trial and Lloyd's
        /// Did anything change remark finish before this write.
        DarknessRingFirstTrialComplete = 32200,
        /// Darkness 0126 sub_47FA moves linked block 3101 to (-400,105,-133),
        /// waits for the motion and restores the camera before writing this.
        FirstLinkedBlockShiftComplete = 32300,
        /// Darkness 0126 sub_57B3 writes this before its second block sequence,
        /// which moves linked block 3102's Y toward -1715. It marks the start.
        SecondLinkedBlockMoveStarted = 32400,
        /// Darkness 0126 sub_28DF: all five gathered-fragment flags are set,
        /// then the party discusses taking them down to the bottom-level seal.
        FiveShadowsGatheredOnUpperFloor = 32500,
        /// Darkness 0126's monitor requires all five Z values below -1900 and
        /// all five Y values above -1100, then starts the lower-floor handoff.
        FiveShadowsReadyForLowerFloor = 33000,
        /// Darkness 0127 entry restoration and its retained event 8000 accept
        /// this alongside 33000. No direct literal writer is recovered.
        LowerFloorAlternateEntryInput = 33001,
        /// Darkness 0127's monitor requires all five fragments below Z -8000,
        /// then removes the transition triggers and starts the final seal scenes.
        FiveShadowsReachedFinalSealLevel = 34000,
        /// Darkness 0127 sub_2522: battle outcome Defeat(3) takes Shadow's
        /// Leave response, revives/restores the party and writes this retry phase.
        ShadowBattleRetryAvailable = 41000,
        /// Darkness 0127 sub_2522: the pact, ShadowPactFormed bit, Amethyst,
        /// summon-technique awards and departure discussion precede this write.
        ShadowPactRewardsComplete = 50000,
    }
}

ids! {
    /// GlobalId::ManaLeafHerbRoute, word 0x12c. This route spans Ymir,
    /// Heimdall and Latheon; it is independent of the main story word and of
    /// item possession. Failed Ymir deliveries can restore FruitRouteReady.
    /// Earlier Palmacosta warp-room state reuses the storage without these phases.
    pub enum ManaLeafHerbStage: u32 {
        /// Ymir 0519 sub_32F1: Raine identifies Heimdall ahead and Genis recalls
        /// his birthplace. The blue seed and fruit search still follow.
        YmirApproachToHeimdallConfirmed = 1000,
        /// Ymir 0520 event 5100: the selected character notices a round blue
        /// object. It is examined before the blue-seed pickup, not the fruit.
        YmirBlueObjectNoticed = 1010,
        /// Ymir 0520 event 3600 grants BlueSeed and discusses planting it.
        YmirBlueSeedObtained = 1100,
        /// Ymir 0519's flower-inspection dispatcher accepts 1101..1399 for
        /// the one-more-seed-space dialogue. This is a reader boundary, not a
        /// recovered event at 1101; the authored inclusive comparison remains.
        YmirOneSeedSpaceDialogueLowerBound = 1101,
        /// Ymir 0519 sub_2D48 grows the blue flowers after seed planting.
        YmirBlueSeedPlanted = 1200,
        /// Ymir 0521 sub_3CEF: a small fish brings the chest to (-3126,-462,-64).
        /// WhiteSeed is awarded separately by the chest's pickup event.
        YmirWhiteSeedChestRecovered = 1300,
        /// Ymir 0521 event 3400 awards WhiteSeed, retaining its <1400 guard.
        YmirWhiteSeedObtained = 1400,
        /// Ymir 0519's flower-inspection dispatcher accepts 1401..2999 for
        /// the no-space-to-plant dialogue. No literal writer sets this boundary.
        YmirNoSeedSpaceDialogueLowerBound = 1401,
        /// Ymir 0519 sub_2FFE grows the white flowers after seed planting.
        YmirWhiteSeedPlanted = 1500,
        /// Ymir 0520 sub_717E starts the fruit delivery puzzle at this phase.
        /// Multiple failed fish routes and re-entry paths reset it here while
        /// leaving seed progress intact; this does not assert a fruit pickup.
        YmirFruitRouteReady = 1600,
        /// Ymir 0520 sub_39D4: the boar knocks down the fruit, marks
        /// FruitKnockdownMarked and places interaction actor 3904 at (1042,-208,112).
        YmirFruitKnockedDown = 1700,
        /// Ymir 0520 sub_421E advances from 1700 after the boar sequence,
        /// placing fruit interaction actor 3904 at (2027,6,-50).
        YmirFirstBoarFruitShiftComplete = 1710,
        /// Ymir 0520 sub_2432 advances from 1710 after the fish route,
        /// placing fruit interaction actor 3904 at (-818,614,112).
        YmirFishFruitTransferComplete = 1720,
        /// Ymir 0520 sub_2FD9 advances from 1720, removes interaction actor
        /// 3904 and places carrier 3601 at (-2500,541,-70). This is an alternate
        /// transfer route, distinct from the carrier placement at phase 1800.
        YmirFruitFirstTransferRouteReady = 1725,
        /// Ymir 0520 sub_4BFF advances from 1720 after its boar sequence.
        YmirSecondBoarFruitShiftComplete = 1730,
        /// Ymir 0520 sub_2FD9 advances from 1730, removes interaction actor
        /// 3904 and places carrier 3601 at (-2532,-53,-70).
        YmirFruitSecondTransferRouteReady = 1800,
        /// Ymir 0521 sub_502B writes this before moving carrier 3900 and
        /// small fish 3005 to (2000,-83,-70) and (2080,-83,-82), respectively.
        YmirFinalFishRouteStarted = 1810,
        /// Ymir 0521 sub_2E87 advances from 1810 only on the successful route
        /// past the boulder, requiring both boulder-hit flags. Failure resets 1600.
        YmirFruitCarriedPastBoulder = 1900,
        /// Ymir 0519 event 4800 writes this before the return approach moves
        /// carrier 3700 and fish 3004. The pickup is not yet available.
        YmirFruitReturnRouteStarted = 1910,
        /// Ymir 0519 sub_3817 advances from 1910 after installing pickup actor
        /// 3404 at (-429,576,-70) and removing the fish. Awarding the fruit follows.
        YmirFruitPickupAvailable = 1920,
        /// Ymir 0519 event 3404 marks YmirFruitObtained and grants YmirFruit.
        YmirFruitObtained = 2000,
        /// Both reward-capacity branches of Ymir 0521's boy conversation write
        /// this after handing over YmirFruit; the MetalSphere reward can be full.
        YmirFruitGivenToBoy = 3000,
        /// Heimdall 0282 sub_0A6F: the entrance exchange with Kratos and the
        /// guard ends with Raine and Genis waiting outside under the half-elf ban.
        HeimdallHalfElvesDeniedEntry = 4000,
        /// Heimdall 0289 sub_02C4: the elder explains Latheon's location and
        /// provides his staff for the watchman, after discussing Colette's illness.
        ElfEldersStaffReceived = 5000,
        /// Latheon 0492 event 4001 explains feeding the air-blowing flowers.
        LatheonAirFlowersExplained = 6000,
        /// Latheon 0499's first Storyteller interaction accepts the inclusive
        /// range 0..8000. This is its upper reader boundary, not a quest event.
        StorytellerFirstAudienceUpperBound = 8000,
        /// Latheon 0499 sub_01FB: the Storyteller accepts the elder's proof
        /// and agrees to lead the party to the herb, which remains uncollected.
        StorytellerHerbGuidanceAgreed = 9000,
        /// Latheon 0497 sub_058D: the Storyteller points to the cave ahead.
        StorytellerHerbCaveDirectionsHeard = 10000,
        /// Reader-only alternate input accepted alongside 10000 by Latheon
        /// 0495's cave-approach and 0499's Storyteller dispatchers. No direct
        /// literal writer is recovered.
        LatheonWaterfallApproachAlternateInput = 11000,
        /// Latheon 0495 sub_06C3: its three waterfall/cave dialogue variants
        /// converge here, including the variant still looking for a way across.
        /// This does not assert that the waterfall has already been split.
        LatheonWaterfallCaveApproachDiscussed = 12000,
        /// Latheon 0496 event 4003 defeats the guardian and awards ManaLeafHerb.
        ManaLeafHerbObtained = 13000,
        /// Latheon 0499 sub_08C1: after returning with the herb, the Storyteller
        /// explains Mithos, his companions and the divided worlds. Many later
        /// side-event readers use this threshold; it is not Colette's cure itself.
        StorytellerMithosHistoryHeard = 14000,
        /// Ymir 0519's flower-inspection dispatcher accepts 3000..999999 for
        /// the fruit-search aftermath remark. This is an upper reader bound,
        /// distinct from the equal-valued controlled-actor selector namespace.
        YmirFruitAftermathDialogueUpperBound = 999999,
    }
}

ids! {
    pub enum QuestStep: u32 {
        UnknownId301 = 301,
        UnknownId1000 = 1000,
        UnknownId6000 = 6000,
        UnknownId10000 = 10000,
        PalmacostaDorrRouteComplete = 15000,
        UnknownId40000 = 40000,
        UnknownId600000 = 600000,
    }
}

ids! {
    pub enum StoryStage: u32 {
        IseliaExile = 903000,
        FirstCampComplete = 1000000,
        TrietWantedPostersSeen = 1001000,
        UnknownId1101000 = 1101000,
        UnknownId1201000 = 1201000,
        UnknownId1208000 = 1208000,
        GuardTechniqueTutorialComplete = 1301000,
        UnisonAttackTutorialComplete = 1403000,
        PreseaAwakened = 11903000,
        RheairdsRecovered = 12204000,
        UnknownId12400000 = 12400000,
        OzetteAttack = 12601000,
        OtherworldlyGateSearch = 12904000,
        MithosPanpipeReceived = 13201000,
        RheairdsDimensionalTravelUnlocked = 13503000,
        UnknownId20201000 = 20201000,
        ManaCannonFired = 20401000,
        IseliaRanchRescueComplete = 20701000,
        UnknownId20801000 = 20801000,
        SeekingZelosCruxisCrystal = 21400000,
        ZelosCruxisCrystalRecovered = 21401000,
        UnknownId22601000 = 22601000,
    }
}

ids! {
    pub enum StoryFlag: u16 {
        RegalFullNameRevealed = 27,
        ManualMovementLearned = 104,
        ManualBasicAttacksLearned = 105,
        ManualDefenseLearned = 106,
        ManualOtherActionsLearned = 107,
        ManualTargetingLearned = 108,
        ManualEXSkillSettingsLearned = 109,
        ManualSpecialFeaturesLearned = 110,
        ManualCompoundEXSkillsLearned = 111,
        ManualCombosLearned = 112,
        ManualSpecialAttackCombosLearned = 113,
        ManualStatusEffectsLearned = 114,
        ManualCuringTableLearned = 115,
        ManualStrategySettingsLearned = 116,
        ManualSettingOrdersLearned = 117,
        ManualIssuingOrdersLearned = 118,
        ManualSpAttackShortcutsLearned = 119,
        ManualUnisonAttackSettingsLearned = 120,
        ManualUsingUnisonAttacksLearned = 121,
        ManualLinkingSpecialAttacksLearned = 122,
        ManualEffectOfAttributesLearned = 123,
        ManualElementalBasicsLearned = 124,
        ManualOverLimitsLearned = 125,
        ManualGuardBreakLearned = 126,
        ManualGradeLearned = 127,
        ManualTechnicalSmashLearned = 128,
        ManualAdvancedUAttacksLearned = 129,
        ManualSummoningSpiritsLearned = 130,
        ManualSpecialAttackChangesLearned = 131,
        ManualBattleAdviceLearned = 132,
        ManualReversingRanksLearned = 133,
        SwordDancerTailVisible = 147,
        SwordDancerWingsVisible = 148,
        SavePointTutorialSeen = 520,
        LongRangeTrietDesertFlag1 = 901,
        LongRangeOssaMountainsAndIzooldFlag1 = 902,
        LongRangeNEPalmacostaAndHakonesiaPeakFlag1 = 903,
        LongRangeEPalmacostaAndThodaFlag1 = 904,
        LongRangeEPalmacostaAndThodaFlag2 = 905,
        LongRangeELuinAndAsgardFlag1 = 906,
        LongRangeELuinAndAsgardFlag2 = 907,
        LongRangeWLuinAndHimaFlag1 = 908,
        LongRangeKatzIslandFlag1 = 909,
        LongRangeMeltokioRegionFlag1 = 911,
        LongRangeMeltokioRegionFlag2 = 912,
        LongRangeSybakAndNEArchipelagoFlag1 = 913,
        LongRangeSybakAndNEArchipelagoFlag2 = 914,
        LongRangeGaoracchiaAndFlanoirFlag1 = 915,
        LongRangeAltamiraAndYmirFlag1 = 916,
        LongRangeGaoracchiaAndFlanoirFlag2 = 917,
        LongRangeAltamiraAndYmirFlag2 = 918,
        LongRangeAltamiraAndYmirFlag3 = 919,
        LongRangeTheMiningMountainRangeFlag1 = 920,
        LongRangeTheMiningMountainRangeFlag2 = 921,
        LongRangeSybakAndNEArchipelagoFlag3 = 922,
        SandWormSightingHeard = 1150,
        CursedSwordRumorHeard = 1151,
        CaravanRoaming = 1152,
        SoulEaterAcquired = 1271,
        DevilsArmAcquired = 1287,
    }
}
