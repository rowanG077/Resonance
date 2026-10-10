ids! {
    pub enum GlobalId: u16 {
        Story = 0,
        /// Requests wings when Colette is present. The wings disappear when she leaves or the
        /// request clears. The request is independent of angel progress, animation, shadow and
        /// collision settings and does not guarantee immediate visibility.
        ColetteWingsRequested = 1,
        /// Tracks Colette's angel and crystal transformations. The Hima unicorn quest also
        /// checks her progress.
        ColetteAngelProgress = 3,
        WorldMusicBank = 4,
        /// Each Katz expedition starts at 36000. Values above 1 mean the team is away, 1 means
        /// it has returned and 0 means it is idle. Collecting the result or cancelling resets
        /// the status to 0.
        KatzExpeditionStatusBase = 5,
        PalmacostaRanchAssaultRoute = 30,
        PalmacostaRanchDorrRoute = 31,
        FireSealProgress = 32,
        WaterSealProgress = 33,
        WindSealProgress = 34,
        LightSealProgress = 35,
        /// Sophia's invitation and the search for Piccaring and the Tower of Mana key.
        BoltzmansBookRouteA = 36,
        /// Sophia's report of Pietro's death and the later ranch bargain.
        BoltzmansBookRouteB = 37,
        /// The first reaction to Luin occurs before PalmacostaFirstArrivalComplete.
        AsgardRanchFirstPartRouteA = 38,
        /// The first reaction to Luin occurs at or after PalmacostaFirstArrivalComplete.
        AsgardRanchFirstPartRouteB = 39,
        AsgardRanch = 40,
        BookOfRegeneration = 41,
        /// Tracks the gloves, the lake and the pact with Celsius. Earlier in Palmacosta this
        /// counts warp-room battles.
        CelsiusPactRoute = 42,
        /// Tracks the Gnomelette prerequisites, escort and chasm attempts, Gnome's pact and the
        /// later requirement to gather all five Gnomelettes.
        GnomePactRoute = 43,
        /// Tracks the Blue Candle and Kate rescue prerequisite, the five fragments and the pact
        /// with Shadow. Kate's rescue and individual fragments also have their own progress
        /// markers.
        ShadowPactRoute = 44,
        LuinRebuilding = 46,
        LuinDonationProgress = 47,
        /// The link between Undine and Volt starts the count at 1. Severing the link between
        /// Sylph and Gnome or between Efreet and Celsius adds one. This count determines
        /// earthquake scenes and dialogue. The Linkite Tree quest also checks for a count of 3
        /// and the pact with Shadow.
        SeveredManaLinkCount = 48,
        /// The Tower of Mana saves four pairs of coordinates to place mirrors, aim beams and
        /// check the solution. The debug menu reuses the first five values to save the return
        /// location and heading.
        TowerOfManaLightPuzzle0X = 49,
        TowerOfManaLightPuzzle0Y = 50,
        TowerOfManaLightPuzzle1X = 51,
        TowerOfManaLightPuzzle1Y = 52,
        TowerOfManaLightPuzzle2X = 53,
        TowerOfManaLightPuzzle2Y = 54,
        TowerOfManaLightPuzzle3X = 55,
        TowerOfManaLightPuzzle3Y = 56,
        /// Heimdall uses the companion chosen in Flanoir.
        FlanoirCompanion = 57,
        /// Tracks Kate's rescue through the Coliseum, prison and Ozette. Earlier gossip about
        /// Seles can also set this to 2000.
        KateRescueRoute = 58,
        /// Tracks the Ymir fruit, entry to Heimdall and the search for the Mana Leaf Herb in
        /// Latheon Gorge. Earlier in Palmacosta this selects the warp-room layout.
        ManaLeafHerbRoute = 59,
        LinkiteTree = 60,
        /// Marks each selected checkpoint to prevent repeats. The checkpoint count and current
        /// checkpoint are tracked separately.
        PalmacostaOrienteeringCheckpointMask = 62,
        /// Selects side events and Coliseum modes and counts conversations and search contacts.
        /// Clearing the selection leaves ongoing tasks and saved flags intact.
        SideEvent = 63,
        /// The Altamira beach and Meltokio banquet scenes save costumes for all eight formation
        /// slots. Other scenes use the first slot to save Raine's, Sheena's or Colette's
        /// costume. A costume query of -1 returns the previous costume.
        SavedCostume0 = 71,
        SavedCostume1 = 72,
        SavedCostume2 = 73,
        SavedCostume3 = 74,
        SavedCostume4 = 75,
        SavedCostume5 = 76,
        SavedCostume6 = 77,
        SavedCostume7 = 78,
        /// Lloyd's title to restore after changing costumes at Altamira beach or the Meltokio
        /// banquet.
        SavedLloydEquippedTitle = 79,
        /// Highest of the three Red Light/Green Light levels cleared.
        SeaKatzHighestClearedLevel = 82,
        /// Best time in ticks for each Red Light/Green Light level. A successful round replaces
        /// a zero or slower time.
        SeaKatzBestTimeBase = 83,
        /// The test skit waits for Lloyd's neutral portrait to load using this handle.
        TestSkitLloydNeutralHandle = 87,
        /// Clearing five stages in Triet unlocks high-speed mode, which adds five to the stage
        /// count. The test skit also uses this value for a Lloyd portrait.
        UncleGameBestClearedStage = 88,
        /// The Uncle Game displays the total correct selections and uses it to award Midlife
        /// Crisis independently of the best stage.
        UncleGameCorrectSelections = 89,
        /// Highest round reached in each Emotional Balloon mode in Izoold. Subtract four from
        /// the mode number to select Non-stop (4) or Endless (5). The test skit also sets the
        /// first record to 1.
        EmotionalBalloonBestRoundsBase = 90,
        /// Highest Gald payout at the Palmacosta cafeteria. A zero record accepts the first
        /// result.
        PalmacostaCafeteriaBestGaldReward = 92,
        /// Fastest completed orienteering time in field ticks. A zero record accepts the first
        /// finish.
        PalmacostaOrienteeringBestTimeTicks = 93,
        /// Altamira's cashier, prize counter and both games share the same chip balance.
        CasinoChips = 94,
        /// Machines 1, 2 and 3 take stakes of 1, 10 and 100 chips respectively.
        CasinoMachine = 95,
        /// The battle camera starts at (0, 1000, 4000) before pitch and heading are applied.
        BattleCameraEyeX = 178,
        BattleCameraEyeY = 179,
        BattleCameraEyeZ = 180,
    }
}

ids! {
    /// Palmacosta's warp rooms share these values with the later Celsius and Mana Leaf Herb
    /// quests.
    pub enum PalmacostaGlobalId: u16 {
        /// Counts returns from warp-room battles regardless of the outcome. At 20 battles a
        /// hint can appear if both ranch routes are still in their early stages.
        WarpBattleCount = 42,
        /// Portals select layouts 0 through 8. Entering through a card door selects layout 7.
        WarpRoomState = 59,
    }
}

ids! {
    /// Locations of signed 8-bit story values.
    pub enum ByteOffset: u16 {
        /// Each Katz expedition has a result separate from its status. The high bit is a flag.
        KatzExpeditionResultBase = 0xa4,
        /// The eight saved party members can be restored independently of their costumes.
        SavedFormation0 = 0x150,
        SavedFormation1 = 0x151,
        SavedFormation2 = 0x152,
        SavedFormation3 = 0x153,
        /// The debug menu also saves a truncated return heading here. Travel uses the full
        /// heading saved separately.
        SavedFormation4 = 0x154,
        SavedFormation5 = 0x155,
        SavedFormation6 = 0x156,
        SavedFormation7 = 0x157,
        /// Field leader saved alongside the formation.
        SavedFieldLeader = 0x158,
        /// Hima and Meltokio use a second formation backup. Hima clears it after restoring the
        /// party.
        SecondarySavedFormationBase = 0x180,
    }
}

ids! {
    /// Locations of signed 16-bit story values.
    pub enum HalfwordOffset: u16 {
        /// Checkpoint selection stops once the count reaches four.
        PalmacostaOrienteeringCheckpointCount = 0x134,
        /// Stopping at checkpoint 5 sets the current checkpoint to 14. Reaching the
        /// four-checkpoint limit sets it to 15.
        PalmacostaOrienteeringCurrentCheckpoint = 0x136,
        /// Heimdall uses the companion chosen in Flanoir to find the corresponding party
        /// member's position.
        HeimdallCompanionActor = 0x146,
    }
}

ids! {
    /// Kate's rescue progresses separately from the Blue Candle prerequisite and individual
    /// rescue and affinity flags.
    pub enum KateRescueStage: u32 {
        /// Sebastian can report the planned execution when this value is zero.
        ExecutionReportNotHeardInput = 0,
        /// Sebastian suggests the Coliseum passage and asks the party to visit the laboratory
        /// first. Meltokio's test menu can also select this stage.
        KateExecutionReportHeard = 1000,
        /// The laboratory conversation prepares the party to register for the rescue bout.
        /// Earlier gossip about Seles and the new Chosen or the Coliseum test menu can also
        /// select this stage.
        ColiseumRescueRegistrationInput = 2000,
        /// All eight entrants reach this stage after registering and before entering the
        /// waiting room.
        ColiseumRescueRegistrationAccepted = 3000,
        /// The entrant confirms readiness before entering the arena.
        ColiseumRescueBoutReady = 4000,
        /// Any result except defeat restores 10% of HP and TP and returns the entrant to the
        /// waiting room's prison exit.
        ColiseumRescueBoutCleared = 5000,
        /// Kate leaves her cell and the party regroups before returning to Zelos's house.
        KatePrisonEscapeComplete = 6000,
        /// Lloyd agrees to escort Kate to the ruins of Ozette, her birthplace.
        KateOzetteEscortAgreed = 7000,
        /// A Tower of Mana test preset for Kate's rescue.
        RetainedKate10000Preset = 10000,
        /// Kate discusses the Pope and her half-elf heritage in Ozette. This also advances the
        /// Shadow quest.
        KateOzetteFamilyDiscussionComplete = 11000,
    }
}

ids! {
    /// Side events include Coliseum options and counters for conversations and search contacts.
    pub enum SideEventState: u32 {
        /// No event is selected. Ongoing tasks and saved quest flags persist.
        Idle = 0,
        /// The Mizuho exit scene accepts values of at least 2000, well before the duel request
        /// at 20000.
        MizuhoExitSceneLowerBound = 2000,
        /// At Zelos's house the party accepts the invitations and saves its formation before
        /// changing into formal attire.
        NoblePartyInvitationsAccepted = 10100,
        /// The party enters the banquet hall after the castle audience.
        NoblePartyHallEntry = 10101,
        /// The terrace invitation starts the count. Each conversation with a companion adds
        /// one.
        NoblePartyConversationBase = 10102,
        NoblePartyOneConversation = 10103,
        NoblePartyTwoConversations = 10104,
        NoblePartyThreeConversations = 10105,
        /// Four conversations reach this value. Leaving the hall or terrace for Zelos's house
        /// also sets it.
        NoblePartyConversationTarget = 10106,
        /// The party learns of Kuchinawa's request in Mizuho. Permission to observe, the duel
        /// outcome and Corrine's bell are separate.
        KuchinawaDuelReported = 20000,
        /// Lloyd receives permission to observe the duel. The party must tell Orochi when
        /// ready.
        KuchinawaObserverPermissionGranted = 20001,
        /// Telling Orochi the party is ready starts the trip to the isle.
        KuchinawaDuelDeparture = 20003,
        /// The waiting room treats any value of at least 80000 as a Coliseum visit.
        ColiseumDispatchLowerBound = 80000,
        /// Solo entry costs 5,000, 10,000 or 30,000 Gald for Beginner, Intermediate or Advanced
        /// respectively.
        ColiseumSingleBeginner = 80101,
        ColiseumSingleIntermediate = 80102,
        ColiseumSingleAdvanced = 80103,
        /// Teams of three can enter Beginner for 15,000 Gald or Advanced for 40,000 Gald.
        ColiseumTeamBeginner = 80111,
        ColiseumTeamAdvanced = 80112,
        /// Presea and Tabatha visit the Toize Valley Mine.
        PreseaExsphereVoicesVisit = 120200,
        /// Accepting the search in Sybak starts a contact count. Each person's information is
        /// tracked separately.
        SybakLostChildSearchBase = 130000,
        /// One contact's first denial resets the count to one even after earlier inquiries.
        /// Other contacts increment the count.
        SybakLostChildCounterOne = 130001,
        /// The reunion requires a count of exactly three, the right story and party conditions,
        /// and no previous reunion.
        SybakLostChildCounterTarget = 130003,
        /// Genis prepares for the Palmacosta Academy exam. The selection clears after the study
        /// session.
        PalmacostaAcademyStudySession = 140100,
        /// Each helpful answer earns one preparation point.
        PalmacostaStudyOnePreparationPoint = 140101,
        PalmacostaStudyTwoPreparationPoints = 140102,
        PalmacostaStudyThreePreparationPoints = 140103,
        /// Adding 100 carries the preparation points into the exam results. With zero points
        /// Mighty beats Genis 400 to 398. One or two points give a tie at 398. With three
        /// points Genis wins 400 to 398.
        PalmacostaExamZeroPreparationPoints = 140200,
        PalmacostaExamOnePreparationPoint = 140201,
        PalmacostaExamTwoPreparationPoints = 140202,
        PalmacostaExamThreePreparationPoints = 140203,
        KratosPalmacostaSwordLesson = 160100,
        KratosAsgardSwordLesson = 160200,
        KratosLuinSwordLesson = 160300,
        KratosHimaFinalSwordLesson = 160400,
        /// George and Presea prepare for her mascot debut in Altamira.
        PreseaMascotDebut = 220100,
        /// Return from Regal's cooking challenge. Separate flags record how the dish turned
        /// out.
        RegalCookingChallengeReturn = 230000,
        /// Colette fills in as a maid at the castle before returning to the entrance.
        ColetteMaidSubstitution = 240000,
        ColetteMaidJobReturn = 240001,
        /// Colette says she must do her best alone and turns back inside Martel Temple.
        ColetteSoloTempleExitBlockedInput = 270100,
        /// Janet's repeat response before the conversation with Horace.
        PreseaJanetRepeatVisit = 390100,
        /// Presea has spoken to Janet once. The follow-up depends on meeting Horace.
        PreseaJanetFirstVisit = 390101,
        /// After meeting Horace, leaving starts Janet's follow-up and marks the second visit.
        PreseaJanetHoraceFollowupPending = 390102,
        PreseaJanetSecondVisitReturn = 390103,
        /// The party agrees to help a mother in Altamira find Mary, Jo, Beth and Diana.
        AltamiraLostDaughtersSearch = 470100,
        /// All four daughters have returned. The reward awaits at the hotel.
        AltamiraLostDaughtersHotelReward = 470101,
        /// A stay at the Triet inn leads to a discussion with Kratos about the war.
        TrietKratosWarDiscussion = 520000,
    }
}

ids! {
    /// Tracks the Celsius pact separately from the gloves, Celsius Tear, frozen lake and pact
    /// flags. Palmacosta uses the same counter for warp room battles.
    pub enum CelsiusPactStage: u32 {
        /// Entering the Temple of Ice advances progress from zero without dialogue.
        TempleEntryHandled = 100,
        /// In Flanoir, bringing one or two Penguinist Quills prompts a request for three.
        /// Discussing the unfrozen lake, Celsius Tear and the gloves at the temple also
        /// reaches this stage. The party may still lack the gloves.
        PenguinistGlovesRequirementExplained = 1000,
        /// All three ways to freeze the lake reach this stage.
        LakeFrozen = 2000,
        /// Only available when testing the seal.
        RetainedSealTest3000 = 3000,
        /// The first Celsius encounter requires progress below this value.
        InitialBattleInputLimit = 40000,
        /// After defeat, the party revives with 10% HP and TP and can challenge Celsius again.
        CelsiusBattleRetryAvailable = 41000,
        /// The party has received the Sapphire and summon techniques, formed the pact and
        /// finished the departure conversation.
        CelsiusPactRewardsComplete = 50000,
        /// The party has discussed the earthquake on leaving the temple after the pact. The
        /// return fade follows.
        ExitEarthquakeHandled = 51000,
    }
}

ids! {
    /// Tracks the Gnome pact separately from the individual Gnomelettes, potions, Curry, escort
    /// retries and exit earthquake.
    pub enum GnomePactStage: u32 {
        /// Before entering the Temple of Earth, the Gnomelette in Toize Valley Mine responds
        /// differently.
        InitialTempleEntryInput = 0,
        /// The first temple visit advances progress from zero without dialogue.
        TempleEntryHandled = 100,
        /// The fifth Gnomelette blocks the gate until Big Brother returns and directs the party
        /// to the mine.
        MissingGnomeletteSearchRequested = 1000,
        /// The gate opens once Big Brother returns. The mine potion and his return have
        /// separate flags.
        GnomeletteGatePassageGranted = 2000,
        /// The request comes before the checks for the Curry recipe and ingredients. The request
        /// itself grants no recipe.
        SpicyFoodRequested = 11000,
        /// The meal ends and the prompt disappears before the ingredients leave the inventory.
        GnomeletteCurryServed = 12000,
        /// The third Gnomelette offers help at the chasm and asks the party to meet at the
        /// secret passage.
        GnomeletteChasmHelpAgreed = 22000,
        /// Big Brother introduces the shortcut. Returning to the area during the escort resets
        /// progress from 23100 to this stage.
        GnomeletteEscortReady = 23000,
        /// The escort starts or resumes after a potion break.
        GnomeletteEscortActive = 23100,
        /// After contact with an enemy, the third Gnomelette stops in distress and the party
        /// can talk to him again.
        EscortStoppedAfterEnemyContact = 23200,
        /// The party can choose a Palma, Flanoir or Mizuho Potion before consuming one.
        EscortPotionChoiceAvailable = 23300,
        /// The party has none of the three suitable potions.
        EscortPotionUnavailable = 23400,
        /// The Gnomelette reaches the final waypoint and leaves the area.
        GnomeletteEscortDestinationReached = 23500,
        /// The chasm remains open. The party can try the joint earthquake again or leave.
        JointEarthquakeAttemptFailed = 23600,
        /// The path drops and the party lands. The Gnomelette leaves and the earthquake retry
        /// flag clears.
        ChasmPathDropped = 24000,
        /// The first Gnome encounter requires progress below this value.
        InitialBattleInputLimit = 40000,
        /// Defeat allows another challenge and marks the arena for reloading before the field
        /// view returns.
        GnomeBattleRetryAvailable = 41000,
        /// The party has formed the pact, received the Ruby and summon techniques and finished
        /// the departure conversation.
        GnomePactRewardsComplete = 50000,
        /// The party has discussed the earthquake on leaving the temple after the pact. The
        /// camera resets before the return fade.
        ExitEarthquakeHandled = 55000,
        /// Reuniting all five Gnomelettes clears the passage.
        AllGnomelettesPassageOpened = 60000,
    }
}

ids! {
    /// Tracks the Shadow pact route separately from the pact and individual fragment flags.
    pub enum ShadowPactStage: u32 {
        /// At zero, entering the temple introduces the darkness blocking the party's path.
        InitialTempleVisitInput = 0,
        /// Sheena suggests consulting the Elemental Research Laboratory about the darkness.
        LaboratoryHelpForDarknessProposed = 1000,
        /// In Meltokio, Lloyd proposes visiting the laboratory and Raine warns that the party
        /// is wanted.
        FirstLaboratoryVisitPlanned = 2000,
        /// Leaving Zelos's house at this stage prompts a discussion about revisiting the
        /// laboratory only at the point when Regal requests a trip to Altamira.
        LaboratoryRevisitDispatchInput = 3000,
        /// Lloyd and Sheena hope the laboratory expedition has returned. The door may still be
        /// locked.
        LaboratoryRevisitPlanned = 4000,
        /// Laboratory staff explain the Blue Candle and Kate's execution. The party agrees to
        /// rescue her through the Coliseum.
        BlueCandleKateRescuePlanAgreed = 10000,
        /// After the prison rescue, Kate explains her relationship to the Pope in Ozette. The
        /// party discusses half-elves before returning for the candle.
        KateOzetteDiscussionComplete = 20000,
        /// The laboratory staff thank the party and give them the Blue Candle.
        BlueCandleObtained = 30000,
        /// The candle lights the entrance. The party senses instability in the Summon Spirit's
        /// mana.
        BlueCandleUsedAtEntrance = 31000,
        /// The party learns that the five fragments avoid light and must return to the seal.
        ShadowFragmentsExplained = 32000,
        /// The controlled character agrees to inspect the passage alone before crossing it.
        SoloPassageEntryAgreed = 32100,
        /// The first trial of the changed ring ends with Lloyd asking if anything changed.
        DarknessRingFirstTrialComplete = 32200,
        /// The first linked block has reached (-400, 105, -133) and the camera has reset.
        FirstLinkedBlockShiftComplete = 32300,
        /// The second block sequence begins before the linked block moves toward Y = -1715.
        SecondLinkedBlockMoveStarted = 32400,
        /// After gathering all five fragments, the party discusses taking them to the
        /// bottom-level seal.
        FiveShadowsGatheredOnUpperFloor = 32500,
        /// All five fragments must be below Z = -1900 and above Y = -1100 to begin the descent.
        FiveShadowsReadyForLowerFloor = 33000,
        /// The lower floor accepts this value and 33000 when restoring the fragments.
        LowerFloorAlternateEntryInput = 33001,
        /// Once all five fragments are below Z = -8000, the transition ends and the final seal
        /// scenes begin.
        FiveShadowsReachedFinalSealLevel = 34000,
        /// After defeat, Shadow tells the party to leave. They revive and can try again.
        ShadowBattleRetryAvailable = 41000,
        /// The party has formed the pact, received the Amethyst and summon techniques and
        /// finished the departure conversation.
        ShadowPactRewardsComplete = 50000,
    }
}

ids! {
    /// Tracks the Mana Leaf Herb quest through Ymir, Heimdall and Latheon independently of main
    /// story progress and inventory. Palmacosta uses this counter to select warp rooms.
    pub enum ManaLeafHerbStage: u32 {
        /// Raine identifies Heimdall ahead and Genis recalls his birthplace.
        YmirApproachToHeimdallConfirmed = 1000,
        /// The selected character notices a round blue object before picking up the seed.
        YmirBlueObjectNoticed = 1010,
        /// The party receives the Blue Seed and discusses planting it.
        YmirBlueSeedObtained = 1100,
        /// From 1101 through 1399, inspecting the flowers reveals room for one more seed.
        YmirOneSeedSpaceDialogueLowerBound = 1101,
        /// Blue flowers grow after the party plants the seed.
        YmirBlueSeedPlanted = 1200,
        /// A small fish brings the chest to (-3126, -462, -64). The party must still collect
        /// the White Seed.
        YmirWhiteSeedChestRecovered = 1300,
        /// The chest awards the White Seed only while progress is below 1400.
        YmirWhiteSeedObtained = 1400,
        /// From 1401 through 2999, inspecting the flowers reveals no more room to plant.
        YmirNoSeedSpaceDialogueLowerBound = 1401,
        /// White flowers grow after the party plants the seed.
        YmirWhiteSeedPlanted = 1500,
        /// The fruit delivery puzzle begins here. Failed fish routes and returning to the area
        /// can reset this stage without losing seed progress.
        YmirFruitRouteReady = 1600,
        /// The boar knocks down the fruit, leaving it at (1042, -208, 112).
        YmirFruitKnockedDown = 1700,
        /// From 1700, the boar moves the fruit to (2027, 6, -50).
        YmirFirstBoarFruitShiftComplete = 1710,
        /// From 1710, the fish moves the fruit to (-818, 614, 112).
        YmirFishFruitTransferComplete = 1720,
        /// One route from 1720 replaces the fruit with its carrier at (-2500, 541, -70).
        YmirFruitFirstTransferRouteReady = 1725,
        /// The other route from 1720 has the boar move the fruit again.
        YmirSecondBoarFruitShiftComplete = 1730,
        /// From 1730, the carrier replaces the fruit at (-2532, -53, -70).
        YmirFruitSecondTransferRouteReady = 1800,
        /// The final route begins before the carrier and small fish move to (2000, -83, -70)
        /// and (2080, -83, -82), respectively.
        YmirFinalFishRouteStarted = 1810,
        /// Passing the boulder from 1810 requires both hits. Failure resets progress to 1600.
        YmirFruitCarriedPastBoulder = 1900,
        /// The carrier and fish begin their return before the party can pick up the fruit.
        YmirFruitReturnRouteStarted = 1910,
        /// From 1910, the fish leaves the fruit at (-429, 576, -70) for collection.
        YmirFruitPickupAvailable = 1920,
        /// The party picks up the Ymir Fruit.
        YmirFruitObtained = 2000,
        /// The boy accepts the fruit even if the party cannot carry the Metal Sphere reward.
        YmirFruitGivenToBoy = 3000,
        /// After speaking with Kratos and the guard, Raine and Genis wait outside Heimdall
        /// because of the ban on half-elves.
        HeimdallHalfElvesDeniedEntry = 4000,
        /// After discussing Colette's illness, the elder gives directions to Latheon and lends
        /// his staff to show the watchman.
        ElfEldersStaffReceived = 5000,
        /// The party learns how to feed the flowers that blow air.
        LatheonAirFlowersExplained = 6000,
        /// The first audience with the Storyteller is available from 0 through 8000 inclusive.
        StorytellerFirstAudienceUpperBound = 8000,
        /// The Storyteller accepts the elder's proof and agrees to guide the party to the herb.
        StorytellerHerbGuidanceAgreed = 9000,
        /// The Storyteller points to the cave ahead.
        StorytellerHerbCaveDirectionsHeard = 10000,
        /// The cave approach and the Storyteller accept this value as well as 10000.
        LatheonWaterfallApproachAlternateInput = 11000,
        /// All three conversations about the waterfall and cave reach this stage, even when the
        /// party is still looking for a way across.
        LatheonWaterfallCaveApproachDiscussed = 12000,
        /// Defeating the guardian yields the Mana Leaf Herb.
        ManaLeafHerbObtained = 13000,
        /// On returning with the herb, the party hears about Mithos, his companions and the
        /// divided worlds. Several side events use this threshold before Colette's cure.
        StorytellerMithosHistoryHeard = 14000,
        /// From 3000 through 999999, inspecting the flowers prompts a remark about the fruit
        /// search.
        YmirFruitAftermathDialogueUpperBound = 999999,
    }
}

ids! {
    /// The Fire Seal sets Colette's progress to 1. Remiel uses this for his second-seal
    /// dialogue. Each seal night after the first adds 100. The first camp has a separate main
    /// story milestone.
    pub enum ColetteAngelStage: u32 {
        BeforeFirstSeal = 0,
        FirstSealReleased = 1,
        /// After the second seal, Colette cannot sleep. Remiel uses the resulting 101 for his
        /// third-seal dialogue.
        SecondSealNightComplete = 101,
        /// After the third seal, Colette cannot feel her bleeding hand. The private coffee
        /// scene also sets progress to 201. The usual camp checks for 201 before marking Luin
        /// as ruined. Remiel's next blessing opens the route to the Tower of Salvation.
        ThirdSealNightComplete = 201,
        /// After the fourth seal, Colette loses her voice and Sheena explains Tethe'alla.
        /// Colette loses her soul later at the Tower.
        FourthSealNightComplete = 301,
        /// From 300 through SoulLost inclusive, Colette is silent when naming dogs, greeting
        /// villagers and taking part in the academy and false Chosen scenes. An Undine pact
        /// response requires progress below 300 even after her soul returns.
        VoicelessEligibilityLowerBound = 300,
        SoulLost = 1000,
        SoulRestored = 2000,
        CrystalDiseaseRevealed = 3000,
        CrystalDiseaseCured = 10000,
        /// Lloyd and Colette's appeal on entering Iselia requires progress both below 301 and
        /// at least 20000, so the scene cannot play at a single progress value.
        IseliaEntryAppealLowerBound = 20000,
    }
}

ids! {
    /// Tracks the Fire Seal and Efreet's trial separately from the night at camp.
    pub enum FireSealStage: u32 {
        /// The guardian falls before Colette's altar prayer, Remiel's blessing and the main
        /// story milestone for releasing the Fire Seal.
        GuardianBattleAftermath = 21000,
        /// Efreet agrees to test Sheena before the party regroups for battle. The story
        /// sets the battle formation and dialogue. A failed trial leaves this stage unchanged.
        EfreetTrialIntroduced = 41000,
        /// Victory starts this stage before the vow, Garnet, summon techniques and pact flag.
        /// It lasts through the ceremony and synopsis update.
        EfreetVictoryAftermathStarted = 50000,
        /// The earthquake discussion outside the ruins reaches this stage only with two severed
        /// mana links. The Gnome and Sylph pacts affect the dialogue. A separate flag tracks
        /// the pending earthquake.
        ExitEarthquakeDiscussionComplete = 51000,
    }
}

ids! {
    /// Tracks the Water Seal, the night at camp and the Undine pact.
    pub enum WaterSealStage: u32 {
        /// The first washtub trip introduces Raine's fear of water. Departures from 1000 onward
        /// skip the introduction.
        BeforeWashtubIntroduction = 0,
        /// The party regroups before the departure flag clears and the travel scene begins.
        FirstWashtubDepartureMarked = 1000,
        /// Raine expresses relief on arrival. Sheena may also discuss Altamira.
        FirstThodaArrivalConversationComplete = 10000,
        /// After discussing the geyser, Colette recognizes a familiar sign on the lookout
        /// platform.
        GeyserLookoutSignNoticed = 11000,
        /// The party identifies the oracle stone. The entrance scene varies with the Book of
        /// Regeneration, statue retrieval and the presence of Sheena, Corrine and Noishe.
        OracleStoneEntryMarked = 12000,
        /// The first temple entry can include Kratos's warning about an assassin, Sheena asking
        /// for Colette's consent to a pact, or no dialogue.
        InitialTempleEntryHandled = 13000,
        /// The guardian falls before the defeat flag, altar prayer and Remiel's blessing.
        /// Colette's angel progress determines whether this is the second, third or fourth
        /// seal.
        GuardianBattleAftermath = 20000,
        /// Remiel's blessing and the party discussion end before the optional first Undine
        /// trial.
        SealReleaseConversationComplete = 21000,
        /// Before camp, a failed trial advances progress from 21000 to 22000 when Undine finds
        /// the party unworthy. Later failures use 41000.
        UndineTrialFailedBeforeAngelNight = 22000,
        /// Winning from 21000 or 22000 grants the Aquamarine and water summon techniques and
        /// establishes the pact before camp.
        UndinePactCompleteBeforeAngelNight = 23000,
        /// The party discusses Colette's illness and agrees to rest before traveling to camp.
        AngelNightCampPending = 30000,
        /// The night at camp advances Colette's angel progress and returns the party to Thoda,
        /// whether or not they formed the pact.
        PostSealAngelNightComplete = 31000,
        /// Returning at 31000 can prompt Sheena's pact discussion or advance silently,
        /// depending on the story, party, consent and pact status.
        UndineRevisitEntryHandled = 40000,
        /// A failed trial from 31000 or 40000 allows another attempt after camp.
        UndineTrialFailedAfterAngelNight = 41000,
        /// Winning from 31000, 40000 or 41000 grants the Aquamarine and summon techniques and
        /// establishes the pact after camp.
        UndinePactCompleteAfterAngelNight = 50000,
    }
}

