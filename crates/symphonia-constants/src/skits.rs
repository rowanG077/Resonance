//! Skit identities and initial resource names from the maintained retail filename/title bindings.
asset_schema_derive::catalogue! {
    pub enum SkitId: u16 named {
        1..=4: WhatsTheTempleLike, TheJourney, RestlessNoishe, WhatIsColetteHiding;
        5..=9: EmptyId5 = "empty", ToPalmacosta, TheOssaTrail, AnAssassin, DorrOfPalmacosta;
        10..=14: Imposters, DontTellLloyd, TheyreElves, LloydConfessesHisLove, DontGiveUp;
        15..=17: AngryNoishe, TetheallaTheFlourishingWorld, Similar;
        18..=19: HurryAlongTheTetheallaBridge, HalfElvesInTethealla;
        20..=24: CorrineInDanger, PrettyBoysDieYoung, WeirdGuest, UseYourHead, IsTabathaAnAngel;
        25..=28: FightWithYourFeet, SheenasRealName, DoYourBest, ThankYouCorrine;
        29: ICantTellAnyone;
        30..=33: LetsBeFriends, KendamaAndMithos, TwoWhoCantReturn, WhatZelosWants;
        34..=37: WhatSheenaGave, Traitors, ShesAWalkingBomb, HumanRanchRebuilt;
        38..=39: BetterToBeDeceived, Enemies;
        40..=44: DontBetrayMe, WhatIsBest, MyExsphere, EndOfTheRevenge, TheConman;
        45..=47: GreatMysteriousHandsomeWarrior, FifteenYearsFromNow, CursedSwordOfNebilim;
        48..=49: YouHaveUs, Dolls;
        50..=53: GoodDoctor, HeWasMyFriend, ChiefAwakens, CorrineIsCallingMe;
        54..=58: EmptyId54 = "empty", PactWithMaxwell, ZelosBetrayal, AfterTheBattle, DearFriend;
        59: Sacrifices;
        60..=63: ForestOfTheElves, SwordsFromTwoFathers, PitifulMithos, NoTurningBack;
        64..=67: DerrisEmblem, TheDarknessInMithos, GettingBoring, LloydsBadHabit;
        68..=69: SummonerSheena, LooksCanBeDeceiving;
        70..=74: TopOfTheClass, ToBecomeAnAngel, LloydPraised, PalmacostasFuture, AngelLanguage;
        75..=79: Someday, MysteryOfTheDesians, ParentalLove, HesAFather, LeaveItToMe;
        80..=84: TragedyInLuin, TheTruth, JustAnotherPact, PresidentsJob, ShamefulKnowledge;
        85..=89: TheLifeSheChose, ColetteDressedUp, KindHeart, ImSorry, EscapeRate;
        90..=94: AncestralObsidianJewel, ThePowerOfExspheres, TheSecondRanch, MakeSense, Avenge;
        95..=98: WhenTheWorldsSplitApart, DarknessBeam, AskaFascinating, GiveTheFluteToMithos;
        99: Trust;
        100..=102: WhereShallWeLiveTetheallaTeam, WhereShallWeLiveSylvarantTeam, Mother;
        103..=105: TheEternalObsession, ThroughTheForest, EmptyPaddedId105 = "empty-padded";
        106..=108: EmptyPaddedId106 = "empty-padded", EmptyId107 = "empty", EmptyId108 = "empty";
        250..=253: TestForTheChosen, PanaceaBottle, DesiansAttack, FeelsDifferent;
        254..=256: ComboLloydAndColette, ComboLloydAndGenis, ComboLloydAndRaine;
        257..=259: ComboLloydAndKratos, ComboLloydAndSheena, ComboLloydAndZelos;
        260..=262: ComboLloydAndRegal, ComboLloydAndPresea, ComboAgainLloydAndPresea;
        263..=267: AnAdultsSenseOfTaste, ChefRaine, TooHot, LightEater, ICanTasteAgain;
        268..=269: ChefRegal, UnforgettableTaste;
        270..=272: MasterChefGenis, DwarvenPotLuckSurprise, EmptyId272 = "empty";
        273..=275: EmptyId273 = "empty", EmptyId274 = "empty", EmptyId275 = "empty";
        276..=278: EmptyId276 = "empty", EmptyId277 = "empty", RemnantsOfTheGiantTree;
        279: EmptyId279 = "empty";
        280..=281: ThePowerThatTranscendsTime, EliteFromTheUnderworld;
        282..=283: EliteFromTheUnderworldReturns, EliteFromTheUnderworldTakeThree;
        284: EmptyPaddedId284 = "empty-padded";
        350: EmptyId350 = "empty";
        450..=452: TheWantedPoster, IDontSleepInClass, KnowTheEnemy;
        453..=455: EmptyPaddedId453 = "empty-padded", Prayer, SenseOfDirection;
        456..=457: EmptyPaddedId456 = "empty-padded", EmptyPaddedId457 = "empty-padded";
        458..=459: IntellectualHunnies, EmptyPaddedId459 = "empty-padded";
        460..=461: EmptyPaddedId460 = "empty-padded", PrayForColettesSafety;
        462..=463: EmptyPaddedId462 = "empty-padded", NotTheTimeToWanderOff;
        464..=465: EmptyPaddedId464 = "empty-padded", EmptyId465 = "empty";
        466..=468: EmptyPaddedId466 = "empty-padded", RegalsSuggestion, LloydsSuggestion;
        469: EmptyPaddedId469 = "empty-padded";
        470..=473: TheDesianHero, AFineChosen, ChildhoodMemory, Maxwell;
        474..=475: EmptyPaddedId474 = "empty-padded", EmptyPaddedId475 = "empty-padded";
        476..=479: WelcomeBackColette, WelcomeBackGenis, WelcomeBackRaine, WelcomeBackPresea;
        480..=483: WelcomeBackSheena, WelcomeBackZelos, WelcomeBackRegal, WelcomeBackKratos;
        484..=487: SleeplessNight, WhyIsColette, KratosAndNoishe, EmptyId487 = "empty";
        488..=489: EmptyId488 = "empty", EternalSwordAndTheRight;
        490..=493: BornToSaveTheWorld, TheFirstPact, Heimdall, EmptyPaddedId493 = "empty-padded";
        494..=495: ThereSheGoes, EmptyPaddedId495 = "empty-padded";
        496..=498: EmptyPaddedId496 = "empty-padded", SheenasNightmare, HumanRanch;
        499: EmptyId499 = "empty";
        500..=502: EmptyId500 = "empty", EmptyId501 = "empty", ColetteMakingFriends;
        503..=505: ColetteFearOfDying, ColetteWantsADog, ColetteDragonWagonRide;
        506..=507: ColetteTetheallasPoverty, ColetteEightHundredYearsOfPeace;
        508..=509: GenisPurposeOfTheJourney, GenisHomework;
        510..=511: GenisAndLloydsFirstMeeting, GenisLearningToBeStubborn;
        512..=513: GenisCookingAndStudying, RaineScienceAndMagitechnology;
        514..=516: RaineWatchingLloydGrowUp, RaineStudyingWithoutSchool, RaineFollowingTheRecipe;
        517..=519: RaineFearOfWater, SheenasGuardianCards, SheenaTrustingFormerEnemies;
        520..=521: SheenaAndLloydsSwordTraining, SheenasElementalResearchStudies;
        522..=524: SheenaCryingAboutThePast, ZelosMissingCasinosAndBars, ZelosAdviceAboutGirls;
        525..=527: ZelosRichAndPoor, ZelosHidingHisTroubles, ZelosPopularityAsTheChosen;
        528..=529: PreseasAge, PreseasFlyingCharms;
        530..=532: PreseasFearOfDeath, PreseaAsksWhoLloydLikes, PreseaGrowingOlder;
        533..=534: RegalIdealsAndSacrifice, RegalFundingReconstruction;
        535..=537: RegalTrainingWithShackles, RegalCookingAndStrength, RegalAndGrowingUp;
        538..=539: KratosOnWorldRegeneration, KratosLifeAsAMercenary;
        540..=541: KratosArrivalInIselia, KratosWarningToLloyd;
        542: LloydPortraitDemoId542 = "lloyd-portrait-demo";
        543: LloydPortraitDemoId543 = "lloyd-portrait-demo";
        600..=604: ItllBeFine, DirkTheCraftsman, TheOracle, DoIHaveTo, LloydsThoughtsOnAngels;
        605..=608: SoleRedeemingFeature, GenisFriend, EvidenceOfColette, LonelyDeparture;
        609: WhyDoDesiansExist;
        610..=613: GetStrong, UnknownTechnology, LloydAcknowledgesHisMistake, HelpGenis;
        614..=617: GoodJobNoishe, JourneyToSaveTheWorld, TheHoleInTheWall, NoisheWorries;
        618..=619: TeamCoordination, KratosIntention;
        620..=623: WereNotOnVacation, KratosTrainsLloyd, ImFine, RaisedByADwarf;
        624..=626: ColettesImposter, MysteryOfTheImposters, StrangeRaine;
        627..=629: EmptyPaddedId627 = "empty-padded", YggdrasillsAim, BetrayerKratos;
        630..=633: LloydHumiliated, KratosOurEnemy, HunniesOfTheWorld, PreseasJob;
        634..=637: SharpNosedSpottedJerboa, TetheallasChosen, AngelYggdrasill, Flying;
        638..=639: ImAHypocrite, HappinessCharms;
        640..=642: OzetteAndColette, TetheallasArchitecturalTechnology, SheenasSpell;
        643..=646: CuriosityTowardsTheUnknown, YouChangedToo, WereAlike, AGirlWhoLostHerHeart;
        647..=649: Ec, ImSoTired, ZelosPowerOfObservation;
        650..=653: CuteRibbon, TwoChosens, MizuhoKingdomOfGold, MizuhoTheMysteriousKingdom;
        654..=657: PeopleOfMizuho, LegendaryStrategy, BestStrategy, MizuhoTheMysticalVillage;
        658..=659: ReasonsForTheShackles, ChosenFromTheOtherWorld;
        660..=663: SmallKnight, MizuhosInformationNetwork, EmptyId662 = "empty", Shackles;
        664..=668: AutomaticDollTabatha, DirkAndAltessa, Homesick, YouAndIAre, ImTiredOfMines;
        669: BomberRing;
        670..=673: MachinesThatAreStillAlive, MineFromAncientTimes, ImNotAKid, IIIII;
        674..=678: Reminiscent, SmallHope, ColettesSecret, PreseasWishTag, WishTagFromSacredWood;
        679: WhenTheWishComesTrue;
        680..=683: PokePoke, PactWithVolt, BeautifulMutualTrust, BornAsAHalfElf;
        684..=686: BewareOfLightning, ForDepressedPeople, EmptyPaddedId686 = "empty-padded";
        687..=689: CommonAndSilly, SmileAndForgive, LloydReluctant;
        690..=693: ThankYouForSavingMe, YoureNotAlone, TimeDoesNotGoBack, CuteAndStrongRibbon;
        694..=698: KendamaCompetition, TheirRelationship, Paw, SecretOfOzette, MithosTheHero;
        699: NoisheAndMithos;
        700..=703: OldFriendOfNoishe, OtherworldlyGate, WhatRaineWants, WhatColetteWants;
        704..=706: PastWounds, EmptyPaddedId705 = "empty-padded", Avenged;
        707..=709: RemoteIslandHumanRanch, MemoriesOfCorrine, NextChief;
        710..=714: Klonoa, IsItAPunishment, IsItMyFault, ChosensSickness, ToHeimdall;
        715..=718: FutureOfThisKingdom, YourSisterHatesYou, AngelsWithoutSoul, StrangeCity;
        719: GenisDisturbed;
        720..=723: Weightless, EmptySilentWorld, AlmostToTheExit, LookingAtTheStars;
        724..=728: MindOverMatter, NoisheInDanger, LuinRebuilt3, LuinRebuilt4, LuinRebuilt;
        729: LuinReborn;
        730..=733: LivingOurDaysToTheFullest, LloydsStatue, SheenasStatue, RainesStatue;
        734..=736: EmptyPaddedId734 = "empty-padded", GenisApprehensive, Priorities;
        737..=739: MartelsMemories, Hurry, WhenThisJourneyIsOver;
        740..=743: MithosCruxisCrystal, PridefulElves, NextStep, Recognition;
        744..=746: AsLongAsGenisIsAlive, SearchingForColette, SearchingForGenis;
        747..=749: SearchingForRaine, SearchingForSheena, SearchingForZelos;
        750..=752: SearchingForPresea, SearchingForRegal, TheresStillTime;
        753..=755: MithosAbandonmentAndSadness, MithosCrimeAndSadness, NoishesMission;
        756..=759: SeparationOfDerrisKharlan, ZelosHormones, RenegadesTechnology, Tingles;
        760..=763: SmallFirstStep, ToAltamira, EvenIfIBecomeAnAngel, AssassinWithKindEyes;
        764..=767: ThatsEnough, ColetteNotCold, AreYouTiredGenis, IWantToSaveColette;
        768..=769: DoGoddessesGetSick, WhatsEc;
        770..=773: SheenaAfraidOfFailure, ItJustGotHotter, ZelosLecture, ForLazyPeople;
        774..=778: DirkAndAnimals, MoreThanWords, ZelosAndAnimals, YmirFruit, ZelosSister;
        779: ZelosDepressed;
        780..=783: SheenaTheEvilWitch, TowerOfSalvation, LloydAdmonished, DorrsTrueIntention;
        784..=787: LetsMakeThemPay, ChickenOrTheEgg, TruthAboutExspheres, MasterBoltzman;
        788..=789: CorrinesHappyToo, QualificationsAsATeacher;
        790..=793: JusticeAndStrength, DefeatMagnius, LloydsParents, KratosAngry;
        794..=797: AtThePalmacostaRanch, GetBoredBeforeLloyd, SealOfWater, TrapsInRuins;
        798..=799: TestInRuins, Restless;
        800..=802: SplittingUpIsNervous, SplittingUpIsAnxious, HurryAndRegroup;
        803..=804: DifficultToFightSeparated, SplittingUpIsWorrisome;
        805..=806: EmptyPaddedId805 = "empty-padded", EmptyPaddedId806 = "empty-padded";
        807..=809: Gnomelette, GreedyPeople, Earthquake;
        810..=815: ColdWeather, WhenYouGetOlder, AnotherSideOfLloyd, OnPurpose, Rhythm, Despised;
        816..=819: LuinRebuilt1, LuinRebuilt2, MySister, DirksWayOfMemorization;
        820..=822: MysteryBehindZelosTheValedictorian, AllGuysAreTheSame, Nicknames;
        823..=826: ARuinInTheSea, LabyrinthForest, WorryingBrother, GenisDecision;
        827..=829: ToFightTheStrong, OlderSister, AgainOnAJourneyOfRegeneration;
        830..=834: ProofForMaxwell, DirksSkills, FlowOfTime, ThePursuitOfStrength, ImAPirate;
        835..=836: Ribbon, ZelosTrueNature;
    }
}

