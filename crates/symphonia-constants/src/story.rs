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
    /// The word at 0x4c. Fire writes 1; Wind/Water/Light read 1 for Remiel's
    /// second-seal dialogue. Shared camp 0522 then adds 100 for each subsequent
    /// seal night. The first Fire camp uses a separate main-story marker.
    /// Retained camp 0240 assigns 201 inside a condition; preserve that operator.
    pub enum ColetteAngelStage: u32 {
        BeforeFirstSeal = 0,
        FirstSealReleased = 1,
        /// Camp 0522 sub_065F at input 1 discusses Colette being unable to sleep, then adds 100. Wind 0510 sub_0447 reads resulting 101 for Remiel's third-seal dialogue. This is the second seal's night, rather than the first Fire camp. The original debug menus retain their exact presets.
        SecondSealNightComplete = 101,
        /// The shared camp's 101 branch discovers Colette's bleeding hand without pain and detours to the private coffee scene in retained 0240. The normal +100 continuation reaches 201; Remiel's next blessing opens the route to the Tower of Salvation. Camp 0240 also assigns 201 inside a condition, while 0522 compares its updated value with 201 before setting Luin ruined. Preserve that distinct assignment quirk.
        ThirdSealNightComplete = 201,
        /// Shared camp 0522 handles input 201 after the fourth pre-Tower seal, with Colette's voice loss and Sheena explaining Tethealla, then adds 100 to reach 301. Lake Umacy's cannot-speak debug option also assigns 301. The first Fire camp and the later Tower soul-loss phase remain separate.
        FourthSealNightComplete = 301,
        /// Dog-naming, NPC greetings, academy/fake-Chosen side events and an Undine-pact response compare against 300. Most readers pair >=300 with <=SoulLost for Colette's silent branch, or <300 with >SoulLost for speech eligibility; the pact response uses <300 alone. Palmacosta 0056 shows an ellipsis instead of her greeting inside the range. This is an inclusive reader boundary, with no recovered constant setter or event at 300.
        VoicelessEligibilityLowerBound = 300,
        SoulLost = 1000,
        SoulRestored = 2000,
        CrystalDiseaseRevealed = 3000,
        CrystalDiseaseCured = 10000,
        /// Iselia 0344 and 0346 entry call their Colette/Lloyd village-entry appeal helper only for ColetteAngelProgress <301 AND >=20000. Those conditions are mutually exclusive for an unchanged word. Preserve the original >=20000 operand and eager AND; do not repair it to 2000 or OR. The name describes the retained helper-selection bound, not a reachable angel milestone or recovered setter.
        IseliaEntryAppealLowerBound = 20000,
    }
}

ids! {
    /// GlobalId::FireSealProgress; seal scenes, camp and later pact scenes remain distinct.
    pub enum FireSealStage: u32 {
        /// Triet Ruins 0221 sub_0A13 runs formation 12, sets FireSealGuardianDefeated and writes this before Colette's altar prayer, Remiel's blessing and the separate main FireSealReleased stage. The retained Efreet debug choice also writes it directly. This word alone is not a completed pact or angel night.
        GuardianBattleAftermath = 21000,
        /// Triet Ruins 0221 sub_4C8E writes this after Efreet accepts the request to test Sheena, before party reorganization and formation 23 or 39. Failed trials preserve this phase. The different battle formation and dialogue depend on the original main-story branch.
        EfreetTrialIntroduced = 41000,
        /// Triet Ruins 0221 sub_54BA writes this before the vow, Garnet, summon
        /// techniques and EfreetPactFormed bit. It persists through the success
        /// scene and the shared synopsis checks.
        EfreetVictoryAftermathStarted = 50000,
        /// Triet Ruins 0218 sub_3DF7 writes this after the exterior earthquake discussion only on its word-0x0100-equals-2 branch, before restoration. The Gnome/Sylph conditions select different dialogue. Preserve that original condition and the separate pending-earthquake flag.
        ExitEarthquakeDiscussionComplete = 51000,
    }
}

ids! {
    /// GlobalId::WaterSealProgress; seal scenes, camp and later pact scenes remain distinct.
    pub enum WaterSealStage: u32 {
        /// Thoda dock 0082 sub_059D tests zero before the first washtub and Raine-water-fear introduction. Subsequent departures use the >=1000 branch. This is the initial WaterSealProgress word, separate from other temples' equal-valued states.
        BeforeWashtubIntroduction = 0,
        /// Thoda dock 0082 sub_059D writes this after the first washtub introduction and party restoration, before clearing SightseeingBoatDeparturePending and playing the travel cinematic. The arrival conversation on Thoda uses a separate later phase.
        FirstWashtubDepartureMarked = 1000,
        /// Thoda 0006 sub_25F5 plays the first washtub-arrival discussion, including Raine's relief and the optional Sheena/Altamira exchange. It writes this before the common restoration helper; the lookout sign and oracle stone are later phases.
        FirstThodaArrivalConversationComplete = 10000,
        /// Thoda 0006 sub_2A58 discusses the geyser and Colette recognizes a familiar sign on the lookout platform. Party restoration precedes this write. The oracle-stone entrance sequence has not yet completed.
        GeyserLookoutSignNoticed = 11000,
        /// Thoda 0006 sub_8943 identifies the oracle stone and handles the entrance scene with route-dependent book, Sheena, Corrine and Noishe material. Both setting paths write this before the shared helper. The BookConsulted and statue-retrieval branches keep their distinct dialogue; entering room 0007 is handled separately.
        OracleStoneEntryMarked = 12000,
        /// Thoda 0007 at the oracle-entry phase can play Kratos's assassin warning, Sheena's pact/Colette-consent discussion, or silently advance under its original conditions. All five setting paths share this entry-handled value; it does not guarantee that the consent discussion or any particular dialogue played.
        InitialTempleEntryHandled = 13000,
        /// Thoda 0010 sub_0B71 writes this after formation 13 and before the guardian bit, altar prayer and Remiel's blessing. The second/third/fourth seal dialogue depends on ColetteAngelProgress. This early phase must not be treated as a completed Undine pact or a fixed ordinal seal release.
        GuardianBattleAftermath = 20000,
        /// Thoda 0010 sub_0B71 writes this after the branch-specific Remiel/blessing and party discussion, before the common helper and optional first Undine trial. Colette's angel progress determines which ordinal seal was released; this value does not identify a fixed second seal or a completed camp night.
        SealReleaseConversationComplete = 21000,
        /// Thoda 0010 failure helpers sub_6320 and sub_63FA advance the pre-camp 21000 phase here after Undine says the party is not yet worthy. Later trial failures from 31000/40000 use the distinct 41000 phase. Repeated retries and the original battle-result conditions remain unchanged.
        UndineTrialFailedBeforeAngelNight = 22000,
        /// Thoda 0010 sub_64C0 writes this from 21000 or 22000 after the Aquamarine, water summon techniques and UndinePactFormed bit. The following angel-toxicosis camp has separate pending and completed phases. This is the early pact route, not Fire's equal-numbered progress.
        UndinePactCompleteBeforeAngelNight = 23000,
        /// Thoda 0006 sub_A0DC discusses Colette's post-seal illness, agrees to rest and writes this before transfer to camp 0522. The camp debug menu also directly selects 30000 for each of its three angel-night presets. This is not proof that the night conversation has finished.
        AngelNightCampPending = 30000,
        /// Camp 0522 sub_065F and retained camp 0240 sub_0048 update Colette's angel progression, advance WaterSealProgress from 30000 here and return to Thoda. Room 0240 retains its assignment-in-condition quirk. These are camp continuations, not merely debug presets or proof of an Undine pact.
        PostSealAngelNightComplete = 31000,
        /// Thoda 0007 entry at 31000 can play sub_0CF9's later Sheena/pact introduction under its original story, consent, party and pact conditions, or silently advance. Both setting paths use 40000; it does not prove the Undine trial was won.
        UndineRevisitEntryHandled = 40000,
        /// Thoda 0010 failure helpers sub_6320 and sub_63FA write this from 31000 or 40000 after Undine's not-yet-worthy response. The earlier pre-camp failed-trial phase is 22000. Preserve the distinction and all retry behavior.
        UndineTrialFailedAfterAngelNight = 41000,
        /// Thoda 0010 sub_64C0 writes this from 31000, 40000 or 41000 after the Aquamarine, summon-technique awards and UndinePactFormed bit. The earlier 21000/22000 success path instead writes 23000. Fire's equal-valued phase is written earlier in its different pact ceremony.
        UndinePactCompleteAfterAngelNight = 50000,
    }
}

