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