ids! {
    /// An early visit to Balacruf adds 500 to cumulative Wind Seal progress through the Asgard
    /// scenes.
    pub enum WindSealStage: u32 {
        /// At zero, discussing Balacruf adds 500. The Asgard ruin history conversation is
        /// available below 1000.
        BeforeAsgardRuinHistory = 0,
        /// The ruin history conversation adds 1000, bringing progress to 1500 if the party
        /// visited Balacruf first.
        RuinHistoryConversationComplete = 1000,
        /// Either introduction to Harley and Linar adds 1000 after the bomb incident. The
        /// follow-up requires exactly 2000 or 2500.
        RuinBombIncidentComplete = 2000,
        /// An earlier visit to Balacruf puts the party at 2500 for the same follow-up.
        RuinBombIncidentCompleteAfterBalacrufVisit = 2500,
        /// Discussing the attempted destruction adds 1000 and starts The Sacrificial Altar
        /// synopsis. Aisha explains her situation at 3000 through 3999, including 3500 after
        /// visiting Balacruf.
        BombIncidentFollowupComplete = 3000,
        /// Aisha explains her sacrifice, Linar opening the seal and the Balacruf writing. This
        /// adds 1000, bringing progress to 4000 or 4500. The synopsis covers 4000 through 4999.
        AishaSacrificeExplanationComplete = 4000,
        /// Raine can offer to dance from 4000 through 4500 inclusive. The upper endpoint
        /// includes the earlier Balacruf visit. A separate flag records refused permission.
        AishaSacrificeExplanationCompleteAfterBalacrufVisit = 4500,
        /// The mayor accepts Raine's offer, adding 1000 before the ritual. Progress stays
        /// between 5000 and 5999 through the guardian battle and its aftermath until the inn
        /// visit.
        RaineDancerAgreementComplete = 5000,
        /// At the inn, the party heals while Raine stays to research with Linar. This adds
        /// 1000. From 6000 through 6999, the party can return for the deciphered map.
        RaineResearchReturnPending = 6000,
        /// Raine rejoins the party and explains the deciphered Map of Balacruf. Receiving the
        /// map adds 1000.
        BalacrufMapReceived = 7000,
        /// Balacruf accepts both 7000 and 7500 for the altar discussion. An earlier visit
        /// accounts for the extra 500.
        BalacrufMapReceivedAfterEarlierVisit = 7500,
        /// The Sacrificial Altar synopsis reaches status 3 when the party holds the Map of
        /// Balacruf and progress is at least 7000 but below 8000.
        BalacrufMapSynopsisUpperBound = 8000,
        /// Colette must climb the central stairs and offer the map at the altar.
        BalacrufAltarPlanAgreed = 10000,
        /// The map responds and Colette touches the oracle stone, opening the entrance before
        /// the party goes inside.
        OracleStoneEntranceOpened = 11000,
        /// Lloyd is eager to explore, Kratos responds and Colette hears the wind.
        FirstInteriorConversationComplete = 11400,
        /// Leaving the first interior area advances progress from 11400 before checking for the
        /// Tower of Mana encounter with Sheena. That encounter skips the outside scene and
        /// advances directly to 12000.
        InitialInteriorExitMarked = 11500,
        /// Outside, Noishe growls and Sheena calls Corrine. Skipping this scene also reaches
        /// this stage.
        ExteriorSheenaCutawayHandled = 12000,
        /// The initial guardian encounter requires progress at or below 20000.
        GuardianEntryUpperBound = 20000,
        /// After the guardian battle, Remiel's blessing and dialogue precede the guardian
        /// defeat flag. Angel progress of 1, 101 or 201 selects the second, third or fourth
        /// seal, respectively.
        SealReleaseConversationComplete = 21000,
        /// The Tower Key and main story affect the introduction. After battle, the party
        /// discusses Sheena's other world and she escapes before the encounter flag is set.
        SheenaBattleConversationComplete = 22000,
        /// Colette's symptoms depend on her angel progress. The party agrees to rest before
        /// leaving for camp.
        AngelNightCampPending = 30000,
        /// The night at camp advances Colette's angel progress and returns the party to
        /// Balacruf. The Sylph pact follows separately.
        PostSealAngelNightComplete = 31000,
        /// After defeat, Sylph responds and the party can try again.
        SylphTrialFailed = 41000,
        /// This stage follows the vow, Opal, wind summon techniques, pact flag and any
        /// Elemental Summoner title award. Separate flags track the mana link earthquakes.
        SylphPactComplete = 50000,
        /// Lloyd, Raine and Sheena discuss the earthquake outside Balacruf. The Gnome pact
        /// affects the dialogue.
        ExitEarthquakeDiscussionComplete = 60000,
        /// At exactly this value, Lloyd answers the ruin history question correctly and credits
        /// a guide. Otherwise Genis answers.
        RuinHistoryCorrectAnswerSelector = 999999,
    }
}

ids! {
    /// Tracks the Tower of Mana team split and puzzles, Light Seal guardian and night at camp.
    /// The Light pact has separate progress.
    pub enum LightSealStage: u32 {
        /// On the first visit, the main story determines the tower introduction. Hima dialogue
        /// also varies before the introduction, independently of Tower Key possession.
        BeforeTowerIntroduction = 0,
        /// Luin's lost Tower Key hint accepts this exact value or the Desian Orb. Book and key
        /// possession and synopsis progress also affect the hint.
        LuinLostTowerKeyHintSelector = 1,
        /// The party discusses the locked tower and its key. They may still need to obtain the
        /// key and open the door.
        TowerIntroductionHandled = 1000,
        /// With BoltzmansBookRouteA at 40000, Key to the Tower reaches synopsis status 3 from
        /// 1001 onward, excluding the introduction at 1000.
        PostIntroductionSynopsisLowerBound = 1001,
        /// The party identifies the oracle stone and three circles in the library. Some members
        /// must stay behind while a team of two or three advances.
        LibraryTeamSplitPlanAgreed = 10000,
        /// Departure starts before the synopsis update, door opening and team movement.
        SplitPartyDepartureStarted = 11000,
        /// A cutaway to Sheena outside the tower is pending. It depends on the Balacruf
        /// encounter, Sheena's presence and, on one route, team size. The party returns to the
        /// same room afterward.
        ExteriorSheenaCutawayPending = 11500,
        /// Sheena silently approaches the tower. The scene fades before the party returns
        /// inside. The battle occurs later.
        ExteriorSheenaCutawayComplete = 12000,
        /// At 12000 or below, activating the light source removes the target and starts
        /// the beam. Reflecting the beam activates the path separately.
        Room0365LightSourceActivated = 12100,
        /// The reflected beam starts the path sequence before the camera moves, the light
        /// effects play and collision returns.
        Room0365LightPathActivationStarted = 12200,
        /// On entry at 12200 or below, the puzzle saves four pairs of mirror coordinates before
        /// the teams speak.
        Room0366MirrorPositionsInitialized = 12250,
        /// Below 13000, the first projector conversation begins. Raine's team affects the
        /// dialogue. The agreement and optional change of control follow.
        FirstRemoteTeamConversationStarted = 12300,
        /// The teams discuss the open door and agree to advance and regroup before the player
        /// can switch teams.
        RemoteTeamAdvanceAgreed = 13000,
        /// The library restores the team from 13000 through 13499. Only entry at exactly 13000
        /// with a member in the first slot advances to 13050.
        LibraryTeamReentryMarked = 13050,
        /// Below 13100, activating the light source removes the target and starts the beam. The
        /// reflected path follows separately.
        Room0363LightSourceActivated = 13100,
        /// Progress must be exactly 13100 to start the path sequence. The camera movement and
        /// collision changes follow.
        Room0363LightPathActivationStarted = 13200,
        /// Below 13300, activating the light source starts a countdown of 360 and removes the
        /// target. Three targets still need illumination.
        Room0366LightSourceActivated = 13300,
        /// Lighting all three targets completes the puzzle after the path and platform
        /// sequence, before control returns. An expired countdown affects only the sound.
        Room0366LightPuzzleComplete = 13400,
        /// The other team reaches the inner area and asks Lloyd to regroup. The party is still
        /// split.
        RegroupCallComplete = 13500,
        /// The pedestal and door sequence restores the saved party. From 13600 onward, the
        /// party enters together.
        PartyReunited = 13600,
        /// The guardian encounter requires progress at or below 20000 and the guardian defeat
        /// flag clear.
        GuardianEntryUpperBound = 20000,
        /// The battle, altar prayer, Luna's request for Aska and Remiel's blessing precede the
        /// guardian defeat flag. Colette's angel progress determines the dialogue. The Luna and
        /// Aska pact comes later.
        SealReleaseConversationComplete = 21000,
        /// After the library battle, the party discusses Sheena's other world and she escapes
        /// before the encounter flag is set. The Boltzman book route affects the introduction.
        SheenaBattleConversationComplete = 22000,
        /// The party discusses Colette's illness and agrees to rest before leaving for camp.
        /// The seal order and Sheena's presence affect the conversation.
        AngelNightCampPending = 30000,
        /// The night at camp advances Colette's angel progress and returns the party to the
        /// Tower of Mana.
        PostSealAngelNightComplete = 31000,
        /// From reunion through 99999 inclusive, the library restores the reunited party's
        /// surroundings and locks team selection.
        LibraryReunitedSetupUpperBound = 99999,
        /// The guardian room is accessible from reunion through 999999 inclusive, beyond the
        /// library's limit of 99999. Outside this range the way is blocked.
        GuardianRoomAccessUpperBound = 999999,
    }
}

ids! {
    /// Sophia's invitation and the search for the Tower Key. Book ownership and Pietro's cure
    /// are tracked separately.
    pub enum BoltzmanTowerKeyStage: u32 {
        /// Sheena and Sophia meet in Hima if the party arrives before completing its first
        /// visit to Palmacosta.
        BeforeSophiaInvitation = 0,
        /// Both friendship choices lead to Sophia's invitation to speak privately.
        SophiaPrivateDiscussionInvited = 1000,
        /// Sophia welcomes the party to the inn before explaining Pietro's curse.
        SophiaInnWelcomeComplete = 2000,
        /// Sophia explains Pietro's curse and directs the party to the Tower of Mana and Luin
        /// if the tower is still unfamiliar. Agreeing to help is optional.
        TowerSearchPlannedBeforeFirstVisit = 3000,
        /// The inquiry begins on reaching the tower, before checking the lock or the key. If
        /// the party has visited the tower, Sophia's explanation leads straight here.
        TowerKeyInquiryPhase = 10000,
        /// The party learns at Luin's church that Pastor Piccaring has the key and is on
        /// pilgrimage.
        PiccaringPilgrimageLearned = 20000,
        /// In Asgard the party learns that Piccaring went to Balacruf Mausoleum.
        PiccaringBalacrufDestinationLearned = 30000,
        /// Piccaring gives the party the Tower Key at Balacruf. The synopsis also requires
        /// Light Seal progress of at least 1001.
        TowerKeyReceivedFromPiccaring = 40000,
    }
}

ids! {
    /// Sophia's account of Pietro's fate and the bargain to enter the ranch.
    pub enum PietroInfiltrationStage: u32 {
        /// Sophia claims Pietro died and gives directions to his grave, where the party later
        /// finds him alive.
        SophiaReportedPietroDead = 11000,
        /// Sophia offers help infiltrating the ranch in exchange for curing Pietro. She
        /// explains the blocked escape route and gives the party the Desian Orb.
        RanchInfiltrationDealAgreed = 12000,
    }
}

ids! {
    /// First Asgard ranch infiltration when the party sees Luin's ruins before completing its
    /// first visit to Palmacosta.
    pub enum AsgardRanchEarlyRouteStage: u32 {
        /// The party sees Luin in ruins. Rebuilding progress is tracked separately.
        LuinDestructionWitnessed = 1000,
        /// The party discusses the attack with Sheena. Her decision to join is separate.
        LuinAftermathIntroductionComplete = 2000,
        /// The party plans to hide behind the trees, ambush the patrol and steal Desian
        /// uniforms.
        DesianDisguiseAmbushPlanAgreed = 11000,
        /// After the patrol battle, the party discusses returning to Luin before anyone
        /// notices.
        PatrolAmbushBattleAftermath = 12000,
        /// At camp, Raine takes the one usable uniform. The others will pose as prisoners.
        RaineDisguisePreparationComplete = 21000,
        /// Disguised as a Desian, Raine gains entry by presenting Lloyd as a wanted criminal.
        WantedPrisonerGateBluffComplete = 31000,
        /// A silent cutaway shows the ranch interior before the party meets Botta.
        InnerRanchArrivalCutawayComplete = 31500,
        /// Colette warns the party about voices just before Botta appears.
        VoicesBeforeBottaEncounterHeard = 32000,
        /// Botta retreats at the sight of Kratos. Kvar reveals the Angelus Project and Colette
        /// helps the party escape the room.
        BottaKvarRoomEscapeComplete = 33000,
        /// Kvar explains Exsphere cultivation, Anna's fate and the danger of losing a Key
        /// Crest. Sheena uses her final Guardian to get everyone out, even if she hasn't
        /// joined.
        ExsphereOriginsAndSheenaEscapeComplete = 34000,
        /// The party thanks Sheena and agrees to return to Luin.
        ReturnToLuinAfterEscapeAgreed = 35000,
        /// Rejecting the use of Exspheres leads to a private talk with Kratos about ending the
        /// cycle. Agreeing lets the party return to Luin at 35000.
        KratosPrivateExsphereDiscussionComplete = 40000,
        /// Dialogue changes at 41000 in Luin, Hima and the House of Salvation. This route
        /// normally skips from 35000 or 40000 to 50000.
        PostEscapeNpcDialogueBoundary = 41000,
        /// On return at 35000 or 40000, the party discusses Exspheres and Sheena may join. The
        /// later decision to visit Hima leaves this stage unchanged.
        LuinEscapeAftermathComplete = 50000,
    }
}

ids! {
    /// First Asgard ranch infiltration when the party sees Luin's ruins after completing its
    /// first visit to Palmacosta.
    pub enum AsgardRanchLaterRouteStage: u32 {
        /// The party sees Luin in ruins. Rebuilding progress is tracked separately.
        LuinDestructionWitnessed = 1000,
        /// The party discusses the attack with Sheena. Her decision to join is separate.
        LuinAftermathIntroductionComplete = 2000,
        /// The party plans to hide behind the trees, ambush the patrol and steal Desian
        /// uniforms.
        DesianDisguiseAmbushPlanAgreed = 11000,
        /// After the patrol battle, the party discusses returning to Luin before anyone
        /// notices.
        PatrolAmbushBattleAftermath = 12000,
        /// At camp, Raine takes the one usable uniform. The others will pose as prisoners.
        RaineDisguisePreparationComplete = 21000,
        /// Disguised as a Desian, Raine gains entry by presenting Lloyd as a wanted criminal.
        WantedPrisonerGateBluffComplete = 31000,
        /// A silent cutaway shows the ranch interior before the party meets Botta.
        InnerRanchArrivalCutawayComplete = 31500,
        /// Colette warns the party about voices just before Botta appears.
        VoicesBeforeBottaEncounterHeard = 32000,
        /// Botta retreats at the sight of Kratos. Kvar reveals the Angelus Project and Colette
        /// helps the party escape the room.
        BottaKvarRoomEscapeComplete = 33000,
        /// Kvar explains Exsphere cultivation, Anna's fate and the danger of losing a Key
        /// Crest. Sheena uses her final Guardian to get everyone out, even if she hasn't
        /// joined.
        ExsphereOriginsAndSheenaEscapeComplete = 34000,
        /// The party thanks Sheena and agrees to return to Luin.
        ReturnToLuinAfterEscapeAgreed = 35000,
        /// Rejecting the use of Exspheres leads to a private talk with Kratos about ending the
        /// cycle. Agreeing lets the party return to Luin at 35000.
        KratosPrivateExsphereDiscussionComplete = 40000,
        /// On return at 35000 or 40000, the party discusses Exspheres and Sheena may join. The
        /// early route reaches 50000 at this point.
        LuinEscapeAftermathComplete = 41000,
        /// On leaving Luin the party discusses tighter ranch security. Sheena identifies Pietro
        /// in Hima and the party agrees to visit him.
        HimaPietroVisitAgreed = 50000,
    }
}

ids! {
    /// Palmacosta crisis when the party attacks the ranch first.
    pub enum PalmacostaRanchAssaultStage: u32 {
        /// The party chooses to attack despite Neil's warning about a trap.
        AssaultChosen = 1000,
        /// Neil asks to accompany the assault. Lloyd agrees and the party discusses
        /// preparations before entering.
        NeilAssaultEscortAgreed = 1100,
        /// Opening either entrance door advances the assault.
        RanchEntranceOpened = 1200,
        /// Neil and the army will free the captives while the party rescues Chocolat. Any Blue
        /// Card award comes first.
        NeilCaptiveRescuePlanAgreed = 2000,
        /// After the battle, Chocolat thanks the party and offers to guide them to the control
        /// room.
        ChocolatRescuedAndGuiding = 3000,
        /// The ambush begins before Magnius reveals the guards surrounding the party.
        ControlRoomAmbushStarted = 4000,
        /// The projector shows Neil and the captives trapped. Chocolat's abduction follows.
        CaptiveTrapProjectionSeen = 4100,
        /// The party fights the guards after Magnius takes Chocolat. The Pass award here
        /// depends on the Dorr route.
        ChocolatAbductionGuardBattleAftermath = 5000,
        /// The confrontation begins before Magnius challenges the party to battle.
        MagniusConfrontationStarted = 6000,
        /// Magnius has lost the battle. The cutaway showing Chocolat's removal follows.
        MagniusBattleAftermath = 6100,
        /// The cutaway ends after the guards escort Chocolat away.
        ChocolatRemovalCutawayComplete = 6200,
        /// The escape route opens and the ten-minute countdown starts. This stage follows
        /// Rodyle's scene with Magnius.
        SelfDestructEscapeActive = 7000,
        /// Neil confirms that all captives have reached Palmacosta. The party warns him about
        /// the explosion.
        NeilCaptiveEvacuationConfirmed = 8000,
        /// After escaping, Neil agrees to contact Dirk about Exsphere removal and asks to join
        /// the party to confront Dorr.
        NeilDorrVisitJoinAgreed = 9000,
        /// The journey to Dorr begins immediately after Neil's request. The world map now shows
        /// the destroyed ranch.
        DorrVisitAfterRanchReady = 10000,
        /// Dorr explains Clara's fate and the party battles Kilia and receives the Pass.
        /// Helping Clara remains optional.
        DorrKiliaConfrontationComplete = 14000,
        /// Neil discusses reorganizing the government and the party vows to find Chocolat
        /// before saying farewell.
        CrisisAftermathComplete = 15000,
    }
}

ids! {
    /// Palmacosta crisis when the party investigates Dorr first.
    pub enum PalmacostaRanchDorrStage: u32 {
        /// The party returns to Palmacosta to investigate Dorr while Neil watches the ranch.
        DorrInvestigationChosen = 1000,
        /// From 1000 through 4000, Neil promises to wait for the party. At 5000 he discusses
        /// the Card Key.
        NeilWaitBeforeCardKeyUpperBound = 4000,
        /// After the Kilia battle, Dorr supplies the Card Key and passcode 3341. The party
        /// resolves to rescue Chocolat. Helping Clara remains optional.
        DorrConfrontationCardKeyReceived = 5000,
        /// Neil agrees to honor Dorr's last wish and Raine suggests using the Card Key.
        NeilCardKeyInfiltrationAgreed = 6000,
        /// Neil and the army will free the captives while the party rescues Chocolat. Any Blue
        /// Card award comes first.
        NeilCaptiveRescuePlanAgreed = 7000,
        /// After the battle, Chocolat thanks the party and offers to guide them to the control
        /// room.
        ChocolatRescuedAndGuiding = 8000,
        /// The ambush begins before Magnius reveals the guards surrounding the party.
        ControlRoomAmbushStarted = 9000,
        /// The projector shows Neil and the captives trapped. Chocolat's abduction follows.
        CaptiveTrapProjectionSeen = 9100,
        /// The party fights the guards after Magnius takes Chocolat. Reaching the battle at
        /// 9100 enables the Pass award.
        ChocolatAbductionGuardBattleAftermath = 10000,
        /// The confrontation begins before Magnius challenges the party to battle.
        MagniusConfrontationStarted = 11000,
        /// Magnius has lost the battle. The cutaway showing Chocolat's removal follows.
        MagniusBattleAftermath = 11100,
        /// The cutaway ends after the guards escort Chocolat away.
        ChocolatRemovalCutawayComplete = 11200,
        /// The escape route opens and the ten-minute countdown starts. This stage follows
        /// Rodyle's scene with Magnius.
        SelfDestructEscapeActive = 12000,
        /// Neil confirms that all captives have reached Palmacosta. The party warns him about
        /// the explosion.
        NeilCaptiveEvacuationConfirmed = 13000,
        /// After escaping, Neil hears the request for Dirk's help with Exsphere removal and
        /// promises to welcome the party in Palmacosta.
        RanchEscapeAftermathMarked = 14000,
        /// The crisis ends immediately after Neil's promise because the party already
        /// confronted Dorr.
        CrisisAftermathComplete = 15000,
    }
}

ids! {
    /// Second Asgard ranch infiltration using the Desian Orb.
    pub enum AsgardRanchStage: u32 {
        /// The party has yet to enter the ranch with the orb.
        BeforeOrbEntry = 0,
        /// Entry begins with or without the discussion of Pietro's mechanism and the Desian
        /// Orb.
        OrbEntryMarked = 1000,
        /// After the guard battle, the party studies the ranch map, guards and conveyors before
        /// choosing teams.
        RanchMapBriefingStarted = 2000,
        /// Both teams have been chosen and the optional refresher is over.
        TeamsAssigned = 3000,
        /// Choosing shutdown advances the quest before the announcement about the system that
        /// turns captives into monsters.
        MonsterProductionShutdownRequested = 3010,
        /// All six long-range fire targets are clear. The two guard switches are tracked
        /// separately.
        ConveyorTargetsCleared = 3020,
        /// Control switches to the support team before their arrival scene.
        SupportTeamArrivalPending = 3100,
        /// The support team agrees to get started before encountering the guards.
        SupportTeamActivated = 3110,
        /// Either support team guard encounter leads here.
        SupportTeamGuardBattleAftermath = 3200,
        /// After the battle, the support leader tells the captives to follow. Asking about
        /// Chocolat and Iselia depends on the Dorr route.
        CaptiveEvacuationStarted = 4000,
        /// The guard system blocks the transporter after evacuation begins.
        TransporterGuardSystemDenied = 4100,
        /// The party returns to the transporter after being denied access or switching back to
        /// the attack team.
        TransporterReturnPending = 4200,
        /// Lloyd notices the transporter move and calls out to Kvar before the confrontation.
        KvarTransporterActivated = 5000,
        /// The party chooses Asgard over ruined Luin so Colette can rest. The ranch is now
        /// blocked.
        AsgardRestDepartureAgreed = 6000,
        /// At the inn the party discusses Colette's lost sensations and resolve to regenerate
        /// the world. The Unicorn Horn may come up. Sophia's invitation clears.
        ColetteHumanityDiscussionComplete = 11000,
        /// The cleared conveyor scenery applies from 3020 through this value.
        ClearedConveyorSceneryUpperBound = 999999,
    }
}

ids! {
    /// The Palma Potion dispute and the search for the Book of Regeneration.
    pub enum BookOfRegenerationStage: u32 {
        /// From 0 through 9999, Koton discusses the passage fee and reacts to the party
        /// touching his collection.
        PrePursuitDialogueLowerBound = 0,
        /// Colette agrees to replace the imposters' potion in Palmacosta.
        PalmaPotionReplacementAgreed = 1000,
        /// Desians threaten Chocolat and Cacao over gel prices during the potion dispute.
        CacaoShopDesianThreatSeen = 2000,
        /// After delivery, information about Dorr and the pastor can lead directly to the
        /// pursuit plan.
        PalmaPotionDelivered = 3000,
        /// The party identifies the false Chosen and agrees to pursue them to Hakonesia Peak
        /// for the book.
        HakonesiaImposterPursuitAgreed = 10000,
        /// Koton repeats his demand for money and the Spiritua Statue from 10001 through 39999.
        /// At 10000 he gives a different response.
        StatueDemandReminderLowerBound = 10001,
        /// Koton says he bought the book from the Chosen and wants the House of Salvation's
        /// Spiritua Statue before he will show it.
        KotonStatueExchangeRequested = 20000,
        /// The displayed statue is a fake. The party plans to freeze Thoda's geyser to recover
        /// the real one, even if Genis still lacks Icicle.
        ThodaStatueRecoveryPlanAgreed = 30000,
        /// This phase starts after Genis mentions Icicle, before the timed retrieval, and lasts
        /// until the exchange with Koton.
        ThodaStatueRetrievalPhase = 40000,
        /// Before the Rheaird departure, Koton accepts the statue and lets Colette or Raine
        /// read the seal passages. He keeps the book.
        BookConsulted = 50000,
        /// The book and statue synopsis entries update from 10000 up to but excluding 50001,
        /// including the consultation at 50000.
        ConsultationSynopsisUpperBound = 50001,
    }
}

ids! {
    /// The search for Aska and the revival of the Linkite Tree.
    pub enum LinkiteTreeStage: u32 {
        /// At the Tower of Mana, the party recalls that Nova was absent when they met his
        /// family. A separate reminder tracks the search for Nova.
        BeforeCaravanProgress = 0,
        /// Nova's family offers hospitality before departure for the first seal. The tower
        /// discussion now identifies Nova as a zoologist.
        EarlyHospitalityReceived = 500,
        /// After Ossa, Nova describes the glowing bird and asks Lloyd to question his family.
        /// Each first interview adds to the total.
        FamilyInquiryStarted = 10000,
        /// Sarah says the bird must live somewhere inaccessible on foot. Her clue adds 1000.
        SarahClueCollected = 11000,
        /// May gives the party a Linkite Nut and describes its sound. Her interview adds 3000.
        MayNutReceived = 13000,
        /// Sarah and May have both answered, adding 4000 to the starting total.
        SarahClueAndMayNutCollected = 14000,
        /// Alduin recalls the wind on Ossa peak, the melody of the nuts and the vanished tree.
        /// His clue adds 6000.
        AlduinClueCollected = 16000,
        /// Sarah and Alduin have both answered. May's nut is still missing.
        SarahAndAlduinCluesCollected = 17000,
        /// Alduin and May have both answered. Sarah's clue is still missing.
        AlduinClueAndMayNutCollected = 19000,
        /// All three interviews bring the total to exactly 20000 and trigger the summary.
        FamilyCluesCollected = 20000,
        /// Without the Wing Pack, Raine summarizes the inaccessible tree, melody, wind and
        /// revival problem. Obtaining Rheairds alone leaves this stage unchanged.
        InitialAskaRequirementsRecorded = 22000,
        /// After finding the dead tree, Raine and Lloyd decide to check their information with
        /// Nova.
        DeadTreeReconfirmationRequested = 22500,
        /// The party discusses using the nut, an Exsphere, the Unicorn Horn and summon spirits.
        /// They may still lack the tree's location, the shard or Sylph's pact.
        RevivalPlanRecorded = 25000,
        /// After discussing Mithos's flute in Palmacosta, Lloyd proposes making a similar flute
        /// with Presea's help. The party may still lack revival supplies.
        FluteConstructionPlanAgreed = 30000,
        /// The party receives the Linkite Ocarina after reviving the tree. The world map now
        /// shows the restored tree. The Light pact is separate.
        LinkiteOcarinaReceived = 40000,
    }
}

ids! {
    /// Luin's rebuilding stages. Credited Gald accumulates separately. Leaving town applies one
    /// pending funding goal at a time.
    pub enum LuinRebuildingStage: u32 {
        /// The world map shows undamaged Luin below 1000.
        Undamaged = 0,
        /// Luin falls into ruin when Colette's angel progress reaches 201. The ruins remain
        /// through stage 3000.
        Ruined = 1000,
        /// After recovering in Hima, Pietro vows to rebuild Luin. The party can now find him in
        /// Luin.
        PietroRebuildingPledgeHeard = 1500,
        /// Pietro starts explaining the fund before asking for the first donation.
        ReconstructionFundActive = 1600,
        /// The fund has reached 5,000 Gald. The next goal is 17,000.
        FundingGoal5000Applied = 2000,
        /// The next goal is 38,500 Gald, which starts visible reconstruction.
        FundingGoal17000Applied = 3000,
        /// At 38,500 Gald, early reconstruction begins. The next goal is 53,500. Pietro
        /// describes gradual progress through stage 99999.
        EarlyReconstructionStarted = 10000,
        /// At 53,500 Gald, the town remains in early reconstruction. The next goal is 73,500.
        FundingGoal53500Applied = 11000,
        /// The fund has reached 73,500 Gald. The next goal is 98,500.
        FundingGoal73500Applied = 12000,
        /// The fund has reached 98,500 Gald. Work can begin throughout the city at 133,500.
        FundingGoal98500Applied = 13000,
        /// The world map switches from rebuilding to restored Luin at this threshold between
        /// funding stages.
        WorldModelRestoredBoundary = 40000,
        /// At 133,500 Gald, Pietro announces work in all districts. Further progress requires
        /// the debrief after returning through the Sylvarant Gate.
        AllDistrictsRebuilding = 100000,
        /// The 173,500 Gald goal requires the Sylvarant Gate debrief. Basic services resume.
        BasicFunctionsRestored = 200000,
        /// At 218,500 Gald, Pietro reports that city services are nearly back to normal.
        CityFunctionsNearlyRestored = 300000,
        /// At 268,500 Gald, Pietro announces that Luin has been rebuilt. He explains expansion
        /// separately.
        CityRebuilt = 400000,
        /// At 343,500 Gald, expansion is underway. The next goal is 443,500.
        ExpansionInProgress = 500000,
        /// At 443,500 Gald, the city is ready for statues. Totals of 448,500, 453,500 and
        /// 458,500 add Sheena, Lloyd and Raine respectively without advancing this stage.
        /// Pietro gives his final thanks once Raine's statue is in place.
        ExpandedCityStatuePhase = 600000,
        /// The expanded layouts apply from 500000 through 699999.
        ExpandedLayoutTransferUpperBound = 699999,
    }
}