ids! {
    /// GlobalId::WindSealProgress; early Asgard phases preserve the optional Balacruf +500 offset.
    pub enum WindSealStage: u32 {
        /// Balacruf 0507 entry tests zero before sub_236B discusses the building and adds 500. Asgard 0031 separately tests below 1000 before its ruin-history conversation and adds 1000. The optional prior Balacruf visit therefore offsets the early Asgard phases by 500; this word is not a set of independent flags.
        BeforeAsgardRuinHistory = 0,
        /// Asgard 0031 event_1_03ED_r10 calls sub_0FB4 then adds 1000. The ordinary phase is 1000, or 1500 after the optional Balacruf visit. The following Harley/Linar bomb incident has its own increment; do not replace these additions with assignments.
        RuinHistoryConversationComplete = 1000,
        /// Asgard 0031 events_1_07D3_r14 and_1_07D4_r15 run alternate Harley/Linar introductions, sub_1FD1 and sub_31DE, then add 1000. From the preceding phase this yields 2000 or 2500. Asgard 0029 tests those exact values before the follow-up discussion.
        RuinBombIncidentComplete = 2000,
        /// Asgard 0029 entry accepts 2000 or 2500 before sub_1240 discusses the two men and the attempted destruction. The 2500 alternative retains the optional earlier Balacruf +500 offset. Entry then adds 1000 on either path; this is not a separate bomb scene or literal setter.
        RuinBombIncidentCompleteAfterBalacrufVisit = 2500,
        /// Asgard 0029 entry calls sub_1240 at 2000 or 2500, adds 1000 and sets
        /// synopsis entry 33 (The Sacrificial Altar) to status 1. Asgard 0046
        /// accepts 3000..3999 for Aisha's explanation, including 3500 after the
        /// optional Balacruf visit. The permission-refused bit is separate.
        BombIncidentFollowupComplete = 3000,
        /// Asgard 0046 sub_02AA explains Aisha's sacrifice, Linar opening the
        /// seal and the Balacruf writing, then adds 1000. Asgard 0031 uses the
        /// resulting 4000 or 4500 for Raine's offer to dance. The synopsis
        /// checks also select 4000 <= progress < 5000.
        AishaSacrificeExplanationComplete = 4000,
        /// Asgard 0031 event_1_07D1_r13 accepts 4000..4500 before sub_5BDE's Raine-as-dancer agreement. The 4500 endpoint is the same explanation after the optional earlier Balacruf visit adds 500; Asgard 0046 adds 1000 to either incoming phase. Preserve the cumulative additions and the separate permission-refused flag.
        AishaSacrificeExplanationCompleteAfterBalacrufVisit = 4500,
        /// Asgard 0031 sub_5BDE has Raine volunteer as the dancer and the mayor consent, then adds 1000 before transfer to 0047. The resulting 5000..5999 range dispatches sub_3BA6's ritual and formation 18, and persists through its aftermath until inn 0033 advances it. It does not mean the guardian battle was already won at the addition.
        RaineDancerAgreementComplete = 5000,
        /// Asgard inn 0033 sub_0278 says Raine is still researching with Linar, then adds 1000, heals the party and removes Raine. The resulting 6000..6999 range selects the return conversation in 0046, where the map is deciphered and awarded. The inn addition itself does not grant the map.
        RaineResearchReturnPending = 6000,
        /// Asgard 0046 sub_0823 explains the deciphered map, restores Raine and
        /// grants MapOfBalacruf before adding 1000. Balacruf 0507 accepts both
        /// 7000 and 7500. The synopsis update also checks for the map itself.
        BalacrufMapReceived = 7000,
        /// Balacruf 0507 entry explicitly accepts 7500 alongside 7000 for
        /// sub_2E03. The optional earlier sub_236B visit adds 500 to cumulative
        /// Asgard progress. No literal assignment of 7500 was recovered.
        BalacrufMapReceivedAfterEarlierVisit = 7500,
        /// The shared field scripts set synopsis entry 33 (The Sacrificial
        /// Altar) to status 3 when the party holds MapOfBalacruf and
        /// 7000 <= WindSealProgress < 8000. This exclusive bound includes both
        /// 7000 and 7500. No literal assignment of 8000 was recovered.
        BalacrufMapSynopsisUpperBound = 8000,
        /// Balacruf 0507 sub_2E03 instructs Colette to climb the central stairway and offer the Map at the altar, then writes 10000. The later oracle-stone opening and initial interior conversation remain separate phases.
        BalacrufAltarPlanAgreed = 10000,
        /// Balacruf 0507 event_1_07D0_r9 shows the Map responding, identifies the oracle stone and has Colette touch it. Scenery animation opens the entrance; the script writes 11000 before its shared helper and transfer to 0508. Preserve the original animations and transfer order.
        OracleStoneEntranceOpened = 11000,
        /// Balacruf 0508 sub_2394 plays Lloyd's exploration enthusiasm, Kratos's response and Colette hearing the wind, then writes 11400. Event_2_03E9_r1 later advances it before continuing deeper; this is not the guardian or Sheena battle aftermath.
        FirstInteriorConversationComplete = 11400,
        /// Balacruf 0508 event_2_03E9_r1 writes 11500 from 11400 before testing TowerOfManaSheenaEncounterSeen. The unseen branch transfers to 0507, whose entry selects sub_3C7E; the other branch directly writes 12000. Preserve the subsequent original transfer to 0509 and do not infer that the exterior cutaway has completed at this write.
        InitialInteriorExitMarked = 11500,
        /// Balacruf 0507 sub_3C7E writes 12000 after the Noishe growl and Sheena calling Corrine. Balacruf 0508 event_2_03E9_r1 also writes it when the TowerOfManaSheenaEncounterSeen bit skips that exterior cutaway. This phase does not prove that the cutaway played or that Sheena was defeated.
        ExteriorSheenaCutawayHandled = 12000,
        /// Balacruf 0510 entry calls sub_0447 for WindSealProgress <= 20000. That helper runs formation 14 and the branch-dependent Remiel blessing before writing 21000. This inclusive entry bound has no recovered constant setter and is not Water's equal-valued guardian-aftermath phase.
        GuardianEntryUpperBound = 20000,
        /// Balacruf 0510 sub_0447 runs formation 14 and Remiel's branch-dependent blessing/dialogue, then writes 21000 before its common helper and WindSealGuardianDefeated bit. ColetteAngelProgress 1/101/201 selects the second/third/fourth seal dialogue. Preserve this late write and the separate guardian flag.
        SealReleaseConversationComplete = 21000,
        /// Balacruf 0508 event_1_10D9_r29 runs formation 17, discusses Sheena's other world and shows her escape, then writes 22000 before its common helper and BalacrufSheenaEncounterSeen bit. The Tower Key/main-story branch selects different introductory dialogue; this does not change the assignment timing.
        SheenaBattleConversationComplete = 22000,
        /// Balacruf 0507 sub_415D discusses Colette's post-seal illness under its original angel-progress branches, agrees to rest and writes 30000 before camp 0522. The night completion and later Sylph pact remain separate phases.
        AngelNightCampPending = 30000,
        /// Camp 0522 sub_065F and retained camp 0240 sub_0048 update Colette's angel progression, advance WindSealProgress from 30000 to 31000 and return to Balacruf 0507. Camp 0240 retains its assignment-in-condition quirk. This does not establish a Sylph pact or a fixed ordinal night.
        PostSealAngelNightComplete = 31000,
        /// Balacruf 0510 sub_4BF5 tests battle result 3, plays Sylph's failure response and writes 41000. Entry permits retries at this value. Unlike Fire's equal-numbered trial-introduction phase, this is written after a failed trial, not before the battle.
        SylphTrialFailed = 41000,
        /// Balacruf 0510 sub_4BF5 writes 50000 near the success scene's end, after the vow, Opal, wind summon techniques, SylphPactFormed bit and conditional Elemental Summoner title. Battle formation, main-story dialogue and separate mana-pair earthquake bits keep their original conditions. Fire's equal-valued marker is written earlier in its ceremony.
        SylphPactComplete = 50000,
        /// Balacruf 0507 event_1_0834_r16 writes 60000 after the exterior earthquake and Lloyd/Raine/Sheena discussion, before restoration. Gnome-related dialogue and the earthquake trigger remain separately conditional; this is not the pact flag itself.
        ExitEarthquakeDiscussionComplete = 60000,
        /// Asgard 0031 sub_0FB4 tests this exact value to select Lloyd's correct ruin-history answer, crediting a guide, instead of Genis answering. No recovered constant setter or ordinary quest milestone uses 999999. The name describes this retained reader only and does not assert a normal reachable progression phase.
        RuinHistoryCorrectAnswerSelector = 999999,
    }
}

