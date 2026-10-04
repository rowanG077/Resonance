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