ids! {
    /// Starting flags for groups of related story events.
    pub enum StoryFlagBase: u16 {
        /// Entering the world clears this group of temporary flags shared by unrelated scenes.
        WorldResetSceneBank150 = 150,
        /// Tracks the five shadows gathered in the Temple of Darkness.
        TempleOfDarknessGatheredShadows = 623,
        /// The mapping service unlocks all eleven Sylvarant map flags. Travel destinations are
        /// tracked separately.
        LongRangeSylvarantBank = 900,
        /// The mapping service unlocks the first ten Tethe'alla map flags, leaving the last two
        /// unchanged.
        LongRangeTetheallaBank = 911,
        /// Naming all thirty dogs earns Colette the Dog Lover title if she doesn't already have
        /// it.
        DogNamingBank = 1214,
        WorldResetSceneBank1700 = 1700,
        WorldResetSceneBank1800 = 1800,
    }
}

ids! {
    pub enum StoryStage: u32 {
        /// After the GRADE Shop, the story resets just before entering Iselia. This leaves other
        /// flags and globals unchanged.
        NewGameStart = 0,
        /// The completion notice appears before the save menu opens. Loading clear data leads to
        /// the GRADE Shop and new game setup.
        GameClearData = 1,
        /// The oracle's light interrupts Raine's Day of Prophecy lesson. She leaves to check the
        /// chapel and tells the pupils to stay in class.
        DayOfProphecyClassInterrupted = 1000,
        /// After the dying pastor warns of the temple attack, either reply sends Lloyd and Genis
        /// with Colette. They join the party and learn about skits before leaving class.
        ColetteFirstTempleEscortStarted = 2000,
        /// Frank says the Desians passed through Iselia on their way to the temple, where Phaidra
        /// is preparing the ritual. He agrees that Lloyd and Genis may go with Colette.
        FrankTempleAttackWarningHeard = 2500,
        /// The two outdoor combat tutorials cover Lloyd's Exsphere, magical and physical enemies,
        /// and target selection. The party receives the Training Manual later.
        IseliaFirstCombatTutorialsComplete = 3000,
        /// The party reaches Martel Temple amid the light and commotion, before confronting Botta.
        MartelTempleApproachComplete = 101000,
        /// After Botta retreats, Phaidra hires Kratos to guard Colette during the oracle trial.
        /// Either reply lets Lloyd and Genis accompany them.
        KratosHiredForOracleTrial = 103000,
        /// Kratos criticizes Lloyd's self-taught swordplay. The party learns the basic topics and
        /// receives the Training Manual before facing the golem.
        TrainingManualReceived = 104000,
        /// The first golem battle and the explanation of falling blocks introduce the puzzle. A
        /// golem need not be present at this stage.
        MartelTempleGolemPuzzleStarted = 105000,
        /// Both required blocks must be in place to advance from the start of the puzzle. They stay
        /// in place on later visits. The other three floor blocks are independent.
        MartelTempleRequiredFloorBlocksPlaced = 106000,
        /// Both sealed-door conversations introduce the Church's Sorcerer's Ring. The party
        /// receives the ring and sees the X Button instructions.
        SorcerersRingReceived = 107000,
        /// The two halves of the door slide apart and the barrier disappears. Lloyd wonders if that
        /// is all the ring does.
        MartelTempleFirstRingDoorOpened = 108000,
        /// Remiel names Colette the seventh Chosen, grants her the Cruxis Crystal, reveals the
        /// Tower of Salvation and directs her south to the Fire Seal.
        ColetteOracleReceived = 109000,
        /// As Colette leaves the altar with Kratos, she invites Lloyd and Genis to her house. The
        /// boys discuss her claim that her father is an angel.
        ColetteTempleDepartureComplete = 110000,
        /// Raine scolds the boys for leaving class and sends them home. She has permission to stay
        /// and study the temple.
        RaineTempleReprimandComplete = 111000,
        /// As they leave, Lloyd asks about Raine's laugh. Genis says he is better off not knowing.
        RaineTempleLaughHeard = 112000,
        /// At Colette's house, the mayor approves Kratos and Raine as her escorts. Phaidra gives
        /// the party the Collector's Book and the boys must stay home.
        IseliaJourneyEscortCouncilComplete = 201000,
        /// Genis gives Colette birthday cookies and Lloyd promises to finish her necklace by
        /// tomorrow. Genis asks Lloyd to visit a friend on their way home.
        ColetteBirthdayNecklacePromised = 202000,
        /// Lloyd retrieves Noishe. The gatekeeper relays the mayor's warning to avoid the human
        /// ranch, and the boys deny going there.
        IseliaRanchWarningHeard = 202500,
        /// Noishe flees the monsters in Iselia Forest. This also marks the forest as visited.
        NoisheFledIseliaForest = 301000,
        /// Genis wants to tell his friend at the ranch about the oracle. Lloyd agrees to go despite
        /// the treaty.
        GenisRanchVisitAgreed = 301500,
        /// The boys arrive at Iselia Human Ranch for the first time, before they meet Marble.
        FirstIseliaRanchArrivalComplete = 302000,
        /// After the discussion about Marble's Key Crest, guards take her away for punishment.
        /// Lloyd suggests finding higher ground.
        MarbleTakenAwayByDesians = 303000,
        /// Lloyd spots a way up and the Action Button instructions appear. The rescue begins at
        /// this stage, with Genis attacking from above and Lloyd acting as a decoy.
        IseliaRanchClimbTutorialShown = 304000,
        /// Lloyd's battle with the guards has ended. The escape sequence still has to finish.
        MarbleRescueGuardBattleComplete = 305000,
        /// The boys escape from the ranch. Returning to Iselia Forest starts the scene where Genis
        /// apologizes.
        MarbleRescueForestAftermathPending = 306000,
        /// Lloyd reassures Genis about being seen at the ranch, asks him to do his homework and
        /// sends him back to the village.
        GenisSentHomeAfterMarbleRescue = 307000,
        /// The Desians order a review of the gate surveillance to find out how a human could make
        /// that jump.
        LloydGateSurveillanceInvestigationOrdered = 307500,
        /// Back in the forest after the surveillance scene, Lloyd receives Genis's equipment.
        GenisEquipmentReturnedAfterRanchVisit = 308000,
        /// Lloyd greets his mother at her grave outside Dirk's house. Control returns before the
        /// argument with Dirk.
        AnnaGraveGreetingComplete = 501000,
        /// Lloyd asks Dirk for a Key Crest for Marble and admits visiting the ranch. Dirk explains
        /// that Lloyd's Exsphere belonged to his murdered mother.
        DirkExsphereKeepsakeExplanationHeard = 502000,
        /// Colette invites Lloyd onto the terrace. Accepting starts the conversation immediately.
        /// Asking for a moment leaves her waiting on the bench.
        ColetteBirthdayTerraceTalkPending = 503000,
        /// On the terrace, Colette talks about her birthday, her angel father and her plans to
        /// leave at noon. Lloyd decides to finish her present.
        ColetteBirthdayTerraceTalkComplete = 504000,
        /// Lloyd finishes the necklace in the morning and decides to speak to Dirk.
        ColetteBirthdayNecklaceFinished = 505000,
        /// Dirk gives Lloyd the Key Crest, two Apple Gels, a Life Bottle, 500 Gald and the
        /// Sylvarant Map. Genis reports that Colette has already left and they head to the village.
        DirkKeyCrestAndTravelSuppliesReceived = 506000,
        /// At Iselia's gate, Lloyd learns that Phaidra wants to see him.
        PhaidraDepartureSummonsHeard = 801000,
        /// Frank delivers Colette's letter explaining her early departure. A rumble interrupts him
        /// as he begins to explain the Chosen's journey.
        ColetteFarewellLetterRead = 802000,
        /// Lloyd and Genis watch in shock as the camera pans over the Desian raid, just before
        /// Forcystus appears.
        IseliaDesianRaidPanComplete = 803000,
        /// Forcystus and his escort advance through the burning village. The camera returns to the
        /// boys before exploration resumes.
        ForcystusIseliaEntranceComplete = 804000,
        /// The player can explore burning Iselia. Approaching Forcystus leads to the confrontation
        /// with Marble.
        BurningIseliaExplorationActive = 901000,
        /// After the confrontation, the mayor banishes Lloyd and Genis. Phaidra asks them to
        /// protect Colette and Genis accepts Marble's Exsphere before they depart.
        IseliaBanishmentDeclared = 902000,
        IseliaExile = 903000,
        FirstCampComplete = 1000000,
        TrietWantedPostersSeen = 1001000,
        /// Examining Lloyd's wanted poster adds 500 to the story stage and marks the poster as
        /// examined. Discussing the crater only sets its own flag. Both conversations use the stage
        /// at the start of the interaction, with this value as the inclusive upper bound for
        /// dialogue and the exact stage for the ellipsis response.
        TrietWantedPosterExamined = 1001500,
        /// At this exact stage the guards recognize Lloyd and the fight leading to his capture
        /// begins. Triet's exit reminders stop here.
        TrietWantedCaptureTrigger = 1002000,
        /// After the fight, Lloyd makes a complacent remark and is seized. Genis begs the guards to
        /// spare him.
        LloydCapturedInTriet = 1003000,
        /// Genis tricks the guards into releasing him and meets Noishe. Lloyd remains in his cell.
        /// Recapture also returns Lloyd to this stage and closes the cell.
        SylvarantBaseLloydImprisoned = 1101000,
        /// Lloyd wakes in the cell, hears the execution threat and finds his equipment missing. He
        /// decides to hit the guard with the Sorcerer's Ring.
        SylvarantBaseCellEscapePlanReady = 1102000,
        /// The injured guard flees before the cell door opens. The door counts as open only after
        /// its 100-tick animation finishes.
        SylvarantBaseCellGuardDrivenOff = 1103000,
        /// Lloyd recovers his gear before fighting the prison guards.
        SylvarantBaseLloydEquipmentRecovered = 1104000,
        /// A guard raises the alarm and Lloyd finishes the first battle of the escape.
        SylvarantBaseFirstEscapeBattleComplete = 1105000,
        /// While hiding, Lloyd watches the guards use electricity and the floor panels to open the
        /// door. He has yet to use the passage himself.
        SylvarantBaseOrbMechanismDemonstrated = 1105100,
        /// Crossing the enabled passage in either direction, including back toward the cells,
        /// clears the temporary passage flag.
        SylvarantBaseFirstOrbPassageTraversed = 1105200,
        /// Lloyd enters the rotating-door room just before remarking that these doors are locked
        /// too.
        SylvarantBaseRotatingDoorRoomEntered = 1105300,
        /// The first rotation finishes just before Lloyd comments on the spinning center and the
        /// lit button.
        SylvarantBaseFirstDoorRotationComplete = 1105400,
        /// On a later rotation, Lloyd suggests that the angle marked on the floor determines how
        /// far the center turns. This hint cannot begin during the first rotation.
        SylvarantBaseRotationAngleHintStarted = 1105500,
        /// The blocker disappears and the southern exits open at this stage or later.
        SylvarantBase0274SouthExitThreshold = 1106000,
        /// A guard spots Lloyd just before the confrontation with Yuan and Botta.
        SylvarantBaseGuardsSpotLloyd = 1107000,
        /// Lloyd meets Yuan and reunites with the Chosen's group. After the battle, Botta flees and
        /// Raine opens an escape route.
        SylvarantBaseBottaBattleComplete = 1108000,
        /// Outside the base, the party reunites with Noishe, notices the Exsphere on the recovered
        /// weapon and agrees to discuss it in Triet.
        ReturningToTrietAfterBaseEscape = 1109000,
        /// Leaving Triet at this exact stage restores player control. This is also the upper bound
        /// for the second skit.
        TrietExitInputReleaseMarker = 1201000,
        /// Genis asks to rest and Lloyd suggests talking at the inn.
        TrietPostEscapeInnRestRequested = 1202000,
        /// Raine finds a worn Key Crest among her research materials. Lloyd agrees to repair it
        /// before starting work.
        RaineKeyCrestRepairAgreed = 1203000,
        /// Lloyd delivers the repaired Key Crest and Raine accepts the Exsphere.
        RaineKeyCrestDelivered = 1204000,
        /// As Lloyd and Raine say good night at the door, Raine expresses her delight at receiving
        /// the Exsphere.
        RaineTrietNightFarewellComplete = 1205000,
        /// Lloyd can follow Kratos outside or leave him alone. Both choices reach this stage, but
        /// only the latter immediately marks Kratos's departure as seen.
        TrietKratosNightDepartureChoiceResolved = 1206000,
        /// Morning arrives whether Lloyd heard Kratos's sword advice or went to sleep.
        TrietFirstInnMorning = 1207000,
        /// The party receives the Monster List and agrees to visit the Fire Seal southwest of
        /// Triet. One version of the departure also shows Raine joining and records that she
        /// received the Exsphere.
        TrietFirstSealDepartureReady = 1208000,
        GuardTechniqueTutorialComplete = 1301000,
        /// Raine identifies the oracle stone and Colette retracts the entrance slab. The party is
        /// ready to enter after the Archaeological Mania title award.
        TrietRuinsEntranceOpened = 1302000,
        /// Each of the three torch approaches can start the conversation. This stage prevents it
        /// from repeating while Raine suggests lighting a torch.
        TrietRuinsTorchIntroductionStarted = 1302100,
        /// This stage can mark an interaction with one of five fire switches before the game
        /// checks whether that switch is active. The number of lit torches remains independent.
        TrietRuinsFireSwitchUseMarked = 1302200,
        /// The party defeats the Fire Seal guardian. Remiel grants Colette her first angel power
        /// and directs her east to the next seal. The Efreet pact comes later.
        FireSealReleased = 1303000,
        /// Colette falls ill after receiving her wings. Kratos recommends rest and Lloyd suggests
        /// camping.
        FirstAngelNightCampPending = 1304000,
        /// Colette takes a walk, Lloyd and Genis talk, and Colette coughs in private. The party
        /// regroups and heals before returning to the world map. Later camp nights add 100 to
        /// Colette's separate angel progress.
        FirstAngelNightCampDepartureReady = 1305000,
        /// The assassin challenges the Chosen at Ossa and falls through a hidden maintenance
        /// passage. The party discusses helping her. Their first encounter ends without a fight.
        OssaAssassinFirstEncounterComplete = 1402000,
        /// The assassin catches up and threatens to return after the battle. The party resumes its
        /// search for a ship before the Unison Attack tutorial.
        OssaAssassinBattleComplete = 1402500,
        UnisonAttackTutorialComplete = 1403000,
        /// After the Unison Attack tutorial, the party arrives in Izoold seeking a ship.
        IzooldFirstArrivalMarked = 1501000,
        /// A traveler explains that passenger ships have stopped running. Aifread gave the traveler
        /// a ride and has since returned to his hometown.
        AifreadDepartureRumorHeard = 1502000,
        /// Genis and Lloyd tell Lyla that Aifread went home. She sees her chance to reach him.
        LylaToldAifreadReturnedHome = 1503000,
        /// Accepting Lyla's request gives the party her letter. If they decline, Raine and Kratos
        /// pressure Max into taking them anyway. Either way, Max agrees to provide passage.
        MaxSeaPassageSecured = 1504000,
        /// Max agrees to set sail. Genis is excited about the small boat as the party sets out for
        /// Palmacosta.
        IzooldSeaVoyageStarted = 1505000,
        /// Max drops off the party in Palmacosta and plans to seek a warship escort. Lloyd thanks
        /// him and the party sets out to find the next seal. A scene at Dirk's house shares this
        /// value.
        PalmacostaFirstArrivalComplete = 1601000,
        /// Colette bumps into the potion carriers and agrees to replace the potion. The Book of
        /// Regeneration quest advances to 1000. A separate Key Crest repair scene at Dirk's house
        /// shares this story stage.
        PalmaPotionReplacementAgreed = 1602000,
        /// The party hands over the Palma Potion. The carriers plan to sell Dorr's treasure to a
        /// collector in Hakonesia. The Book of Regeneration quest then advances to 3000.
        PalmaPotionDelivered = 1604000,
        /// A traveler warns that Magnius and the Desians are heading to Palmacosta and recommends
        /// waiting at Hakonesia Peak.
        MagniusPalmacostaApproachWarningHeard = 1701000,
        /// The party intervenes in Cacao's execution. Magnius leaves his soldiers behind to fight
        /// and the party defeats them.
        PalmacostaCacaoRescueBattleComplete = 1802000,
        /// Cacao and Chocolat thank the party and discuss their family, Chocolat's work as a
        /// pilgrimage guide and her faith in Martel. Both versions of the conversation end here.
        CacaoFamilyPostRescueThanksComplete = 1803000,
        /// Neil recognizes the real Chosen and invites the party to meet Dorr. Colette accepts and
        /// Neil offers to wait outside the government building.
        NeilDorrAudienceInvitationAccepted = 1804000,
        /// Neil asks the party to follow him into the government building for the audience with
        /// Dorr.
        NeilGovernmentBuildingEscortStarted = 1805000,
        /// Dorr explains the loss of the Book of Regeneration. If the party has already heard this
        /// explanation, the story can skip here directly after Cacao and Chocolat give thanks.
        DorrRegenerationBookDiscussionHandled = 1806000,
        /// From the interrupted Day of Prophecy lesson through this stage, Lloyd warns the party to
        /// keep away from the ranch. Once the party accepts the rescue request, the entrance scene
        /// plays instead.
        PalmacostaRanchApproachWarningUpperBound = 1901000,
        /// At Hakonesia Peak or the House of Salvation, the party receives Dorr's request to rescue
        /// Chocolat during the militia attack. Both replies lead to an agreement to help.
        ChocolatRanchRescueRequestAccepted = 1902000,
        /// The camera pans over the Desian patrols in the courtyard before returning to the ranch
        /// entrance.
        PalmacostaRanchEntrancePanComplete = 2001000,
        /// Neil reveals Dorr's trap. The party chooses to attack immediately or return to question
        /// Dorr. Separate quest stages track the chosen route.
        PalmacostaRanchTrapResponseChosen = 2002000,
        /// Both routes reach this stage after Neil's farewell in town or his return from the ranch.
        /// Chocolat is still missing and the party promises to find her.
        PalmacostaCrisisAftermath = 2100000,
        /// The guards accept the road pass and open the northern route. The party can reach this
        /// stage before resolving the crisis in Palmacosta.
        HakonesiaNorthernRouteActive = 2101000,
        /// With the last seal ahead, Raine asks the party to split up for the night and Kratos
        /// announces a morning departure. The individual conversations follow.
        HimaPreTowerNightStarted = 2201000,
        /// Choosing to stay with Colette grants an affinity bonus before their private conversation
        /// begins.
        HimaColettePrivateTalkChosen = 2202000,
        /// On the hilltop, Lloyd and Colette discuss her transformation into an angel, his
        /// unfinished gift and whether she regrets her choice.
        HimaColettePreTowerTalkComplete = 2203000,
        /// Inns in Asgard, Luin, Palmacosta and Triet can start angel nights from
        /// TrietFirstSealDepartureReady up to but excluding this stage. Colette must also be below
        /// FourthSealNightComplete.
        AngelNightInnUpperBound = 2204000,
        /// Lloyd interrupts the attack on Kratos. After the assassin flees, Kratos warns Lloyd to
        /// stay alive. The party finds the Assassin's Ring and regroups before boarding the
        /// dragons.
        HimaMorningAssassinEncounterComplete = 2205000,
        /// Kratos rides with Colette. Lloyd chooses Genis, Raine or Sheena as his passenger.
        /// Separate flags record that choice before takeoff.
        HimaDragonPassengersChosen = 2206000,
        /// WhyIsColette and KratosAndNoishe remain eligible through this stage, subject to their
        /// angel progress, party, Hima and affinity requirements.
        PreTowerCompanionSkitsUpperBound = 2301000,
        /// Lloyd arrives with his chosen companion. Raine explains that Colette and the others have
        /// already entered the Tower of Salvation.
        FirstTowerDragonArrivalComplete = 2302000,
        /// Isabelle's steamship introduction in Palmacosta requires an earlier stage. It also
        /// depends on her flag, Colette's angel progress and both Asgard ranch routes.
        IsabelleSteamshipIntroductionUpperBound = 2303000,
        /// After the first Tower visit, Kratos's equipment is removed. Colette's angel progress
        /// then advances to SoulLost before Lloyd wakes at the Renegade base.
        FirstTowerEscapeBaseReturnPending = 2306000,
        /// Lloyd wakes and hears about the Renegades, Kratos and Cruxis. An attendant invites him
        /// to meet the leader.
        RenegadeBaseAwakeningBriefingComplete = 2401000,
        /// Yuan explains the Renegades' aims and tries to seize Lloyd, but his Hima wound stops
        /// him. Sheena helps the party escape. Colette rejoins and the block position is saved.
        RenegadeLeaderConfrontationEscapeComplete = 2402000,
        /// The party regroups just before healing and resuming exploration. The second escape
        /// continues with the block and Sorcerer's Ring puzzles.
        RenegadeBaseSecondEscapeStarted = 2403000,
        /// The block reaches (525, 450) and drops to Z -145. The switch moves and the camera
        /// returns to the party.
        SylvarantBase0279Block303Lowered = 2403100,
        /// At (75, 1650), the second block drops to Z -445 and the scenery moves. The ring door
        /// opens separately.
        SylvarantBase0280Block303Lowered = 2403200,
        /// The Sylvarant Electric Orb releases the door after the lead character reacts, before the
        /// passage opens. The nearby timed charges work independently.
        SylvarantBase0280RingDoorReleaseMarked = 2403300,
        /// To save Colette, the party decides to seek Exsphere and Cruxis Crystal research in
        /// Tethe'alla. Sheena explains how Rheairds can cross the dimensional distortion.
        TetheAllaRheairdPlanAgreed = 2404000,
        /// The party finds the Rheairds and Lloyd announces their departure for Tethe'alla. The
        /// craft become available and the music changes afterward.
        RheairdsFirstDepartureStarted = 2405000,
        /// The Tower blocks departure below this threshold. The ranch route in Luin includes the
        /// threshold itself.
        TetheAllaPhaseBoundary = 10000000,
        /// After the emergency landing on Fooji, the party discusses Volt as fuel and the two
        /// worlds' shared history. They leave the empty Rheairds behind before losing access to
        /// them.
        FoojiRheairdLandingDiscussionComplete = 10001000,
        /// Sheena gives the party a letter asking the King to help Colette before leaving to report
        /// to Mizuho's chief.
        SheenasLetterReceivedInMeltokio = 10101000,
        /// Genis spots a dog. Colette reacts violently and Lloyd recalls how much she loved dogs.
        /// Zelos watches before his introduction.
        MeltokioColetteDogEncounterComplete = 10101500,
        /// Colette startles Zelos with her strength and Raine notices his Exsphere. His identity as
        /// Tethe'alla's Chosen comes out later.
        MeltokioFirstZelosEncounterComplete = 10102000,
        /// The castle guards refuse an audience because the King is ill. Hearing of the prayer
        /// ritual, the party decides to ask at the church.
        MeltokioRoyalAudienceDenied = 10103000,
        /// A priest directs Presea's sacred wood to the royal chambers. Lloyd proposes posing as a
        /// porter to get inside.
        SacredWoodCastleEntryPlanChosen = 10104000,
        /// Presea agrees to let the party carry the wood. Lloyd struggles with its weight and the
        /// party follows her to the gate.
        PreseaSacredWoodDeliveryAgreed = 10105000,
        /// Presea confirms Raine's story and the guards let the party through. Presea joins inside
        /// the castle.
        MeltokioCastleEntryAuthorized = 10106000,
        /// Presea joins the party inside the castle with her initial equipment and EX Gems. Her
        /// awakening comes much later.
        PreseaJoinedInMeltokioCastle = 10200000,
        /// Raine claims the Pope requested help with prayer preparations. The guard leaves to check
        /// before the party reaches the King.
        RoyalChamberGuardConsultsPope = 10201000,
        /// Zelos reveals himself as Tethe'alla's Chosen. Lloyd hands Sheena's letter to the King,
        /// who sends the party to the Crimson Chamber. The letter stays in inventory.
        SheenasLetterDeliveredToTetheAllaKing = 10202000,
        /// After the Pope's failed attack, either of Lloyd's replies secures permission to travel
        /// under Zelos's supervision. The party will meet him at the cathedral.
        TetheAllaTravelUnderZelosApproved = 10203000,
        /// Zelos explains the Academy's permission. The party agrees to travel to Sybak via the
        /// Grand Tethe'alla Bridge and drop Presea off along the way. Zelos joins afterward.
        ZelosSybakJourneyAgreed = 10204000,
        /// Zelos describes the bridge's 3,000 Exspheres and the party explains their human origin.
        GrandBridgeExsphereDiscussionComplete = 10301000,
        /// Presea asks to hurry home to Ozette. Genis apologizes and Zelos and Lloyd promise to
        /// finish quickly.
        SybakPreseaHomeRequestHeard = 10401000,
        /// An Academy attendant recognizes Zelos and invites the party inside before Colette's
        /// diagnosis.
        SybakAcademyReceptionComplete = 10402000,
        /// The Academy explains Colette's parasitic Cruxis Crystal and proposes a Key Crest. Only
        /// one version of the scene awards Ill-Fated Girl.
        ColetteCruxisCrystalDiagnosisExplained = 10403000,
        /// Zelos reveals his identity and persuades the junk collector to waive the 10,000 Gald
        /// price. The exchange leaves inventory and funds unchanged.
        SybakJunkKeyCrestSecured = 10404000,
        /// Lloyd thanks Zelos and proposes borrowing an Academy lab to repair the Key Crest.
        SybakKeyCrestLabPlanAgreed = 10405000,
        /// The Academy attendant authorizes the party to use the previous room. One version
        /// proceeds directly to the necklace and arrest scene.
        SybakKeyCrestLabAuthorized = 10406000,
        /// Lloyd asks the others to wait at the entrance. The repair begins during the fade, before
        /// he announces completion.
        SybakKeyCrestRepairStarted = 10406500,
        /// The necklace fails to restore Colette immediately. The Papal Knights declare the party
        /// traitors and order Raine and Genis detained as half-elves.
        SybakPapalArrestOrdered = 10407000,
        /// Sheena returns and the party learns of Presea's experiment. Kate offers a secret escape
        /// route in exchange for a promise to return with the rescued half-elves.
        KateSybakEscapePassageOffered = 10408000,
        /// Sheena rejoins after the escape. The party heads to the bridge to rescue Raine and
        /// Genis. Only one version grants the Tethe'alla Map.
        SybakRescuePursuitReady = 10409000,
        /// After the drawbridge jump, Undine's rescue and the battle, the party welcomes Genis and
        /// Raine back and discusses recovering the Rheairds.
        GrandBridgeHalfElfRescueComplete = 10502000,
        /// Colette refuses to give up Lloyd's Key Crest, speaks again and frees the party. Pronyma
        /// threatens them just before the battle.
        ColetteRestoredPronymaBattlePending = 10601000,
        /// After the battle and the departure of Kratos and Yuan, Colette confirms her senses have
        /// returned. Lloyd welcomes her back and the party decides to seek help in Meltokio.
        FoojiColetteRecoveryAftermathComplete = 10602000,
        /// Through this stage, Lloyd says there is nothing to do at the sewer entrance.
        MeltokioSewerEntranceReminderUpperBound = 10700000,
        /// A guard refuses passage to the wanted party. Zelos offers to show them a secret
        /// entrance.
        MeltokioSecretEntrancePlanOffered = 10701000,
        /// Zelos explains the sewer entrance. Presea senses enemies and the party decides to
        /// proceed carefully.
        MeltokioSewerInfiltrationStarted = 10801000,
        /// The first switch between Fire and Shrink after entering the sewer enables the tutorial.
        /// Either mode can be active afterward.
        Sewer0466FirstRingChangeHandled = 10801008,
        /// The tutorial begins before Lloyd demonstrates how a shrunken character can walk on
        /// spider webs.
        Sewer0466SpiderWebTutorialStarted = 10801024,
        /// The party begins discussing the locked door. Presea suspects the city lockdown and Lloyd
        /// suggests looking for a way to open it.
        Sewer0466LockedDoorDiscussionStarted = 10801040,
        /// The trash compactor explanation begins. Each block placement adds to this stage value.
        Sewer0466TrashCompactorExplanationStarted = 10801120,
        /// Before the lever moves, the three blocks add 1, 2 and 4 to 10801120. Later lever stages
        /// also satisfy this threshold, even if a block is missing.
        Sewer0466AllBlocksSumThreshold = 10801127,
        /// At or above this threshold, the first gate and two blocks return, the lower exit opens
        /// and the lever disappears. The lever adds 74, so 10801126 reaches the threshold exactly
        /// and 10801127 exceeds it by one.
        Sewer0466FirstLeverThreshold = 10801200,
        /// A normal-sized character can open the upper passage. The exit at Z 775 becomes available
        /// once the mechanism stops moving.
        Sewer0466UpperPassageOpened = 10801280,
        /// The falling block settles at (1145, 1900, -540) and stays fixed on return visits.
        Sewer0467Block3003Placed = 10801300,
        /// A normal-sized character can remove the barrier. The mechanism turns and the party waits
        /// 60 ticks before advancing.
        Sewer0467Barrier3105Removed = 10801400,
        /// Entering above Z 700 just after removing the barrier prompts Lloyd to point out a new
        /// spider web.
        Sewer0467FirstSpiderWebHintStarted = 10801401,
        /// The block falls below Z 0 and settles at (245, 2950, -20) before its later relocation.
        Sewer0467Block3004FirstPlacementComplete = 10801500,
        /// Relocation begins before the block descends to (-355, 2950, -40) and the barrier moves.
        Sewer0467Block3004RelocationStarted = 10801600,
        /// Entering above Z 700 during the relocation phase prompts Lloyd to point out another
        /// spider web.
        Sewer0467SecondSpiderWebHintStarted = 10801601,
        /// Once the block reaches Z 370 or lower, it settles at (-505, 4150, 350). The alternate
        /// landing has a separate stage.
        Sewer0467Block3005PlacementAComplete = 10801700,
        /// The alternate landing is at (-655, 4300, 350). Returning after either landing restores a
        /// movable block at (-505, 4150, 350).
        Sewer0467Block3005PlacementBComplete = 10801701,
        /// The block falls past Z -520 and settles at (245, 3700, -540), enabling the exit
        /// mechanism.
        Sewer0467Block3006Placed = 10801800,
        /// A normal-sized character can operate the mechanism. The passage opens once the camera
        /// sequence ends.
        Sewer0467ExitPassageOpened = 10801900,
        /// The sewer restores the post-exit scenery and blocks from one stage after the passage
        /// opens through EndingClearDataPending, inclusive.
        Sewer0467PostExitSetupLowerBound = 10801901,
        /// Entering through this stage enables the ambush when the party reaches the target area.
        Sewer0468AmbushWatcherUpperBound = 10802000,
        /// The ambush starts before the party returns to normal size, fights the prisoners and
        /// encounters Regal in the hostage scene.
        MeltokioSewerAmbushStarted = 10803000,
        /// After reaching Meltokio, Sheena explains Corrine's connection to the Elemental Research
        /// Laboratory. Lloyd agrees to meet her contacts there.
        MeltokioElementalLaboratoryVisitPlanned = 10803100,
        /// Sheena introduces Kuchinawa and asks the laboratory staff for help crossing the bridge.
        KuchinawaMetAtElementalLaboratory = 10901000,
        /// The laboratory agrees to prepare an Undine-powered Elemental Cargo in a day. The party
        /// decides to rest at Zelos's mansion.
        ModifiedElementalCargoCommissioned = 10902000,
        /// Sebastian welcomes Zelos and Sir Bud and agrees to keep their return secret. The party's
        /// formation is saved for the evening.
        ZelosMansionFirstEveningStarted = 10903000,
        /// Lloyd proposes returning to the laboratory and notices Colette's stiff shoulder. The
        /// party regroups before leaving.
        ZelosMansionFirstMorningComplete = 10904000,
        /// The staff say Kuchinawa took the Elemental Cargo to the bridge beach. Corrine says
        /// goodbye and the party receives the Wing Pack.
        WingPackReceivedAtElementalLaboratory = 10905000,
        /// Either Sheena's directions to the right staircase or Lloyd unlocking the door can start
        /// the approach to the Elemental Cargo.
        GrandBridgeEcPickupApproachActive = 11001000,
        /// Kuchinawa delivers the Elemental Cargo and gives Sheena his charm. Lloyd tries the Wing
        /// Pack and the party learns the controls before the craft becomes available.
        GrandBridgeElementalCargoDepartureStarted = 11002000,
        /// Kratos overpowers Lloyd and warns Colette to remove her Key Crest. She refuses and the
        /// party decides to visit Kate again.
        SybakKratosKeyCrestWarningHeard = 11101000,
        /// The party returns with the rescued half-elves. Kate explains Presea's experimental Key
        /// Crest and directs them to Altessa beyond Gaoracchia.
        KateAltessaReferralReceived = 11102000,
        /// Lloyd and Colette remark on the dark forest and Zelos comments on Colette's
        /// cheerfulness.
        GaoracchiaFirstArrivalDiscussionComplete = 11201000,
        /// After fighting the Papal Knights, the party hurries toward Altessa before reinforcements
        /// can arrive.
        GaoracchiaPapalKnightsBattleComplete = 11203000,
        /// After the fight with Regal, Corrine warns of approaching soldiers. Sheena chooses Mizuho
        /// as a refuge and Colette carries Regal there as a captive.
        GaoracchiaMizuhoRetreatAgreed = 11205000,
        /// Orochi sends Sheena to the Vice-Chief and asks the party to wait at the Chief's house.
        /// Regal wakes before the audience.
        MizuhoFirstArrivalReceptionComplete = 11301000,
        /// Lloyd and Tiga agree to seek prosperity for both worlds. Tiga offers Mizuho's
        /// intelligence network and appoints Sheena as its representative. Lloyd receives Gentle
        /// Idealist afterward.
        MizuhoAllianceAgreed = 11303000,
        /// Regal identifies himself and promises loyalty. He joins with his equipment and any
        /// applicable EX Gems.
        RegalJoinedInMizuho = 11304000,
        /// Orochi reports that the pursuers have left. Raine agrees to visit Ozette at Presea's
        /// request before going to Altessa.
        MizuhoOzetteDepartureAgreed = 11305000,
        /// Genis urges Lloyd to follow Presea. In one version she has already left the party.
        OzetteFollowPreseaStarted = 11501000,
        /// Presea introduces the party as porters and returns to work despite Genis's request.
        /// After the wood broker leaves, Regal suggests talking to her.
        OzettePreseaWoodDeliveryEncounterComplete = 11502000,
        /// Raine attributes Presea's unawareness of the person in her bed to her Exsphere. The
        /// party decides to leave her home while consulting Altessa.
        PreseaHomeWaitAgreed = 11503000,
        /// Lloyd checks on Colette after she stumbles in Ozette. She insists she is unharmed.
        OzetteColetteStumbleDiscussionComplete = 11504000,
        /// The party reaches Altessa's house after Colette stumbles. The meeting with Altessa and
        /// Tabatha takes place inside.
        AltessaFirstVisitStarted = 11701000,
        /// Altessa refuses to help Presea. Tabatha recommends finding inhibitor ore and promises to
        /// persuade him.
        TabathaInhibitorOreAdviceReceived = 11702000,
        /// Regal offers to guide the party to a southern Exsphere mine where inhibitor ore lies
        /// near the surface.
        InhibitorOreMineJourneyAgreed = 11704000,
        /// On the first visit to Toize, the party destroys the malfunctioning guard system and
        /// discusses searching for inhibitor ore.
        ToizeMineFirstGuardBattleComplete = 11801000,
        /// A bomb blast within 400 horizontal units breaks the barrier. The cart switch operates
        /// independently.
        ToizeMine0412BombBarrierRemoved = 11803000,
        /// Regal suggests searching wooden boxes for inhibitor ore. Lloyd and Zelos decide to blow
        /// them up.
        ToizeInhibitorOreSearchStarted = 11804000,
        /// The party receives one Inhibitor Ore before confronting Vharley on the way back.
        ToizeInhibitorOreReceived = 11805000,
        /// Regal confronts Vharley over the Pope's broken promise. Vharley escapes and Lloyd and
        /// Colette support Regal after he admits his murder conviction.
        ToizeVharleyRegalConfrontationComplete = 11806000,
        /// The Papal Knights demand Colette alive. The battle ends before her fever and abduction.
        OzettePapalKnightsBattleComplete = 11901000,
        /// Colette falls ill and Rodyle takes her despite Presea's intervention. Colette leaves the
        /// party before side events are suspended.
        RodyleColetteAbductionAftermath = 11902000,
        /// Presea asks where her father is. Her awakening began before Lloyd helped her.
        PreseaAwakened = 11903000,
        /// After the burial, Presea explains Vharley's experiment. Either reply welcomes her and
        /// Regal on the rescue mission. Kratos points them toward the Rheairds and they choose
        /// Mizuho.
        PreseaPostAwakeningRescueJourneyAgreed = 11904000,
        /// Tiga requires a pact with Volt before revealing the Rheairds' location. He recounts the
        /// Chief's coma after Sheena's earlier failure, and she refuses the trial.
        MizuhoVoltTrialAssigned = 12001000,
        /// Corrine and Lloyd reassure Sheena. She agrees to try again after Lloyd promises to stop
        /// Volt if necessary.
        SheenaVoltRetryAgreed = 12002000,
        /// Tiga sends the party north to the Temple of Lightning, where Orochi will bring the
        /// Rheairds' location.
        MizuhoLightningTempleDepartureBriefed = 12003000,
        /// Lloyd notices the missing oracle stone. Raine explains that temples in a flourishing
        /// world no longer function as seals.
        LightningTempleFirstArrivalDiscussionComplete = 12101000,
        /// After Corrine's sacrifice and Sheena's vow, the party learns that opposing pacts sever
        /// the mana link. The Volt pact, Corrine's Bell, Sardonyx, lightning techniques and
        /// Sheena's Summoner title precede this stage.
        VoltPactAftermathComplete = 12104000,
        /// Orochi locates the guardian signal beneath an icy fjord southeast of the temple. The
        /// party agrees to retrieve the Rheairds and rescue Colette.
        RheairdUnderseaBaseLocationReceived = 12105000,
        /// Orochi identifies a Mizuho infiltrator and the guard admits the party to the base.
        TetheAllaBaseInfiltrationAuthorized = 12201000,
        /// Zelos returns claiming to have checked for traps. Orochi invites the party to hear the
        /// infiltration plan.
        TetheAllaBaseZelosReconnaissanceReturnComplete = 12202000,
        /// Orochi explains the hangar's three pass codes and the base energy charge required for
        /// interworld flight.
        TetheAllaBasePassCodeSearchBriefed = 12203000,
        /// The first Tethe'alla Electric Orb target activates from X greater than -1325 and Z at
        /// least 150. The animation begins before the 30-tick wait.
        TetheAllaBase0254OrbTarget43Activated = 12203100,
        /// The second Electric Orb target begins its animation. A separate flag tracks the third
        /// target.
        TetheAllaBase0254OrbTarget44Activated = 12203200,
        RheairdsRecovered = 12204000,
        /// After the battle, Presea interrupts the magic-circle trap. Colette agrees to live as the
        /// platform collapses. She rejoins after landing.
        FlyingDragonColetteRescueEscapeStarted = 12301000,
        /// The blocked Flying Dragon marker appears from RheairdsRecovered through this value,
        /// inclusive.
        FlyingDragonWorldVisibilityUpperBound = 12400000,
        /// After landing, the party discusses Rodyle's Mana Cannon and decides to seek Gnome.
        /// Colette rejoins before the return to the world map.
        ColetteRejoinedAfterFlyingDragonRescue = 12401000,
        OzetteAttack = 12601000,
        /// The party finds Mithos in ruined Ozette and agrees to escort him while following
        /// Altessa. Mithos travels as a guest.
        MithosOzetteSurvivorEscortAgreed = 12701000,
        /// Altessa explains Rodyle's coercion, the experiment on Presea and his guilt over Ozette.
        /// Presea agrees to listen to his account of Cruxis despite being unable to forgive him.
        AltessaOzetteExperimentConfessionHeard = 12801000,
        /// Colette wakes Lloyd to report Raine's disappearance. The party discusses the note and
        /// the Rheaird sighting outside.
        RainesAltessaDepartureDiscovered = 12802000,
        /// Raine leaves the party for Altamira. Either reply allows Mithos to join the search on
        /// Genis's Rheaird. Altessa offers Presea a better Key Crest.
        RaineSearchWithMithosAgreed = 12803000,
        /// Regal waits outside Altamira. His departure advances the story only during the search
        /// for Raine at 12803000.
        RegalAltamiraWaitStarted = 12901000,
        /// George mistakes Presea for Alicia, reports Alicia's death and gives the party an
        /// Employee ID to visit her grave on the Sky Terrace.
        AliciaGraveEmployeeIdReceived = 12902000,
        /// Lezareno reception accepts George's identification and permits access to the Sky
        /// Terrace.
        LezarenoSkyTerraceEntryAuthorized = 12902500,
        /// Alicia speaks through the Exsphere at her grave and asks Presea to find Master Bryant.
        /// Lloyd and Genis agree to help.
        AliciaBryantSearchRequestAccepted = 12903000,
        OtherworldlyGateSearch = 12904000,
        /// Raine explains where she and Genis were abandoned. After the battle with Kuchinawa,
        /// Zelos stops Sheena from surrendering and the party flees through the gate.
        KuchinawaGateEscapeToSylvarantStarted = 13001000,
        /// From PalmacostaCrisisAftermath through this value, the instructor encourages study.
        /// Later visits prompt a warning against interrupting class.
        PalmacostaAcademyCrisisDialogueUpperBound = 13100099,
        /// Back in Sylvarant, the party discusses Kuchinawa's ties to the Pope and rejects Sheena's
        /// self-sacrifice. They plan to investigate the Desians and leave Mithos with Neil.
        SylvarantGateReturnDebriefComplete = 13101000,
        MithosPanpipeReceived = 13201000,
        /// The meeting with Yuan and Botta begins at Palmacosta Ranch before Yuan explains the
        /// Great Seed.
        RenegadeAllianceAudienceStarted = 13301000,
        /// Yuan explains the Great Seed, Martel and the Renegades. Lloyd agrees to cooperate
        /// against Rodyle and the Mana Cannon despite temporarily losing dimensional travel. Botta
        /// awaits confirmation.
        RenegadeGreatSeedAllianceAgreed = 13302000,
        /// Only confirming readiness to Botta starts the journey. The Rheairds become unavailable
        /// afterward.
        BottaIslandRanchDepartureStarted = 13303000,
        /// The ranch restores its later scenery and access only above this value, beginning with
        /// the reactor briefing at 13401000.
        IslandRanchBriefingPredecessor = 13400999,
        /// Botta warns the party to keep the mana reactor intact. They decide to seek the top-floor
        /// control room.
        IslandRanchManaReactorBriefingComplete = 13401000,
        /// Rodyle introduces his underwater projection in the control room before the scene cuts to
        /// the flooding.
        IslandRanchFloodProjectionStarted = 13401100,
        /// The flooding scene and the escape share this stage. Returning to the control room starts
        /// the battle and Botta's sacrifice, and the stage remains active afterward.
        IslandRanchFloodingSequenceActive = 13401200,
        /// The flute and a mysterious attack scatter the dragons. The party agrees to board the
        /// Rheairds at Mithos's invitation before the craft become available.
        MithosIslandRanchRheairdRescueStarted = 13401300,
        /// Mithos describes the borrowed Rheaird and the golden bird. After discussing Aska and the
        /// flute, the party decides to return to Neil in Palmacosta.
        MithosRheairdRescueDebriefComplete = 13406000,
        /// Neil welcomes the survivors. Genis discovers the broken flute and Mithos explains its
        /// origin. Both versions of the Nova conversation lead to reporting Botta's fate to Yuan
        /// and taking Mithos home.
        PalmacostaMithosFluteDebriefComplete = 13501000,
        /// Mithos promises to wait outside the Sylvarant base while the party returns the borrowed
        /// Rheaird and reports to Yuan.
        MithosWaitsOutsideSylvarantBase = 13502000,
        RheairdsDimensionalTravelUnlocked = 13503000,
        /// Mithos greets the returning party and Lloyd agrees to take him to Altessa.
        MithosAltessaReturnAgreed = 13504000,
        /// Through this stage, Shadow pact progress of 2000, 3000 or 4000 prompts Lloyd and Sheena
        /// to discuss the locked laboratory door and a possible expedition.
        Meltokio0394LockedDoorUpperBound = 13600000,
        /// The party leaves Mithos with Altessa. After hearing about Alicia, Regal asks to visit
        /// Altamira.
        RegalAltamiraVisitRequested = 13601000,
        /// The Ozette synopsis ends just before this point. The Rheaird and pact entries include
        /// it, as does the next range. Earlier dialogue and figurines at Dirk's house also depend
        /// on Asgard, the book and the figurine introduction.
        LightPactEraBoundary = 20000000,
        /// The final Tower of Mana approach requires all seven prior pacts, Linkite Tree stage
        /// 40000, Regal's full name, story progress in the range 13601000..20001000 and arrival
        /// stage 11000. The Light pact battle follows later.
        LightPactTowerApproachActive = 20001000,
        /// Kratos warns against removing the Great Seed's last protection. Yuan holds him off and
        /// sends Lloyd to form the Light pact. Both the Light and Aska sequences advance before the
        /// battle.
        YuanHoldsOffKratosForLightPact = 20002000,
        /// After the battle, Sheena vows to Luna and Aska. The party receives Topaz and the Light
        /// techniques. Yuan and Kratos react before the Great Seed movie.
        LightPactRewardsReceived = 20003000,
        /// Kratos explains the runaway Great Seed and joins the party to stop Iselia's mana reactor
        /// while Sheena prepares the Mana Cannon. He receives the Traitor title twice before this
        /// stage, along with his equipment and EX Gems.
        KratosJoinedForIseliaManaReactorOperation = 20101000,
        /// At Altessa's house, Mithos thinks he hears Genis. He and Tabatha react to the quake
        /// before the scene returns to Iselia Ranch.
        AltessaMithosTabathaQuakeCutawayComplete = 20201000,
        /// The Rune Helm chest appears at Iselia Ranch only above this value. A separate flag
        /// tracks whether the party has opened it.
        IseliaRanchRuneHelmSpawnBoundary = 20301000,
        /// Lloyd explains why he keeps Kratos nearby. Kratos offers to fly over the closed gate,
        /// and the party gets inside before choosing teams.
        IseliaRanchKratosGateEntryComplete = 20302000,
        /// Lloyd chooses three companions for the reactor team. The rescue leader asks everyone to
        /// stay together until they reach Chocolat.
        IseliaRanchReactorTeamChosen = 20303000,
        /// Defeating the guards frees Chocolat and the other captives. The survivors report that
        /// the others escaped, and the two teams are still together.
        IseliaRanchCaptiveGuardBattleComplete = 20304000,
        /// The rescue leader leads the captives away. Lloyd tells Chocolat she can credit the
        /// Chosen with her rescue, then takes his chosen team to the reactor.
        IseliaRanchRescueTeamDeparted = 20305000,
        /// Affinity determines who debates Forcystus. After the battle, Lloyd says the team can now
        /// stop the reactor.
        IseliaRanchForcystusBattleComplete = 20306000,
        /// The companions shut down the reactor by operating or breaking the machinery. Forcystus
        /// attacks again outside.
        IseliaRanchManaReactorStopped = 20307000,
        /// The teams reunite, Forcystus attacks and Colette hides her altered body. Kratos urges
        /// Lloyd to send the message. Colette's angel progress records the disease separately.
        ColetteCrystalDiseaseRevealedAtIseliaRanch = 20308000,
        ManaCannonFired = 20401000,
        /// At the Sylvarant base, Yuan reacts silently to the Mana Cannon firing. The scene then
        /// shifts to Altessa's house.
        YuanPostManaCannonSilentCutawayComplete = 20501000,
        /// Mithos stirs in bed with Altessa and Tabatha nearby. Altessa tells him to stay in bed
        /// before the scene returns to Iselia Ranch.
        MithosAltessaBedsideCutawayComplete = 20601000,
        /// After the bedside scene, Yuan says the news may be good for the others but bad for him.
        /// The scene returns to Iselia Ranch.
        YuanPostManaCannonReactionComplete = 20602000,
        IseliaRanchRescueComplete = 20701000,
        /// Iselia can refuse entry from ReturningToTrietAfterBaseEscape through this value. One
        /// entrance shows Colette's appeal. At the others, the exception requires angel progress
        /// both below 301 and at least 20000, so the prohibition always applies.
        IseliaEntryRefusalUpperBound = 20800000,
        /// Phaidra learns the truth about Cruxis and reports that the Tower of Salvation and giant
        /// tree disappeared after the quake. The party discusses the blame falling on Colette and
        /// investigates the village while Kratos stays behind.
        PhaidraTowerDisappearanceBriefingComplete = 20801000,
        /// Chocolat and the children challenge the Mayor. The villagers welcome the party and the
        /// captives, and Chocolat thanks Lloyd for helping Marble.
        IseliaWelcomesPartyAndCaptives = 20802000,
        /// Raine sees hope for Iselia and dismisses the idea of lecturing the Mayor.
        IseliaRaineMayorAftermathComplete = 20803000,
        /// Colette feels better, Kratos reports Phaidra and Frank's escort request, and Lloyd
        /// agrees to ask Dirk about Cruxis Crystals.
        ColetteDirkConsultationAgreed = 20804000,
        /// Dirk recommends asking a dwarf in Tethe'alla about Cruxis Crystals. He offers the party
        /// a night's rest, which Kratos declines.
        DirkCruxisCrystalConsultationComplete = 20901000,
        /// Lloyd questions Kratos before he leaves, and Sheena returns. Kratos or Sheena may have
        /// extra dialogue if they have the highest affinity. Other companions' night scenes follow.
        DirkPostTreeNightStarted = 20902000,
        /// An extended talk with Colette, Genis, Raine, Zelos, Presea or Regal leads to morning.
        /// Going straight to bed or taking the alternate affinity scene also leads to morning.
        DirkPostTreeMorningPending = 20903000,
        /// Despite doubts about Kratos, the party decides to return to Tethe'alla and seek
        /// Altessa's help for Colette.
        AltessaReturnForColetteAgreed = 20904000,
        /// The party learns how Mithos protected Tabatha during the quake. Altessa diagnoses
        /// Colette's crystal rejection and recommends Ancient War records. Mithos agrees to visit
        /// Sybak's archive with the party.
        AltessaCrystalDiseaseDiagnosisHeard = 21001000,
        /// Sybak's unicorn record offers a clue, but Raine's healing arts alone cannot cure
        /// Colette. Both answers about trusting Kratos lead to Meltokio's royal Kharlan War
        /// records. Mithos offers to return alone.
        SybakRoyalWarRecordsReferralReceived = 21101000,
        /// From this point, Regal can earn Eternal Sinner by talking with George in Altamira about
        /// Vharley, Alicia and revenge. Regal must be present and lack the title. The archive and
        /// title conditions change during the Rune Crest search.
        RegalEternalSinnerConversationLowerBound = 21201000,
        /// In Meltokio's sewers, the party overhears Vharley's poison deal and confronts him about
        /// the Pope, Rodyle and the Exsphere experiments. Lloyd decides to pursue the Pope. The
        /// conspiracy flag follows separately.
        VharleyPopePoisonPlotConfrontationComplete = 21202000,
        /// The castle guards recognize the sacred-wood intruders but accept Lloyd and Regal's claim
        /// that they are delivering the Chosen and wanted travelers to the Pope.
        MeltokioPrisonerRuseEntryAuthorized = 21301000,
        /// The Pope reveals the antidote's location under threat. Colette finds it without adding
        /// it to inventory. The party confronts the Pope about Kate and half-elves, then Presea
        /// offers to face the guards as he escapes.
        PopeAntidoteConfrontationComplete = 21302000,
        /// Zelos presents Colette as Spiritua. The guards agree to capture the Pope and his
        /// soldiers and revoke the party's wanted status. Colette receives Spiritua Reborn before
        /// the King receives treatment.
        SpirituaRuseWantedRevocationOrdered = 21303000,
        /// Raine administers the antidote. The King wakes and grants access to the second-floor war
        /// archive.
        TetheAllaRoyalArchiveAccessGranted = 21304000,
        /// The party finds the Rune Crest recipe and decides to seek materials in Heimdall or
        /// Altamira. Receiving the King's Letter from Hilda also sets this stage, so the search can
        /// begin before the party holds the letter.
        RuneCrestMaterialsSearchActive = 21305000,
        /// The material search begins below this synopsis boundary. From here on, seeking Zelos's
        /// Cruxis Crystal with both Zircon and Mana Leaf Herb sets the "To Derris-Kharlan" synopsis
        /// to status 1.
        RuneCrestMaterialsSynopsisBoundary = 21306000,
        SeekingZelosCruxisCrystal = 21400000,
        /// At the abbey, Seles agrees to return Zelos's Cruxis Crystal. Their awkward farewell
        /// precedes the actual handover.
        SelesCruxisCrystalReturnAgreed = 21400500,
        ZelosCruxisCrystalRecovered = 21401000,
        /// Eighteen steps appear as Zelos approaches Tethe'alla's Tower of Salvation. The party
        /// discusses entering afterward.
        TetheAllaTowerStairwayCreated = 21402000,
        /// The party recalls the regeneration journey. Raine urges Zelos to open the way, and
        /// Presea notices his unusual behavior before the encounter with Kratos.
        ZelosCureJourneyTowerEntryPrepared = 21502000,
        /// Rosa's money delivery, the forced engagement and Joshua's reply are available only below
        /// this value. Each also depends on its own start point, quest flags, side-event
        /// restrictions and party members.
        RosaJoshuaQuestUpperBound = 21503000,
        /// After either outcome of the tower battle, Kratos warns the party against resistance. The
        /// music changes to late Tethe'alla before the transfer to Welgaia prison.
        SecondTowerKratosPrisonTransferPending = 21505000,
        /// Lloyd, Zelos and Regal discuss why their captors are keeping them alive while preparing
        /// Colette's treatment. The cell door is still closed.
        WelgaiaPrisonAwakeningDiscussionComplete = 21601000,
        /// After Lloyd, Sheena, Colette and Presea fail to open the cell, Regal breaks the barrier
        /// with his hands and explains his vow. Lloyd calls for an escape.
        RegalWelgaiaCellDoorBroken = 21601100,
        /// When the transporter fails, Raine suspects the destination is blocked. Colette offers to
        /// fly over and investigate, and Raine agrees after Lloyd cautions her.
        ColetteWelgaiaTransporterScoutingStarted = 21601200,
        /// Colette flies to the destination and spots a box blocking the transporter.
        ColetteWelgaiaTransporterBoxLocated = 21601300,
        /// Colette clears the obstruction and walks back. The party checks the transporter
        /// afterward.
        ColetteWelgaiaTransporterObstructionCleared = 21601400,
        /// Lloyd remarks on Colette's quick return. Raine and Colette agree the transporter works
        /// again, and Lloyd urges everyone onward.
        WelgaiaTransporterRestored = 21602000,
        /// Lloyd spots angels in Welgaia. Since Colette is an angel, Raine suggests posing as her
        /// prisoners, and Lloyd agrees.
        WelgaiaColettePrisonerDisguiseAgreed = 21603000,
        /// The party poses as research assistants and then as Kratos's couriers after his call. The
        /// attendant gives them one Mana Fragment. The identification dialogue has its own flag.
        WelgaiaManaFragmentReceived = 21604000,
        /// Angels discover the party at the emergency exit, and Lloyd urges everyone to flee. The
        /// pursuers report the escape before the giant transporter hint resets.
        WelgaiaEmergencyExitEscapeStarted = 21605000,
        /// "A Fine Chosen" is available from PopeAntidoteConfrontationComplete through this value
        /// if Lloyd and Zelos are present and the skit is still unseen.
        AFineChosenSkitUpperBound = 21701000,
        /// Lloyd starts floating, and Raine and Genis explain Gnome and gravity. Raine warns that
        /// contact is the only way to stop. Zelos demonstrates the danger, and Lloyd agrees to be
        /// careful.
        TowerWeightlessnessTutorialComplete = 21702000,
        /// Until this point, the Red Gate console can unlock the gate. The console disappears after
        /// the gate opens.
        TowerRedGateUnlockMarked = 21703000,
        /// The Blue Gate console opens its gate and disappears at this later threshold, separately
        /// from the Red Gate.
        TowerBlueGateUnlockMarked = 21704000,
        /// The party receives one Elevator Key. Using it at the elevator advances the story again.
        TowerElevatorKeyReceived = 21705000,
        /// Once the party has the Elevator Key, using it opens the passage without consuming the
        /// key.
        TowerElevatorKeyUsed = 21710000,
        /// Yggdrasill explains his plan and battles the party at the Eternal Sword. Pronyma
        /// interrupts and he leaves. The party resolves to hurry Colette's treatment.
        YggdrasillEternalSwordEncounterAftermath = 21802000,
        /// Raine explains the Rune Crest process. Altessa and Tabatha finish treating Colette and
        /// expect her to recover when she wakes. After Lloyd goes to bed, Colette's angel progress
        /// records the cure separately.
        ColetteRuneCrestTreatmentComplete = 21901000,
        /// Lloyd cannot move. Yuan asks whether he wants to meet his father, and Lloyd demands to
        /// know what happened to Dirk. The revelation follows outside.
        YuanLloydFatherMeetingTransferPending = 21902000,
        /// The second Sword Dancer encounter in Gaoracchia is available through this value. The
        /// third in Iselia Forest requires a higher value. Both also depend on earlier victories
        /// and party members.
        ThirdSwordDancerEncounterBoundary = 21903000,
        /// Yuan reveals that Kratos is Lloyd's father. Kratos protects Lloyd, and Colette restores
        /// his resolve. Mithos reveals himself as Yggdrasill and attacks Altessa and Tabatha.
        /// Zelos's part in the scene depends on affinity.
        MithosIdentityAltessaAttackAftermath = 21904000,
        /// The party must complete the three conversations with Yuan, Altessa and Tabatha in any
        /// order. Yuan explains Origin's seal and the Eternal Sword restriction. The other
        /// conversations concern the injured victims.
        AltessaAttackAftermathConversationsComplete = 21904100,
        /// Raine stands silently beside the injured Altessa in bed. The discussion about finding a
        /// doctor follows.
        AltessaRaineBedsideCutawayComplete = 21904200,
        /// Raine has given first aid but needs a doctor. Sheena recalls the physician in Flanoir,
        /// and the party agrees to fetch him.
        FlanoirDoctorSearchAgreed = 21905000,
        /// In Flanoir, Lloyd and Sheena notice Zelos has wandered off and decide to see the doctor
        /// first.
        ZelosMissingAtFlanoirDoctorVisit = 22001000,
        /// The doctor agrees to treat Altessa for payment upon success plus travel costs. Affinity
        /// determines the three escorts, whose individual flags can differ. Lloyd agrees to wait in
        /// Flanoir.
        FlanoirDoctorEscortArranged = 22002000,
        /// Accepting an invitation or falling back to the fourth-ranked companion selects Lloyd's
        /// companion for the night. Declining leads to the next invitation. FlanoirCompanion
        /// records the choice before the private conversation.
        FlanoirNightCompanionSelected = 22003000,
        /// All eight private conversations end here before the return to the inn. Only Colette
        /// gives Lloyd the Snow Hare. Kratos's conversation selects his route at the start.
        FlanoirNightConversationComplete = 22004000,
        /// The returning escorts report that Altessa is safe. Lloyd proposes attacking Cruxis and
        /// releasing Origin, and the party agrees to bring Colette.
        FlanoirCruxisAssaultPlanAgreed = 22005000,
        /// Lloyd and Zelos finish discussing trust before leaving Flanoir. The wording depends on
        /// Lloyd's chosen companion.
        FlanoirCruxisAssaultDepartureReady = 22006000,
        /// The "Maxwell" skit is available from here through LateJourneySkitsUpperBound if Sheena
        /// and Presea are present and the skit is unseen. The Maxwell pact is separate.
        MaxwellSkitLowerBound = 22082000,
        /// The party reaches the tower after preparing to leave Flanoir for the assault. The
        /// blocked route and pursuit follow.
        FinalTowerAssaultArrival = 22101000,
        /// Lloyd finds the way blocked. Raine warns about their escape route, and Sheena spots more
        /// pursuers. Yuan offers another way out, and Colette urges Lloyd to follow.
        YuanTowerEscapeRouteOffered = 22102000,
        /// Yuan explains that Yggdrasill has discovered his involvement, forcing him to work with
        /// the party. Lloyd thanks him before continuing into the tower.
        YuanTowerRescueThanksComplete = 22103000,
        /// On the Kratos route, the party battles Zelos. Otherwise, Mizuho intervenes. Both
        /// outcomes immediately lead to the final descent.
        ZelosBetrayalEncounterAftermath = 22104000,
        /// Just before the descent, the "Betrayal" synopsis takes status 0 on the Kratos route or 2
        /// otherwise.
        FinalTowerDescentPending = 22105000,
        /// The party begins the final descent through the tower. The companion rescues follow
        /// later.
        Tower0168FinalDescentStarted = 22201000,
        /// During the descent, Lloyd warns that the road ahead is one-way. The trap crossing
        /// follows.
        Tower0183OneWayWarningHeard = 22212000,
        /// Lloyd crosses the trap. The animation and dialogue depend on his companion, with
        /// variations for the Snow Hare, Zelos's crystal and Kratos's pendant.
        Tower0183TrapCrossingComplete = 22213000,
        /// The final door opens after the trap crossing. Who approaches Lloyd depends on whether he
        /// took the Kratos route.
        Tower0183FinalDoorSequenceComplete = 22214000,
        /// Lloyd reunites with Zelos or Kratos before Martel's farewell and the battle with Mithos.
        /// Kratos changes equipment after the reunion. This stage lasts through the aftermath.
        GreatSeedHallRescueAlliesReunited = 22301000,
        /// The party may question Zelos about the Eternal Ring. Lloyd decides to go to Heimdall
        /// despite his doubts about fighting Kratos.
        HeimdallOriginSealJourneyAgreed = 22302000,
        /// From NewGameStart through this value, Raine and Genis can separate from or rejoin the
        /// party in Heimdall. HeimdallHalfElvesWaitingApart determines the welcome-back dialogue.
        /// The pre-duel rest and later returns have separate scenes.
        HeimdallEarlySeparationUpperBound = 22401000,
        /// The Elder temporarily admits Raine and Genis. The party persuades Lloyd to rest before
        /// facing Kratos.
        HeimdallPreDuelRestAgreed = 22402000,
        /// The night begins before the chosen companion walks over. On the Kratos route, the party
        /// goes straight to the morning transition.
        HeimdallPreDuelCompanionNightStarted = 22402200,
        /// The chosen companion invites the sleepless Lloyd outside, and he accepts. Colette stands
        /// in for Kratos if he was the selected companion.
        HeimdallStarTalkInvitationAccepted = 22402500,
        /// The conversation under the stars leads to morning. The Kratos route skips the outdoor
        /// conversation and goes straight to rest.
        HeimdallPreDuelMorningPending = 22403000,
        /// Leaving Heimdall after the night marks this stage on either the Ymir or Torent route.
        /// Taking the Torent exit again keeps the same stage.
        HeimdallPreDuelVillageExitMarked = 22404000,
        /// After the duel, Lloyd forgives Kratos. Kratos releases Origin's seal, and Yuan supplies
        /// mana to keep him alive. Yuan urges Sheena to make the pact with Origin.
        KratosDuelOriginSealReleased = 22501000,
        /// Five elves react to Heimdall's destruction after Kratos releases the seal. The damaged
        /// village remains in place for the rescues.
        Heimdall0292DestructionCutawayComplete = 22601000,
        /// The next scene shows Heimdall collapsing. The three elf rescues have separate
        /// conditions.
        Heimdall0291CollapseCutawayComplete = 22602000,
        /// After all three elf rescues, Yuan, Kratos and Tabatha explain Derris-Kharlan's movement,
        /// the missing companion and the need for the Ring of the Pact. Lloyd chooses Dirk and
        /// agrees to let Kratos come along.
        DirkEternalRingJourneyAgreed = 22605000,
        /// Kratos supplies the materials, and Dirk forges the Ring of the Pact. The route
        /// determines Kratos's return and Judgment. The Eternal Ring and any Judgment title come
        /// afterward.
        DirkEternalRingForged = 22701000,
        /// The "Dumb" word game is available through this value. The Aisha and Izoold dialogue and
        /// later word chains start here. Both ranges include the boundary, with the word game
        /// taking priority.
        SalvationWordGameLateDialogueBoundary = 22701999,
        /// Outside Dirk's house, Lloyd gathers the available party and urges everyone onward. The
        /// Eternal Sword comes later.
        DirkFinalJourneyDepartureReady = 22702000,
        /// "Colette Dressed Up", "My Sister", "I'm a Pirate" and "Maxwell" are available through
        /// this value. Each also has its own start point, party, costume, viewing and quest
        /// requirements.
        LateJourneySkitsUpperBound = 22704000,
        /// Lloyd obtains the Eternal Sword and the Eternal Swordsman title. He asks the sword to
        /// carry the party to Mithos and their captured friend. The late Tethe'alla music returns
        /// before departure.
        EternalSwordDerrisKharlanDepartureStarted = 22801000,
        /// A trap on Derris-Kharlan separates Lloyd from his companions. The sword assures him they
        /// are still somewhere in the city, and Lloyd resolves to find them.
        DerrisKharlanCompanionTrapTriggered = 22802000,
        /// Lloyd and his rescued companion see the abandoned city and discuss Mithos's rejection of
        /// his people. The dialogue depends on whom Lloyd rescued. He refuses to abandon his
        /// friends.
        AbandonedWelgaiaArrivalDiscussionComplete = 22901000,
        /// In the alternate Welgaia trap scene, Lloyd's companions disappear. He learns they are
        /// elsewhere in the city and sets out to find them.
        WelgaiaCompanionTrapTriggered = 22902000,
        /// From AbandonedWelgaiaArrivalDiscussionComplete through this value, Welgaia offers
        /// searches for the Chipped Dagger, Spider Figurine and Mirror Shard. Separate item flags
        /// determine which searches remain.
        WelgaiaCompanionSearchSetupUpperBound = 22903000,
        /// Each of the three item rescues adds 1000 once to the usual arrival value of 22901000. At
        /// this total, MithosMemoryReturnPending allows one of eight memory scenes for the missing
        /// companion. The alternate trap has a separate stage.
        WelgaiaCompanionMemoryReturnPhase = 22904000,
        /// The Derris Emblem opens the way to Mithos and disarms the trap. The explanation varies
        /// between Zelos and Kratos. Side events resume after the party receives the emblem.
        DerrisEmblemReceived = 22905000,
        /// From this point, Dirk uses the season 9 common and rare figurine pools when turning
        /// pellets into figurines.
        FigurineSeasonNineLowerBound = 22907000,
        /// On Derris-Kharlan, the party resolves to recover the Great Seed, reunite the worlds and
        /// reject sacrifice before the final battles.
        FinalMithosBattleApproachReady = 23001000,
        /// Clara can appear as a monster and regain human form in Izoold from
        /// RegalAltamiraVisitRequested through this value. The current side event, side-event
        /// restrictions and Clara's restoration flag also affect availability.
        ClaraIzooldRestorationUpperBound = 24002000,
        /// After both final battles and Mithos's farewell, Lloyd destroys Mithos's crystal and asks
        /// the Eternal Sword to restore the two worlds. Side events then stop, and the attempt to
        /// link the worlds begins.
        FinalMithosDefeatedWorldRestorationRequested = 25001000,
        /// The worlds have regained their true form but still need a link. The sword warns that
        /// retrieving Derris-Kharlan may destroy Lloyd's body. Lloyd insists, and the sword agrees.
        EternalSwordDerrisKharlanLinkAttemptStarted = 30000000,
        /// The first Great Seed ending sequence finishes before the closing sounds and the return
        /// to the tower. The seed has yet to awaken.
        GreatSeedFirstEndingCameraSequenceComplete = 30000100,
        /// Lloyd sees the mana deflect, and Colette says the Great Seed is already dead. Lloyd
        /// pleads for it to wake. Their final wish comes later.
        GreatSeedAwakeningFailureMarked = 30000200,
        /// When the Eternal Sword returns, Lloyd and Colette make their final wish to awaken the
        /// seed and raise the Giant Kharlan Tree. The epilogue begins in Iselia.
        GreatSeedFinalAwakeningWishComplete = 30001000,
        /// Colette returns home to Phaidra and Frank in Iselia. Raine and Genis's visit to Altessa
        /// follows.
        EpilogueAltessaVisitPending = 30002000,
        /// At Altessa's house, Raine and Genis discuss their new journey and how Iselia will always
        /// be home. Sheena's homecoming in Mizuho follows.
        EpilogueMizuhoVisitPending = 30003000,
        /// After Sheena's homecoming, the epilogue continues to Meltokio only if Zelos survived.
        /// Otherwise it goes straight to Altamira.
        EpilogueMeltokioVisitPending = 30004000,
        /// Altamira follows Zelos's discussion of his role as a royal peace emissary. If Zelos
        /// died, the epilogue skips Meltokio and comes here from Mizuho.
        EpilogueAltamiraVisitPending = 30005000,
        /// At Alicia's grave, Presea and Regal discuss the mine closure and rebuilding plans. Lloyd
        /// and Kratos's farewell at the tower follows.
        EpilogueKratosFarewellPending = 30006000,
        /// At the tower, Kratos accepts responsibility for Cruxis and Lloyd calls him Dad. Kratos
        /// still has a final wish to share.
        EpilogueKratosFinalWordsPending = 30007000,
        /// Kratos asks Lloyd to outlive him. The farewell fades out before the next scene.
        EpilogueKratosFinalWordsComplete = 30008000,
        /// Altamira plays ThankForAll from EternalSwordDerrisKharlanLinkAttemptStarted through this
        /// value and at RegalAltamiraVisitRequested. Otherwise it plays DanceInTheSunshine.
        AltamiraEndingMusicUpperBound = 31000000,
        /// The farewell at Anna's grave leads to the completion save. The game marks the clear data
        /// before opening the save menu.
        EndingClearDataPending = 99999999,
        /// Ossa's scenery animates from OssaAssassinBattleComplete through this value. Another Ossa
        /// entrance shares the upper limit but has a different lower bound and no special effect.
        /// This limit applies only to Ossa.
        OssaEntryDispatchUpperBound = 999999999,
    }
}