// Packed skit portrait resources: resource type 13 and its bank slot.
asset_schema_derive::catalogue! {
    pub enum PortraitId: u32 named {
        Lloyd "lloyd/";
        851968..=851974: Neutral, Laughing, Angry, Dejected, Worried, Surprised, Confident;
        851975..=851979: Shocked, Startled, Thinking, Stern, Embarrassed;

        Colette "colette/";
        851989..=851995: Neutral, Smiling, Worried, Laughing, Stern, Surprised, Determined;
        851996..=851999: Shocked, Crying, Blushing, Wings;
        852009..=852010: PlainCollarNeutral, PlainCollarSmiling;
        852013..=852015: PlainCollarStern, PlainCollarSurprised, PlainCollarDetermined;

        Genis "genis/";
        852022..=852029: Neutral, Smiling, Angry, Sad, HalfLidded, Startled, Worried, Blushing;
        852030..=852034: Downcast, Hopeful, Exasperated, Uncertain, ScratchingHead;

        Raine "raine/";
        852043..=852049: Neutral, Smiling, Angry, Dejected, Smirking, Blushing, EyesClosed;
        852050..=852052: Studying, Shocked, Thinking;

        Sheena "sheena/";
        852064..=852071: Neutral, Smiling, Angry, Dejected, Worried, Smug, Surprised, Blushing;
        852072..=852073: Embarrassed, Uncertain;

        Zelos "zelos/";
        852085..=852091: Neutral, Laughing, Angry, Dejected, Worried, Shocked, Grinning;
        852092..=852096: EyesClosed, Smug, Confident, Annoyed, HeartEyes;

        Presea "presea/";
        852106..=852113: Neutral, Smiling, Angry, Sad, Uncertain, Hopeful, EyesClosed, Shocked;
        852114..=852117: Blushing, Worried, Stern, Determined;

        Regal "regal/";
        852127..=852133: Neutral, Smirking, Angry, Frowning, Worried, Shocked, EyesClosed;
        852134..=852135: Blushing, Shouting;

        Kratos "kratos/";
        852148..=852154: Neutral, Smiling, Angry, EyesClosed, Shocked, Worried, Sad;

        Mithos "mithos/";
        /// Guest 2000 in Let's Be Friends uses all three Mithos portraits.
        852169..=852171: Neutral, Smiling, Downcast;

        Corrine "corrine/";
        852172: Smiling;

        Noishe "noishe/";
        852173: SideView;

        "";
        /// Tales of Destiny 2 guest artwork in the original portrait archive.
        852190: KyleDunamis = "kyle-dunamis/default";
        /// Tales of Destiny 2 guest artwork in the original portrait archive.
        852191: Judas = "judas/default";
    }
}

ids! { pub enum PortraitTalkMode: u32 { StopAll = 0x604F1, Exclusive = 0xAE71B, KeepOtherSpeakers = 0x604F0 } }