ids! {
    /// GlobalId::LightSealProgress; team/puzzle, guardian, camp and later Light-pact state remain separate.
    pub enum LightSealStage: u32 {
        /// Tower exterior 0361 entry tests zero, sets TowerOfManaVisited and selects sub_0766 or sub_1DAA according to the main story. Hima 0304 also reads zero for its dialogue. Normal introduction helpers later write 1000; Tower Key possession and other quest words remain independent.
        BeforeTowerIntroduction = 0,
        /// Luin 0448 event_0_0067_r11 accepts LightSealProgress == 1 or the
        /// Desian Orb for the lost Tower Key hint. Book and key possession
        /// and synopsis status 48 also affect the update. No literal setter
        /// for 1 was recovered. The normal introduction marker is 1000.
        LuinLostTowerKeyHintSelector = 1,
        /// Tower exterior 0361 sub_0766 and sub_1DAA write 1000 after their route-dependent introduction and lock/key discussion. The retained key-grant debug choice also sets it when progress <=1000. It does not prove that the key was acquired, the door opened or every introduction branch played.
        TowerIntroductionHandled = 1000,
        /// With BoltzmansBookRouteA == 40000, shared field scripts set
        /// synopsis entry 49 (Key to the Tower) to status 3 when
        /// LightSealProgress >= 1001. This excludes the introduction marker
        /// 1000. No literal assignment of 1001 was recovered.
        PostIntroductionSynopsisLowerBound = 1001,
        /// Library 0362 sub_09E3 identifies the oracle stone, demonstrates the three circles and agrees that some party members must remain behind. It writes 10000 before the shared restoration helper; party selection and the departure opening remain separate operations. ThreeMemberTeamAEnabled selects the original two- or three-member advance plan.
        LibraryTeamSplitPlanAgreed = 10000,
        /// Library 0362 sub_27D9 raises progress to 11000 before updating
        /// the synopsis, opening the door and handling party departure.
        /// Team selection, puzzle completion and regrouping remain separate.
        SplitPartyDepartureStarted = 11000,
        /// Rooms 0363 sub_0391 and 0364 sub_04AD write 11500, set their respective return-location pending bits and transfer to exterior 0361. Their entry conditions retain the Balacruf encounter, Sheena-presence and room-0364 team-size checks. The exterior cutaway is still pending at this assignment.
        ExteriorSheenaCutawayPending = 11500,
        /// Exterior 0361 sub_392A shows Sheena moving toward the tower, writes 12000 after the fade, then clears the originating room bit and returns to 0363 or 0364. This silent cutaway is separate from the later Sheena battle and its encounter-seen flag.
        ExteriorSheenaCutawayComplete = 12000,
        /// Room 0365 event_0_FFFFFFFF_r4 handles actor 400 while progress <=12000, animates scenery and calls sub_0308 to remove that actor and start event 700, then writes 12100. Event 700 draws the light path and can call sub_0575; the subsequent path activation has its own early marker.
        Room0365LightSourceActivated = 12100,
        /// Room 0365 sub_0575 writes 12200 at its start, before the camera, light-path effects, actor replacements and collision restoration. The reflected-ray condition in event_2_02BC_r2 calls it. Preserve this early assignment; 12200 is not proof that the activation animation has finished.
        Room0365LightPathActivationStarted = 12200,
        /// Room 0366 entry at progress <=12200 initializes four pairs of persistent puzzle coordinates in words 0x0104..0x0120, then writes 12250. This marks the room setup, before the remote-team conversation and later light-puzzle solution. It does not grant an item or complete the puzzle.
        Room0366MirrorPositionsInitialized = 12250,
        /// Room 0366 event_2_044C_r7 writes 12300 when progress <13000 after its setup helper and before the first projector/remote-team conversation. The dialogue and Raine-team variants retain their original conditions. The later agreement and optional control switch occur after this early write.
        FirstRemoteTeamConversationStarted = 12300,
        /// Room 0366 event_2_044C_r7 writes 13000 after the two teams discuss the opened door, proceeding and regrouping. It then calls the team helper before offering the control-switch choice. It is not proof that the other team has already reached the library or that the full party has reunited.
        RemoteTeamAdvanceAgreed = 13000,
        /// Library 0362 entry in the 13000..13499 dispatch range calls sub_3437 to reconstruct team members. If its first team-member slot at i16[0x0816] is nonzero and progress ==13000, entry writes 13050 before further team/door setup. Preserve that guard; this entry marker is not full-party reunion.
        LibraryTeamReentryMarked = 13050,
        /// Room 0363 event_0_FFFFFFFF_r5 handles actor 400 while progress <13100, animates scenery and calls sub_03B4 to remove that actor and start light-path event 800, then writes 13100 and Target400RemovalMarked. The next reflected-path activation is a separate phase.
        Room0363LightSourceActivated = 13100,
        /// Room 0363 sub_0687 accepts exactly 13100, then writes 13200 before its light-path camera sequence, scenery actor replacements and collision restoration. Preserve the early assignment and exact prior-state test; it does not mean the animation has completed at that instruction.
        Room0363LightPathActivationStarted = 13200,
        /// Room 0366 event_0_FFFFFFFF_r15 handles actor 200 below 13300, animates scenery, sets the field countdown to 360 and calls sub_3453 to remove the actor and start light-path event 900. It then writes 13300. The three illuminated targets and final path activation have a later phase.
        Room0366LightSourceActivated = 13300,
        /// Room 0366 sub_3DB5 requires the three illuminated-target actors 603/604/605. After its light-path and platform sequence it writes 13400 before replacing the movable puzzle actors and restoring control. Its countdown-zero check only selects a sound and does not prevent completion. Team communication and reunion still follow.
        Room0366LightPuzzleComplete = 13400,
        /// Room 0366 sub_2AEF tells Lloyd that the other team has reached the inner area and asks him to regroup. After its remote-team and leader handling it writes 13500. Event_1_044D_r8 subsequently selects sub_2FA1; the full roster has not yet been restored at this assignment.
        RegroupCallComplete = 13500,
        /// Room 0366 sub_2FA1 performs the pedestal/door sequence and restores the saved party roster from bytes 0x0150..0x0155, then writes 13600. Entry uses >=13600 for the reunited setup. This is before the guardian and Remiel seal-release conversation, not a completed seal or Light pact.
        PartyReunited = 13600,
        /// Guardian room 0369 entry calls sub_09A4 when LightSealProgress <=20000 and LightSealGuardianDefeated is clear. The helper runs formation 15 and the seal-release scene before writing 21000. This inclusive bound has no recovered constant setter and is distinct from Water's equal-valued aftermath marker.
        GuardianEntryUpperBound = 20000,
        /// Guardian room 0369 sub_09A4 runs formation 15, the altar prayer, Luna's request for Aska and Remiel's angel-progress-dependent blessing. It writes 21000 after those conversations, before its common helper and LightSealGuardianDefeated bit. Second/third/final-pre-Tower dialogue remains conditional; this does not establish a Luna/Aska pact.
        SealReleaseConversationComplete = 21000,
        /// Library 0362 event_1_0FA0_r18 runs formation 17 and Sheena's other-world/escape conversation, then writes 22000 before its common helper and TowerOfManaSheenaEncounterSeen bit. SheenaEncounterBoltzmanBookVariantSelected chooses the introduction independently; the value is separate from the earlier silent exterior cutaway.
        SheenaBattleConversationComplete = 22000,
        /// Exterior 0361 sub_3A96 plays the angel-progress-dependent post-seal illness discussion, agrees to rest and writes 30000 before transfer to camp 0522. The seal ordinal and Sheena-presence variants remain conditional. This assignment does not mean the night conversation has completed.
        AngelNightCampPending = 30000,
        /// Camp 0522 sub_065F and retained camp 0240 sub_0048 update Colette's angel progression, advance LightSealProgress from 30000 to 31000 and return to the Tower of Mana exterior. Camp 0240 preserves its assignment-in-condition quirk. A Light pact and its later main-story progression remain separate.
        PostSealAngelNightComplete = 31000,
        /// Library 0362 entry accepts PartyReunited..99999 for its reunited scenery setup and TeamSelectionLocked bit. This inclusive reader bound has no recovered constant setter. Room 0366's guardian-room access uses a different, wider upper bound.
        LibraryReunitedSetupUpperBound = 99999,
        /// Room 0366 event_2_0BC0_r6 permits transfer to guardian room 0369 for PartyReunited..999999, after the room helper and camera setup. The other branch displays the blocked response. Preserve this wider inclusive bound separately from library 0362's 99999; neither is an additional completed seal or pact.
        GuardianRoomAccessUpperBound = 999999,
    }
}