ids! {
    pub enum StoryFlag: u16 {
        /// Forming each pact awards the matching summon technique and gem. The earlier seal
        /// battles have separate flags.
        EfreetPactFormed = 1,
        UndinePactFormed = 2,
        SylphPactFormed = 3,
        GnomePactFormed = 4,
        VoltPactFormed = 5,
        CelsiusPactFormed = 6,
        ShadowPactFormed = 7,
        /// The Tower of Mana marks Aska's quest complete both before and after the fight with
        /// Luna and Aska.
        AskaQuestCompletionMarked = 8,
        /// The Light pact flag is set when Yuan sends the party onward before the battle, then
        /// again after the Topaz and summon technique rewards, before the Great Seed movie.
        LightPactSequenceMarked = 9,
        /// The party forms pacts with Origin in Heimdall and Maxwell in Exire.
        OriginPactFormed = 10,
        MaxwellPactFormed = 11,
        VeriusReawakened = 12,
        EternalSwordObtained = 13,
        /// Presea's awakening begins in Ozette before Lloyd is asked to help. Her awakening is
        /// complete after the dialogue.
        PreseaAwakeningStarted = 17,
        /// Affects Raine's appearance.
        RaineExsphereReceived = 18,
        /// Colette's crystal changes appearance during the vessel scene at the Tower of
        /// Salvation and reverts after the necklace scene in Sybak. Whether the crystal is
        /// active is unclear.
        ColetteAlternateCrystalAppearance = 19,
        /// Drains an additional ten Soulfire in Niflheim. The condition that enables this drain
        /// is unknown.
        NiflheimExtraSoulfireDrainEnabled = 21,
        /// The party gains the Rheairds at Sylvarant Base and loses access on landing at Fooji.
        /// Access returns at Tethe'alla Base, then lapses again from Palmacosta Ranch until
        /// Mithos's rescue at Island Ranch.
        RheairdsAvailable = 22,
        /// The Elemental Cargo becomes available after the controls are explained at Tethe'alla
        /// Bridge and remains available until the party regains the Rheairds at Tethe'alla Base.
        ElementalCargoAvailable = 23,
        ColetteCruxisCrystalReceived = 24,
        GenisExsphereReceived = 25,
        /// Starting Kratos's private conversation in Flanoir selects his route. At the tower
        /// betrayal, the party fights Zelos and he dies. The other routes lead to the Mizuho
        /// intervention.
        FlanoirKratosRouteSelected = 26,
        RegalFullNameRevealed = 27,
        /// Presea's default costume returns as her awakening begins in Ozette.
        PreseaDefaultCostumeEnabled = 28,
        LloydExsphereUncovered = 29,
        /// First visits control the location captions. Some locations track visits to individual
        /// rooms separately.
        DirksHouseVisited = 30,
        IseliaVisited = 31,
        TrietVisited = 32,
        IzooldVisited = 33,
        PalmacostaVisited = 34,
        AsgardVisited = 35,
        LuinVisited = 36,
        HimaVisited = 37,
        MeltokioVisited = 38,
        SybakVisited = 39,
        MizuhoVisited = 40,
        OzetteVisited = 41,
        AltessasHouseVisited = 42,
        HeimdallVisited = 43,
        FlanoirVisited = 44,
        AltamiraVisited = 45,
        ExireVisited = 46,
        KatzVillageVisited = 47,
        IslandRanch0079Visited = 48,
        OtherworldlyGateVisited = 49,
        IseliaForestVisited = 50,
        /// The map uses a shared visit flag for the early visit to Iselia Ranch and entry into
        /// Palmacosta Ranch.
        Iselia0193OrPalmacosta0201VisitRecorded = 51,
        MartelTempleVisited = 52,
        SylvarantBaseVisited = 53,
        TrietRuinsVisited = 54,
        OssaTrailVisited = 55,
        PalmacostaRanchVisited = 56,
        ThodaGeyserVisited = 57,
        BalacrufMausoleumVisited = 58,
        AsgardRanchVisited = 59,
        TowerOfManaVisited = 60,
        TowerOfSalvation0147Visited = 61,
        TowerOfSalvation0148Visited = 62,
        FoojiMountainsVisited = 63,
        TetheAllaBridgeVisited = 64,
        Meltokio0466Visited = 65,
        GaoracchiaForestVisited = 66,
        TetheAllaBaseVisited = 67,
        ToizeValleyMineVisited = 68,
        TempleOfLightningVisited = 69,
        TempleOfIceVisited = 70,
        TempleOfEarthVisited = 71,
        TempleOfDarknessVisited = 72,
        IslandRanch0222Visited = 73,
        YmirForestVisited = 74,
        TowerOfSalvation0501Visited = 75,
        TowerOfSalvation0153Visited = 76,
        LatheonGorgeVisited = 77,
        TowerOfSalvation0168Visited = 78,
        TowerOfSalvation0184Visited = 79,
        Heimdall0479Visited = 80,
        TowerOfSalvation0152Visited = 81,
        DerrisKharlanVisited = 82,
        HakonesiaPeakVisited = 85,
        LakeUmacyVisited = 86,
        LinkiteTreeVisited = 87,
        HouseOfSalvation0081Visited = 88,
        ThodaDockVisited = 89,
        HouseOfSalvation0083Visited = 90,
        HouseOfSalvation0084Visited = 91,
        VirginiasHouseVisited = 92,
        HotSpringVisited = 96,
        HouseOfGuidance0091Visited = 98,
        SEAbbeyVisited = 99,
        HouseOfGuidance0093Visited = 100,
        /// Showing either Luin caption suppresses future displays of the ruined-city caption.
        LuinRuinedCaptionHandled = 102,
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
        /// The prompt counts as dismissed even if Lloyd declines the customizer's invitation.
        TrietCustomizerPromptDismissed = 134,
        /// The Triet customizer requests a Beast Hide, then offers Soft Leather and a
        /// customization lesson.
        TrietBeastHideCustomizationRequested = 135,
        /// The customization lesson ends when the party leaves the menu with Hard Leather in its
        /// inventory. The customizer explains that the armor is free.
        TrietHardLeatherCustomizationComplete = 136,
        /// Each Coliseum division awards a prize on the first clear.
        ColiseumSoloBeginnerCleared = 137,
        ColiseumSoloIntermediateCleared = 138,
        ColiseumSoloAdvancedCleared = 139,
        ColiseumTeamNormalCleared = 140,
        ColiseumTeamManiaCleared = 141,
        /// Luin's recovery caption requires a rebuilding stage of at least 10000 or 300000,
        /// depending on the part of town. It also counts as a visit and suppresses the
        /// ruined-city caption.
        LuinRecoveryCaptionShown = 142,
        /// If funds are low on the first shop visit, Colette hears about a waitress job at the
        /// academy cafeteria.
        PalmacostaWaitressJobSuggested = 143,
        /// Opening the shop counts as a visit whether or not Colette hears about the job.
        MarbleItemShopVisited = 144,
        /// Checkpoints across Palmacosta stay active from the start of the race until completion.
        PalmacostaOrienteeringInProgress = 145,
        /// Defeating the first Sword Dancer on Ossa Trail normally awards the Yata Mirror.
        FirstSwordDancerDefeated = 146,
        /// The second victory awards the Yasakani Jewel, reveals the tail in the preview and
        /// unlocks the third encounter in Iselia Forest. The alternate Palmacosta Ranch encounter
        /// shares this flag with the one in Gaoracchia.
        SecondSwordDancerDefeated = 147,
        /// The final victory in Iselia Forest awards the Kusanagi Blade, reveals the wings in the
        /// preview and prevents another encounter.
        ThirdSwordDancerDefeated = 148,
        /// Each seal guardian's defeat is recorded before the corresponding angel scene.
        FireSealGuardianDefeated = 200,
        WaterSealGuardianDefeated = 201,
        WindSealGuardianDefeated = 202,
        LightSealGuardianDefeated = 203,
        /// Genis and Colette can discuss the temple in Iselia.
        IseliaGenisTempleConversationSeen = 204,
        /// The round trip at Dirk's House clears this flag on departure and sets it on return.
        /// The next scene checks it at story stage 1602000.
        DirksHouseReturnedFrom0375 = 205,
        /// The sealed door requires the temple's Sorcerer's Ring.
        MartelTempleSealedDoorExamined = 206,
        /// Starting the golem puzzle advances the story to stage 105000, reveals the first floor
        /// block and makes golems respawn.
        MartelTempleGolemPuzzleStarted = 207,
        /// Where the dropped block lands determines which floor block appears. Placed blocks
        /// remain visible and solid on return.
        MartelTemple0308FloorBlock5002Placed = 208,
        MartelTemple0308FloorBlock5003Placed = 209,
        MartelTemple0308FloorBlock5004Placed = 210,
        MartelTemple0308FloorBlock5005Placed = 211,
        MartelTemple0308FloorBlock5006Placed = 212,
        /// As the Desians threaten a school defender in burning Iselia, Genis asks Lloyd to save
        /// him.
        IseliaSchoolDesianThreatSeen = 213,
        /// The rescued defender gives two Apple Gels and one Orange Gel and points out the
        /// remaining villagers.
        IseliaSchoolDefenderRescued = 214,
        /// Lloyd and Genis examine Lloyd's wanted poster.
        TrietWantedPosterExamined = 215,
        /// The oracle points to the oasis destroyed by Efreet.
        TrietOracleRevealedRuinsLocation = 216,
        /// Genis reacts to the damage and bloodstains the Desians left behind.
        TrietDesianDamageConversationSeen = 217,
        /// The party mistakes the imprint left by the Chosen for Desian damage.
        TrietChosenCraterConversationSeen = 218,
        /// Lloyd's nighttime conversation ends with Colette's promise.
        TrietColetteNightConversationSeen = 219,
        /// Raine discusses Lloyd's exile and changing the world.
        TrietRaineExileConversationSeen = 220,
        /// Lloyd and Raine hear Genis talking in his sleep.
        TrietGenisSleepConversationSeen = 221,
        /// Lloyd notices Kratos leaving and chooses whether to follow.
        TrietKratosNightDepartureSeen = 222,
        /// Kratos warns Lloyd about weaknesses in his swordsmanship.
        TrietKratosSwordAdviceSeen = 223,
        /// Lloyd chooses to go to sleep at the inn.
        TrietNightRestChosen = 224,
        /// The party receives Lyla's letter in Izoold.
        LylasLetterReceived = 225,
        /// Max's fishing boat is the only ship still operating.
        IzooldMaxBoatRumorHeard = 226,
        PalmacostaRanchPurpleCardObtained = 227,
        /// Colette investigates a sparkle and finds the Red Card.
        PalmacostaRanchRedCardObtained = 228,
        /// Both sources of the Blue Card share this flag.
        PalmacostaRanchBlueCardObtained = 229,
        /// At Z = -150, the stone block's X coordinate determines which of two sockets it
        /// occupies. This socket restores the block at X = -1275 and Y = 75.
        TrietRuins0220Block5001AtSocketXMinus1275 = 230,
        /// The second block settles at Z = -150 and returns to its fixed socket on reentry.
        TrietRuins0220Block5002Placed = 231,
        /// Each switch lights and raises its platform when struck by fire. Lit switches stay lit
        /// on return, though entering the temple early can reset the puzzle.
        TrietRuins0220FireSwitch5020Activated = 232,
        TrietRuins0220FireSwitch5031Activated = 233,
        TrietRuins0220FireSwitch5022Activated = 234,
        TrietRuins0220FireSwitch5023Activated = 235,
        TrietRuins0220FireSwitch5024Activated = 236,
        /// In Luin, the party learns that Piccaring has the Tower of Mana key and is on a
        /// pilgrimage.
        PiccaringPilgrimageLearned = 237,
        /// After story stage 1601000, the conversation precedes the affinity check that
        /// determines whether Sheena joins.
        LuinSheenaLateRouteConversationSeen = 238,
        /// Selects the dialogue in which Sheena treats Boltzman's Book as already obtained,
        /// independently of the party's inventory.
        SheenaEncounterBoltzmanBookVariantSelected = 239,
        /// At the Tower of Mana, Kratos refuses to explain how he recognizes Sheena.
        TowerOfManaSheenaEncounterSeen = 240,
        /// The party finds the Tower of Mana entrance locked.
        TowerOfManaLockedDoorExamined = 241,
        /// Either answer to Sophia's question about Sheena leads to an invitation to speak
        /// privately at her house.
        SophiaPrivateDiscussionInvited = 242,
        /// Lloyd agrees to seek Boltzman's healing technique.
        PietroHealingRequestAccepted = 243,
        /// Clara appears alongside Neil in Palmacosta and can give three responses during the
        /// follow-up conversation.
        ClaraAtNeilFollowupEnabled = 245,
        /// Marks acquisition of the Tower of Mana key in the debug menu.
        TowerOfManaDebugKeyAcquisitionMarked = 246,
        /// Magnius orders Chocolat taken away at Palmacosta Ranch.
        ChocolatTakenByMagnius = 248,
        /// At the House of Salvation, the party hears that a unicorn may appear on the surface of
        /// Lake Umacy.
        UnicornRumorHeard = 249,
        /// The unicorn appears, but the party cannot reach it.
        LakeUmacyUnicornSighted = 250,
        /// The party learns it needs the water spirit and heads for Thoda Geyser.
        UnicornRequiresUndineLearned = 251,
        /// The party obtains the horn to heal Pietro.
        UnicornHornObtained = 252,
        /// Pastor Marche discusses the impostors and explains that the church lacks a copy of the
        /// Book of Regeneration.
        PastorMarcheRegenerationBookDiscussed = 255,
        /// Either the initial audience or the one after the ranch reveals that Dorr gave the Book
        /// of Regeneration to impostors.
        DorrRegenerationBookLossDiscussed = 256,
        /// At Hakonesia Peak, Koton recommends the paid tour of the Asgard ruins.
        KotonPassageFeeLearned = 258,
        /// The Grand Priest identifies where the Spiritua Statue is on display.
        SpirituaStatueLocationLearned = 259,
        /// At the House of Salvation, Colette talks with Sheena about her prayer to kill the
        /// Chosen.
        SheenaChurchPrayerConversationSeen = 260,
        /// The prayer conversation at the House of the Goddess has a separate flag.
        SheenaGoddessPrayerConversationSeen = 261,
        /// Sheena plays hide-and-seek with the children in Luin before speaking with Lloyd.
        SheenaLuinChildrenEncounterSeen = 262,
        /// At Balacruf, Kratos refuses to explain how he recognizes Sheena.
        BalacrufSheenaEncounterSeen = 263,
        /// The party receives the Sorcerer's Ring in Martel Temple and learns how to use it.
        SorcerersRingObtained = 264,
        /// The party learns about the steamship Isabelle and its supposedly ancient technology
        /// whether Sheena is an ally or an enemy.
        IsabelleSteamshipIntroduced = 265,
        /// Candy explains the sightseeing boat's 200 Gald fare.
        ThodaBoatFareExplained = 266,
        /// Candy recognizes the Chosen and waives the fare.
        ThodaBoatChosenRecognized = 267,
        /// After speaking with Pastor Marche, the party follows up on Dorr and the impostors
        /// according to its progress in the search for the Book of Regeneration. The book may
        /// still be missing.
        PalmacostaPastorBookFollowupHandled = 268,
        /// After Sheena falls through the Ossa trapdoor, Lloyd can suggest that she attacked the
        /// party at the inn.
        OssaInnAttackReferenceEnabled = 269,
        /// Chocolat offers a discount on a future pilgrimage tour.
        ChocolatDiscountTourOffered = 270,
        /// The way into Triet Ruins is clear once the opening animation finishes.
        TrietRuinsEntranceObstructionCleared = 271,
        /// The party examines the missing stairs and Kratos explains how they respond to the
        /// Chosen.
        ThodaRetractingStairsExamined = 272,
        /// Genis reminds Lloyd to find the party and examine Lloyd's wanted poster.
        TrietDepartureWarningSeen = 273,
        /// The offer counts even if Lloyd declines or cannot afford the 100 Gald fee and misses
        /// the fortune-teller's clue.
        TrietFortuneTellerFeeOfferSeen = 274,
        /// After the cooking lesson, Genis gives three each of Bread, Lettuce and Beef.
        CookingTutorialSuppliesReceived = 275,
        /// At rebuilding stage 600000, donations fund statues of Sheena, Lloyd and Raine in that
        /// order. Each statue and its interactions persist once built. Examining a statue has a
        /// separate flag.
        LuinSheenaStatueBuilt = 277,
        LuinLloydStatueBuilt = 278,
        LuinRaineStatueBuilt = 279,
        /// Both versions of the first conversation at Toize explain the Gnomelette's search for a
        /// potion and let the party offer or refuse it. His return to the temple is tracked
        /// separately.
        ToizeGnomelettePotionRequestIntroduced = 280,
        /// The first Gnomelette finishes the potion and leaves for the Temple of Earth.
        GnomeletteOneReturnedToTemple = 281,
        /// At Altessa's house, the second Gnomelette agrees to go home after Lloyd explains the
        /// party is looking for him.
        GnomeletteTwoReturnedToTemple = 282,
        /// The party discusses the mine and helping Presea.
        ToizeMineEntryConversationSeen = 289,
        /// Keeps part of the mine scenery in its default state on entry. Otherwise it is hidden.
        ToizeValley0412SceneryNode8Retained = 290,
        /// Regal explains the delay before the Sorcerer's Ring bomb explodes.
        ToizeBombRingExplained = 291,
        /// Both discussing how to reach the lever and activating it count as discovering the
        /// switch.
        ToizeMineCartSwitchDiscovered = 292,
        /// A bomb blast within 400 units breaks the target. Once it fades, it no longer blocks
        /// movement and stays gone on return.
        ToizeMine0413BombTarget111Destroyed = 293,
        ToizeMine0413BombTarget112Destroyed = 294,
        ToizeMine0413BombTarget113Destroyed = 295,
        ToizeMine0413BombTarget114Destroyed = 296,
        ToizeMine0413BombTarget115Destroyed = 297,
        ToizeMine0413BombTarget116Destroyed = 298,
        ToizeMine0413BombTarget117Destroyed = 299,
        ToizeMine0413BombTarget118Destroyed = 300,
        /// A second boulder run cannot start until the current run finishes or a collision stops
        /// it. Reentering the mine also resets the run.
        ToizeMineRollingBoulderActive = 301,
        /// George unlocks the mining records room in Altamira. Sheena trades Corrine's bell for
        /// the zircon shipment document.
        LezarenoMiningArchivesUnlocked = 302,
        KuchinawaDuelPromised = 303,
        /// The zircon is in the newly unlocked room next door.
        SybakZirconStorageUnlocked = 304,
        /// The rescued elf thanks the party.
        Heimdall0292ElfRescued = 305,
        /// The rescued elf thanks the party and Kratos checks whether all villagers are safe.
        Heimdall0291ElfRescued = 306,
        /// The siblings' escape, the elder's evacuation and a room transition in Heimdall share
        /// this flag.
        HeimdallSiblingsOrElderRescued = 307,
        /// Either version of the reunion awards the Mirror Shard.
        MirrorShardObtained = 308,
        SpiderFigurineObtained = 309,
        /// Either version of the reunion awards the Chipped Dagger.
        ChippedDaggerObtained = 310,
        /// The Neglected, the Fugitive and the Judged each have a separate victory flag.
        TheNeglectedDefeated = 311,
        TheFugitiveDefeated = 312,
        TheJudgedDefeated = 313,
        /// In Sybak, Kratos confronts Lloyd, warns Colette about the Key Crest and leaves the
        /// party to seek Kate.
        KratosSybakConfrontationSeen = 314,
        /// Both versions of the Ozette welcome scene advance the story to stage 11904000 after
        /// Presea awakens.
        PreseaWelcomedAfterAwakening = 315,
        /// Kratos's warnings in Meltokio and Altamira share this flag.
        KratosSacredWoodWarningSeen = 316,
        RegalInformedOfAliciasGrave = 318,
        /// A wounded guard reports Vharley's intrusion and the party enters. An alternate scene
        /// marks the confrontation at a later reveal.
        LezarenoVharleyConfrontationStarted = 319,
        /// Both sewer exits queue a scene before restoring the party to normal size. Arrival in
        /// Meltokio clears the flag and plays the scene for the current story stage.
        Meltokio0468ExitScenePending = 320,
        /// Bomb targets stay gone on return and no longer block movement.
        ToizeMine0414BombTarget111Destroyed = 321,
        /// A blast hitting any of the next three targets destroys all three.
        ToizeMine0414BombTarget112Destroyed = 322,
        ToizeMine0414BombTarget113Destroyed = 323,
        ToizeMine0414BombTarget114Destroyed = 324,
        /// Of the last four targets, the first, third and fourth break together. Hitting the
        /// second destroys the whole group.
        ToizeMine0414BombTarget115Destroyed = 325,
        ToizeMine0414BombTarget116Destroyed = 326,
        ToizeMine0414BombTarget117Destroyed = 327,
        ToizeMine0414BombTarget118Destroyed = 328,
        /// Choosing to go down selects the lower level. Going up clears the selection. The
        /// platform and its collision surface return to the selected level on entry.
        TowerOfSalvation0165LowerLevelSelected = 329,
        /// Wounded in the attack on Luin, Sheena explains the Desian raid and the villagers'
        /// abduction.
        LuinAttackAftermathIntroduced = 330,
        /// Entering the world map clears this selection. Approaching Luin from this entrance sets
        /// it before the route changes according to rebuilding progress.
        LuinWorldEntrance44Selected = 331,
        /// Skips Presea's or Regal's comment on the dais and Lloyd's identification of the
        /// Eternal Sword. The final battle readiness prompt still appears.
        FinalSwordDaisDescriptionSuppressed = 332,
        /// Turning the pinwheels in order 1, 4, 2, 3, 5 opens the seal room door. The door stays
        /// open on return.
        BalacrufMausoleum0509SealRoomDoorOpened = 333,
        /// The party discusses why the new ring ability works only in certain places.
        YmirRingAbilityExamined = 334,
        /// The party connects the ring's animal call with flowers and tree stumps.
        YmirAnimalCallingExplained = 335,
        YmirFruitObtained = 336,
        /// Without identification, the party plans to take the emergency route.
        WelgaiaIdentificationRequirementLearned = 337,
        /// The party examines the terminal and discusses the Mana Fragment needed for the
        /// emergency route.
        WelgaiaEmergencyRouteExamined = 338,
        /// The pinwheel order 5, 1, 4, 3, 2 opens the door and triggers an encounter. The trap
        /// cannot trigger again, even without a victory.
        BalacrufMausoleum0509TrapDoor201Opened = 339,
        /// The pinwheel order 1, 2, 4, 3, 5 opens the door and triggers an encounter. The trap
        /// cannot trigger again, even without a victory.
        BalacrufMausoleum0509TrapDoor202Opened = 340,
        /// On both Hima routes, Sophia explains Pietro's curse, Boltzman's healing technique and
        /// the Tower of Mana. Lloyd's promise to help is tracked separately.
        SophiaBoltzmanBookQuestExplained = 341,
        /// After his recovery in Hima, Pietro explains the Angelus Project.
        PietroHealed = 342,
        /// In Hima, the party receives Clara's key and learns that it opens the Tower of Mana.
        TowerOfManaKeyObtained = 343,
        /// Raine tells Sophia she found the healing technique but cannot use it yet.
        PietroHealingTechniqueNotMasteredExplained = 344,
        /// At the Hima lookout, the merchant describes his plans for Dragon Tours. Booking a ride
        /// is a separate conversation.
        HimaDragonToursIntroduced = 345,
        /// Lloyd proposes riding the tour operator's dragons to the Tower of Salvation.
        HimaDragonRidePlanMade = 346,
        /// Raine suggests viewing the tower from the mountain behind Hima.
        HimaTowerViewSuggested = 347,
        /// The merchant arranges three free dragons for the Chosen the next morning, even if the
        /// party never heard his plans for Dragon Tours.
        HimaDragonTransportArranged = 348,
        /// The party drops the rock to split the waterfall in Latheon Gorge.
        LatheonWaterfallRockDropped = 349,
        /// Lloyd reassures Genis during the nighttime farewells in Hima.
        HimaGenisNightConversationSeen = 350,
        /// Raine discusses Colette's transformation into an angel and sends Lloyd to her.
        HimaRaineNightConversationSeen = 351,
        /// Lloyd and Sheena discuss the two worlds and their two Chosen.
        HimaSheenaNightConversationSeen = 352,
        /// Kratos warns Lloyd against doing anything he might regret.
        HimaKratosNightConversationSeen = 353,
        /// Lloyd and Colette react to the destruction of Luin as they enter town.
        LuinDestructionWitnessed = 354,
        /// On the bridge, Genis compares Tethe'alla's supposedly thin mana with Sylvarant's.
        TetheAllaBridgeManaConversationSeen = 355,
        /// On the bridge or at Fooji, the party wonders whether declining mana or Cruxis caused the
        /// sudden appearance of monsters.
        TetheAllaMonsterAppearanceDiscussed = 356,
        /// Passing through the Sybak doorway or reuniting with Sheena hides the door. Leaving by
        /// the other exit restores it.
        Sybak0443Door6002Suppressed = 357,
        /// Genis and Raine wait apart because Heimdall bars half-elves from village facilities. The
        /// party saves its formation before they leave. Rejoining or leaving the village clears
        /// this flag.
        HeimdallHalfElvesWaitingApart = 358,
        /// After the first use, the switch skips the camera sequence and animates faster. Its
        /// current position is tracked separately.
        Meltokio0466Switch1100FirstUseSequenceSeen = 359,
        /// The correct password disengages the lock at Palmacosta Ranch.
        PalmacostaRanchPasswordAccepted = 360,
        /// The mysterious man watches Colette interact with the dog in Meltokio.
        MeltokioColetteDogEncounterSeen = 361,
        /// In Exire, Raine realizes the strange elf woman's house may be her mother's.
        VirginiasHouseLocated = 362,
        /// Virginia fails to recognize Raine and Genis during their reunion in Exire.
        VirginiaReunionSeen = 363,
        /// Exire's elder explains Virginia and Kloitz's history and offers Virginia's diary.
        VirginiasHistoryHeard = 364,
        /// The party receives Virginia's diary in Exire.
        VirginiasDiaryObtained = 365,
        /// Colette refuses to re-enter Iselia while the villagers exclude Lloyd.
        IseliaLloydEntryRefusalSeen = 366,
        /// Lloyd confronts the Desians attacking Iselia's surviving villagers.
        IseliaDesianAttackEncounterSeen = 367,
        /// Before fighting the Desians in Iselia, Genis laments losing another possible home.
        IseliaGenisLostHomeConversationSeen = 369,
        /// The party agrees to follow Ymir Forest's butterflies to find the missing child.
        YmirMissingChildRescueRequested = 370,
        /// The animals uncover the Solar Guard chest in Ymir Forest. It stays visible on return. A
        /// separate flag tracks whether the party opened it.
        YmirSolarGuardChestUncovered = 371,
        /// Once the first Gnomelette returns, the second agrees to leave Altessa's house. His
        /// arrival at the Temple of Earth is tracked separately.
        GnomeletteTwoDepartedAltessasHouse = 372,
        /// Genis reminds Lloyd about the Chosen's test and Colette's house.
        IseliaColetteHouseReminderSeen = 373,
        /// Lloyd gets a reminder to visit Genis's house before Colette's.
        IseliaGenisHouseReminderSeen = 374,
        /// The blocked bridge forces the party to return to Sybak.
        TetheAllaBridgeClosureLearned = 375,
        /// In Meltokio, the party connects the Pope and Vharley to Rodyle's experiments.
        PopeExsphereConspiracyLearned = 376,
        /// An elf in Heimdall explains that Aionis and the elves came from Derris-Kharlan.
        AionisOriginLearned = 377,
        /// At Thoda, Lloyd asks whether Colette still agrees to release the seal.
        ThodaSealReleaseConsentDiscussed = 378,
        /// In the Altamira flashback, Vharley demands the mine and reveals that Alicia was the
        /// victim of a failed Exsphere experiment. Regal's story continues after the flashback.
        RegalAliciaExsphereFlashbackSeen = 379,
        /// Cleared barriers in Gaoracchia Forest leave the path open on subsequent visits.
        GaoracchiaForest0513Barrier710Cleared = 380,
        /// For this barrier only, returning to the forest applies the cleared state to a different
        /// barrier.
        GaoracchiaForest0513Barrier713Cleared = 381,
        GaoracchiaForest0513Barrier714Cleared = 382,
        GaoracchiaForest0513Barrier715Cleared = 383,
        GaoracchiaForest0512Barrier710Cleared = 384,
        GaoracchiaForest0514Barrier720Cleared = 385,
        GaoracchiaForest0515Barrier710Cleared = 386,
        GaoracchiaForest0515Barrier712Cleared = 387,
        GaoracchiaForest0515Barrier713Cleared = 388,
        GaoracchiaForest0513Barrier711Cleared = 389,
        GaoracchiaForest0513Barrier712Cleared = 390,
        GaoracchiaForest0515Barrier711Cleared = 391,
        GaoracchiaForest0514Barrier721Cleared = 392,
        /// The party learns how to feed Kirima to the flowers in Latheon Gorge. This unlocks the
        /// feeding menu before any fruit is used.
        LatheonFlowerFeedingIntroduced = 393,
        /// Entering from below selects the lower flower arrangement and its flight path. Entering
        /// from above clears this flag.
        LatheonGorge0492LowerFlightLayoutActive = 394,
        /// Returning from the upper route selects the upper flower and flight layout. The lower and
        /// middle exits clear this selection.
        LatheonGorge0492UpperEntrySelected = 395,
        /// Lloyd and Genis call their journey a pilgrimage and accept the caravan's hospitality.
        /// The residents remember them on later visits.
        NovaCaravanEarlyHospitalityReceived = 396,
        /// The Papal Knights complain about Bryant's traps. Zelos recognizes them and Lloyd urges
        /// the party to run. Later visits give only a short warning.
        ToizeMinePapalKnightsEncounterSeen = 397,
        /// The ring's Mana mode removes each target it hits and leaves a persistent mana effect.
        IseliaRanch0194ManaTarget730Activated = 398,
        IseliaRanch0194ManaTarget731Activated = 399,
        /// The two targets disappear together when hit in Mana mode.
        IseliaRanch0194ManaTarget732And733Activated = 400,
        /// The lift starts at the party's arrival level. Rising to Z 300 sets this flag and
        /// descending to Z -600 clears it.
        IseliaRanch0194LiftAtUpperLevel = 401,
        /// Each of the eight targets here responds independently to the ring's Mana mode.
        IseliaRanch0196ManaTarget730Activated = 402,
        IseliaRanch0196ManaTarget731Activated = 403,
        IseliaRanch0196ManaTarget732Activated = 404,
        IseliaRanch0196ManaTarget733Activated = 405,
        IseliaRanch0196ManaTarget734Activated = 406,
        IseliaRanch0196ManaTarget735Activated = 407,
        IseliaRanch0196ManaTarget736Activated = 408,
        IseliaRanch0196ManaTarget737Activated = 409,
        /// Suppresses the first trigger on entry to Latheon Gorge, allowing the second to appear
        /// unless it too is suppressed.
        LatheonGorge0492Record4025Suppressed = 410,
        /// Suppresses the second trigger on entry to Latheon Gorge. It can appear only when the
        /// first is suppressed.
        LatheonGorge0492Record4026Suppressed = 411,
        /// The party identifies Kirima and suggests collecting some before picking any fruit.
        LatheonKirimaPlantIntroduced = 412,
        /// The party identifies Amango and considers its uses despite the flowers' preference for
        /// Kirima. Picking the fruit is a separate action.
        LatheonAmangoPlantIntroduced = 413,
        /// The party can receive an Exsphere Shard at either Dirk's or Altessa's house.
        ExsphereShardObtained = 414,
        /// At Hakonesia, a freed captive reports seeing someone like Chocolat sent to Iselia Human
        /// Ranch. The party decides to wait for a chance to rescue her.
        ChocolatsIseliaRanchLocationLearned = 415,
        /// After the first intrusion at the Triet inn, Lloyd describes the stranger and Raine warns
        /// the group. Sheena denies involvement if present. Later incidents get a shorter reaction.
        TrietInnIntruderIncidentSeen = 416,
        /// At the Triet inn, this flag marks an upcoming intrusion. The first is guaranteed and
        /// later ones are random. The incident clears the flag.
        TrietInnIntruderScenePending = 417,
        /// At either the Asgard or Palmacosta inn, Colette screams and says she struck a stranger
        /// who approached her. The flag clears before the party returns to reception.
        ColetteInnIntruderScenePending = 418,
        /// During a random night incident in Luin, Kratos says their visitor was hardly a threat.
        /// The flag clears before the party returns to reception.
        LuinKratosIntruderScenePending = 419,
        /// Neil discusses the freed captives and asks the party to keep Dorr's betrayal quiet.
        /// Whatever their answer, they wish the Acting Governor-General luck.
        NeilActingGovernorConversationSeen = 420,
        /// Only the first of these evening conversations at Dirk's house grants affinity. Accepting
        /// Colette's good-night offer gives +120. Talking to Genis or Raine gives +60, and talking
        /// to Kratos gives +180. Conversations can still repeat.
        DirksHouseFirstEveningAffinityBonusClaimed = 421,
        /// At rebuilding stages 400000 through 499999, Pietro thanks the party for rebuilding Luin
        /// and proposes expanding it as a sign of resistance. His final thanks are separate.
        LuinExpansionPlanExplained = 422,
        /// The blue block locks into the socket at (-2475, 525, -10) and stays there on return.
        BalacrufMausoleum0508Block5000Placed = 423,
        /// The blue block locks into the socket at (1275, 3525, -10) and stays there on return.
        BalacrufMausoleum0508Block5001Placed = 424,
        /// Pressing the wall switch stops the boulders. Toggling it again restarts the trap.
        ToizeMineBoulderTrapDisabled = 425,
        /// During the first chase, Lloyd dodges the boulder, Zelos complains and Regal explains the
        /// wall switch. Later chases skip the introduction.
        ToizeMineBoulderTrapIntroduced = 427,
        /// The boulder crushes Bacura, leaving wreckage and exposing the Evil Eye. The wreckage
        /// persists on return. A separate flag tracks the pickup.
        ToizeMineBacuraDestroyed = 429,
        /// Kirima makes each Latheon flower blow air. Feeding it Amango stops the wind, except
        /// where the flower refuses the fruit.
        LatheonGorge0492Flower3000Blowing = 430,
        LatheonGorge0492Flower3001Blowing = 431,
        LatheonGorge0492Flower3002Blowing = 432,
        /// This flower refuses Amango.
        LatheonGorge0492Flower3003Blowing = 433,
        LatheonGorge0492Flower3004Blowing = 434,
        LatheonGorge0492Flower3005Blowing = 435,
        LatheonGorge0492Flower3006Blowing = 436,
        LatheonGorge0492Flower3007Blowing = 437,
        /// This flower refuses Amango.
        LatheonGorge0492Flower3008Blowing = 438,
        LatheonGorge0492Flower3009Blowing = 439,
        /// This flower refuses Amango.
        LatheonGorge0492Flower3010Blowing = 440,
        LatheonGorge0492Flower3011Blowing = 441,
        /// Each bubble flight flag stays active only during its stretch of the flight.
        LatheonGorge0492BubbleFlightSegment12Active = 442,
        LatheonGorge0492BubbleFlightSegment13Active = 443,
        LatheonGorge0492BubbleFlightSegment14Active = 444,
        LatheonGorge0493Flower3000Blowing = 445,
        LatheonGorge0493Flower3001Blowing = 446,
        LatheonGorge0493Flower3002Blowing = 447,
        LatheonGorge0493BubbleFlightSegment3Active = 448,
        /// This flower refuses Amango.
        LatheonGorge0494Flower3000Blowing = 449,
        LatheonGorge0494Flower3001Blowing = 450,
        LatheonGorge0494Flower3002Blowing = 451,
        /// This flower refuses Amango.
        LatheonGorge0494Flower3003Blowing = 452,
        LatheonGorge0494Flower3004Blowing = 453,
        LatheonGorge0494Flower3005Blowing = 454,
        LatheonGorge0494Flower3006Blowing = 455,
        /// This flower refuses Amango.
        LatheonGorge0494Flower3007Blowing = 456,
        LatheonGorge0494BubbleFlightSegment8Active = 457,
        LatheonGorge0494BubbleFlightSegment9Active = 458,
        LatheonGorge0494BubbleFlightSegment10Active = 459,
        /// These two flowers refuse Amango.
        LatheonGorge0498Flower3000Blowing = 460,
        LatheonGorge0498Flower3001Blowing = 461,
        LatheonGorge0498Flower3002Blowing = 462,
        /// This flower refuses Amango.
        LatheonGorge0498Flower3003Blowing = 463,
        /// The first four flowers here refuse Amango.
        LatheonGorge0495Flower3000Blowing = 464,
        /// A flower in another room shares this state.
        LatheonGorge0495Flower3001Blowing = 465,
        LatheonGorge0495Flower3002Blowing = 466,
        LatheonGorge0495Flower3003Blowing = 467,
        LatheonGorge0495Flower3004Blowing = 468,
        /// This flower refuses Amango.
        LatheonGorge0495Flower3005Blowing = 469,
        LatheonGorge0495Flower3006Blowing = 470,
        LatheonGorge0495Flower3007Blowing = 471,
        /// These two flowers refuse Amango.
        LatheonGorge0495Flower3008Blowing = 472,
        LatheonGorge0495Flower3009Blowing = 473,
        LatheonGorge0495Flower3010Blowing = 474,
        /// These three flowers refuse Amango.
        LatheonGorge0495Flower3011Blowing = 475,
        LatheonGorge0495Flower3012Blowing = 476,
        LatheonGorge0495Flower3013Blowing = 477,
        /// This stretch of the bubble flight depends on a flower in another room. The flag clears
        /// when the flight leaves this stretch.
        LatheonGorge0495BubbleFlightSegment14Active = 478,
        LatheonGorge0495BubbleFlightSegment15Active = 479,
        LatheonGorge0495BubbleFlightSegment16Active = 480,
        /// This flower refuses Amango.
        LatheonGorge0497Flower3000Blowing = 481,
        LatheonGorge0497Flower3001Blowing = 482,
        LatheonGorge0497Flower3002Blowing = 483,
        /// This flower refuses Amango.
        LatheonGorge0497Flower3003Blowing = 484,
        LatheonGorge0497BubbleFlightSegment4Active = 485,
        LatheonGorge0497BubbleFlightSegment5Active = 486,
        LatheonGorge0497BubbleFlightSegment6Active = 487,
        LatheonGorge0497BubbleFlightSegment7Active = 488,
        LatheonGorge0497BubbleFlightSegment8Active = 489,
        /// Activating all 13 tiles opens the route. The grid stays solved and inactive on return.
        IslandRanch0226TileGrid500Solved = 490,
        /// Activating all 28 tiles opens the route. The grid stays solved and inactive on return.
        IslandRanch0226TileGrid400Solved = 491,
        /// The attendant at checkpoint 14 gives a voucher that takes no inventory slot. The Wonder
        /// Chef collects it before the quiz. Restarting the route also clears it.
        PalmacostaOrienteeringVoucherHeld = 492,
        /// The Flanoir merchant explains Celsius' Tear or asks for it if the party already has it.
        /// Either answer unlocks guidance about Penguinist Gloves elsewhere.
        CelsiusTearMerchantIntroductionSeen = 493,
        /// Using Celsius' Tear freezes the lake, opens the crossing and advances the pact quest to
        /// stage 2000. The lake stays frozen on return.
        TempleOfIceLakeFrozen = 494,
        /// The main door opens once all three locks are disengaged.
        IslandRanch0230Lock1Disengaged = 495,
        IslandRanch0230Lock2Disengaged = 496,
        IslandRanch0230Lock3Disengaged = 497,
        /// The earthquake topples the obstacle. The path stays clear on return.
        TempleOfEarth0235Obstacle1300Collapsed = 498,
        /// The earthquake opens this passage. It remains clear on return.
        TempleOfEarth0235Passage1306Cleared = 499,
        /// The earthquake collapses the obstacle. It remains in its fallen position on return.
        TempleOfEarth0235Obstacle1301Collapsed = 500,
        /// After the first ring change, Lloyd and Raine discuss what blue electricity can destroy.
        TempleOfLightningBlueElectricityExplanationSeen = 502,
        /// After the switch shocks Lloyd, Raine explains that lightning strikes higher ground. This
        /// requires Raine and Sheena at story stage 12101000.
        TempleOfLightningLightningRodExplanationSeen = 503,
        /// After a shock from the water or a press of the rod switch, Raine and Presea explain the
        /// higher lightning rod.
        TempleOfLightningElectrifiedWaterExplanationSeen = 504,
        /// The lead character comments on the dark walkway before the game explains how to hang on
        /// with the A Button.
        TempleOfLightningDarkPathExplanationSeen = 505,
        /// An escort from Palmacosta to Hakonesia Peak or the House of Salvation sets this flag
        /// until the arrival scene.
        PalmacostaEscortArrivalPending = 507,
        /// The food peddler's escort sets this flag in either direction between Luin and Hima. The
        /// arrival scene clears it.
        LuinHimaEscortArrivalPending = 508,
        /// On the return to Balacruf during Sylph's pact quest, the party discusses the earthquake
        /// and the flow of mana. The conversation clears this flag.
        BalacrufEarthquakeConversationPending = 510,
        /// The receptionist invites Lloyd to meet a companion on the rear terrace. Once he chooses
        /// whom he expects, both exits lead to the meeting.
        Meltokio0401TerraceInvitationReceived = 513,
        /// During Luin rebuilding stages 1000 through 2999, this flag is set 100 ticks after the
        /// animation begins. Returning restores the final pose.
        LuinATrapAnimationPlayed = 514,
        /// During Luin rebuilding stages 1000 through 2999, this flag is set before the dust
        /// appears and the animation begins. Returning restores the final pose.
        LuinBTrapAnimationStarted = 515,
        /// The Temple of Ice introduces the ring's freezing ability before switching to ice mode.
        IceRingIntroductionSeen = 516,
        /// At Thoda, the party learns how to shoot water over long distances with the ring.
        WaterRingIntroductionSeen = 517,
        /// Lloyd and Genis discuss wind mode the first time they activate it at Balacruf.
        WindRingIntroductionSeen = 518,
        /// The first use of sunlight mode in Gaoracchia Forest introduces the ring's new ability.
        SunlightRingIntroductionSeen = 519,
        SavePointTutorialSeen = 520,
        /// At Sylvarant Base, either answer dismisses the Memory Gem tutorial prompt.
        MemoryGemTutorialPromptDismissed = 521,
        /// A frightened boy in Heimdall tells Lloyd he refuses to evacuate without his sister.
        HeimdallMissingSisterRequestHeard = 522,
        /// The girl says she cannot find her brother. This changes her later dialogue. The escort
        /// begins only after the party finds him.
        HeimdallMissingBrotherRequestHeard = 523,
        /// Once the party finds her brother, the girl asks Lloyd to lead her out. She follows him
        /// until they reunite.
        HeimdallSisterFollowing = 524,
        /// Before the Kratos duel, Lloyd tells Colette he is ready for bed.
        HeimdallColetteGoodNightAccepted = 525,
        /// When Lloyd declines to go to bed before the duel, Colette reassures him with her good
        /// luck and optimism.
        HeimdallColetteReassuranceConversationSeen = 526,
        /// At story stage 22402000, Genis shows Lloyd Mithos's Cruxis Crystal and warns him against
        /// doing anything he might regret.
        HeimdallGenisMithosCrystalConversationSeen = 527,
        /// When Lloyd asks to leave Heimdall, Raine reminds him that Kratos is waiting. Their
        /// conversation about his decision is separate.
        HeimdallRaineLeaveVillageReminderSeen = 528,
        /// Raine discusses releasing Origin and preparing to kill Kratos. Lloyd says he will decide
        /// that night.
        HeimdallRaineKratosDecisionConversationSeen = 529,
        /// Sheena tries to cheer Lloyd up about a father and son fighting to the death. Lloyd
        /// promises to think carefully.
        HeimdallSheenaKratosDuelConversationSeen = 530,
        /// Zelos criticizes Kratos and shares his magic words, "Whatever will be, will be."
        HeimdallZelosMagicWordsConversationSeen = 531,
        /// Presea wonders whether saving the world defies nature and encourages Lloyd to follow his
        /// beliefs.
        HeimdallPreseaChooseYourPathConversationSeen = 532,
        /// Regal discusses the choice between what Lloyd wants and what he must do.
        HeimdallRegalDesireOrDutyConversationSeen = 533,
        /// While seeking the Tower Key, Lloyd notices a commotion outside Hima's inn. This enables
        /// the next scene. The key comes later.
        HimaInnCommotionNoticed = 534,
        /// At Zelos's house, Genis stammers that Presea is pretty and she returns the compliment.
        /// Later conversations are brief and embarrassed.
        MeltokioGenisPreseaComplimentSeen = 535,
        /// The chosen companion rejoins the party in Derris-Kharlan. All eight companions share
        /// this flag.
        DerrisKharlanCompanionRescued = 536,
        /// At the Tower of Salvation, the rescued companion describes how the crystal lost its hold
        /// on them. All eight companions share this flag.
        TowerOfSalvationCompanionRescued = 537,
        /// After the party defeats the otherworldly warriors, the Monster List records Garr, Farah
        /// and Meredy.
        ColiseumCameoTeamDefeated = 539,
        /// After paying for a room and choosing a night out in Altamira, the party gets a special
        /// greeting on its next hotel visit. The greeting clears this flag.
        AltamiraNightOutReturnPending = 540,
        /// Raising the lift sets this flag and lowering it clears it. At the upper control, the
        /// party notices a burnt smell.
        TetheAllaBase0253LiftRaised = 542,
        /// The block stays at (75, 1275, 900) once placed, even after the party leaves and returns.
        TetheAllaBase0253Block330Placed = 543,
        /// The ring's electric orb activates this target, changing its animation and the lift
        /// controls.
        TetheAllaBase0254OrbTarget45Activated = 544,
        /// Winning the encounter reveals the Past Stone chest. The party must open it to receive
        /// the stone.
        DerrisKharlanPastStoneChestRevealed = 545,
        /// Winning the encounter reveals the Future Stone chest. The party must open it to receive
        /// the stone.
        DerrisKharlanFutureStoneChestRevealed = 546,
        /// The party learns how Efreet's hellfire destroyed old Triet.
        TrietEfreetHistoryHeard = 547,
        /// At the Past Stone door, the party reads the inscription about anger, fire and lightning.
        DerrisKharlanPastDoorInscriptionRead = 548,
        /// At the Future Stone door, the party reads the inscription about earth, wind, water and
        /// light.
        DerrisKharlanFutureDoorInscriptionRead = 549,
        /// At the Tower of Mana, the party hears a suggestion to look for Professor Nova near his
        /// hometown of Asgard.
        NovaSearchSuggested = 550,
        /// Returning to Mizuho for the Kuchinawa duel without Zircon earns a rebuke from Sheena.
        /// Only the first such visit costs 180 affinity.
        MizuhoMissingZirconAffinityPenaltyApplied = 551,
        /// Using the Vinheim Key opens the double door. It stays unlocked on return.
        DerrisKharlanVinheimDoorUnlocked = 552,
        /// Receiving Boltzman's Book at the Tower of Mana sets this flag only at angel stage 301,
        /// during Colette's crisis after the fourth seal.
        BoltzmansBookObtainedDuringAngelCrisis = 553,
        /// At Lake Umacy, acquiring the Unicorn Horn also sets this flag if Colette is at angel
        /// stage 301 after the fourth seal.
        UnicornHornObtainedDuringAngelCrisis = 554,
        /// Dirk introduces his customization service and asks what to customize.
        DirkCustomizationIntroduced = 555,
        /// On the early Luin route, this flag is set just before Sheena joins the party. The later
        /// route tracks her conversation separately.
        SheenaJoinedOnEarlyLuinRoute = 556,
        /// At story stage 22802000 or 22904000, the chosen companion guides Lloyd through Mithos's
        /// memory. Returning to Derris-Kharlan or the Tower of Salvation starts the aftermath
        /// dialogue and clears this flag.
        MithosMemoryReturnPending = 557,
        /// Altessa offers customization as repayment.
        AltessaCustomizationIntroduced = 558,
        /// The House of Salvation unlocks long-range mode around Iselia even if the party declines
        /// the optional explanations.
        IseliaLongRangeModeIntroduced = 559,
        /// When Lloyd notices the boulder, the party discusses the mine's special item on the early
        /// route or recalls blowing up the previous boulder on the later route.
        ToizeMineBlockingBoulderNoticed = 560,
        /// Outside story stage 10409000, both crossing scenes check whether the party has entered
        /// the bridge. The location caption tracks visits separately.
        TetheAllaBridge0076Entered = 561,
        /// At story stage 22802000, the reunion with any Flanoir companion after Mithos's memory
        /// prevents the memory scene from repeating on re-entry.
        DerrisKharlanCompanionRescueConversationSeen = 562,
        /// Entering Mithos's memory from Derris-Kharlan sets the return destination there for any
        /// of the eight companions. The default destination is the Tower of Salvation.
        MithosMemoryDerrisKharlanReturnSelected = 563,
        /// Lloyd remarks once that the raised bridge cannot be crossed.
        TetheAllaRaisedBridgeCommentSeen = 565,
        /// After the rescue request, the party spots the unreachable Ymir Fruit and dangerous fish.
        /// They consider asking the little fish for help.
        YmirFruitFishHelpHintSeen = 566,
        /// On first seeing the fish, Lloyd wonders whether it is guarding its territory.
        YmirTerritorialFishNoticed = 567,
        /// The wind ring toggles each target and its light. Both must be active to open the
        /// entrance gate. Active targets light up again on re-entry.
        BalacrufMausoleum0508WindTarget3006Active = 568,
        BalacrufMausoleum0508WindTarget3007Active = 569,
        /// Before the party enters Torent Forest, Heimdall's elder explains Kratos's search for
        /// Aionis and reminds Lloyd of his ninth companion.
        HeimdallElderAionisConversationSeen = 570,
        /// The first time the floor tilts, the party learns it needs a counterweight. Later tilts
        /// skip this explanation.
        TowerOfSalvationTiltingFloorIntroduced = 571,
        /// When Lloyd admits he is lost, Sheena explains that Meltokio, the Imperial City, lies
        /// north of Fooji.
        FoojiMeltokioDirectionsHeard = 572,
        /// The positions of the three rods determine where lightning strikes and persist on return.
        TempleOfLightning0475Rod4111Raised = 573,
        TempleOfLightning0475Rod4112Raised = 574,
        TempleOfLightning0475Rod4113Raised = 575,
        /// Lightning from the raised rod launches and destroys the obstacle, permanently clearing
        /// the path.
        TempleOfLightning0475Obstacle4220Destroyed = 576,
        /// Matching ring electricity destroys each block and lowers the rest of the stack. The new
        /// positions persist on return.
        TempleOfLightning0475StackBlock305Destroyed = 577,
        TempleOfLightning0475StackBlock315Destroyed = 578,
        TempleOfLightning0475StackBlock323Destroyed = 579,
        /// Destroying the last block lowers the rod and opens the approach to Volt. The approach
        /// remains available on return until the pact is complete.
        TempleOfLightning0475VoltApproachEnabled = 580,
        /// At height 0, this rod intercepts lightning before it reaches the other two. Lowering
        /// the rod to -230 clears this flag.
        TempleOfLightning0476Rod102Raised = 581,
        /// Lightning through the rod that drops from its support powers the apparatus. The
        /// connected machine starts running and can be heard in the next room.
        TempleOfLightningMachineryPowered = 582,
        /// After landing, the rod can be raised to 0 or lowered to -230. Raising it can power the
        /// apparatus if the higher-priority rod is down.
        TempleOfLightning0476Rod106Raised = 583,
        /// The machine strikes and destroys the obstacle, leaving the passage clear on later
        /// visits.
        TempleOfLightning0477Obstacle700Removed = 584,
        /// Lloyd, Raine and Genis discuss the newly powered machine once. Later visits go
        /// straight to its controls.
        TempleOfLightningPoweredMachineConversationSeen = 585,
        /// Its switch raises the rod to 0 or lowers it to -230. With both other rods down,
        /// lightning can electrify the water.
        TempleOfLightning0476Rod101Raised = 586,
        /// Matching electricity destroys the support. The rod lands at (1981, 2188, 450) and its
        /// switch becomes usable.
        TempleOfLightning0476Rod106Landed = 587,
        /// Each socket records its block separately. At Z = -150 the block stays in the socket at
        /// (-1275, 75) on later visits.
        TrietRuins0220Block5000AtSocketXMinus1275 = 588,
        /// Either block stays in the socket at (-1125, 75) after settling at Z = -150.
        TrietRuins0220Block5000AtSocketXMinus1125 = 589,
        TrietRuins0220Block5001AtSocketXMinus1125 = 590,
        /// Nova records the requirements for meeting Aska.
        NovaAskaRequirementsRecorded = 591,
        /// Either speaker in Welgaia can start this one-time discussion of reversing mana flow,
        /// sustaining the Great Seed and Yggdrasill's planned Age of Half-elves.
        WelgaiaManaManagementConversationHeard = 592,
        /// The World Prolongation Project entry describes how the world was split to limit
        /// prosperity. Reading only the Derris-Kharlan entry leaves this flag clear.
        WelgaiaWorldProlongationDataRead = 593,
        /// The Eternal Sword entry describes its pact with Origin and its power over time and
        /// space. The terminal tracks each required entry separately.
        WelgaiaEternalSwordDataRead = 594,
        /// After reading both entries, Lloyd calls the information mind-numbing and Raine urges
        /// the party to leave. The emergency route shares this conclusion.
        WelgaiaDataBankConclusionSeen = 595,
        /// The camera angle inside the Tower of Salvation depends on which entrance the party
        /// used. Using this entrance clears the other entrance flag.
        TowerOfSalvationEnteredVia0147 = 596,
        /// The route back from the tower interior depends on which entrance the party used. Using
        /// this entrance clears the other entrance flag.
        TowerOfSalvationEnteredVia0148 = 597,
        /// Luin's pastor says a monster has the Tower Key. The Light Seal and Desian Orb routes
        /// can start the Clara and the Key synopsis here. The hint determines which synopsis
        /// entry Hima updates.
        LuinTowerKeyMonsterHintRecorded = 598,
        /// The gate chimes only the first time it opens. The two wind targets determine whether
        /// it stays open.
        BalacrufMausoleum0508GateOpeningChimePlayed = 599,
        /// At story stage 11301000, entering Mizuho through the front prompts the guard to drive
        /// the party out. This clears the flag and prompts Orochi's hint.
        MizuhoGuardRejectionPending = 600,
        /// After the guard refuses entry, Orochi points out the hidden door in the wall to his
        /// right. Giving the hint clears this flag.
        MizuhoOrochiHiddenDoorHintPending = 601,
        /// Both ring changers unlock more types of electricity based on which stations the party
        /// has used. Changing modes preserves this history.
        TempleOfLightning0476RingChanger400Used = 602,
        /// Using this station also helps unlock more types of electricity at both ring changers.
        TempleOfLightning0476RingChanger410Used = 603,
        /// In Luin, the party learns that Pietro escaped from the ranch to Hima. Either the party
        /// discussion or a resident's directions unlock the peddler escort.
        PietrosHimaLocationLearned = 604,
        /// After monsters appear in Tethe'alla, the captain denies the wanted party entry to
        /// Meltokio, apologizes to Zelos and Presea and urges them to hide.
        MeltokioWantedPartyGateWarningSeen = 605,
        /// During the Latheon ascent, Zelos complains about the climb, Presea criticizes him and
        /// Colette encourages everyone to keep going.
        LatheonAscentEncouragementConversationSeen = 606,
        /// Discussing the hidden cave while the waterfall still flows changes the conversation
        /// after the party splits the waterfall.
        LatheonHiddenCaveDiscussionSeen = 607,
        /// Accepting the merchant's request earns 5,000 Gald. The merchant leaves and the party
        /// keeps Celsius' Tear.
        CelsiusTearMerchantRewardReceived = 608,
        /// Regal explains that ordinary attacks cannot harm the spinning Naploosa Bacura and
        /// suggests a powerful impact.
        ToizeMineBacuraExplained = 609,
        /// In Dorr's empty room, Colette hears voices below and Kratos directs the party to the
        /// basement. This conversation happens only once.
        DorrMansionBasementVoicesHeard = 610,
        /// Kilia nearly mentions reporting to "Pro..." before asking to see the Chosen's wings
        /// again. The first request counts even if Dorr interrupts.
        KiliaAngelWingsRequestSeen = 611,
        /// If the boulder hits the player, it cannot hit the Bacura on the same attempt.
        /// Returning by ladder or starting another attempt clears the flag.
        ToizeMineBoulderHitPlayerThisRun = 612,
        /// After the discussion about separating the worlds, Gnome pact stage 50000 enables the
        /// earthquake conversation at the temple exit. The conversation advances the quest and
        /// leaves this flag set.
        TempleOfEarthExitEarthquakeRequested = 613,
        /// After either victory or defeat against Gnome, returning to the arena hides the arena
        /// scenery and clears this flag. Pact completion is tracked separately.
        TempleOfEarthArenaReloadPending = 614,
        /// At rebuilding stage 600000, Pietro thanks the party, credits Luin's residents and sets
        /// out to help other Desian victims.
        LuinRebuildingCompletionThanksHeard = 615,
        /// Moving the linked block to Y = -1245 clears the obstruction permanently.
        TempleOfDarkness0126Block3001Removed = 616,
        /// When the block reaches (-975, -1475), the small Shadow moves past it and the block
        /// returns to its place. The Shadow stays free on later visits.
        TempleOfDarknessShadow2304ReleasedFromBlock = 617,
        /// When the small Shadow reaches Y >= -789, it moves to Y = -496 and resumes following.
        /// Later visits restore its new position.
        TempleOfDarknessShadow2302MoveSequenceSeen = 618,
        /// Once all five small Shadows pass Z = -3765, they appear near Z = -4942 on later
        /// visits. Reaching the final seal is a later milestone.
        TempleOfDarkness0127FiveShadowsDescended = 619,
        /// Fully shifting both linked blocks disables their earlier interactions permanently.
        /// Their current positions are tracked separately.
        TempleOfDarknessLinkedBlocksFullyShiftedOnce = 620,
        /// Crossing the lower passage disables both of its block interactions on later visits.
        TempleOfDarkness0126LowerBlockTrigger5004Crossed = 621,
        /// Each small Shadow moves to the gathering point at X <= -684 and Z <= -1800. Later
        /// visits restore the Shadows gathered so far. Gathering all five advances the quest to
        /// stage 32500.
        TempleOfDarknessShadow2301Gathered = 623,
        TempleOfDarknessShadow2302Gathered = 624,
        TempleOfDarknessShadow2303Gathered = 625,
        TempleOfDarknessShadow2304Gathered = 626,
        TempleOfDarknessShadow2305Gathered = 627,
        /// Kratos thanks Dirk for raising Lloyd and changing his way of life. Dirk replies that
        /// he is Lloyd's father too. Either interaction can start this conversation.
        DirkKratosFatherhoodConversationSeen = 628,
        /// Lloyd tries the vending machine at the Sylvarant Base and realizes it sells items.
        /// This introduction plays once.
        SylvarantBaseVendingMachineIntroduced = 629,
        /// At story stage 1207000, the morning audio fade at the Triet inn plays only once.
        TrietInnMorningAudioFadeApplied = 630,
        /// After the Luin rescue, Sheena promises to repay her debt and leaves despite Colette's
        /// concern. This also skips her later solitary prayer if she has yet to join.
        LuinSheenaRescueFarewellSeen = 631,
        /// After the attack on Altessa at story stage 21904000, Raine leaves to treat the
        /// wounded. The eight formation slots and leader are saved only on the first visit.
        AltessaRecoveryPartyPrepared = 632,
        /// Donations have reached the current goal for rebuilding Luin.
        LuinDonationGoalReached = 633,
        /// Lloyd can tell Koton the Book of Regeneration is no longer needed, or Raine can read
        /// the seal locations after all seals are released. Either conversation counts.
        KotonLateBookConversationHandled = 634,
        /// Asgard's mayor refuses Raine permission to study the ruins, blames a local scholar for
        /// hurting tourism and directs her to Linar.
        AsgardRuinsResearchPermissionRefused = 635,
        /// On the early ranch route, the introduction to Luin's destruction plays only once,
        /// before the wounded Sheena explains what happened.
        LuinEarlyAftermathIntroductionSeen = 636,
        /// Raine or Genis tells Lloyd that the machine controls the apparatus. Lloyd reacts and
        /// the others ask whether he said something.
        SylvarantBaseMachineControlConversationSeen = 637,
        /// Each of the first six blocks sinks to Z = -150 in its slot. Placed blocks stay in
        /// their slots and disappear from the room where they could be moved.
        DerrisKharlan0135Block3000Placed = 638,
        DerrisKharlan0135Block3001Placed = 639,
        DerrisKharlan0135Block3002Placed = 640,
        DerrisKharlan0135Block3003Placed = 641,
        DerrisKharlan0135Block3004Placed = 642,
        DerrisKharlan0135Block3005Placed = 643,
        /// The last two blocks sink to Z = -32 and also stay in place. Both must be in their
        /// slots to open the passage.
        DerrisKharlan0135Block3006Placed = 644,
        DerrisKharlan0135Block3007Placed = 645,
        /// Dorr greets the Chosen and thanks her for saving people from the Desians. Kilia's
        /// dialogue changes depending on whether Dorr joins in.
        DorrRanchRescueThanksIntroduced = 646,
        /// After Dorr reassures a child, Palmacosta residents describe his resistance to the
        /// Desians and how he raised Kilia alone. Lloyd and Colette praise the city.
        DorrPublicReputationIntroduced = 647,
        /// Janet sings the childhood song Presea taught her and explains its significance.
        /// Leaving immediately skips this conversation.
        JanetChildhoodSongHeard = 648,
        /// The Balacruf pastor hands over the Tower Key and advances the Boltzman quest. Later
        /// visits use his farewell.
        TowerKeyReceivedFromBalacrufPastor = 650,
        /// After the Sylph pact, people outside Balacruf react to the earthquake until the party
        /// leaves.
        BalacrufEarthquakeReactionsPending = 651,
        /// Planting the Blue Seed consumes it and starts growth at quest stage 1200. The fish's
        /// route depends on whether the seed has been planted.
        YmirBlueSeedPlanted = 653,
        /// Planting the White Seed consumes it and starts growth at quest stage 1500.
        YmirWhiteSeedPlanted = 654,
        /// Lloyd chooses Genis, Raine or Sheena to ride with him from Hima. The chosen
        /// companion joins him on arrival at the Tower of Salvation.
        HimaDragonCompanionGenisChosen = 655,
        HimaDragonCompanionRaineChosen = 656,
        HimaDragonCompanionSheenaChosen = 657,
        /// Lloyd tells Raine he is ready for the Tower of Salvation and proceeds to the dragon
        /// departure area.
        HimaTowerDepartureConfirmed = 658,
        /// At story stage 2302000, Lloyd notices the bodies and Raine suggests the coffins
        /// contain Chosen who failed regeneration.
        TowerOfSalvationFailedChosenCoffinsExplained = 659,
        /// Reaching Wonder Chef in the word chain awards a Spirit Bottle only once.
        SalvationWordChainRewardReceived = 660,
        /// The first quake startles the party and Raine explains that the ring could reshape the
        /// dungeon.
        EarthquakeRingIntroduced = 661,
        /// At Iselia Ranch, Lloyd notices the ring's warm light. Kratos explains that releasing
        /// too much of one's mana causes exhaustion.
        ManaRingIntroduced = 662,
        /// After a resident discourages a reunion with Virginia, Raine asks Lloyd to find her.
        /// This opens the search with Exire's elder.
        ExireVirginiaSearchRequested = 663,
        /// After acquiring Virginia's diary, Raine learns Virginia has fled. Lloyd and Genis
        /// reassure her that they will meet again.
        ExireVirginiaDepartureAfterDiarySeen = 664,
        /// If the search is underway but the party has yet to find Virginia's house late in the
        /// story, Raine learns that Virginia fled and says she abandoned them again.
        ExireVirginiaDepartureBeforeReunionSeen = 665,
        /// Matching ring electricity destroys each of these blocks permanently, leaving the way
        /// clear on later visits.
        TempleOfLightning0475Block303Destroyed = 667,
        TempleOfLightning0475Block313Destroyed = 668,
        TempleOfLightning0475Block314Destroyed = 669,
        /// Pastor Marche asks Colette about regeneration and wishes her luck. After her hesitant
        /// reply he skips this greeting on later visits.
        PastorMarcheLateGreetingSeen = 670,
        /// Zelos dies at the Tower of Salvation after asking the party to destroy his Cruxis
        /// Crystal. His death enables Seles's revenge challenge.
        ZelosDied = 671,
        /// Raine explains once, at either ranch, that a refresher is a magitechnology healing
        /// machine. Only the Palmacosta scene includes immediate use.
        RefresherHealingMachineExplained = 672,
        /// After the advanced solo Coliseum match, Seles and Tokunaga hurry in, spot Zelos and
        /// leave. This enables Seles's later challenge.
        MeltokioSelesMatchArrivalSeen = 673,
        /// Declining the Flanoir merchant's initial request still leaves the option to accept by
        /// speaking to the merchant again.
        CelsiusTearMerchantInitialOfferDeclined = 674,
        /// The lift remembers its last landing. Boarding the casino or theater transport also
        /// leaves the lift at the lower landing.
        Altamira0012LiftLowered = 675,
        /// In Flanoir, Lloyd interrupts Zelos as he wonders about the Aionis he ingested and the
        /// ring of the pact.
        FlanoirZelosAionisSoliloquySeen = 676,
        /// Pietro's recovery scene in Hima persists until he appears in Luin.
        HimaPietroRecoveryAftermathActive = 677,
        /// After leaving the Temple of Ice during the Ozette attack, the party reacts on return
        /// to lightning in Ozette's direction.
        TempleOfIceOzetteAttackFollowupRequested = 678,
        /// Raising or lowering the rod counts as using the switch. The rod's current height is
        /// tracked separately.
        TempleOfLightning0475Rod4112SwitchUsed = 679,
        /// Trying to leave Triet before consulting the oracle prompts Genis to remind Lloyd to
        /// search for Raine and the others.
        TrietCompanionSearchReminderSeen = 680,
        /// Trying to leave Triet can also prompt a separate reminder from Genis to inspect
        /// Lloyd's wanted poster.
        TrietWantedPosterReminderSeen = 681,
        /// Examining Lloyd Irving's statue can show the inscription or start the optional
        /// conversation with Kratos about Anna's birthplace.
        LuinLloydStatueExamined = 682,
        /// Raine Sage's inscription describes how she supported the hearts of Luin's people.
        LuinRaineStatueExamined = 683,
        /// Sheena Fujibayashi's inscription describes how she saved people from the Desians.
        LuinSheenaStatueExamined = 684,
        /// After the infiltration, Raine expects Kvar to increase security and suggests returning
        /// to Hima to consult Pietro.
        LuinReturnToHimaDecisionSeen = 685,
        /// Defeating Living Armor in Niflheim awards the Persian Boots only once.
        NiflheimPersianBootsReceived = 686,
        /// If the party already has the Celsius pact, forming the Efreet pact prompts the
        /// discussion of the earthquake and mana flow on leaving Triet Ruins. The discussion
        /// clears this flag and advances the Fire Seal quest.
        TrietRuinsExitEarthquakePending = 687,
        /// If the party already has the Efreet pact, forming the Celsius pact prompts the
        /// discussion of the earthquake and mana flow on leaving the Temple of Ice. The
        /// discussion clears this flag.
        TempleOfIceExitEarthquakePending = 688,
        /// Lloyd examines the Linkite Tree and declares it dead. Nova's caravan dialogue changes
        /// once the party has seen the tree.
        DeadLinkiteTreeExamined = 689,
        /// Destroying the support starts the Lv. 2 EX Gem chest's fall. The chest stays
        /// accessible below on later visits, with its contents tracked separately.
        TempleOfLightning0476EXGemLv2ChestLoweringStarted = 710,
        /// Destroying the support starts the Thunder Scepter chest's fall. The chest stays
        /// accessible below on later visits, with its contents tracked separately.
        TempleOfLightning0476ThunderScepterChestLoweringStarted = 711,
        /// Either the Duel Helm or Battle Cloak chest starting to fall sets this flag. Only the
        /// Duel Helm chest uses it to restore its position.
        TempleOfLightningDuelHelmOrBattleCloakChestLoweringStarted = 712,
        /// Destroying the support starts the Lv. 3 EX Gem chest's fall. The chest stays
        /// accessible below on later visits, with its contents tracked separately.
        TempleOfLightning0476EXGemLv3ChestLoweringStarted = 713,
        /// The Battle Cloak chest has landed and can be opened. It stays at the lower position on
        /// later visits.
        TempleOfLightning0477BattleCloakChestLanded = 714,
        /// Each enemy's Memory Gem can be claimed once. Only receiving the gem counts, so a full
        /// inventory leaves the reward available.
        TrietRuins0220MemoryGemObtained = 800,
        ThodaGeyser0008MemoryGemObtained = 801,
        BalacrufMausoleum0508MemoryGemObtained = 802,
        TowerOfMana0364MemoryGemObtained = 803,
        SylvarantBase0269MemoryGemObtained = 804,
        PalmacostaRanch0203MemoryGemObtained = 805,
        AsgardRanch0213MemoryGemObtained = 806,
        Meltokio0466MemoryGemObtained = 807,
        GaoracchiaForest0515MemoryGemObtained = 808,
        TetheAllaBase0253MemoryGemObtained = 809,
        ToizeValleyMine0412MemoryGemObtained = 810,
        TempleOfLightning0477MemoryGemObtained = 811,
        TempleOfDarkness0126MemoryGemObtained = 813,
        LatheonGorge0496MemoryGemObtained = 816,
        Heimdall0481MemoryGemObtained = 819,
        IseliaHumanRanch0194MemoryGemObtained = 822,
        /// Each Memory Circle records separately whether its save point is unsealed.
        TrietRuins0220MemoryCircleUnlocked = 850,
        ThodaGeyser0009MemoryCircleUnlocked = 851,
        BalacrufMausoleum0508MemoryCircleUnlocked = 852,
        TowerOfMana0366MemoryCircleUnlocked = 853,
        SylvarantBase0270MemoryCircleUnlocked = 854,
        PalmacostaRanch0206MemoryCircleUnlocked = 855,
        AsgardRanch0214MemoryCircleUnlocked = 856,
        Meltokio0467MemoryCircleUnlocked = 857,
        GaoracchiaForest0516MemoryCircleUnlocked = 858,
        TetheallaBase0254MemoryCircleUnlocked = 859,
        ToizeValleyMine0413MemoryCircleUnlocked = 860,
        TempleOfLightning0476MemoryCircleUnlocked = 861,
        TempleOfDarkness0127MemoryCircleUnlocked = 863,
        LatheonGorge0495MemoryCircleUnlocked = 866,
        Heimdall0482MemoryCircleUnlocked = 869,
        IslandRanch0230MemoryCircleUnlocked = 871,
        IseliaHumanRanch0196MemoryCircleUnlocked = 872,
        /// Long-range Mode in the Iselia region unlocks at the House of Salvation or when the
        /// Katz map service fills in the Iselia and Triet area.
        LongRangeIseliaRegionUnlocked = 900,
        LongRangeTrietDesertFlag1 = 901,
        LongRangeOssaMountainsAndIzooldFlag1 = 902,
        LongRangeNEPalmacostaAndHakonesiaPeakFlag1 = 903,
        LongRangeEPalmacostaAndThodaFlag1 = 904,
        LongRangeEPalmacostaAndThodaFlag2 = 905,
        LongRangeELuinAndAsgardFlag1 = 906,
        LongRangeELuinAndAsgardFlag2 = 907,
        LongRangeWLuinAndHimaFlag1 = 908,
        LongRangeKatzIslandFlag1 = 909,
        /// This unnamed region covers 38 map cells in Sylvarant and has no associated discovery
        /// stone. The Katz map service unlocks it independently of Katz Island, either through
        /// a regional map or the full Sylvarant map.
        LongRangeSylvarantRegion10Unlocked = 910,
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
        /// Optional events pause while story scenes make party members unavailable and resume
        /// when normal exploration returns.
        SideEventsSuppressed = 1000,
        /// Sebastian delivers royal outfits and invitations in Meltokio. Lloyd must collect his
        /// missing outfit.
        NoblePartyInvitationsReceived = 1001,
        /// Lloyd and Zelos discuss the previous evening's party.
        NoblePartyAftermathSeen = 1002,
        /// Orochi discusses Kuchinawa's duel challenge in Mizuho, and Sheena reports the details
        /// to Tiga.
        KuchinawaDuelReported = 1003,
        /// Sheena finishes the duel and gets Corrine's Bell back whether she wins or loses.
        KuchinawaDuelComplete = 1005,
        /// Raine collapses with a fever at Altessa's house and the party splits up to find
        /// doctors.
        RaineOzetteColdEventStarted = 1006,
        /// Genis and Mithos leave for Fooji to find Fandalia nectar. Lloyd can follow or stay
        /// behind.
        GenisMithosFlowerTripStarted = 1007,
        /// Lloyd secretly watches Genis and Mithos fight a monster on Fooji during their search
        /// for the flower.
        GenisMithosFoojiBattleSeen = 1008,
        /// Genis and Mithos find the flower and discuss their friendship before returning to cure
        /// Raine.
        FandaliaFlowerFound = 1009,
        /// The nectar cures Raine's fever whether Lloyd followed Genis and Mithos or stayed
        /// behind.
        RaineOzetteColdCured = 1010,
        /// Sheena senses Corrine at Martel Temple and asks to go farther inside.
        CorrinePresenceSensedAtMartelTemple = 1011,
        /// Corrine can appear in the light at Martel Temple once Sheena has sensed Corrine's
        /// presence and the bell and party requirements are met. The Verius scene comes later.
        MartelTempleCorrineApparitionEnabled = 1012,
        /// Abyssion gives the party Nebilim and Nebilim's Key after they accept his request.
        DevilsArmsQuestStarted = 1013,
        /// Abyssion discusses how the Devil's Arms cause Presea's symptoms.
        DevilsArmsPreseaSymptomsDiscussed = 1014,
        /// The party meets the bankrupt kendama seller before deciding whether to buy.
        DisasterKendamaSellerMet = 1015,
        /// The party discusses how the Devil's Arms choose a person and whisper to them.
        DevilsArmsVoicesDiscussed = 1016,
        /// The party learns that Koton may own the last Devil's Arm.
        DevilsArmsKotonSearchSuggested = 1017,
        /// Presea recovers from possession and the Necronomicon breaks apart.
        DevilsArmsPreseaPossessionSceneSeen = 1018,
        /// The receptionist introduces the current party member to the Coliseum before the
        /// optional rules explanation and registration.
        ColiseumReceptionistIntroductionSeen = 1019,
        /// In Meltokio, Tokunaga asks Zelos about someone defeating him at the Coliseum.
        TokunagaColiseumInquirySeen = 1020,
        /// Zelos spots Seles in Meltokio while Tokunaga insists she could not be there.
        SelesSpottedInMeltokio = 1021,
        /// Seles issues her first challenge. The waiting-room conversation later explains that
        /// she wants to travel with Zelos.
        SelesTravelChallengeStarted = 1022,
        /// Seles concedes defeat after her first challenge, unlocking the waiting-room
        /// conversation.
        SelesTravelChallengeWon = 1023,
        /// In the waiting room, Seles explains her wish to travel with Zelos and he expresses
        /// concern for her.
        ZelosSelesColiseumReunionSeen = 1024,
        /// Seles declares she will avenge her brother and starts the fight.
        SelesRevengeChallengeStarted = 1025,
        /// Seles concedes defeat and Tokunaga explains her grief over her brother's death.
        SelesRevengeChallengeWon = 1026,
        /// The king urgently summons the party because Princess Hilda's life is in danger.
        PrincessRescueSummonsReceived = 1027,
        /// The king explains the plan to exchange Zelos for the princess. The party agrees to the
        /// operation at the bridge.
        PrincessHostageExchangePlanAgreed = 1028,
        /// At Tethe'alla Bridge the party discovers the poisoned hostage is Kate. Raine takes her
        /// to Meltokio for treatment.
        KateRescuedAtBridge = 1029,
        /// Zelos recognizes Kate and his mother's killer as victims of the Pope and says he will
        /// stop hating half-elves.
        ZelosHalfElfPrejudiceDiscussionSeen = 1030,
        /// Zelos earns the Princess Guard title in Gaoracchia before the party returns to report
        /// to the king.
        ZelosPrincessGuardTitleReceived = 1031,
        /// The party learns Kate is resting and the king requests a visit to the castle.
        PrincessRescueRoyalAudienceRequested = 1032,
        /// At the royal audience the king confirms the Pope's dismissal, discusses the laws
        /// concerning half-elves and announces a celebration.
        PrincessRescueRoyalAudienceComplete = 1033,
        /// If Zelos dies before the rescue briefing, the king dismisses the party and Hilda
        /// blames them for losing Zelos.
        PrincessRescueDismissalBeforeBriefingSeen = 1034,
        /// If Zelos dies between the briefing and the bridge encounter, the king reproaches the
        /// party for missing the exchange.
        PrincessRescueMissedExchangeReprimandSeen = 1035,
        /// If Zelos dies after the bridge encounter but before the rescue, the king reproaches
        /// the party for abandoning Hilda.
        PrincessRescueAbandonmentReprimandSeen = 1036,
        /// If Hilda is rescued and Zelos dies before the audience, the king thanks the party and
        /// agrees to help protect the people.
        PrincessRescueRoyalAudienceAfterZelosDeathSeen = 1037,
        /// Lloyd declines the boat offer in Luin and the seller invites him to reconsider.
        AifreadBoatOfferDeclined = 1038,
        /// The party pays 3,000 Gald for what turns out to be a boat lease.
        AifreadBoatLeaseSigned = 1039,
        /// Lloyd initially refuses Aifread's errand and learns he will owe monthly rent if he
        /// declines.
        AifreadErrandInitiallyRefused = 1040,
        /// Lloyd earns the Arrgh, Me Hearties title during Aifread's scene in Luin.
        LloydArrghMeHeartiesTitleReceived = 1041,
        /// Each House of Salvation records its own conversation about Auguste. The order of
        /// visits determines which of the three clues each house provides.
        AugusteSearchHouseOfSalvation0081Visited = 1042,
        AugusteSearchHouseOfSalvation0083Visited = 1043,
        AugusteSearchHouseOfSalvation0084Visited = 1044,
        /// The first clue concerns Spiritua's ring and the pilgrim descended from the Seven
        /// Saints.
        SpirituasRingPilgrimClueHeard = 1045,
        /// The second clue identifies High Priest Auguste and his plan to offer Spiritua's
        /// treasure at the end of his pilgrimage.
        AugusteOfferingPilgrimageClueHeard = 1046,
        /// The last clue reveals that Auguste is at the House of Salvation by Thoda Dock at
        /// Aifread's request.
        AugusteAtThodaDockReported = 1047,
        /// The party receives Spiritua's Ring during Auguste's conversation about Aifread at
        /// Thoda Dock.
        SpirituasRingReceived = 1048,
        /// The party receives Aifread's Letter in Hima and directions to Izoold.
        AifreadsLetterReceived = 1049,
        /// In Izoold, Lyla sends Max with the party to Hakonesia Peak to raise money for the debt
        /// by selling to Koton.
        AifreadDebtFundraisingStarted = 1050,
        /// At Hakonesia Peak, Koton pays Max the agreed 100,000,000 Gald and the party returns to
        /// Lyla.
        AifreadDebtMoneyRaised = 1051,
        /// Max pays Lyla in Izoold and she confirms the debt is settled.
        AifreadDebtRepaid = 1052,
        /// In an unused ending to Max's story in Izoold, the party receives Aifread's Hat.
        AifreadsHatReceived = 1053,
        /// Orochi reports moaning from the unconscious chief's house in Mizuho.
        IgaguriMoaningReported = 1054,
        /// The party hears Igaguri counting missing guardians and decides to investigate the
        /// Temple of Lightning.
        IgaguriTempleInvestigationStarted = 1055,
        /// Sheena recognizes Igaguri's counting voice at the Temple of Lightning and Lloyd
        /// suggests going farther inside.
        IgaguriVoiceHeardAtLightningTemple = 1056,
        /// Igaguri's spirit goes ahead to Mizuho and the party follows.
        IgaguriSpiritReturnedToMizuho = 1057,
        /// Sheena reunites with the awakened Igaguri and the party leaves them alone together.
        SheenaIgaguriReunionSeen = 1058,
        /// Sheena stays in Mizuho overnight on the chief's orders. The Successor title comes at
        /// the subsequent ceremony.
        SheenaSuccessionRitualStarted = 1059,
        /// Sheena earns the Successor title after Igaguri entrusts her to the party.
        SheenaSuccessorTitleReceived = 1060,
        /// The party learns about the twelve guardians, the three given to Sheena and why
        /// Igaguri's spirit was searching for the missing ones.
        IgaguriGuardiansExplained = 1061,
        /// The party chooses who stays at Altessa's house so Tabatha can ride a Rheaird to Toize
        /// Valley Mine.
        TabathaMineExcursionStarted = 1062,
        /// In the mine, Tabatha explains the living Exspheres' loneliness and Presea resolves to
        /// understand them.
        TabathaExsphereVoicesSceneSeen = 1063,
        /// Back at Altessa's house, Presea reflects that hatred gives birth to nothing. The
        /// companion who stayed behind rejoins the party.
        TabathaMineExcursionComplete = 1064,
        /// The party agrees to find a lost child's mother in Sybak.
        SybakLostChildSearchStarted = 1065,
        /// Soldiers find the child's mother in Sybak and Zelos offers her work at his house.
        SybakLostChildReunited = 1066,
        /// Genis hears the academy challenge in Palmacosta. Both accepting and declining it count.
        PalmacostaAcademyChallengeOffered = 1067,
        /// Accepting the challenge or trying again leads to intensive training with Raine.
        PalmacostaAcademyStudySessionRequested = 1068,
        /// Genis earns the Honor Roll title at the end of the Palmacosta academy exam.
        GenisHonorRollTitleReceived = 1069,
        /// Both choices about showing mercy lead to the same outcome in Asgard. The party exposes
        /// the impostors, returns the donations and agrees to stay overnight.
        AsgardFakeChosenExposed = 1070,
        /// The impostors leave Balacruf for another city, and the party debates whether they are
        /// bad people.
        BalacrufFakeChosenEncounterSeen = 1071,
        /// In Luin, Colette releases Christopher and asks him to stop his brother's fraud.
        LuinFakeChosenMercySceneSeen = 1072,
        /// In Asgard, the impostors defend Colette from blame for the failed regeneration and thank
        /// her for saving Christopher.
        FakeChosenDefendedColette = 1073,
        /// Blocks Kratos's first Palmacosta sword lesson independently of lesson completion, story
        /// progress, party membership and orienteering.
        KratosPalmacostaSwordLessonBlocked = 1074,
        /// Kratos points out a weakness in Lloyd's two-sword style before they return to
        /// Palmacosta.
        KratosPalmacostaSwordLessonComplete = 1075,
        /// A stay at the Asgard inn starts Kratos's next lesson. Completion is tracked separately.
        KratosAsgardSwordLessonStarted = 1076,
        /// Lloyd compares Kratos to a big brother before they return to Asgard.
        KratosAsgardSwordLessonComplete = 1077,
        /// Lloyd accepts Kratos's offer to practice in Luin.
        KratosLuinSwordLessonStarted = 1078,
        /// Kratos teaches Lloyd to pause and breathe when frustrated before they return to Luin.
        KratosLuinSwordLessonComplete = 1079,
        /// Lloyd accepts Kratos's offer of a lesson in Hima.
        KratosHimaSwordLessonStarted = 1080,
        /// Lloyd thanks Kratos as his master after their final lesson and returns to Hima.
        KratosHimaSwordLessonComplete = 1081,
        /// A Sybak resident reports seeing Kratos enter the academy. Lloyd can then investigate.
        KratosSybakVisitsReported = 1082,
        /// Lloyd chooses to investigate Kratos's visits through the academy's rear entrance.
        KratosSybakInvestigationChosen = 1083,
        /// In Sybak, Kate says Kratos repaired an Ancient War machine and made adamantite.
        KratosAdamantiteRefiningReported = 1084,
        /// In Ozette, the party hears that Kratos seeks wood that burns hot enough to melt Aionis.
        /// Lloyd's response comes afterward.
        KratosAionisFirewoodSearchReported = 1085,
        /// Lloyd sees Kratos leave Meltokio Castle before deciding whether to follow him.
        KratosCastleExitSeen = 1086,
        /// Lloyd chooses to follow Kratos from the castle.
        KratosCastlePursuitChosen = 1087,
        /// In Meltokio, Lloyd confronts Kratos about sacred wood and Aionis. Kratos urges him to
        /// cure Colette quickly.
        KratosSacredWoodConfrontationSeen = 1088,
        /// The guard asks the party to avoid tiring Altessa and leads them inside his house.
        AltessaRecoveryVisitStarted = 1089,
        /// While recovering, Altessa explains how Aionis converts mana and suggests asking Kratos
        /// or Pronyma where to find it.
        AltessaAionisRecoveryAdviceHeard = 1090,
        /// At Altessa's house, Zelos speaks privately with Kratos and denies it when Lloyd arrives.
        ZelosKratosSecretConversationSeen = 1091,
        /// Heimdall's elder reveals that Kratos begged the elves to give the party Mana Leaf Herb.
        KratosManaLeafAppealRevealed = 1092,
        /// In Hima, Yuan says he is searching for something important but refuses to explain.
        YuanSearchInHimaSeen = 1102,
        /// At Fooji, Raine reads ancient elven letters on the engagement ring. Sheena recognizes it
        /// as the object Yuan was seeking.
        YuansEngagementRingFound = 1103,
        /// At Palmacosta Ranch, Yuan thanks Lloyd for returning his ring. The party discusses Yuan
        /// and Martel.
        YuansEngagementRingReturned = 1104,
        /// Zelos receives the Masked Swordsman title in Meltokio.
        ZelosMaskedSwordsmanTitleReceived = 1105,
        /// Both the Klonoa mascot substitution and the presentation in Altamira count. The Dream
        /// Traveler title is tracked separately.
        AltamiraMascotDebutStarted = 1106,
        /// Presea receives and equips the Dream Traveler title during the Altamira costume scene.
        PreseaDreamTravelerTitleReceived = 1107,
        /// In Meltokio, Regal accepts the cooking challenge and learns the stew recipe before going
        /// to the contest.
        RegalCookingChallengeStarted = 1108,
        /// Regal's dish wins praise in Meltokio. His rival admits he overestimated his skill.
        RegalCookingChallengeGoodDishEnding = 1109,
        /// Regal serves a dish with a demonic flavor. His rival flees and Raine laughs.
        RegalCookingChallengeBadDishEnding = 1110,
        /// Regal earns the God of the Kitchen title at the end of the Meltokio cooking contest.
        RegalGodOfTheKitchenTitleReceived = 1111,
        /// Colette agrees to stand in for the maid before starting work at Meltokio Castle.
        ColetteMaidJobStarted = 1112,
        /// Colette reports praise for her work, a raise and new clothes. She equips the Maid title.
        ColetteMaidJobComplete = 1113,
        /// Crowley teaches Genis Meteor Storm in Heimdall. Genis earns the Mana Master title.
        GenisCrowleyLessonComplete = 1131,
        /// A prisoner in Meltokio explains Levin's influence on Regal's fighting style and points
        /// the party to the hot spring before Lloyd decides whether to visit.
        LevinLocationReported = 1146,
        /// Lloyd agrees to visit Levin to help Regal overcome his hesitation.
        LevinVisitAgreed = 1147,
        /// At the hot spring, Levin and Lloyd reassure Regal about his vow to avoid fighting with
        /// his hands.
        RegalLevinReunionSeen = 1148,
        /// In Ozette, Ralph offers to tell Presea about Sieg and encourages her to trust her
        /// companions.
        PreseaRalphReunionSeen = 1149,
        SandWormSightingHeard = 1150,
        CursedSwordRumorHeard = 1151,
        CaravanRoaming = 1152,
        /// Raine earns the Monster Collector title from Nova's caravan.
        RaineMonsterCollectorTitleReceived = 1153,
        /// In Mizuho, Tiga connects Maxwell with the floating city and its Stone of Power. The
        /// party agrees to search for it.
        TigaMaxwellClueHeard = 1155,
        /// The party first reads the inscription asking for proof of the elements in Exire, with or
        /// without prior knowledge of the stone.
        MaxwellStoneInscriptionRead = 1156,
        /// Maxwell appears in Exire when all four elemental jewels are equipped. Continuing
        /// requires a pact with Origin.
        MaxwellSummonedAtExire = 1157,
        /// The challenge starts before the party must put Sheena in the active formation to battle
        /// Maxwell. The pact is tracked separately.
        MaxwellChallengeStarted = 1158,
        /// At Hakonesia Peak, Koton notices Genis's book and introduces the collector challenge.
        /// Completing the collection is tracked separately.
        KotonCollectorsBookConversationSeen = 1159,
        /// Genis earns the Item Collector title for completing the collection at Hakonesia Peak.
        GenisItemCollectorTitleReceived = 1160,
        /// Genis earns the Brotherly Love title in Iselia.
        GenisBrotherlyLoveTitleReceived = 1161,
        /// Raine says she came to say goodbye to her classroom in Iselia. She explains this only
        /// the first time the subject comes up.
        RaineClassroomFarewellDiscussed = 1162,
        /// Leaving the Iselia classroom at story stages 202000 through 301000 prompts the early
        /// farewell. Brotherly Love comes later.
        FirstIseliaClassroomDepartureSeen = 1163,
        /// In Heimdall, Elan identifies Noishe as an ancient protozoan and asks Lloyd to bring him
        /// back.
        NoisheProtozoanNatureExplained = 1165,
        /// Genis earns the Figurine Collector title in Asgard.
        GenisFigurineCollectorTitleReceived = 1170,
        /// Dirk explains how to project thoughts onto pellets for the Figurine Book before the
        /// first optional crafting attempt.
        DirkFigurineCraftingIntroduced = 1171,
        /// In Meltokio, Presea encourages Janet to keep practicing music. Her wording depends on
        /// whether the party knows Horace.
        PreseaJanetFirstConversationSeen = 1172,
        /// Lloyd can ask Presea about Janet's resemblance or leave without asking. Either choice
        /// ends the first visit.
        PreseaJanetFirstVisitAftermathSeen = 1173,
        /// The second visit to Janet ends whether the party discusses the song or leaves
        /// immediately.
        PreseaJanetSecondVisitComplete = 1174,
        /// Lloyd and Presea discuss the joy and pain of Janet remembering her.
        PreseaJanetReunionAftermathSeen = 1175,
        /// In Sybak, Presea recognizes Horace and his sister Janet but keeps her own identity
        /// secret.
        PreseaHoraceConversationSeen = 1176,
        /// The visit ends whether Lloyd asks why Presea hides the truth from Horace or simply
        /// leaves.
        PreseaHoraceVisitAftermathSeen = 1177,
        /// Raine earns the Sisterly Love title in Triet after discussing her care for Genis.
        RaineSisterlyLoveTitleReceived = 1178,
        /// Wells calls Presea a monster and asks the party to take her away from Ozette. Either
        /// response counts.
        PreseaOstracismInOzetteSeen = 1185,
        /// In Altamira, Wells apologizes for driving Presea away, and she earns the Mature Kid
        /// title.
        PreseaMatureKidTitleReceived = 1186,
        /// Both the request for Puninja's lost account book at the Mizuho shop and its return at
        /// the well set this flag. The reward is tracked separately.
        PuninjaNotebookRequestKnown = 1187,
        /// Returning the lost account book in Mizuho always earns the Secret Notebook.
        PuninjaSecretNotebookReceived = 1188,
        /// Joshua gives the party the Pink Pearl Ring in Sybak.
        PinkPearlRingReceived = 1189,
        /// The mother in Altamira explains that her daughters are missing before Lloyd decides
        /// whether to help.
        AltamiraLostDaughtersRequestHeard = 1190,
        /// Lloyd agrees to search Altamira for the missing daughters.
        AltamiraLostDaughtersSearchAccepted = 1191,
        /// Beth promises to return to her mother. She needs another reminder before she goes.
        AltamiraBethFirstReturnRequestHeard = 1192,
        /// Beth returns to her mother after another request.
        AltamiraBethReturnedToMother = 1193,
        /// The mother explains that Beth may need several reminders to come back.
        AltamiraBethRepeatRequestHintHeard = 1194,
        /// Diana agrees to return to her mother when a charming man is present.
        AltamiraDianaReturnedToMother = 1195,
        /// Mary agrees to go home once everyone else has returned.
        AltamiraMaryReturnedToMother = 1197,
        /// Jo agrees to return to her mother.
        AltamiraJoReturnedToMother = 1198,
        /// The mother confirms that all her daughters have returned and arranges a reward at the
        /// hotel. The party picks up the swimsuits separately.
        AltamiraLostDaughtersReunited = 1199,
        /// Lloyd earns the Beach Boy title in Altamira before choosing his companions.
        LloydBeachBoyTitleReceived = 1200,
        /// After the third companion interaction, the party restores its roster, costumes, leader
        /// and Lloyd's title before returning to the hotel.
        AltamiraBeachOutingComplete = 1201,
        /// During the night in Triet, Kratos and Lloyd discuss whether human conflict can end and
        /// Lloyd's resolve to work toward that goal.
        TrietKratosWarDiscussionSeen = 1202,
        /// In Altamira, Rosa asks the party to take money to Joshua before Lloyd decides whether to
        /// accept.
        RosaMoneyDeliveryRequested = 1203,
        /// Lloyd accepts 5,000 Gald from Rosa in Altamira and agrees to report back to her in
        /// Meltokio.
        RosaMoneyDeliveryAccepted = 1204,
        /// In Sybak, Joshua refuses Rosa's money as charity. Lloyd agrees to return it.
        JoshuaRefusedRosasMoney = 1205,
        /// In Meltokio, the party returns the 5,000 Gald and learns Rosa was forced to marry
        /// Cromwell to repay her parents' debt.
        RosasForcedEngagementRevealed = 1206,
        /// Lloyd tells Joshua about Rosa's sacrifice in Sybak. Joshua leaves for Cromwell's house.
        JoshuaToldOfRosasEngagement = 1207,
        /// Lloyd tells Joshua only that he returned the money. Joshua stays in Sybak to focus on
        /// his studies.
        JoshuaMoneyReturnOnlyEndingChosen = 1208,
        /// After reuniting in Meltokio, Joshua and Rosa thank the party and discuss Joshua resuming
        /// his studies.
        JoshuaRosaReunited = 1209,
        /// In Sybak, Sheena gives Joshua the Pink Pearl Ring as a keepsake of Rosa, removing it
        /// from the party's inventory.
        JoshuaPinkPearlRingReturned = 1210,
        /// Aisha asks Raine to visit Asgard's mayor, and the party goes to his house.
        RaineAsgardMayorAudienceRequested = 1211,
        /// Raine agrees to perform the ceremonial dance again in Asgard, and the party goes to the
        /// dais.
        RaineAsgardDanceAgreed = 1212,
        /// Raine earns the Maiden title after the dance in Asgard.
        RaineMaidenTitleReceived = 1213,
        /// Each of the thirty dogs counts once Colette names it while leading the party.
        DogBobNamed = 1214,
        DogLuluNamed = 1215,
        DogHalNamed = 1216,
        DogMurryNamed = 1217,
        DogTeddyNamed = 1218,
        DogPepeNamed = 1219,
        DogKennyNamed = 1220,
        DogKittyNamed = 1221,
        DogBinkyNamed = 1222,
        DogCaramelNamed = 1223,
        DogMonmonNamed = 1224,
        DogSimonNamed = 1225,
        DogCocoNamed = 1226,
        DogCookieNamed = 1227,
        DogBooNamed = 1228,
        DogRockieNamed = 1229,
        DogPoochiNamed = 1230,
        DogPennyNamed = 1231,
        DogTiggyNamed = 1232,
        DogBunzNamed = 1233,
        DogPookieNamed = 1234,
        DogChibiNamed = 1235,
        DogPuddingNamed = 1236,
        DogSammyNamed = 1237,
        DogKalcyNamed = 1238,
        DogChappyNamed = 1239,
        DogTurbieNamed = 1240,
        DogLuckyNamed = 1241,
        DogChuchuNamed = 1242,
        DogCammyNamed = 1243,
        /// On first inspecting the sealed book in Sybak, the party hears it leads to Niflheim.
        /// Origin's warning comes later.
        NiflheimCursedBookRumorHeard = 1244,
        /// Origin warns the party it may become trapped in the book before the choice to enter or
        /// ask for help.
        OriginNiflheimEntryWarningHeard = 1245,
        /// Set just before the party enters Niflheim from Sybak, including on direct reentry.
        NiflheimEntered = 1246,
        /// After the book is destroyed, Origin confirms it can no longer harm anyone. The party
        /// reflects on human evil.
        NiflheimDestructionAftermathSeen = 1247,
        /// Origin explains how to strengthen Soulfire and burn the book in Niflheim. He warns of
        /// the danger if the flame dies.
        NiflheimSoulfireRulesExplained = 1248,
        /// An unseen speaker demands that outsiders obey Niflheim's rules, and Presea remarks on
        /// the danger of the book.
        NiflheimWorldRulesConfrontationSeen = 1249,
        /// Lloyd's companion reassures him that Soulfire protects the party from monsters.
        NiflheimSoulfireProtectionDiscussed = 1250,
        /// Another enemy opposes burning the book, revealing that it holds more than one monster.
        NiflheimMultipleSealedMonstersRevealed = 1251,
        /// The party defeats the Hell Knight in Niflheim. Losing this battle ends the game.
        NiflheimHellKnightDefeated = 1252,
        /// The party defeats Living Armor before deciding whether to burn Soulfire.
        NiflheimLivingArmorDefeated = 1253,
        /// Victory over Living Armor leaves the finale pending until the aftermath of the book's
        /// destruction in Sybak. The victory flag persists.
        NiflheimFinaleAftermathPending = 1254,
        /// The party chooses to burn Soulfire after defeating Living Armor.
        NiflheimBookBurned = 1255,
        /// Raine restores Clara's human form in Izoold, and Clara confirms she is back to normal.
        ClaraRestoredToHuman = 1256,
        /// Lloyd stays at Altessa's house and lets Genis and Mithos go alone to find Fandalia
        /// flowers.
        LloydStayedDuringFlowerTrip = 1257,
        /// The first reception visit counts even when the hot spring is closed for maintenance. No
        /// bath is required.
        HotSpringReceptionIntroduced = 1258,
        /// The first men's bath ends with a suggestion that the women bathe next.
        HotSpringFirstMensBathSeen = 1259,
        /// During a later men's bath, the group jokes about what Zelos is thinking. The peeping
        /// incident is tracked separately.
        HotSpringRepeatMensBathSeen = 1260,
        /// Colette and Sheena receive titles during the peeping incident. Lloyd earns Peeping Tom
        /// at the end.
        HotSpringPeepingIncidentSeen = 1261,
        /// Kratos thanks Lloyd for rebuilding Luin, Anna's birthplace. They vow to protect it.
        AnnasLuinBirthplaceRevealed = 1262,
        /// The chosen companion stays at Altessa's house to lend Tabatha a Rheaird and rejoins
        /// the party after the mine trip.
        ColetteStayedBehindForTabathaMineTrip = 1263,
        GenisStayedBehindForTabathaMineTrip = 1264,
        RaineStayedBehindForTabathaMineTrip = 1265,
        SheenaStayedBehindForTabathaMineTrip = 1266,
        ZelosStayedBehindForTabathaMineTrip = 1267,
        RegalStayedBehindForTabathaMineTrip = 1268,
        /// At Hakonesia Peak, Koton gives the party Heart of Chaos. They prepare to return to the
        /// Temple of Darkness.
        KotonDevilsArmExchangeComplete = 1269,
        /// Abyssion asks for the collected Devil's Arms at the Temple of Darkness before the final
        /// battle.
        AbyssionFinalMeetingStarted = 1270,
        /// The party receives Soul Eater after the Sand Worm battle. This reward flag is set before
        /// the Devil's Arm acquisition flag.
        SandWormSoulEaterRewardReceived = 1271,
        /// After Origin's finale in Sybak, the pending aftermath clears and the book's destruction
        /// is marked complete just before the library scene resumes.
        NiflheimBookDestructionComplete = 1272,
        /// In Meltokio, Genis asks the party to bring a Katz to Vice, starting the costume search.
        GenisKatzCostumeSearchStarted = 1273,
        /// The Katz in Meltokio refuse to help Noah's friend and direct Genis to the elder without
        /// revealing the village's location.
        KatzElderVisitSuggested = 1274,
        /// The Katz Village elder gives Genis the suit Noah wore to hunt Katz so Genis can fool
        /// him. The title comes later.
        KatzDisguiseReceived = 1275,
        /// Genis earns the Katz Katz Katz title in Meltokio.
        GenisKatzKatzKatzTitleReceived = 1276,
        /// In Palmacosta, Lloyd promises Cacao that the party will rescue Chocolat.
        CacaoChocolatRescuePromiseSeen = 1277,
        /// The party tells Cacao about Marble's fate and Chocolat's transfer to another ranch.
        /// Lloyd renews his promise to rescue Chocolat.
        CacaoMarbleDeathReported = 1278,
        /// At Altessa's house, Mithos discusses the extinct Linkite Tree with the party and offers
        /// to help.
        MithosLinkiteTreeConversationSeen = 1279,
        /// Collecting the Spirit Bottle in Triet Ruins prevents a second pickup.
        TrietRuins0219SpiritBottlePickupTaken = 1280,
        /// Collecting the Elixir in Meltokio prevents a second pickup.
        Meltokio0468ElixirPickupTaken = 1281,
        /// Collecting the Elixir in Latheon Gorge prevents a second pickup.
        LatheonGorge0496ElixirPickupTaken = 1283,
        /// Both encounters with Candy at Thoda Dock count. After Regal's identity is revealed, the
        /// conversation can cover Lezareno's annual turnover.
        CandyAtThodaDockMet = 1284,
        /// In Heimdall, an elf explains the cursed book and the Sacred Stone and asks Lloyd to burn
        /// the book before the evils inside escape.
        NiflheimBookDestructionRequested = 1285,
        /// The party receives Evil Eye. Several Devil's Arms may be awarded in succession.
        EvilEyeDevilsArmObtained = 1286,
        /// Soul Eater counts as one Devil's Arm in Flanoir. Without Evil Eye or Disaster, the
        /// dialogue names Soul Eater alone. The Sand Worm reward is recorded first.
        SoulEaterDevilsArmObtained = 1287,
        /// The party receives Nebilim and Nebilim's Key in Flanoir. The start of the quest is
        /// tracked separately.
        NebilimDevilsArmObtained = 1288,
        /// The party buys Disaster from the kendama seller. Meeting the seller is tracked
        /// separately.
        DisasterDevilsArmObtained = 1289,
        /// Each Devil's Arm counts toward the collection once the party receives it.
        FafnirDevilsArmObtained = 1290,
        GatesOfHellDevilsArmObtained = 1291,
        DiablosDevilsArmObtained = 1292,
        ApocalypseDevilsArmObtained = 1293,
        /// Receiving Heart of Chaos at Hakonesia Peak also completes Koton's exchange.
        HeartOfChaosDevilsArmObtained = 1294,
        /// Either exit reminder from Genis in Triet suppresses further reminders until the oracle
        /// reveals the location of the ruins.
        TrietExitReminderSuppressed = 1731,
        /// Zelos's Personal skill uses shared slots across towns. Each records whether he has
        /// already used the corresponding flirt or gift interaction.
        ZelosFlirtSlot00Used = 1800,
        ZelosFlirtSlot01Used = 1801,
        ZelosFlirtSlot02Used = 1802,
        ZelosFlirtSlot03Used = 1803,
        ZelosFlirtSlot04Used = 1804,
        ZelosFlirtSlot05Used = 1805,
        ZelosFlirtSlot06Used = 1806,
        ZelosFlirtSlot07Used = 1807,
        ZelosFlirtSlot08Used = 1808,
        ZelosFlirtSlot09Used = 1809,
        ZelosFlirtSlot10Used = 1810,
        ZelosFlirtSlot11Used = 1811,
        ZelosFlirtSlot12Used = 1812,
        ZelosFlirtSlot13Used = 1813,
        ZelosFlirtSlot14Used = 1814,
        ZelosFlirtSlot15Used = 1815,
        ZelosFlirtSlot16Used = 1816,
        ZelosFlirtSlot17Used = 1817,
        ZelosFlirtSlot18Used = 1818,
        ZelosFlirtSlot19Used = 1819,
        ZelosFlirtSlot20Used = 1820,
        ZelosFlirtSlot21Used = 1821,
        ZelosFlirtSlot22Used = 1822,
        ZelosFlirtSlot23Used = 1823,
        ZelosFlirtSlot24Used = 1824,
        ZelosFlirtSlot25Used = 1825,
        ZelosFlirtSlot26Used = 1826,
        ZelosFlirtSlot27Used = 1827,
        ZelosFlirtSlot28Used = 1828,
        ZelosFlirtSlot29Used = 1829,
        ZelosFlirtSlot30Used = 1830,
        ZelosFlirtSlot31Used = 1831,
        ZelosFlirtSlot32Used = 1832,
        ZelosFlirtSlot33Used = 1833,
        ZelosFlirtSlot34Used = 1834,
        ZelosFlirtSlot35Used = 1835,
        ZelosFlirtSlot36Used = 1836,
        /// Leaving a town updates its completion from Zelos's interactions. Towns count toward
        /// completion in Sylvarant and Tethe'alla, and both worlds count toward overall completion.
        ZelosFlirtAllComplete = 1850,
        ZelosFlirtSylvarantComplete = 1851,
        ZelosFlirtTetheAllaComplete = 1852,
        ZelosFlirtIseliaComplete = 1853,
        ZelosFlirtTrietComplete = 1854,
        ZelosFlirtIzooldComplete = 1855,
        ZelosFlirtPalmacostaComplete = 1856,
        ZelosFlirtAsgardComplete = 1857,
        ZelosFlirtLuin0447Complete = 1858,
        ZelosFlirtLuin0449Complete = 1859,
        ZelosFlirtLuin0452Complete = 1860,
        ZelosFlirtLuin0455Complete = 1861,
        ZelosFlirtHimaComplete = 1862,
        ZelosFlirtMeltokioComplete = 1863,
        ZelosFlirtSybakComplete = 1864,
        ZelosFlirtOzetteComplete = 1865,
        ZelosFlirtAltamiraComplete = 1866,
        ZelosFlirtFlanoirComplete = 1867,
        ZelosFlirtHeimdallComplete = 1868,
        ZelosFlirtExireComplete = 1869,
        ZelosFlirtHouseOfSalvation0081Complete = 1870,
        ZelosFlirtThodaDockComplete = 1871,
        ZelosFlirtHouseOfSalvation0084Complete = 1873,
        ZelosFlirtHotSpringComplete = 1874,
        ZelosFlirtHouseOfGuidance0091Complete = 1875,
        ZelosFlirtSEAbbeyComplete = 1876,
        ZelosFlirtHouseOfGuidance0093Complete = 1877,
        ZelosFlirtThodaGeyserComplete = 1878,
        ZelosFlirtBalacrufMausoleumComplete = 1879,
        ZelosFlirtMizuhoComplete = 1880,
    }
}

