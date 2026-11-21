asset_schema_derive::catalogue! {
    /// Track names preserve the original sound test's spellings. Tracks 6 and
    /// 97 use different spellings in their cooked music paths.
    /// All nine Placeholder entries select byte-identical dummy arrangements.
    pub enum MusicId: u16 named {
        0..=2: Placeholder0 = "placeholder0", TalesOfSymphonia, TheLandOfSylvarant;
        3..=6: WalkingOnTetheAlla, TripOnTheShip, AviatorsRheaBird, DikeIMHome = "dirk-i-m-home";
        7..=9: OldFamiliarScent, DesertFlower, AlongTheBeach;
        10..=13: HarborTown, TownOfAWindAndRuins, WaterSymphony, WaterSymphonyDespair;
        14..=17: VenturersColony, TheKingdomCity, DarksideOfMeltokio, TetheAllaCastle;
        18..=19: AcademicCity, ShinobiLife;
        20..=24: DeepestWoods, Anchoret, SerenadeOfElves, ASnowLight, DanceInTheSunshine;
        25..=27: ForgottenCity, Nekonin = "katz-village", RestOfTheHeart;
        28..=29: RestOfTheHeartSanctuary, RomanyCaravan;
        30..=33: ASelfishWant, TalkAboutSylvarant, FarFromOurWorld, SearchASealSylvarant;
        34..=38: UntoldDespair, Rovers, UndergroundPassage, DryTrail, InAShadowyWoods;
        39: EscapeFromEnemyBase;
        40..=43: ForestOfTheTreant, DerrisKharlanAppear, DerrisKharlanFear, DerrisKharlanShrine;
        44..=47: DerrisKharlanRequiem, LastBattleWill, LastBattleDecision, SearchASealTetheAlla;
        48..=49: Lloyd, LloydOcarinaVer;
        50..=52: Collet = "collete", ColletItIsSad = "collete-it-is-sad", Genius = "genis";
        53..=54: SecretFromTheBlueSky, Refill = "raine";
        55..=57: RefillRelicalMode = "raine-relical-mode", Shihna = "sheena", Zelos;
        58..=59: ZelosSeriousArrange, Presea;
        60..=63: Placeholder60 = "placeholder60", Regal, Placeholder62 = "placeholder62", Kratos;
        64..=66: Placeholder64 = "placeholder64", Mitos = "mithos", EncountWithRenegade;
        67..=69: Placeholder67 = "placeholder67", EternalOath, UnsatisfiedDesire;
        70..=74: JudgmentOfMana, SpiritsWhisper, DelightfulDay, BehindUs, StandingThePain;
        75..=79: InTheAshs = "in-the-ashes", Overcome, DeepFear, OnTheVeryEdge, OffKey;
        80..=83: Moonlight, AWoodCarvingStar, ShiningDew, ThankForAll;
        84..=86: Placeholder84 = "placeholder84", FullForce, LikeAGlintOfLight;
        87..=89: TheStruggleToSurvive, TheEndOfAThought, FightingOfTheSpirit;
        90..=93: TheLawOfTheBattle, KeepYourGuardUp, KeenEdgedBlade, ItCanWaverAndFight;
        94..=96: FinalDestination, WonTheBattle, NobodyKnows;
        97..=98: HaveASweatDream = "have-a-sweet-dream", FunWithIdol;
        99: Placeholder99 = "placeholder99";
        100..=102: FloatingInTheAir, TheGrudge, Placeholder102 = "placeholder102";
        103..=107: TheEdgeOfNowhere, Fatalize, BeatTheAngel, OnTheTightRope, StarryHeavensHiroic;
        108..=109: NewOneWorld, HiddenSorrow;
        110: OnTheHillTheNight = "on-the-hill-that-night";
        111: Placeholder111 = "placeholder111";
    }
}
