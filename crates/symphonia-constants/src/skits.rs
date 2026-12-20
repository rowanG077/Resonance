//! Skit identities and initial resource names from the maintained retail filename/title bindings.
asset_schema_derive::catalogue! {
    pub enum SkitId: u16 named {
        5, 54, 107..=108, 272..=277, 279, 350, 465, 487..=488, 499..=501, 662: alias Empty;
        105..=106, 284, 453, 456..=457, 459..=460, 462, 464, 466, 469: alias EmptyPadded;
        474..=475, 493, 495..=496, 627, 686, 705, 734, 805..=806: alias EmptyPadded;
        542..=543: alias LloydPortraitDemo;
        1..=4: WhatsTheTempleLike, TheJourney, RestlessNoishe, WhatIsColetteHiding;
        6..=9: ToPalmacosta, TheOssaTrail, AnAssassin, DorrOfPalmacosta;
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
        55..=58: PactWithMaxwell, ZelosBetrayal, AfterTheBattle, DearFriend;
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
        103..=104: TheEternalObsession, ThroughTheForest;
        250..=253: TestForTheChosen, PanaceaBottle, DesiansAttack, FeelsDifferent;
        254..=256: ComboLloydAndColette, ComboLloydAndGenis, ComboLloydAndRaine;
        257..=259: ComboLloydAndKratos, ComboLloydAndSheena, ComboLloydAndZelos;
        260..=262: ComboLloydAndRegal, ComboLloydAndPresea, ComboAgainLloydAndPresea;
        263..=267: AnAdultsSenseOfTaste, ChefRaine, TooHot, LightEater, ICanTasteAgain;
        268..=269: ChefRegal, UnforgettableTaste;
        270..=271: MasterChefGenis, DwarvenPotLuckSurprise;
        278: RemnantsOfTheGiantTree;
        280..=281: ThePowerThatTranscendsTime, EliteFromTheUnderworld;
        282..=283: EliteFromTheUnderworldReturns, EliteFromTheUnderworldTakeThree;
        450..=452: TheWantedPoster, IDontSleepInClass, KnowTheEnemy;
        454..=455: Prayer, SenseOfDirection;
        458: IntellectualHunnies;
        461: PrayForColettesSafety;
        463: NotTheTimeToWanderOff;
        467..=468: RegalsSuggestion, LloydsSuggestion;
        470..=473: TheDesianHero, AFineChosen, ChildhoodMemory, Maxwell;
        476..=479: WelcomeBackColette, WelcomeBackGenis, WelcomeBackRaine, WelcomeBackPresea;
        480..=483: WelcomeBackSheena, WelcomeBackZelos, WelcomeBackRegal, WelcomeBackKratos;
        484..=486: SleeplessNight, WhyIsColette, KratosAndNoishe;
        489: EternalSwordAndTheRight;
        490..=492: BornToSaveTheWorld, TheFirstPact, Heimdall;
        494: ThereSheGoes;
        497..=498: SheenasNightmare, HumanRanch;
        502: ColetteMakingFriends;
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
        600..=604: ItllBeFine, DirkTheCraftsman, TheOracle, DoIHaveTo, LloydsThoughtsOnAngels;
        605..=608: SoleRedeemingFeature, GenisFriend, EvidenceOfColette, LonelyDeparture;
        609: WhyDoDesiansExist;
        610..=613: GetStrong, UnknownTechnology, LloydAcknowledgesHisMistake, HelpGenis;
        614..=617: GoodJobNoishe, JourneyToSaveTheWorld, TheHoleInTheWall, NoisheWorries;
        618..=619: TeamCoordination, KratosIntention;
        620..=623: WereNotOnVacation, KratosTrainsLloyd, ImFine, RaisedByADwarf;
        624..=626: ColettesImposter, MysteryOfTheImposters, StrangeRaine;
        628..=629: YggdrasillsAim, BetrayerKratos;
        630..=633: LloydHumiliated, KratosOurEnemy, HunniesOfTheWorld, PreseasJob;
        634..=637: SharpNosedSpottedJerboa, TetheallasChosen, AngelYggdrasill, Flying;
        638..=639: ImAHypocrite, HappinessCharms;
        640..=642: OzetteAndColette, TetheallasArchitecturalTechnology, SheenasSpell;
        643..=646: CuriosityTowardsTheUnknown, YouChangedToo, WereAlike, AGirlWhoLostHerHeart;
        647..=649: Ec, ImSoTired, ZelosPowerOfObservation;
        650..=653: CuteRibbon, TwoChosens, MizuhoKingdomOfGold, MizuhoTheMysteriousKingdom;
        654..=657: PeopleOfMizuho, LegendaryStrategy, BestStrategy, MizuhoTheMysticalVillage;
        658..=659: ReasonsForTheShackles, ChosenFromTheOtherWorld;
        660..=661, 663: SmallKnight, MizuhosInformationNetwork, Shackles;
        664..=668: AutomaticDollTabatha, DirkAndAltessa, Homesick, YouAndIAre, ImTiredOfMines;
        669: BomberRing;
        670..=673: MachinesThatAreStillAlive, MineFromAncientTimes, ImNotAKid, IIIII;
        674..=678: Reminiscent, SmallHope, ColettesSecret, PreseasWishTag, WishTagFromSacredWood;
        679: WhenTheWishComesTrue;
        680..=683: PokePoke, PactWithVolt, BeautifulMutualTrust, BornAsAHalfElf;
        684..=685: BewareOfLightning, ForDepressedPeople;
        687..=689: CommonAndSilly, SmileAndForgive, LloydReluctant;
        690..=693: ThankYouForSavingMe, YoureNotAlone, TimeDoesNotGoBack, CuteAndStrongRibbon;
        694..=698: KendamaCompetition, TheirRelationship, Paw, SecretOfOzette, MithosTheHero;
        699: NoisheAndMithos;
        700..=703: OldFriendOfNoishe, OtherworldlyGate, WhatRaineWants, WhatColetteWants;
        704, 706: PastWounds, Avenged;
        707..=709: RemoteIslandHumanRanch, MemoriesOfCorrine, NextChief;
        710..=714: Klonoa, IsItAPunishment, IsItMyFault, ChosensSickness, ToHeimdall;
        715..=718: FutureOfThisKingdom, YourSisterHatesYou, AngelsWithoutSoul, StrangeCity;
        719: GenisDisturbed;
        720..=723: Weightless, EmptySilentWorld, AlmostToTheExit, LookingAtTheStars;
        724..=728: MindOverMatter, NoisheInDanger, LuinRebuilt3, LuinRebuilt4, LuinRebuilt;
        729: LuinReborn;
        730..=733: LivingOurDaysToTheFullest, LloydsStatue, SheenasStatue, RainesStatue;
        735..=736: GenisApprehensive, Priorities;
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