ids! {
    /// GlobalId::BoltzmansBookRouteA, word 0xd0; distinct from book ownership and Pietro's cure.
    pub enum BoltzmanTowerKeyStage: u32 {
        /// Hima 0300 entry requires main story before PalmacostaFirstArrivalComplete and this word zero before the Sheena/Sophia exchange and private invitation in sub_0E8C/sub_1294. It then writes 1000. Three later Hima dialogue readers distinguish zero from nonzero without proving book or key ownership.
        BeforeSophiaInvitation = 0,
        /// Hima 0300 entry calls sub_0E8C and sub_1294, sets SophiaPrivateDiscussionInvited and writes 1000. Both friendship-choice branches invite the party to hear Sophia privately. The inn welcome, actual explanation of Pietro and acceptance bit occur later.
        SophiaPrivateDiscussionInvited = 1000,
        /// Hima 0303 event_0_00C8_r5 at 1000 has Sophia welcome the party to the inn, then writes 2000. Hima 0304 entry later selects sub_01FF at this value under the original early-story condition. This is not yet proof that the Pietro/Boltzman explanation has played.
        SophiaInnWelcomeComplete = 2000,
        /// Hima 0304 sub_01FF explains cursed Pietro and Boltzman, retains the separate help-choice bit, then writes 3000 on the LightSealProgress-zero branch after directions to the tower and Luin. The alternative 10000 path handles an already introduced tower. This marker does not imply acceptance of the separate healing request or possession of the book.
        TowerSearchPlannedBeforeFirstVisit = 3000,
        /// Hima 0304 sub_01FF writes 10000 after the already-visited-tower/Luin-key discussion. Tower 0361 sub_1DAA also advances 3000 to 10000 at its START, before the introduction and lock/key branches. Preserve that early write and the branch for an already possessed key; this phase does not guarantee any particular inquiry dialogue played.
        TowerKeyInquiryPhase = 10000,
        /// Luin church 0465 sub_018B says Pastor Piccaring holds the key and is on pilgrimage; the party agrees to follow him. It writes 20000 before the common helper and separate PiccaringPilgrimageLearned bit. The optional Pietro-help response remains independent of this progress word.
        PiccaringPilgrimageLearned = 20000,
        /// Asgard 0029 event_0_00D1_r23 at 20000 has the NPC say Pastor Piccaring went on pilgrimage to Balacruf Mausoleum, then writes 30000. This names learning his destination, not arriving there, obtaining the Tower Key or receiving Boltzman's Book.
        PiccaringBalacrufDestinationLearned = 30000,
        /// Balacruf 0507 event_0_00CE_r18 grants the Tower Key before writing
        /// 40000 and sets TowerKeyReceivedFromBalacrufPastor later. The synopsis
        /// update also checks LightSealProgress >= 1001. Current inventory,
        /// Boltzman's Book receipt and Pietro's cure are separate checks.
        TowerKeyReceivedFromPiccaring = 40000,
    }
}

ids! {
    /// GlobalId::BoltzmansBookRouteB, word 0xd4; distinct from book ownership and Pietro's cure.
    pub enum PietroInfiltrationStage: u32 {
        /// Hima 0303 sub_02D4 has Sophia say Pietro passed away, deny belongings and give his grave location, then writes 11000 after restoration. The later grave scene reveals Pietro alive and exposes her lie. Name the report rather than an actual death; ranch-route and subsequent grave-trigger conditions remain separate.
        SophiaReportedPietroDead = 11000,
        /// Hima 0300 event_1_07D8_r9 at 11000 calls sub_165B: Pietro is alive, Sophia agrees to help infiltrate the ranch in exchange for curing him, explains the blocked escape route and grants Desian Orb. After the helper returns, the caller sets SophiaBoltzmanBookQuestExplained and writes 12000. The healing bargain has been agreed, not fulfilled; book receipt and Pietro's cure remain separate.
        RanchInfiltrationDealAgreed = 12000,
    }
}

ids! {
    /// GlobalId::AsgardRanchFirstPartRouteA, word 0xd8; first infiltration before the separate AsgardRanch word.
    pub enum AsgardRanchEarlyRouteStage: u32 {
        /// Luin 0447 entry plays the ruined-city reaction and sets LuinDestructionWitnessed, then advances the selected route to 1000 if lower. The main-story cutoff PalmacostaFirstArrivalComplete selects the early or later route. Other Luin introduction and reconstruction words remain independent.
        LuinDestructionWitnessed = 1000,
        /// Luin 0448 entry handles the attack-aftermath introduction and route-dependent Sheena conversation, including the original optional join responses, then writes 2000 in the route selected by the main-story cutoff. Ranch 0208 debug presets also select 2000 directly. This does not guarantee that Sheena joined or that a ranch infiltration has begun.
        LuinAftermathIntroductionComplete = 2000,
        /// Ranch exterior 0208 sub_0780 proposes disguising the party as Desians and hiding behind the trees to ambush the patrol. It advances this route from 2000 to 11000 after the discussion. The patrol battle and uniform preparation remain later phases.
        DesianDisguiseAmbushPlanAgreed = 11000,
        /// Ranch 0209 sub_0098 runs formation 27, discusses returning to Luin before discovery and advances this route from 11000 to 12000. Camp 0522 and retained 0241 subsequently handle the usable uniform and Raine disguise. This value does not mean that the camp preparation is finished.
        PatrolAmbushBattleAftermath = 12000,
        /// Camp 0522 entry calls sub_38CA at 12000, where Raine takes the usable female Desian uniform and everyone else will pose as prisoners, then advances this route to 21000 before returning to 0208. Retained camp 0241 sub_0103 and exterior 0208 debug presets also write it. The gate bluff is still a separate scene.
        RaineDisguisePreparationComplete = 21000,
        /// Ranch exterior 0208 sub_0CF6 has disguised Raine present the wanted Lloyd as a captured criminal and obtain permission to enter. It advances this route from 21000 to 31000 before its common helper. The interior establishing cutaway and Botta/Kvar encounters occur later.
        WantedPrisonerGateBluffComplete = 31000,
        /// Ranch 0213 entry at 31000 runs sub_1C8B: camera movement establishes the interior, then this route advances to 31500 before transfer to 0211. The cutaway has no dialogue and is not a completed Botta encounter or a defeated Kvar.
        InnerRanchArrivalCutawayComplete = 31500,
        /// Ranch 0211 sub_0F0D has Colette hear voices and warn the party, then advances this route from 31500 to 32000 BEFORE Botta appears, retreats in the presence of Kratos, and Kvar confronts the party. Preserve that early assignment rather than treating it as a completed confrontation.
        VoicesBeforeBottaEncounterHeard = 32000,
        /// Ranch 0211 sub_0F0D runs the Botta/Kratos exchange, Kvar revealing the Angelus Project and Colette helping the party leave the room. It advances this route from 32000 to 33000 near the end, before its common helper and the 0213 scene. The later Exsphere-host revelation and escape from the ranch remain separate.
        BottaKvarRoomEscapeComplete = 33000,
        /// Ranch 0213 sub_1D96 has Kvar reveal Exsphere cultivation, Anna and the Key Crest-less transformation. Sheena uses her final Guardian to get the party out under both Sheena-presence variants. The route advances from 33000 to 34000 after that scene. This is not a won Kvar boss battle or proof of a newly joined Sheena.
        ExsphereOriginsAndSheenaEscapeComplete = 34000,
        /// Ranch exterior 0208 sub_1274 thanks Sheena and agrees to return to Luin, then advances this route from 34000 to 35000. The camp Exsphere discussion and Luin aftermath follow. The later second-infiltration word GlobalId::AsgardRanch remains separate.
        ReturnToLuinAfterEscapeAgreed = 35000,
        /// Camp 0522 sub_3BC0 and retained 0241 offer the original Exsphere-response choice. The rejection/private-reflection branch calls sub_40B1 or sub_148D, where Kratos discusses being useful to someone who can end the cycle, then advances this route from 35000 to 40000. The agreement branch can return to Luin at 35000 instead; preserve both aftermath entry phases.
        KratosPrivateExsphereDiscussionComplete = 40000,
        /// The early route has no recovered constant setter at 41000. House of Salvation 0084 and Luin 0448 compare below it for NPC dialogue, Hima 0300 tests >=41000, and Luin's Pietro-hint NPC also accepts exact 41000. Normal early-route aftermath advances from 35000 or 40000 directly to 50000. This names the retained reader boundary, not an invented early-route event.
        PostEscapeNpcDialogueBoundary = 41000,
        /// Luin 0448 entry accepts 35000 or 40000, handles the Exsphere aftermath and conditionally joins Sheena, restores the party through sub_40F2 and writes the early route to 50000. Ranch 0217 has a retained party debug preset at the same value. Luin exits later decide to return to Hima using a separate bit without changing this word. It is earlier than the later route's equal-valued Hima decision.
        LuinEscapeAftermathComplete = 50000,
    }
}

