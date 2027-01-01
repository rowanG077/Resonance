//! Kind selectors for native treasure creation; custom models use per-field slots.
ids! {
    pub enum TreasureKind: u8 {
        Chest = 0,
        ReinforcedChest = 1,
        Bag = 2,
        CustomModel0 = 3,
        CustomModel1 = 4,
    }
}

// Save bits for native treasure containers and scripted pickups.
// Room prefixes follow FieldId. Rewards identify the original contents.
asset_schema_derive::catalogue! {
    pub enum TreasureFlag: u16 plain in_source_order {
        10..=11: IseliaForest0192AppleGel, IseliaForest0192LifeBottle;
        12..=13: IseliaForest0233AppleGelChest12, IseliaForest0233OrangeGel;
        14..=15: IseliaForest0233AppleGelChest14, MartelTemple0307AppleGel;
        16..=18: MartelTemple0307LifeBottle, MartelTemple0307250Gald, MartelTemple0308LifeBottle;
        19..=20: MartelTemple0308PanaceaBottle, IseliaForest0233LeatherGlove;
        21..=23: TrietRuins0220AppleGel, TrietRuins0219LemonGel, TrietRuins0220LifeBottle;
        24..=26: TrietRuins0220Bracelet, TrietRuins0220Savory, TrietRuins0220Circlet;
        27..=29: TrietRuins0220Stiletto, TrietRuins0220Mumei, TrietRuins02201000Gald;
        30..=32: OssaTrail0348BattleStaff, OssaTrail0349MelangeGel, OssaTrail0349AppleGel;
        33..=35: OssaTrail0350OrangeGel, OssaTrail0351FineGuard, OssaTrail0351BlackSilver;
        36..=38: OssaTrail0352BeastFang, OssaTrail0352EXGemLv1, ThodaGeyser0007MermaidSTear;
        39..=41: ThodaGeyser0007Circlet, ThodaGeyser0007LifeBottle, ThodaGeyser0008StunBracelet;
        42..=44: ThodaGeyser0008Circlet, ThodaGeyser0008WhiteSilver, ThodaGeyser0008OrangeGel;
        45..=46: ThodaGeyser0009EXGemLv1, SylvarantBase0267BeastHide;
        47..=48: SylvarantBase0274MagicalCloth, SylvarantBase0278BeastFang;
        49..=50: SylvarantBase02711500Gald, BalacrufMausoleum05071800Gald;
        51..=52: BalacrufMausoleum0508BeastFang, BalacrufMausoleum0508BeastHide;
        53..=54: BalacrufMausoleum0508IronGuard, BalacrufMausoleum0508BlueRibbon;
        55..=56: BalacrufMausoleum0509BlueRibbon, BalacrufMausoleum0509EXGemLv2;
        63..=65: AsgardRanch0208BeastHide, AsgardRanch0213WhiteRobe, AsgardRanch0213IronBracelet;
        66..=67: AsgardRanch0215CardOfEarth, AsgardRanch0215StunCharm;
        68..=69: AsgardRanch0212LamellarLeather, AsgardRanch0212ClericSHat;
        70..=72: AsgardRanch0212Pellets, AsgardRanch0213EXGemLv2, TowerOfMana0366IronMail;
        73..=74: TowerOfMana0366EXGemLv2Chest73, TowerOfMana0366EXGemLv2Chest74;
        75..=77: TowerOfMana0366LunarGuard, TowerOfMana0366MoonRobe, TowerOfMana0364ArmetHelm;
        78..=80: TowerOfMana0368StingerRing, SylvarantBase0279EXGemLv2, SylvarantBase0279StrawHat;
        81..=82: SylvarantBase0280ProtectRing, FoojiMountains0418CardOfFire;
        83..=84: FoojiMountains0418MistyRobe, FoojiMountains0418BlackOnyx;
        85..=86: FoojiMountains0418CoolOrbit, FoojiMountains0417EXGemLv2;
        88: Meltokio04682500Gald;
        90: Meltokio0466EXGemLv3;
        94..=96: Meltokio0467Breastplate, Meltokio0466SpiritRing, GaoracchiaForest0512PhoenixRod;
        97..=98: GaoracchiaForest0513WitchSRobe, GaoracchiaForest0513PrettyRibbon;
        99..=100: GaoracchiaForest0514AngelBracelet, GaoracchiaForest0512DrainCharm;
        101..=102: ToizeValleyMine0412SaintRapier, ToizeValleyMine0412SandSaber;
        103..=104: ToizeValleyMine0412CrescentAx, ToizeValleyMine0413IronGreaves;
        105..=106: ToizeValleyMine0413SilkRobe, ToizeValleyMine0413ThunderCape;
        107..=108: ToizeValleyMine0413SuperPellets, ToizeValleyMine0414EXGemLv3;
        109..=110: ToizeValleyMine0415Sage, ToizeValleyMine0415EXGemLv1;
        111..=112: TempleOfEarth0236Bellebane, TempleOfEarth0236EXGemLv1;
        113..=114: TempleOfEarth0236EXGemLv2, TempleOfEarth0236EXGemLv3;
        115..=116: TempleOfEarth0236AncientRod, TempleOfEarth0236Bardiche;
        117..=118: TempleOfEarth0236GhostShell, TempleOfEarth0235MythrilGuard;
        119..=120: TempleOfEarth0237MythrilBracelet, TempleOfEarth0237MythrilCirclet;
        121..=122: TempleOfIce0323Defenser, TempleOfIce0323AncientRobe;
        123..=124: TempleOfIce0323MythrilShield, TempleOfIce0324IceCoffin;
        125..=126: TempleOfIce0324MythrilArmor, TempleOfIce0324MythrilGauntlet;
        127..=129: TempleOfIce0324Rosemary, TempleOfIce0324EXGemLv2, TempleOfIce0324EXGemLv3;
        130..=131: IslandRanch0230Saffron, IslandRanch0230EXGemLv1;
        132..=133: IslandRanch0230EXGemLv2Chest132, IslandRanch0230EXGemLv2Chest133;
        134..=135: IslandRanch0230EXGemLv3Chest134, IslandRanch0230EXGemLv3Chest135;
        136..=137: IslandRanch0230EXGemLv4, IslandRanch0230MythrilAx;
        138..=139: IslandRanch0230MythrilGreaves, IslandRanch0230HolyCloak;
        140..=142: IslandRanch0230Minazuki, IslandRanch0230ReviveRing, IslandRanch0228StoneCharm;
        143..=144: IseliaHumanRanch0194Muramasa, IseliaHumanRanch0194SolarSpinner;
        145..=146: IseliaHumanRanch0194RuneStaff, IseliaHumanRanch0194EtherSword;
        147..=148: IseliaHumanRanch0194WarHammer, IseliaHumanRanch0196AquaGreaves;
        149..=150: IseliaHumanRanch0196RuneMail, IseliaHumanRanch0196RuneGuard;
        151..=152: IseliaHumanRanch0196Hairpin, IseliaHumanRanch0196RuneGauntlet;
        153..=154: IseliaHumanRanch0196RuneCloak, IseliaHumanRanch0196RuneCirclet;
        155..=156: IseliaHumanRanch0196RuneRobe, IseliaHumanRanch0196RuneShield;
        157..=158: IseliaHumanRanch0194LovelyMittens, TempleOfDarkness0125EXGemLv2;
        159..=160: TempleOfDarkness0127EXGemLv2, TempleOfDarkness0126EXGemLv3;
        161..=162: TempleOfDarkness0127EXGemLv4, TempleOfDarkness0126ShadowDancer;
        163..=164: TempleOfDarkness0125Headband, YmirForest0519ResistRing;
        165..=166: YmirForest0520CrystalShell, YmirForest0521MaidSHairband;
        167..=168: YmirForest0519SolarGuard, YmirForest0519Gladius;
        169..=170: LatheonGorge0492EXGemLv4Chest169, LatheonGorge0492RarePellets;
        171..=172: LatheonGorge0493EXGemLv3Chest171, LatheonGorge0492EXGemLv4Chest172;
        173..=174: LatheonGorge0494EXGemLv4, LatheonGorge0494Toroid;
        175..=176: LatheonGorge0493EXGemLv3Chest175, LatheonGorge0497BattlePick;
        177..=178: LatheonGorge0494FlareGreaves, LatheonGorge0496Draupnir;
        179..=180: LatheonGorge0498StarCap, LatheonGorge0498RareShield;
        181..=182: TowerOfSalvation0164LaserBlade, TowerOfSalvation0164Nagazuki;
        183..=184: TowerOfSalvation0163DragonFang, TowerOfSalvation0155RareGuard;
        185..=186: TowerOfSalvation0162HolyRobe, TowerOfSalvation0161HolyCirclet;
        187..=188: TowerOfSalvation0160EnergyTablets, TowerOfSalvation0166EXGemLv2;
        189..=190: TowerOfSalvation0154EXGemLv3, TowerOfSalvation0163EXGemLv3;
        191..=192: TowerOfSalvation0159EXGemLv4, TempleOfLightning0476EXGemLv2;
        193..=194: TempleOfLightning0475EXGemLv3, TempleOfLightning0475ShiningStar;
        195..=196: TempleOfLightning0476ThunderScepter, TempleOfLightning0476PowerGreaves;
        197..=198: TempleOfLightning0475SilverGuard, TempleOfLightning0477BattleCloak;
        199..=200: TempleOfLightning0476DuelHelm, TetheallaBase0254Lavender;
        201..=202: TetheallaBase0262EXGemLv2, TetheallaBase0264EXGemLv3;
        203..=204: TetheallaBase0253DragonTooth, TetheallaBase0253LightningSword;
        205..=206: TetheallaBase0263CardOfIce, TetheallaBase0254TomahawkLance;
        207..=208: TetheallaBase0254SilverMail, TetheallaBase0265SilverCirclet;
        209..=210: TetheallaBase0254BeamShield, TetheallaBase0254AquaCape;
        211..=212: TowerOfSalvation0171DiamondShell, TowerOfSalvation0169OgreAx;
        213..=214: TowerOfSalvation0169HanumanSStaff, TowerOfSalvation0169SouthernCross;
        215..=216: TowerOfSalvation0171PhoenixCloak, TowerOfSalvation0170HeavenlyRobe;
        217..=218: TowerOfSalvation0170StarMail, TowerOfSalvation0170EXGemLv4;
        219..=220: TowerOfSalvation0170EnergyTablets, TowerOfSalvation0171StarGuard;
        221..=222: TowerOfSalvation0172ShamanDress, TowerOfSalvation0172EXGemLv3;
        223..=224: TowerOfSalvation0174StarHelm, TowerOfSalvation0175StarShield;
        225..=226: TowerOfSalvation0176StarCirclet, TowerOfSalvation0176StarGauntlet;
        227..=228: TowerOfSalvation0176EXGemLv3, TowerOfSalvation0182EXGemLv2;
        229..=230: TowerOfSalvation0182StarBracelet, TowerOfSalvation0177EXGemLv4;
        231: TowerOfSalvation0177SpiritBottle;
        238..=239: IseliaHumanRanch0193RuneHelm, IseliaHumanRanch0193OrangeGel;
        240: IseliaForest0233500Gald;
        245..=247: IseliaHumanRanch0194CorLeonis, IslandRanch0228HolyStaff, IslandRanch0228Vajra;
        248: ToizeValleyMine0413Battlesuit;
        // FieldId labels the Torent Forest rooms 0479–0484 as Heimdall.
        250..=252: Heimdall0479Stardust, Heimdall0479CrystalDagger, Heimdall0480Acalanatha;
        253..=255: Heimdall0482ManaProtector, Heimdall0482WarlockGarb, Heimdall0482ShieldRing;
        256..=257: Heimdall0482EXGemLv4Chest256, Heimdall0482EXGemLv3;
        258..=259: Heimdall0482EXGemLv4Chest258, Heimdall0480AngelSTear;
        260..=261: DerrisKharlan0128EXGemLv2, DerrisKharlan0128EXGemLv3;
        262..=263: DerrisKharlan0135NinjaSword, DerrisKharlan0129EXGemLv4Chest263;
        264..=265: DerrisKharlan0129EXGemLv3, DerrisKharlan0129GoldenHelm;
        266..=267: DerrisKharlan0129EXGemLv4Chest266, DerrisKharlan0129MagicalRibbon;
        268..=269: DerrisKharlan0133EXGemLv4, DerrisKharlan0133BlueShield;
        270..=271: DerrisKharlan0134ShieldRing, DerrisKharlan0134DemonSSeal;
        272..=273: DerrisKharlan0134Elixir, DerrisKharlan0134SpiritBottle;
        274..=275: DerrisKharlan0134EnergyTablets, TetheallaBase0254EXGemLv3;
        276..=277: TempleOfLightning0476EXGemLv3, TempleOfLightning0478SpiritBottle;
        278..=279: DerrisKharlan0135ElementalGuard, DerrisKharlan0134PrismGuard;
        280: DerrisKharlan0134MortalityCloak;
        // Scripted pickups and custom chests grant their items directly.
        89: Meltokio0469EXGemLv2;
        93: Meltokio0469GreatAx;
        87: Meltokio0469EXGemLv1;
        91..=92: Meltokio0469Thunderbolt, Meltokio0469CardOfLightning;
        60: PalmacostaRanch0202RedCard;
        57..=58: PalmacostaRanch0202WhiteSilver, PalmacostaRanch0202OmegaShield;
        59: PalmacostaRanch0202MageCloak;
        61..=62: PalmacostaRanch0202OrangeGel, PalmacostaRanch0202EXGemLv2;
        232..=233: PalmacostaRanch0202LifeBottle, PalmacostaRanch0202PanaceaBottle;
        234..=235: PalmacostaRanch0203AppleGel, PalmacostaRanch0203OrangeGelChest235;
        236..=237: PalmacostaRanch0203LifeBottle, PalmacostaRanch0203OrangeGelChest237;
        241..=242: PalmacostaRanch0206LifeBottle, PalmacostaRanch0206AppleGel;
        243..=244: PalmacostaRanch0206OrangeGel, PalmacostaRanch0206MelangeGel;
    }
}

// Reward values below 1024 identify items.
ids! { pub enum TreasureRewardEncoding: u16 { GaldBase = 1024 } }
