//! Known native stored spell and skill package identities.
//! Publication names are independent of localized battle captions.

// Original native93 (80042FE4), battle export table data+5380, and camera
// services5CEA4/5C7F4. Commands0/1 route other services and stay unnamed.
ids! { pub enum BattleCameraCommand: u8 {
    SetPose = 2, MoveTo = 3, MoveBy = 4, PitchTo = 5, PitchBy = 6,
    HeadingTo = 7, HeadingBy = 8, MoveInHeading = 9, SetFovTenths = 10,
} }
// Original nativeC0 (80044DE0) selects one of four preference bytes by a
// one-based party formation slot. It does not accept a character ID. Invalid slots
// query slot1 without writing. A full-width -1 mode is also a query.
ids! { pub enum BattleControlSlot: u8 { Slot1 = 1, Slot2 = 2, Slot3 = 3, Slot4 = 4 } }
// New-game choice text15 and its three nativeC0 branches establish0..2.
ids! { pub enum BattleControlMode: i32 { Query = -1, Manual = 0, SemiAuto = 1, Auto = 2 } }

ids! {
    /// Stored action sequence for a spell, summon, or unison attack.
    /// ArenaId identifies the battlefield where the sequence plays.
    pub enum BattleSequenceId: u16 {
        Spread = 201 => "spread-0201",
        TidalWave = 202 => "tidal-wave-0202",
        AquaLaser = 203 => "aqua-laser-0203",
        Eruption = 205 => "eruption-0205",
        Explosion = 206 => "explosion-0206",
        FlameLance = 207 => "flame-lance-0207",
        AirThrust = 209 => "air-thrust-0209",
        Cyclone = 210 => "cyclone-0210",
        AirBlade = 211 => "air-blade-0211",
        Stalagmite = 213 => "stalagmite-0213",
        GroundDasher = 214 => "ground-dasher-0214",
        Grave = 215 => "grave-0215",
        SparkWave = 217 => "spark-wave-0217",
        Indignation = 218 => "indignation-0218",
        ThunderBlade = 219 => "thunder-blade-0219",
        IceTornado = 221 => "ice-tornado-0221",
        FreezeLancer = 222 => "freeze-lancer-0222",
        RagingMist = 223 => "raging-mist-0223",
        DreadedWave = 224 => "dreaded-wave-0224",
        SpiralFlare = 226 => "spiral-flare-0226",
        ThunderArrow = 227 => "thunder-arrow-0227",
        GravityWell = 228 => "gravity-well-0228",
        Atlas = 229 => "atlas-0229",
        Absolute = 230 => "absolute-0230",
        EarthBite = 231 => "earth-bite-0231",
        PrismSword = 232 => "prism-sword-0232",
        MeteorStorm = 233 => "meteor-storm-0233",
        Nurse = 237 => "nurse-0237",
        Heal = 238 => "heal-0238",
        Purify = 240 => "purify-0240",
        Restore = 241 => "restore-0241",
        Nullify = 243 => "nullify-0243",
        AntiMagic = 244 => "anti-magic-0244",
        Acuteness = 246 => "acuteness-0246",
        Keenness = 247 => "keenness-0247",
        FieldBarrier = 249 => "field-barrier-0249",
        Permaguard = 250 => "permaguard-0250",
        Photon = 251 => "photon-0251",
        Ray = 252 => "ray-0252",
        HolyLance = 253 => "holy-lance-0253",
        HealingStream = 255 => "healing-stream-0255",
        HealingWind = 256 => "healing-wind-0256",
        Cure = 257 => "cure-0257",
        HealingCircle = 258 => "healing-circle-0258",
        Resurrection = 259 => "resurrection-0259",
        Revitalize = 260 => "revitalize-0260",
        Revive = 261 => "revive-0261",
        SacredLight = 263 => "sacred-light-0263",
        AcidRain = 265 => "acid-rain-0265",
        TimeStop = 266 => "time-stop-0266",
        AngelFeathers = 267 => "angel-feathers-0267",
        HolySong = 268 => "holy-song-0268",
        Judgment = 269 => "judgment-0269",
        Sacrifice = 270 => "sacrifice-0270",
        DarkSphere = 278 => "dark-sphere-0278",
        IndignationJudg = 280 => "indignation-judg-0280",
        SummonCorrineAndSummonHeart = 282 => "summon-corrine-and-summon-heart-0282",
        BloodyLance = 283 => "bloody-lance-0283",
        SummonFire = 284 => "summon-fire-0284",
        SummonWater = 285 => "summon-water-0285",
        SummonWind = 286 => "summon-wind-0286",
        SummonEarth = 287 => "summon-earth-0287",
        SummonIce = 288 => "summon-ice-0288",
        SummonLightning = 289 => "summon-lightning-0289",
        SummonLight = 290 => "summon-light-0290",
        SummonDarkness = 291 => "summon-darkness-0291",
        SummonBirth = 292 => "summon-birth-0292",
        SummonOrigin = 293 => "summon-origin-0293",
        /// Sequence for Colette's technique 251. Its battle cut-in
        /// reveals the name Holy Judgment.
        HolyJudgment = 296 => "scene-0296",
        PowBlade = 301 => "pow-blade-0301",
        CrossThrust = 302 => "cross-thrust-0302",
        MirageThrustAndPowerThrust = 303 => "mirage-thrust-and-power-thrust-0303",
        DarkSerpent = 304 => "dark-serpent-0304",
        StardustRain = 305 => "stardust-rain-0305",
        InnocentEdge = 306 => "innocent-edge-0306",
        LPunishment = 307 => "l-punishment-0307",
        ArchWind = 308 => "arch-wind-0308",
        PhotonTempest = 309 => "photon-tempest-0309",
        Mjollnir = 310 => "mjollnir-0310",
        PrismStars = 311 => "prism-stars-0311",
        PowDevastation = 312 => "pow-devastation-0312",
        LTigerBlade = 313 => "l-tiger-blade-0313",
        PowSpear = 314 => "pow-spear-0314",
        FieryBeast = 315 => "fiery-beast-0315",
        PhotonBlast = 316 => "photon-blast-0316",
        TTigerBlade = 317 => "t-tiger-blade-0317",
        PlasmaBlade = 318 => "plasma-blade-0318",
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
        /// Both dialogue branches of btl_ev004 lead to the Soul Eater reward
        /// (item 241). After the acquisition notice closes, the script sets
        /// SandWormSoulEaterRewardReceived and then SoulEaterDevilsArmObtained.
        SoulEaterReward = 4 => "unidentified-event-0004",
        UnidentifiedEvent5 = 5 => "unidentified-event-0005",
        UnidentifiedEvent6 = 6 => "unidentified-event-0006",
        UnidentifiedEvent7 = 7 => "unidentified-event-0007",
        UnidentifiedEvent8 = 8 => "unidentified-event-0008",
        UnidentifiedEvent9 = 9 => "unidentified-event-0009",
    }
}
