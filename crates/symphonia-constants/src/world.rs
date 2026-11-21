use crate::CharacterId;

asset_schema_derive::catalogue! {
    pub enum WorldLocationId: u16 plain {
        1..=9: DirksHouse, Iselia, Triet, Izoold, Palmacosta, Asgard, Luin7, Hima, KatzVillage;
        10..=14: UnknownId10, IseliaHumanRanch, IseliaForest12, IseliaForest13, MartelTemple;
        15..=19: SylvarantBase, TrietRuins, OssaTrail17, OssaTrail18, ThodaGeyser;
        20..=23: PalmacostaRanch, BalacrufMausoleum, AsgardRanch, TowerOfMana;
        24..=28: TowerOfSalvation24, IslandRanch, UnknownId26, LakeUmacy, HouseOfSalvation28;
        29: ThodaDock;
        30..=34: HouseOfSalvation30, HouseOfSalvation31, UnknownId32, UnknownId33, UnknownId34;
        35..=39: UnknownId35, UnknownId36, UnknownId37, UnknownId38, UnknownId39;
        40..=45: UnknownId40, HakonesiaPeak41, HakonesiaPeak42, Luin43, Luin44, StoneMarker45;
        46..=49: StoneMarker46, StoneMarker47, StoneMarker48, StoneMarker49;
        50..=54: StoneMarker50, StoneMarker51, UnknownId52, NovasCaravan53, NovasCaravan54;
        55..=59: NovasCaravan55, UnknownId56, NovasCaravan57, NovasCaravan58, UnknownId59;
        60..=63: NovasCaravan60, LinkiteTree, ExSkillTutorialEvent, SylvarantExploration00Genis;
        64..=65: SylvarantExploration01Item1, SylvarantExploration02Raine;
        66..=67: SylvarantExploration03Colette, SylvarantExploration04Kratos;
        68..=69: SylvarantExploration05Item2, SylvarantExploration06Presea;
        70..=71: SylvarantExploration07Item3, SylvarantExploration08Sheena;
        72..=73: SylvarantExploration09Regal, SylvarantExploration10Zelos;
        74..=75: SylvarantExploration11Item4, SylvarantExploration12Item5;
        76..=77: SylvarantExploration13Item6, SylvarantExploration14Zelos;
        78..=79: SylvarantExploration15Item7, SylvarantExploration16Colette;
        80..=81: SylvarantExploration17Raine, SylvarantExploration18Item8;
        82..=83: SylvarantExploration19Kratos, SylvarantExploration20Item9;
        84..=85: SylvarantExploration21Raine, SylvarantExploration22Genis;
        86..=87: SylvarantExploration23Kratos, SylvarantExploration24Colette;
        88..=89: SylvarantExploration25Item10, SylvarantExploration26Genis;
        90..=91: SylvarantExploration27Sheena, SylvarantExploration28Item11;
        92..=93: SylvarantExploration29Regal, SylvarantExploration30Presea;
        94..=98: SylvarantExploration31SandWorm, Skit00, Skit01, Skit02, Skit03;
        257..=259: Meltokio, Sybak, Mizuho;
        260..=263: Ozette, AltessasHouse, Flanoir, Altamira;
        264..=267: ProvisionalGrandTetheallaBridgeEastDeparture, Heimdall, Exire, FoojiMountains;
        268..=269: TetheallaBridge268, TetheallaBridge269;
        270..=274: UnknownId270, TetheallaBase, ToizeValleyMine, TempleOfIce, TempleOfLightning;
        275..=279: TempleOfEarth, TempleOfDarkness, MysteriousTemple, YmirForest, LatheonGorge;
        280..=281: TowerOfSalvation280, UnknownId281;
        /// The Niflheim field uses world location 282.
        /// The overworld table leaves this slot disabled with the caption "#".
        282..=285: Niflheim, GaoracchiaForest283, GaoracchiaForest284, GaoracchiaForest285;
        286..=289: GaoracchiaForest286, UnknownId287, HotSpring, UnknownId289;
        290..=293: HouseOfGuidance290, SEAbbey, HouseOfGuidance292, UnknownId293;
        294..=295: TetheallaLongRangeModeSwitch00, TetheallaLongRangeModeSwitch01;
        296..=297: TetheallaLongRangeModeSwitch02, TetheallaLongRangeModeSwitch03;
        298..=299: TetheallaLongRangeModeSwitch04, UnknownId299;
        300..=304: UnknownId300, UnknownId301, UnknownId302, OzetteAttackEvent, FlyingDragon;
        305..=307: OtherworldlyGate, TetheallaExploration00Item, TetheallaExploration01Raine;
        308..=309: TetheallaExploration02Item, TetheallaExploration03Item;
        310..=311: TetheallaExploration04Genis, TetheallaExploration05Zelos;
        312..=313: TetheallaExploration06Sheena, TetheallaExploration07Item;
        314..=315: TetheallaExploration08Colette, TetheallaExploration09Presea;
        316..=317: TetheallaExploration10Sheena, TetheallaExploration11Colette;
        318..=319: TetheallaExploration12Kratos, TetheallaExploration13Zelos;
        320..=321: TetheallaExploration14Genis, TetheallaExploration15Regal;
        322..=323: TetheallaExploration16Zelos, TetheallaExploration17Item;
        324..=325: TetheallaExploration18Sheena, TetheallaExploration19Raine;
        326..=327: TetheallaExploration20Presea, TetheallaExploration21Regal;
        328..=329: TetheallaExploration22Item, TetheallaExploration23Kratos;
        330..=331: TetheallaExploration24Presea, TetheallaExploration25Item;
        332..=333: TetheallaExploration26Colette, TetheallaExploration27Item;
        334..=335: TetheallaExploration28Kratos, TetheallaExploration29Item;
        336..=337: TetheallaExploration30Regal, TetheallaExploration31Item;
    }
}

