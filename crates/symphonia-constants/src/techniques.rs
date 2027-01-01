//! Known technique identities, including the maintained elemental variants.
asset_schema_derive::catalogue! {
    pub enum TechniqueId: u16 named {
        1..=4: DemonFangLloyd, DoubleDemonFangLloyd, DemonicChaos, FierceDemonFangLloyd;
        5..=9: DemonicCircle, TigerBlade, TigerRage, HeavyTigerBlade, TwinTigerBlade;
        10..=13: SonicThrustLloyd, HurricaneThrustLloyd, SuperSonicThrustLloyd, SwordRain;
        14..=18: SwordRainAlpha, SwordRainBeta, SonicSwordRain, Tempest, OmegaTempest;
        19: PsiTempest;
        20..=24: BeastLloyd, RagingBeast, HuntingBeast, DemonicTigerBlade, DemonicThrust;
        25..=29: RainingTigerBlade, TempestThrust, TempestBeast, BeastSwordRain, RisingFalcon;
        30..=35: FinalJustice, SonicBurst, AuroraSlash, HolyGuardian, Guardian, RayThrust;
        36..=39: DualRayThrust, TripleRayThrust, RaySatellite, TripleRaySatellite;
        40..=44: PowHammer, PowPowHammer, HammerRain, ParaBall, TorrentialParaBall;
        45..=49: RingWhirlwind, RingCyclone, ListraColette47, WhirlwindRush, ListraColette49;
        50..=55: GrandChariot, GrandFall, StardustCross, MirageSaber, DancingSickles, FinalFury;
        56..=59: AngelFeathers, HolySong, JudgmentColetteAndZelos, Sacrifice;
        60..=66: GrandCross, Sephiroth, AquaEdge, Spread, TidalWave, AquaLaser, FireBallGenis;
        67..=69: EruptionGenis, Explosion, FlameLance;
        70..=75: WindBladeGenis, AirThrustGenis, Cyclone, AirBlade, StoneBlastGenis, Stalagmite;
        76..=79: GroundDasher, GraveGenis, LightningGenis, SparkWave;
        80..=85: Indignation, ThunderBladeGenis, Icicle, IceTornado, FreezeLancer, RagingMist;
        86..=89: DreadedWave, Gungnir, SpiralFlare, ThunderArrow;
        90..=96: GravityWell, Atlas, Absolute, EarthBite, PrismSword, MeteorStorm, DivinePower;
        97..=99: Tetraspell, FirstAidRaine, Nurse;
        100..=107: Heal, Recover, Purify, Restore, Dispel, Nullify, AntiMagic, Sharpness;
        108..=109: Acuteness, Keenness;
        110..=116: Barrier, FieldBarrier, Permaguard, Photon, Ray, HolyLance, Charge;
        117..=119: HealingStream, HealingWind, Cure;
        120..=125: HealingCircle, Resurrection, Revitalize, Revive, MagicShell, PyreSeal;
        126..=129: PowerSeal, PowerSealPinion, PowerSealAbsolute, SerpentSeal;
        130..=134: SerpentSealPinion, SSealAbsolute, MirageSeal, MirageSealPinion, MSealAbsolute;
        135..=139: LifeSeal, SpiritSeal, SSealFire, TSealEarth, SummonCorrine;
        140..=145: ForceSeal, DemonSeal, PurgatorySeal, CycloneSeal, Unassigned144, LightSpear;
        146..=149: VictoryLightSpear, LightSpearCannon, HellPyre, LightningBlade;
        150..=154: DemonSpear, SLightningBlade, SpiritOfTheEarth, EternalChaos, Destruction;
        155..=158: DeadlyDestruction, InfiniteDestruction, FieryDestruction, Ultimate;
        159: Punishment;
        160..=163: DualPunishment, RisingPunishment, FinalityPunishment, Infliction;
        164..=167: DualInfliction, ResoluteInfliction, FinalityInfliction, Devastation;
        168..=169: FiniteDevastation, MassDevastation;
        170..=173: FieryInfliction, EternalDamnation, BeastPresea, EndlessInfliction;
        174..=178: EternalWind, EternalDevastation, CrescentMoon, SpinKick, TripleKick;
        179: Wolverine;
        180..=185: HeelKick, DragonFang, SwallowKick, SwallowDance, DragonDance, EagleDive;
        186..=189: EagleRage, EagleFall, RisingDragon, DragonFury;
        190..=195: DragonRage, HeavensCharge, Healer, ChiHealer, GrandHealer, TripleRageKick;
        196..=199: DragonStrike, CrescentDarkMoon, HeavenRising, DragonsTalon;
        200..=205: Rage, Mirage, DamageGuard, ForceField, GuardianSeal, EarthlyProtection;
        206..=208: Bastion, DemonFangZelosAndKratos, DoubleDemonFangZelosAndKratos;
        209: FierceDemonFangZelosAndKratos;
        210..=211: SonicThrustZelosAndKratos, HurricaneThrustZelosAndKratos;
        212..=213: SuperSonicThrustZelosAndKratos, FireBallZelosAndKratos;
        214..=216: EruptionZelosAndKratos, WindBladeZelosAndKratos, AirThrustZelosAndKratos;
        217..=219: StoneBlastZelosAndKratos, GraveZelosAndKratos, LightningZelosAndKratos;
        220..=223: ThunderBladeZelosAndKratos, FirstAidZelosAndKratos, SacredLight, ItemThief;
        224..=229: ItemRover, InspectEye, AcidRain, TimeStop, FalconsCrest, SSealWater;
        230..=235: SSealWind, SSealLight, TSealIce, TSealLightning, TSealDarkness, SummonFire;
        236..=239: SummonWater, SummonWind, SummonLight, SummonEarth;
        240..=244: SummonIce, SummonLightning, SummonDarkness, SummonOrigin, SummonBirth;
        245..=249: SummonHeart, DarkSphere, FairyCircle, IndignationJudg, HolyBinds;
        250: BloodyLance;
        /// Colette's technique selects battle scene 296. The original
        /// technique table masks the name as `-????-`.
        251..=253: HolyJudgment = "unassigned-251", JudgmentKratos, LightningThrust;
        254..=257: LightningTiger, GraveBladeLloyd, GraveBladeZelosAndKratos, IceHammer;
        258..=259: SuperSwallowDance, RisingPhoenix;
        // Steam adds two techniques at IDs 260 and 261.
        262..=266: BlazingTempest, DecisiveSlice, PunishingGale, DecimatingStorm, BlazingStrike;
        267: StormDance;
    }
}