ids! {
    /// Thoda's dog-naming debug menu.
    pub enum Field0006StoryStage: u32 {
        /// Only this story value opens the menu before the usual dog count and title check. The
        /// option to mark every dog as named sets all thirty flags.
        DogFlagsDebugMenu = 1208001,
    }
}

ids! {
    /// A pact preset in the Fire Temple debug menu at Triet Ruins.
    pub enum Field0221StoryStage: u32 {
        /// The Celsius preset sets this stage and marks the pact with Celsius as complete.
        CelsiusPactDebugPreset = 10002000,
    }
}

ids! {
    /// Bottle test presets on the Ossa Trail.
    pub enum Field0351StoryStage: u32 {
        /// The Dark Bottle test is the third option. The fourth option restores the normal
        /// value of zero.
        DarkBottleTestPreset = 100,
        /// The Holy Bottle test is the second option.
        HolyBottleTestPreset = 200,
    }
}

ids! {
    /// Local stages for the alternate sequence at Dirk's house. These share values with the
    /// Palmacosta story.
    pub enum Field0370StoryStage: u32 {
        /// Lloyd mistakes Dirk for dead until Dirk scolds him. The main story uses this value
        /// for arriving at the Palmacosta docks.
        DirkFoundAlive = 1601000,
        /// The party returns after agreeing to make Genis's Key Crest that night.
        GenisKeyCrestRepairNightAgreed = 1602000,
        /// Dirk fits Genis's Key Crest and explains that it strengthens his spells. They
        /// exchange a Dwarven Vow in farewell.
        GenisKeyCrestFittedAndDepartureComplete = 1603000,
    }
}

ids! {
    /// Local stages for the overnight repairs at Dirk's house.
    pub enum Field0371StoryStage: u32 {
        /// Finding Dirk alive leads to the discussion of the overnight repairs.
        DirkFoundAlive = 1601000,
        /// After discussing the Desians' damage and why Lloyd wants to follow Colette, Dirk
        /// agrees to stay up making Genis's Key Crest with Lloyd's help. The main story uses
        /// this value for the Palmacosta potion dispute.
        GenisKeyCrestRepairNightAgreed = 1602000,
        /// The fitting and farewell at Dirk's house complete this sequence.
        GenisKeyCrestFittedAndDepartureComplete = 1603000,
    }
}