ids! {
    /// GlobalId::AsgardRanchFirstPartRouteB, word 0xdc; first infiltration before the separate AsgardRanch word.
    pub enum AsgardRanchLaterRouteStage: u32 {
        /// Luin 0447 entry plays the ruined-city reaction and sets LuinDestructionWitnessed, then advances the selected route to 1000 if lower. The main-story cutoff PalmacostaFirstArrivalComplete selects the early or later route. Other Luin introduction and reconstruction words remain independent.
        LuinDestructionWitnessed = 1000,
        /// Luin 0448 entry handles the attack-aftermath introduction and route-dependent Sheena conversation, including the original optional join responses, then writes 2000 in the route selected by the main-story cutoff. Ranch 0208 debug presets also select 2000 directly. This does not guarantee that Sheena joined or that a ranch infiltration has begun.
        LuinAftermathIntroductionComplete = 2000,
        /// Ranch exterior 0208 sub_0780 proposes disguising the party as Desians and hiding behind the trees to ambush the patrol. It advances this route from 2000 to 11000 after the discussion. The patrol battle and uniform preparation remain later phases.
        DesianDisguiseAmbushPlanAgreed = 11000,
        /// Ranch 0209 sub_0098 runs formation 27, discusses returning to Luin before discovery and advances this route from 11000 to 12000. Camp 0522 and retained 0241 subsequently handle the usable uniform and Raine disguise. This value does not mean that the camp preparation is finished.
        PatrolAmbushBattleAftermath = 12000,
        /// Camp 0522 entry calls sub_38CA at 12000, where Raine takes the usable female Desian uniform and everyone else will pose as prisoners, then advances this route to 21000 before returning to 0208. Retained camp 0241 sub_0103 and exterior 0208 debug presets also write it. The gate bluff is still a separate scene.
        RaineDisguisePreparationComplete = 21000,
        /// Ranch exterior 0208 sub_0CF6 has disguised Raine present the wanted Lloyd as a captured criminal and obtain permission to enter. It advances this route from 21000 to 31000 before its common helper. The interior establishing cutaway and Botta/Kvar encounters occur later.
        WantedPrisonerGateBluffComplete = 31000,
        /// Ranch 0213 entry at 31000 runs sub_1C8B: camera movement establishes the interior, then this route advances to 31500 before transfer to 0211. The cutaway has no dialogue and is not a completed Botta encounter or a defeated Kvar.
        InnerRanchArrivalCutawayComplete = 31500,
        /// Ranch 0211 sub_0F0D has Colette hear voices and warn the party, then advances this route from 31500 to 32000 BEFORE Botta appears, retreats in the presence of Kratos, and Kvar confronts the party. Preserve that early assignment rather than treating it as a completed confrontation.
        VoicesBeforeBottaEncounterHeard = 32000,
        /// Ranch 0211 sub_0F0D runs the Botta/Kratos exchange, Kvar revealing the Angelus Project and Colette helping the party leave the room. It advances this route from 32000 to 33000 near the end, before its common helper and the 0213 scene. The later Exsphere-host revelation and escape from the ranch remain separate.
        BottaKvarRoomEscapeComplete = 33000,
        /// Ranch 0213 sub_1D96 has Kvar reveal Exsphere cultivation, Anna and the Key Crest-less transformation. Sheena uses her final Guardian to get the party out under both Sheena-presence variants. The route advances from 33000 to 34000 after that scene. This is not a won Kvar boss battle or proof of a newly joined Sheena.
        ExsphereOriginsAndSheenaEscapeComplete = 34000,
        /// Ranch exterior 0208 sub_1274 thanks Sheena and agrees to return to Luin, then advances this route from 34000 to 35000. The camp Exsphere discussion and Luin aftermath follow. The later second-infiltration word GlobalId::AsgardRanch remains separate.
        ReturnToLuinAfterEscapeAgreed = 35000,
        /// Camp 0522 sub_3BC0 and retained 0241 offer the original Exsphere-response choice. The rejection/private-reflection branch calls sub_40B1 or sub_148D, where Kratos discusses being useful to someone who can end the cycle, then advances this route from 35000 to 40000. The agreement branch can return to Luin at 35000 instead; preserve both aftermath entry phases.
        KratosPrivateExsphereDiscussionComplete = 40000,
        /// Luin 0448 entry accepts 35000 or 40000, handles the Exsphere aftermath
        /// and conditional Sheena join, restores the party through sub_4161 and
        /// sets the later route to 41000. Synopsis updates and NPC scripts read
        /// this phase before the exit's Pietro/Hima decision. The early route
        /// uses 50000 for its corresponding aftermath.
        LuinEscapeAftermathComplete = 41000,
        /// Luin 0447 and 0448 exit events at later-route 41000 discuss heightened ranch security, Sheena identifies Pietro in Hima and the party agrees to go there. They advance this word to 50000 and set PietrosHimaLocationLearned at their original different positions around restoration. Hima's Sophia report and subsequent infiltration bargain use the separate PietroInfiltrationStage word. The early route's 50000 is written before its Hima decision.
        HimaPietroVisitAgreed = 50000,
    }
}

ids! {
    /// GlobalId::PalmacostaRanchAssaultRoute; original progress is independent of other quest words.
    pub enum PalmacostaRanchAssaultStage: u32 {
        /// Palmacosta 0200 sub_0091 writes this after choosing to attack the ranch despite Neil's trap warning. The Neil-assault conversation-pending bit and the main-story trap-response stage remain separate writes.
        AssaultChosen = 1000,
        /// Ranch 0198 sub_0A17: Neil asks to accompany the assault, Lloyd agrees and the party discusses preparation and the inability to leave. This precedes opening the entrance doors, and clears the separate pending-conversation bit.
        NeilAssaultEscortAgreed = 1100,
        /// Both 0198 door interactions animate opposite scenery-node pairs, despawn actors 250/401 and then write this. Preserve the two original animation-resource slot pairs and the shared phase.
        RanchEntranceOpened = 1200,
        /// Ranch 0204 sub_05BF assigns Neil and the arriving army to free the captives while the party rescues Chocolat. The conditional Blue Card flag/item grant precedes this route update. It does not mean every captive has already evacuated.
        NeilCaptiveRescuePlanAgreed = 2000,
        /// Ranch 0206 sub_0E07 runs formation 20, has Chocolat thank the party and agree to guide them toward the control room, then advances the assault word here. The 0207 debug menu also directly selects this phase before the next scene.
        ChocolatRescuedAndGuiding = 3000,
        /// Ranch 0207 sub_02E1 writes this at its start, before the control-room dialogue and Magnius revealing the surrounding guards. Debug choices in 0201/0207 also write it directly. It is not the later captive-projector observation or a won battle.
        ControlRoomAmbushStarted = 4000,
        /// Ranch 0201 sub_1052 explains the distant-image projector and shows Neil and the captives trapped, then advances from ControlRoomAmbushStarted. The following Chocolat abduction and guard battle occur later.
        CaptiveTrapProjectionSeen = 4100,
        /// Ranch 0207 sub_0EF4 marks ChocolatTakenByMagnius, runs formation 21 and advances here from CaptiveTrapProjectionSeen before calling the Magnius confrontation. The Pass award in this helper is conditional on the Dorr-route word, not a reward implied by this assault phase.
        ChocolatAbductionGuardBattleAftermath = 5000,
        /// Ranch 0207 sub_2A3C advances to this at its start, before Magnius's challenge and formation 22. Preserve this early write rather than interpreting it as proof of a defeated boss.
        MagniusConfrontationStarted = 6000,
        /// Ranch 0207 sub_2A3C writes this after formation 22 and Magnius's defeat conversation, before the Chocolat-removal cutaway in 0198. The cutaway has a separate completion value.
        MagniusBattleAftermath = 6100,
        /// Ranch 0198 sub_1A09 shows Chocolat escorted away by guards, including the guard strike and Lloyd's offscreen Dammit line. It writes this after the cutaway fade and before returning to 0207. The 0207 debug menu can select the same phase directly.
        ChocolatRemovalCutawayComplete = 6200,
        /// Ranch 0207 sub_348F opens the captive route, discusses dangerous Exspheres and Dirk, starts the ten-minute self-destruct escape and plays Rodyle's Magnius cutaway before this write. Neil's later confirmation that the captives reached Palmacosta is a separate phase.
        SelfDestructEscapeActive = 7000,
        /// Ranch 0198 sub_1612: Neil says the captives have all been moved to Palmacosta and the party warns him about the explosion, then this is written. The party's own escape aftermath in 0199 still follows.
        NeilCaptiveEvacuationConfirmed = 8000,
        /// Ranch 0199 sub_04F1: after the escape, Neil agrees to contact Dirk about Exsphere removal and asks to accompany the party to confront Dorr. This intermediate write is immediately followed by DorrVisitAfterRanchReady; preserve both original assignments.
        NeilDorrVisitJoinAgreed = 9000,
        /// Ranch 0199 sub_04F1 writes this immediately after NeilDorrVisitJoinAgreed, before restoration. It marks the post-ranch journey to Dorr, and is the authored terrain's assault-route destroyed-ranch threshold. Dorr's confrontation and farewell have not yet completed.
        DorrVisitAfterRanchReady = 10000,
        /// Palmacosta 0066 event 2000 calls sub_019D: Dorr explains Clara, Kilia is exposed, formation 19 runs, Dorr asks for help and the Pass is granted. The helper returns before this write. The optional Clara response and the later Neil farewell remain distinct.
        DorrKiliaConfrontationComplete = 14000,
        /// Palmacosta 0065 sub_22A6: Neil discusses reorganizing the government, the party vows to find Chocolat and their farewell concludes before this phase and the main PalmacostaCrisisAftermath stage. This is the assault-first route's final aftermath, separate from Dorr-first ranch progression.
        CrisisAftermathComplete = 15000,
    }
}