ids! {
    #[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
    pub enum WorldInteraction: u8 {
        Disabled = 0,
        Active = 1,
        Blocked = 2,
    }
}

ids! {
    /// Model IDs local to Sylvarant's overworld resource table.
    pub enum SylvarantMarkerId: u8 {
        Portal = 1 => "portal-sylvarant",
        DirksHouse = 2 => "dirks-house",
        DirksHouseAlternate = 3 => "dirks-house-alternate",
        Iselia = 4 => "iselia",
        IseliaDamaged = 5 => "iselia-damaged",
        Izoold = 6 => "izoold",
        LuinRuins = 7 => "luin-ruins",
        LuinRebuilding = 8 => "luin-rebuilding",
        Luin = 9 => "luin",
        LuinRebuilt = 10 => "luin-rebuilt",
        NovasCaravan = 11 => "novas-caravan",
        LinkiteTreeDormant = 12 => "linkite-tree-dormant",
        LinkiteTreeRestored = 13 => "linkite-tree-restored",
        TowerOfSalvation = 14 => "tower-of-salvation-sylvarant",
        ManaCannon = 15 => "mana-cannon",
        StoneGuidepost = 16 => "stone-guidepost",
        DiscoveryPoint = 17 => "discovery-point",
    }
}

ids! {
    /// Model IDs local to Tethe'alla's overworld resource table.
    pub enum TetheAllaMarkerId: u8 {
        Portal = 1 => "portal-tethe-alla",
        Exire = 2 => "exire",
        FlyingDragon = 3 => "flying-dragon",
        TowerOfSalvation = 4 => "tower-of-salvation-tethe-alla",
        TowerOfSalvationLate = 5 => "tower-of-salvation-tethe-alla-late",
        Ozette = 9 => "ozette",
        OzetteDestroyed = 10 => "ozette-destroyed",
        Meltokio = 12 => "meltokio",
        StoneGuidepost = 16 => "stone-guidepost",
        DiscoveryPoint = 17 => "discovery-point",
    }
}

ids! {
    /// Native overworld model IDs. The names are the initial editable asset paths.
    pub enum WorldActorId: u16 {
        Lloyd = 1 => CharacterId::Lloyd.resource_name().unwrap(),
        Colette = 2 => CharacterId::Colette.resource_name().unwrap(),
        Genis = 3 => CharacterId::Genis.resource_name().unwrap(),
        Raine = 4 => CharacterId::Raine.resource_name().unwrap(),
        Sheena = 5 => CharacterId::Sheena.resource_name().unwrap(),
        Zelos = 6 => CharacterId::Zelos.resource_name().unwrap(),
        Presea = 7 => CharacterId::Presea.resource_name().unwrap(),
        Regal = 8 => CharacterId::Regal.resource_name().unwrap(),
        Kratos = 9 => CharacterId::Kratos.resource_name().unwrap(),
        FieldPoint = 99 => "field-point",
        EnemySymbol0 = 100 => "enemy-symbol-0",
        EnemySymbol1 = 101 => "enemy-symbol-1",
        Rheaird = 200 => "rheaird",
        Ship = 201 => "ship",
        Noishe = 202 => CharacterId::Noishe.resource_name().unwrap(),
        RheairdExhaust = 203 => "rheaird-exhaust",
        RheairdRiderLloyd = 204 => "rheaird-rider-lloyd",
        RheairdRiderColette = 205 => "rheaird-rider-colette",
        RheairdRiderGenis = 206 => "rheaird-rider-genis",
        RheairdRiderRaine = 207 => "rheaird-rider-raine",
        RheairdRiderSheena = 208 => "rheaird-rider-sheena",
        RheairdRiderZelos = 209 => "rheaird-rider-zelos",
        RheairdRiderPresea = 210 => "rheaird-rider-presea",
        RheairdRiderRegal = 211 => "rheaird-rider-regal",
        RheairdRiderKratos = 212 => "rheaird-rider-kratos",
        ShipWake = 213 => "ship-wake",
        ShipTravelEffect = 214 => "ship-travel-effect",
        FlightBarrier = 215 => "flight-barrier",
        WorldPortal = 216 => "world-portal",
    }
}

ids! {
    #[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
    #[index_base(0)]
    pub enum WorldId: u8 {
        Sylvarant = 0,
        TetheAlla = 1,
    }
}

ids! {
    #[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
    pub enum MountId: u8 {
        Foot = 0,
        Noishe = 1,
        Rheairds = 2,
        Ship = 3,
    }
}

ids! {
    pub enum MusicBankId: u8 {
        Sylvarant = 0,
        TetheAlla = 1,
        TetheAllaLate = 2,
    }
}

ids! {
    pub enum CaravanStopId: u16 {
        Triet = WorldLocationId::NovasCaravan54 as u16,
        Hima = WorldLocationId::NovasCaravan55 as u16,
        LakeUmacy = WorldLocationId::NovasCaravan57 as u16,
        Asgard = WorldLocationId::NovasCaravan58 as u16,
        Palmacosta = WorldLocationId::NovasCaravan60 as u16,
    }
}
