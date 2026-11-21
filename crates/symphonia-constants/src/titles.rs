//! Packed title identities: zero-based character index in the high byte, local title in the low byte.
asset_schema_derive::catalogue! {
    pub enum TitleId: u16 named {
        Lloyd "";
        1..=5: Swordsman, DriftingSwordsman, EternalSwordsman, GourmetKing, Nobleman;
        6..=9: ArrghMeHearties, BeachBoy, GentleIdealist, PeepingTom;
        10: MidlifeCrisis;
        /// Blank caption. The original debug menu can learn and forget this title.
        11: Blank11 = "unused-lloyd-11";
        /// Blank caption. The original debug menu can learn and forget this title.
        12..=15: Blank12 = "unused-lloyd-12", SwordOfSwords, TacticalLeader, GrandSwordsman;
        16..=19: MasterSwordsman, HolySword, ComboNewbie, Comboist;
        20..=25: ComboExpert, ComboMaster, TetraSlash, BraveSoul, LoneGeneral, BoorishGeneral;
        26..=28: GungHo, EternalApprentice, Berserker;

        Colette "";
        257..=259: FledglingChosen, SpirituaReborn, Klutz;
        260..=265: CharismaticChef, FairLady, Maid, Mermaid, IllFatedGirl, DogLover;
        266..=269: IroningBoard, TurboWaitress, SuperGirl, Chosen;
        270..=274: TinyAngel, AngelicMaiden, LittlePickpocket, Oblivious, SingleMinded;
        275..=277: SelfControl, DontRun = "don-t-run", FriendshipFirst;

        Genis "";
        513..=518: MagicUser, HonorRoll, Friend, LittleChef, EasterSunday, KatzKatzKatz;
        519: BeachComber;
        520..=524: BrotherlyLove, ItemCollector, FigurineCollector, Strategist, UltimateKid;
        525..=529: ManaMaster, Sorcerer, Warlock, Experimental, StudyHarder;
        530..=532: Dependent, MagicCycle, IHateGels;

        Raine "";
        769: Teacher;
        770..=774: ArcheologicalMania, GrandHealer, PassableChef, GlamorousBeauty, Maiden;
        775..=779: NoNotTheSun, SisterlyLove, MonsterCollector, GladiatorQueen, Researcher;
        780..=785: Professor, Wisewoman, ItemKeeper, CrimsonRose, NeverSayNever, Survivor;

        Sheena "";
        1025..=1028: MysteriousAssassin, Summoner, ElementalSummoner, MasterSummoner;
        1029: YouLookGreat;
        1030..=1035: Successor, QueenOfTheBeach, MasterCook, TreasureHunter, Wow, RoseOfBattle;
        1036..=1039: Acrobat, UltimateSummoner, Chicken, Indecisive;
        1040..=1041: PartyComboist, ComboConductor;

        Zelos "";
        1281..=1283: MagicSwordsman = "zelos-magic-swordsman", PrincessGuard, Gigolo;
        1284..=1288: GourmetPrince, Narcissist, MaskedSwordsman, PickupArtist, IdiotChosen;
        1289: GrandChampion;
        1290..=1294: GleamingKnight, ElegantSwordsman, TetraSlash, Casanova, Gilgamesh;
        1295..=1296: CommanderInChief, Loudmouth;

        Presea "";
        1537..=1539: TaciturnGirl, MatureKid, EmptySoul;
        1540..=1544: MasterChef, LittleMadam, DreamTraveler, FirstTimerAtSea, PawMania;
        1545..=1549: DeadlyFlower, Axman, BurstingGirl, FragileShield, LoneGirl;
        1550..=1551: Associate, Hunter;

        Regal "";
        1793..=1798: Convict, ElPresidente, EternalSinner, TrueChef, Dandy, GodOfTheKitchen;
        1799: Swimmer;
        1800..=1804: PawDandy, KingOfTheColiseum, BattleArtist, PerfectBattler, Testosterone;
        1805..=1807: PotionKing, WayOfTheJungle, PratfallKing;

        Kratos "";
        2049: Mercenary;
        2050..=2054: Traitor, Dad, GourmetMaster, Judgment, Conqueror;
        2055..=2058: MagicSwordsman = "kratos-magic-swordsman", BattleGod, WarGod, TetraSlash;
    }
}

impl TitleId {
    /// Original local selector. The high byte identifies the owner.
    pub const fn local_id(self) -> u8 {
        self.raw() as u8
    }

    /// Retain the owner's native numbering when an extra title precedes this one.
    pub fn local_selector(self, insertion: Option<u8>) -> u8 {
        self.local_id() + u8::from(insertion.is_some_and(|slot| self.local_id() >= slot))
    }
}