ids! {
    /// GlobalId::PalmacostaRanchDorrRoute; original progress is independent of other quest words.
    pub enum PalmacostaRanchDorrStage: u32 {
        /// Palmacosta 0200 sub_0091 writes this after choosing to return to the city and investigate Dorr instead of attacking first. Neil stays to watch the ranch. The separate route-choice bit and main-story stage retain their original order.
        DorrInvestigationChosen = 1000,
        /// Ranch 0198 event_0_0064_r13 calls sub_10C1 for 1000..4000: Neil says he will wait for the party's return. The exact 5000 branch instead begins the card-key infiltration discussion. This is the inclusive pre-card-key dialogue bound, with no recovered constant setter at 4000.
        NeilWaitBeforeCardKeyUpperBound = 4000,
        /// Palmacosta 0066 event 2000 calls sub_28BB: Dorr's motive is revealed, Kilia's formation 19 runs, Dorr supplies the Card Key and passcode 3341, and the party resolves to rescue Chocolat. This is written after the helper. Helping Clara remains an optional response, not a fact implied by this value.
        DorrConfrontationCardKeyReceived = 5000,
        /// Ranch 0198 sub_0E46: Neil infers Dorr's fate, agrees to aid the Governor-General's last wish and Raine proposes using Dorr's key. This follows the dialogue and precedes the restoration helpers; it is not an assault-route stage or an evacuated ranch.
        NeilCardKeyInfiltrationAgreed = 6000,
        /// Ranch 0204 sub_05BF assigns Neil and the army to free the captives while the party rescues Chocolat. The conditional Blue Card flag/item grant precedes the Dorr-route update from 6000 to 7000. The captives are not yet confirmed evacuated.
        NeilCaptiveRescuePlanAgreed = 7000,
        /// Ranch 0206 sub_0E07 runs formation 20, has Chocolat thank the party and agree to guide them to the control room, then advances the Dorr-route word from 7000 to 8000. The 0207 debug menu also directly selects 8000 before the following scene.
        ChocolatRescuedAndGuiding = 8000,
        /// Ranch 0207 sub_02E1 advances the Dorr-route word from 8000 at its start, before the control-room dialogue and Magnius revealing the surrounding guards. The later projector observation has its own 9100 phase; this is not a won battle.
        ControlRoomAmbushStarted = 9000,
        /// Ranch 0201 sub_1052 explains the distant-image projector and shows Neil and the captives trapped, then advances the Dorr word from 9000 to 9100. The 0207 debug menu can select this phase directly. The following Chocolat abduction and guard battle occur later.
        CaptiveTrapProjectionSeen = 9100,
        /// Ranch 0207 sub_0EF4 marks ChocolatTakenByMagnius, runs formation 21 and advances the Dorr word from 9100 before calling the Magnius confrontation. The original 9100 condition also enables the Pass award in this helper; the corresponding assault phase does not imply that reward.
        ChocolatAbductionGuardBattleAftermath = 10000,
        /// Ranch 0207 sub_2A3C advances the Dorr word from 10000 at its start, before Magnius's challenge and formation 22. This is the confrontation start, not proof that the boss was defeated.
        MagniusConfrontationStarted = 11000,
        /// Ranch 0207 sub_2A3C advances the Dorr word after formation 22 and Magnius's defeat conversation. The Chocolat-removal cutaway in 0198 follows and has its own completion value.
        MagniusBattleAftermath = 11100,
        /// Ranch 0198 sub_1A09 shows Chocolat escorted away by guards, including the guard strike and Lloyd's offscreen Dammit line. It advances the Dorr word from 11100 after the cutaway fade, before returning to 0207. The direct 6200 debug preset belongs to the assault word, not this value.
        ChocolatRemovalCutawayComplete = 11200,
        /// Ranch 0207 sub_348F opens the captive route, discusses Exsphere removal and Dirk, starts the ten-minute self-destruct escape and plays Rodyle's Magnius cutaway. It then advances the Dorr word from 11200. Neil's later confirmation of captive evacuation remains separate.
        SelfDestructEscapeActive = 12000,
        /// Ranch 0198 sub_1612: Neil says all captives have been moved to Palmacosta and the party warns him about the explosion, then advances the Dorr word from 12000. The party's own escape aftermath in 0199 still follows.
        NeilCaptiveEvacuationConfirmed = 13000,
        /// Ranch 0199 sub_04F1: after escaping, Neil hears the Exsphere-removal request for Dirk and promises to receive the party in Palmacosta. This intermediate marker is immediately followed by CrisisAftermathComplete; preserve both writes.
        RanchEscapeAftermathMarked = 14000,
        /// Ranch 0199 sub_04F1 writes this immediately after RanchEscapeAftermathMarked, then writes the main PalmacostaCrisisAftermath stage. Dorr was confronted before the ranch on this route. Its timing differs from the assault word's equal-valued village farewell.
        CrisisAftermathComplete = 15000,
    }
}

