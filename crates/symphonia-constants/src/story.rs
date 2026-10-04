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
        /// Colette plans to present the map at the altar above the central stairs.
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
        /// Cruxis Crystal with both Zircon and Mana Leaf Herb sets synopsis record 149 to status 1.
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
        /// SkitId::AFineChosen is available from PopeAntidoteConfrontationComplete through this
        /// value if Lloyd and Zelos are present and the skit is still unseen.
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
        /// SkitId::Maxwell is available from here through LateJourneySkitsUpperBound if Sheena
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
        /// Just before the descent, synopsis record 161 takes status 0 on the Kratos route or 2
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
        /// The word game with a repeated reply runs through this value. The Aisha and Izoold
        /// dialogue and later word chains start here. Both ranges include the boundary, with
        /// the word game taking priority.
        SalvationWordGameLateDialogueBoundary = 22701999,
        /// Outside Dirk's house, Lloyd gathers the available party and urges everyone onward. The
        /// Eternal Sword comes later.
        DirkFinalJourneyDepartureReady = 22702000,
        /// Skits ColetteDressedUp, MySister, ImAPirate and Maxwell are available through this
        /// value. Each has its own start point, party, costume, viewing and quest requirements.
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
        /// When the mana deflects, Colette believes the Great Seed has died. Lloyd pleads for it
        /// to wake. Their final wish comes later.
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
    /// Local phases in retained Dirk scenes, sharing the original global word.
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
    /// Local phases in retained Dirk scenes, sharing the original global word.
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
