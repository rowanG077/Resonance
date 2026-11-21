//! Stored spell and skill sequences.
//! Publication names are independent of localized battle captions.

// Battle camera commands start at 2. Commands 0 and 1 serve other purposes.
ids! { pub enum BattleCameraCommand: u8 {
    SetPose = 2, MoveTo = 3, MoveBy = 4, PitchTo = 5, PitchBy = 6,
    HeadingTo = 7, HeadingBy = 8, MoveInHeading = 9, SetFovTenths = 10,
} }
// Control preferences follow one-based formation slots. An invalid slot
// reads the first slot's preference without changing it.
ids! { pub enum BattleControlSlot: u8 { Slot1 = 1, Slot2 = 2, Slot3 = 3, Slot4 = 4 } }
// The new game menu offers Manual, Semi-Auto and Auto.
ids! { pub enum BattleControlMode: i32 { Query = -1, Manual = 0, SemiAuto = 1, Auto = 2 } }

asset_schema_derive::catalogue! {
    /// Stored action sequence for a spell, summon, or unison attack.
    /// ArenaId identifies the battlefield where the sequence plays.
    pub enum BattleSequenceId: u16 numbered {
        201..=203: Spread, TidalWave, AquaLaser;
        205..=207: Eruption, Explosion, FlameLance;
        209: AirThrust;
        210..=211: Cyclone, AirBlade;
        213..=215: Stalagmite, GroundDasher, Grave;
        217..=219: SparkWave, Indignation, ThunderBlade;
        221..=224: IceTornado, FreezeLancer, RagingMist, DreadedWave;
        226..=229: SpiralFlare, ThunderArrow, GravityWell, Atlas;
        230..=233: Absolute, EarthBite, PrismSword, MeteorStorm;
        237..=238: Nurse, Heal;
        240..=241: Purify, Restore;
        243..=244: Nullify, AntiMagic;
        246..=247: Acuteness, Keenness;
        249: FieldBarrier;
        250..=253: Permaguard, Photon, Ray, HolyLance;
        255..=259: HealingStream, HealingWind, Cure, HealingCircle, Resurrection;
        260..=261: Revitalize, Revive;
        263: SacredLight;
        265..=269: AcidRain, TimeStop, AngelFeathers, HolySong, Judgment;
        270: Sacrifice;
        278: DarkSphere;
        280: IndignationJudg;
        282..=286: SummonCorrineAndSummonHeart, BloodyLance, SummonFire, SummonWater, SummonWind;
        287..=289: SummonEarth, SummonIce, SummonLightning;
        290..=293: SummonLight, SummonDarkness, SummonBirth, SummonOrigin;
        /// Sequence for Colette's technique 251. Its battle cut-in
        /// reveals the name Holy Judgment.
        296: HolyJudgment = "scene-0296";
        301..=305: PowBlade, CrossThrust, MirageThrustAndPowerThrust, DarkSerpent, StardustRain;
        306..=309: InnocentEdge, LPunishment, ArchWind, PhotonTempest;
        310..=315: Mjollnir, PrismStars, PowDevastation, LTigerBlade, PowSpear, FieryBeast;
        316..=318: PhotonBlast, TTigerBlade, PlasmaBlade;
    }
}

ids! {
    pub enum BattleSkillId: u16 {
        GrandFall = 51 => "grand-fall-0051",
        FalconsCrest = 228 => "falcons-crest-0228",
    }
}

ids! {
    pub enum BattleEventId: u16 {
        VidarrOpening = 2 => "vidarr-opening",
        VidarrRescue = 3 => "vidarr-rescue",
        /// Either dialogue choice awards Soul Eater. Once the notice closes,
        /// the party receives credit for both the quest and the Devil's Arm.
        SoulEaterReward = 4 => "unidentified-event-0004",
        UnidentifiedEvent5 = 5 => "unidentified-event-0005",
        UnidentifiedEvent6 = 6 => "unidentified-event-0006",
        UnidentifiedEvent7 = 7 => "unidentified-event-0007",
        UnidentifiedEvent8 = 8 => "unidentified-event-0008",
        UnidentifiedEvent9 = 9 => "unidentified-event-0009",
    }
}