ids! {
    /// GlobalId::AsgardRanch; original progress is independent of other quest words.
    pub enum AsgardRanchStage: u32 {
        /// Asgard ranch 0208 entry interaction 7003 tests this initial value before marking the transfer into 0211. It is the AsgardRanch word, separate from the two earlier Luin/Pietro route words and the main story.
        BeforeOrbEntry = 0,
        /// Asgard 0208 sub_188C discusses Pietro's mechanism and Desian Orb, then writes this before transfer to 0211. The silent entry interaction also advances zero to this same phase before that transfer. It does not prove the later guard battle or team selection completed.
        OrbEntryMarked = 1000,
        /// Asgard 0211 sub_3676 runs formation 29 and writes this before displaying the ranch map, explaining the guard/conveyor systems and asking Lloyd to choose teams. It is the briefing start, not completed party assignment.
        RanchMapBriefingStarted = 2000,
        /// Asgard 0211 sub_4B04 completes the chosen and remaining members' reactions and the optional refresher explanation, then writes this before restoration. The 0213 debug menu also directly chooses this phase. The team-slot flags and subsequent puzzle state remain separate.
        TeamsAssigned = 3000,
        /// Asgard 0212 terminal 3100 at TeamsAssigned asks to shut down the system that turns captives into monsters. Choosing Shutdown writes this before the in-progress/completed announcement. Preserve the original early write and the cancel paths.
        MonsterProductionShutdownRequested = 3010,
        /// Asgard 0213 sub_428B writes this only when all six LongRangeFireTarget400..405Cleared flags are set. These puzzle bits remain independent; the stage does not imply the support team has already deactivated both guard switches.
        ConveyorTargetsCleared = 3020,
        /// Asgard 0214 trigger 6001 saves team/leader flags, changes the selected group and writes this before transferring to 0211 for the support team. The 0211 debug preset can also write it directly; do not infer the normal team-switch operations from that preset alone.
        SupportTeamArrivalPending = 3100,
        /// Asgard 0211 sub_0921 stages the support team's Let's get started / do our part lines, then writes this. Their following guard encounter, captive rescue and switch operations have separate phases.
        SupportTeamActivated = 3110,
        /// Retained base 0210 sub_0826 and interaction 300 both advance here after their guard battles, using formations 30 and 1 respectively. Preserve the differing encounters and their shared continuation, rather than claiming all ranch guards were defeated.
        SupportTeamGuardBattleAftermath = 3200,
        /// Asgard 0216 sub_0487 runs formation 30, the selected support leader identifies the party and tells captives to follow them, and the group departs before this write. The Dorr-route Chocolat/Iselia inquiry remains conditional. Guard-switch and transporter phases are still separate.
        CaptiveEvacuationStarted = 4000,
        /// Asgard 0214 trigger 6001 at CaptiveEvacuationStarted displays Guard system operational / Transmission halted and the leader's blocked-system line. It writes this before transfer to 0215. This does not mean the guard switches have been deactivated.
        TransporterGuardSystemDenied = 4100,
        /// Asgard 0215 entry advances the 4100 return here before transferring back to 0214. Its sub_0F0C also restores the attacking party/leader and writes this before the same destination. Preserve both entry paths and their different positions.
        TransporterReturnPending = 4200,
        /// Asgard 0214 sub_0CE7: Lloyd says the transporter moved and calls out to Kvar, then writes this. The following travel and Kvar confrontation occur later; this value is not proof that Kvar was defeated.
        KvarTransporterActivated = 5000,
        /// Asgard 0208 sub_15C2 chooses Asgard rather than ruined Luin so Colette can rest, then writes this. It is the post-ranch rest departure and the authored blocked-ranch threshold; the inn humanity discussion remains a later phase.
        AsgardRestDepartureAgreed = 6000,
        /// Asgard inn 0039 entry at 6000 calls sub_00FD: the party discusses Colette losing human sensations and her resolve to regenerate the world, with an optional Unicorn Horn suggestion. It clears the Sophia invitation bit and writes this before the following helper.
        ColetteHumanityDiscussionComplete = 11000,
        /// Ranch 0213 entry accepts ConveyorTargetsCleared..999999 before hiding scenery nodes 21..41, distinct from the earlier 3000/3010 setup. This names that cleared-conveyor scenery reader's inclusive upper limit; it has no recovered constant setter or new ranch event.
        ClearedConveyorSceneryUpperBound = 999999,
    }
}

ids! {
    /// GlobalId::BookOfRegeneration; each quest word has an independent value domain.
    pub enum BookOfRegenerationStage: u32 {
        /// Hakonesia 0124 uses 0..9999 for Koton's pre-pursuit passage-fee dialogue and collection-touch response. The upper limit is one below HakonesiaImposterPursuitAgreed. Zero is the inclusive lower bound of those readers; no book-receipt event or constant setter at zero is asserted.
        PrePursuitDialogueLowerBound = 0,
        /// Palmacosta 0054 event 2001 writes this alongside the main PalmaPotionReplacementAgreed stage after Colette agrees to replace the imposters' potion. This quest word later tracks the book; it does not identify book possession.
        PalmaPotionReplacementAgreed = 1000,
        /// Palmacosta 0063 sub_22AA writes this after Desians threaten Chocolat and Cacao over gel prices, and the shop is restored. It is the shop encounter during the potion sequence, not a book handover.
        CacaoShopDesianThreatSeen = 2000,
        /// Palmacosta 0054 event 2003 writes this after sub_207F's potion delivery, alongside the main PalmaPotionDelivered stage. The Dorr/pastor information flags then determine whether the same event can advance to the Hakonesia pursuit plan.
        PalmaPotionDelivered = 3000,
        /// Five setting paths in Palmacosta 0054/0056/0065 identify the false Chosen and plan to pursue them to Hakonesia Peak for the Book of Regeneration. Their prior Dorr, pastor and potion conditions remain distinct. This is the pursuit plan, not Koton's later agreement to show the book.
        HakonesiaImposterPursuitAgreed = 10000,
        /// Hakonesia 0124 event_0_00C9_r1 handles exact pursuit phase 10000 separately, then accepts 10001..39999 for sub_06F5: Koton asks for money and the Spiritua Statue. The first ordinary phase in that range is KotonStatueExchangeRequested. This inclusive reminder bound has no recovered setter at 10001.
        StatueDemandReminderLowerBound = 10001,
        /// Hakonesia 0124 sub_02F8: Koton says he bought the book from the Chosen and demands the House of Salvation's Spiritua Statue before he will consider showing it. The original restoration helper follows the write.
        KotonStatueExchangeRequested = 20000,
        /// Salvation 0095 sub_16D8 and 0099 sub_144E reveal the displayed statue is a fake, locate the real one at Thoda and discuss freezing the geyser with Genis's magic. The 0095 branch can still lack Icicle; this phase does not prove that technique or statue has been obtained.
        ThodaStatueRecoveryPlanAgreed = 30000,
        /// Thoda 0006 sub_30CC writes this after Genis's Icicle line and fade, before restoring control and spawning the timed retrieval events 7000/7100/7200. It persists afterward into Koton's exchange branch. This early write is not proof that the statue retrieval has already succeeded.
        ThodaStatueRetrievalPhase = 40000,
        /// Hakonesia 0124 event 201 writes this after sub_0719 on the pre-Rheaird-departure branch. Koton accepts the statue in dialogue but explicitly only allows the party to read the book; Colette or Raine reads the seal passages. Preserve the separate late-conversation flag and later Golden Armor conditions; this is not an inventory grant of the book.
        BookConsulted = 50000,
        /// Shared field scripts update the Book and Spiritua Statue synopsis
        /// entries for HakonesiaImposterPursuitAgreed <= BookOfRegeneration
        /// < 50001. This includes BookConsulted at 50000. No literal assignment
        /// of 50001 was recovered.
        ConsultationSynopsisUpperBound = 50001,
    }
}

ids! {
    /// GlobalId::LinkiteTree; each quest word has an independent value domain.
    pub enum LinkiteTreeStage: u32 {
        /// Tower of Mana 0361 sub_539B tests zero separately from EarlyHospitalityReceived before its Aska/Nova search discussion. The zero branch says Nova was absent when the party met the family; the 500 branch instead identifies the zoologist and his family. NovaSearchSuggested independently selects the repeat reminder. This is the initial tracked caravan progress, with no claim that the family has never been encountered.
        BeforeCaravanProgress = 0,
        /// Nova caravan 0243 entry before the first-seal departure phase calls sub_02A9's early rest invitation and hospitality flag, then writes 500. The full Nova family inquiry starts later at 10000.
        EarlyHospitalityReceived = 500,
        /// Nova caravan 0243 entry after Ossa and the three retained 0239 destination branches call the Nova introduction and write this base. Nova explains the glowing bird and directs Lloyd to ask his family. Later first interviews add Sarah 1000, May 3000 and Alduin 6000 to this word.
        FamilyInquiryStarted = 10000,
        /// The standard family-inquiry base 10000 plus Sarah's first-interview addition 1000. Sarah explains the bird must live somewhere inaccessible on foot. Both caravan copies recognize this value when suppressing a duplicate Sarah interview; it is a computed combination, not a constant-written milestone.
        SarahClueCollected = 11000,
        /// The standard inquiry base plus May's addition 3000. Her first interview grants a Linkite Nut and discusses its sound. Both caravan copies recognize this value when suppressing a duplicate May interview; later clue combinations have their own values.
        MayNutReceived = 13000,
        /// Computed as the inquiry base 10000 plus Sarah 1000 and May 3000. Both caravan copies test this combination in the Sarah and May repeat-interview gates. Preserve the additions and independent original item operation, rather than replacing them with a literal assignment.
        SarahClueAndMayNutCollected = 14000,
        /// The standard inquiry base plus Alduin's addition 6000. He recounts the Ossa peak, strong wind, the tree-nut melody and the vanished tree. Both caravan copies recognize this value when suppressing a duplicate Alduin interview.
        AlduinClueCollected = 16000,
        /// Computed as inquiry base 10000 plus Sarah 1000 and Alduin 6000. Both caravan copies test this in their repeat-interview gates. It does not include May's nut interview and grant.
        SarahAndAlduinCluesCollected = 17000,
        /// Computed as inquiry base 10000 plus Alduin 6000 and May 3000. Both caravan copies test this in their repeat-interview gates. It does not include Sarah's inaccessible-location clue.
        AlduinClueAndMayNutCollected = 19000,
        /// The standard base 10000 plus Sarah 1000, May 3000 and Alduin 6000. Either caravan copy calls the summary helper when the last first interview reaches this exact sum. The requirements memo and later revival/flute plans are separate writes; preserve the original arithmetic and equality checks.
        FamilyCluesCollected = 20000,
        /// Nova 0239 sub_0AA6 and 0243 sub_1433 write this on their no-Wing-Pack branch after Raine summarizes the inaccessible tree, melody, wind and revival problem. NovaAskaRequirementsRecorded is set separately. Obtaining Rheairds later does not by itself rewrite this quest word.
        InitialAskaRequirementsRecorded = 22000,
        /// Linkite Tree 0523 sub_20BD identifies the dead tree and has Raine and Lloyd decide to return to Nova to reconfirm the information, then writes this. This is the request for a renewed discussion, not a revived tree or completed flute plan.
        DeadTreeReconfirmationRequested = 22500,
        /// Six Nova conversation paths write this after discussing the nut, Exsphere, Unicorn Horn and summon-spirit revival plan, when the flute-idea branch has not advanced to 30000. The party can still lack the tree location, Exsphere shard or Sylph pact; the separate flags and item checks remain authoritative.
        RevivalPlanRecorded = 25000,
        /// Nine paths across both Nova copies and the tree scene write this after Lloyd proposes making a flute like Mithos's with Presea's help. They depend on the main PalmacostaMithosFluteDebriefComplete stage, but can still lack the tree or revival resources. This is a plan, not an ocarina grant or Aska pact.
        FluteConstructionPlanAgreed = 30000,
        /// Linkite Tree 0523 event 100 writes this after the revival/construction helpers and the Linkite Ocarina item grant. The subsequent helper, field reload and Aska-related handling remain separate. This word also selects the restored-tree world model; it does not establish the Light pact.
        LinkiteOcarinaReceived = 40000,
    }
}

ids! {
    /// GlobalId::LuinRebuilding, word 0x00f8. Credited gald lives separately in
    /// GlobalId::LuinDonationProgress (0x00fc); exit handlers apply queued goals.
    pub enum LuinRebuildingStage: u32 {
        /// Original Luin and world readers use equality with zero for the undamaged town. The authored world model also selects normal Luin below Ruined. This is the initial reconstruction word, not the main story or donation total.
        Undamaged = 0,
        /// Original Luin entries treat 1000..3000 as ruins. Synopsis updates
        /// use this lower bound. Camp 0522 sub_065F writes it when the updated
        /// angel progress equals 201. Retained camp 0240 sub_0048 instead assigns
        /// 201 inside its condition and consequently writes it on that path.
        /// Pietro's pledge and the donation stages come later.
        Ruined = 1000,
        /// Hima 0304 event 201, after PietroHealed, writes this after Pietro vows to use his saved life to rebuild Luin. Luin creates Pietro from this threshold; the first reconstruction-fund conversation advances to ReconstructionFundActive.
        PietroRebuildingPledgeHeard = 1500,
        /// Pietro's first Luin fund conversation writes this at its start, before explaining the need for people and money or asking for a donation. Reaching 5000 credited gald only queues an update; leaving town then applies FundingGoal5000Applied.
        ReconstructionFundActive = 1600,
        /// All eight retained Luin exit handlers advance from ReconstructionFundActive to this when the local RebuildingUpdateOnExitRequested bit is set. The donation helper queues that update at 5000 cumulative credited gald. The next goal is 17000; these numbers are credited totals, not rebuilding stage IDs or required single payments.
        FundingGoal5000Applied = 2000,
        /// Luin exits advance from FundingGoal5000Applied to this after the queued 17000 credited-gald goal. The next goal is 38500. The original snapshot permits one rebuilding-phase transition per exit, with the separate donation counter and request bit unchanged.
        FundingGoal17000Applied = 3000,
        /// Luin exits apply the queued 38500 credited-gald goal after FundingGoal17000Applied. Pietro's 10000..99999 dialogue says restoration is beginning little by little, and the entry switches to the early reconstruction layout. The next funding goal is 53500.
        EarlyReconstructionStarted = 10000,
        /// Luin exits advance from EarlyReconstructionStarted after the queued 53500 credited-gald goal. This remains within the early reconstruction layout/dialogue range. The next goal is 73500.
        FundingGoal53500Applied = 11000,
        /// Luin exits advance from FundingGoal53500Applied after the queued 73500 credited-gald goal. This remains within the early reconstruction range. The next goal is 98500.
        FundingGoal73500Applied = 12000,
        /// Luin exits advance from FundingGoal73500Applied after the queued 98500 credited-gald goal. This remains within the early reconstruction range. The next goal is 133500, which enables work throughout the city.
        FundingGoal98500Applied = 13000,
        /// Authored scripts/world/rules.sym preserves this existing model boundary between LuinRebuilding and Luin. No direct original field assignment or comparison at 40000 is recovered. This names that authored rendering threshold, not an additional normal rebuilding phase.
        WorldModelRestoredBoundary = 40000,
        /// Luin exits apply the queued 133500 credited-gald goal after FundingGoal98500Applied. Pietro's 100000..199999 dialogue says work can begin in all districts. The next 173500 goal is additionally gated by main-story SylvarantGateReturnDebriefComplete.
        AllDistrictsRebuilding = 100000,
        /// Luin exits apply the queued 173500 credited-gald goal from AllDistrictsRebuilding. Its donation helper requires main-story SylvarantGateReturnDebriefComplete before queuing that goal. Pietro's dialogue says basic everyday functions are restored; the next goal is 218500.
        BasicFunctionsRestored = 200000,
        /// Luin exits apply the queued 218500 credited-gald goal from BasicFunctionsRestored. Pietro's dialogue says city functions are almost completely restored, with a little more to go. The next goal is 268500.
        CityFunctionsNearlyRestored = 300000,
        /// Luin exits apply the queued 268500 credited-gald goal from CityFunctionsNearlyRestored. Pietro announces that Luin has been rebuilt and separately explains the expansion plan under LuinExpansionPlanExplained. This phase does not imply that later expansion or statue funding is complete.
        CityRebuilt = 400000,
        /// Luin exits apply the queued 343500 credited-gald goal from CityRebuilt. Pietro describes the expansion as proceeding smoothly. The next goal is 443500, leading to the expanded-city statue phase.
        ExpansionInProgress = 500000,
        /// Luin exits apply the queued 443500 credited-gald goal from ExpansionInProgress. Subsequent 448500, 453500 and 458500 credited-gald goals build Sheena, Lloyd and Raine statues through separate flags while this word remains unchanged. Pietro's final thanks also requires the Raine statue flag; this value alone does not mean all statues or thanks are complete.
        ExpandedCityStatuePhase = 600000,
        /// Seven retained Luin transfer readers accept ExpansionInProgress..699999 and choose the expanded layouts 0455/0456/0457. The interval includes ExpandedCityStatuePhase; its upper endpoint has no recovered constant setter or additional reconstruction milestone. Statue flags and credited gald remain separate.
        ExpandedLayoutTransferUpperBound = 699999,
    }
}

ids! {
    /// Reviewed bases used with a dynamic offset, separate from individual bits.
    /// Darkness 0126 iterates 0..5 over flags 623..627 and actors 2301..2305.
    pub enum StoryFlagBase: u16 {
        /// World entry explicitly clears offsets 0..50. These are reused by
        /// unrelated scenes; no single scene meaning applies to the whole bank.
        WorldResetSceneBank150 = 150,
        TempleOfDarknessGatheredShadows = 623,
        /// Long-range map flags starting at 900. The sixteen mapping-service
        /// copies set offsets 0..10 in their all-Sylvarant loop. Individual
        /// region/stone identities and the native travel grid remain separate.
        LongRangeSylvarantBank = 900,
        /// Long-range map flags starting at 911. The sixteen mapping-service
        /// copies set only offsets 0..9: that loop leaves flags 921 and 922
        /// untouched. This base does not mean every Tethe'alla flag was unlocked.
        LongRangeTetheallaBank = 911,
        /// Thirty persistent named-dog flags, 1214..1243. Completion helpers
        /// count offsets 0..29 and award Colette's Dog Lover title only at 30
        /// when it is not already owned. The retained Thoda debug setter can
        /// set the whole bank without the individual dog-naming conversations.
        DogNamingBank = 1214,
        WorldResetSceneBank1700 = 1700,
        WorldResetSceneBank1800 = 1800,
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
