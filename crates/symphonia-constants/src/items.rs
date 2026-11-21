asset_schema_derive::catalogue! {
    pub enum ItemId: u16 named {
        0..=6: NoItem = "", AppleGel, LemonGel, OrangeGel, PineappleGel, MelangeGel, MiracleGel;
        7..=9: Elixir, EnergyTablets, SpiritBottle;
        10..=14: PanaceaBottle, LifeBottle, MiracleBottle, AntiMagicBottle, FlareBottle;
        15..=19: FlanoirPotion, GuardBottle, AcuityBottle, SyrupBottle, PalmaPotion;
        20..=26: ShellBottle, MizuhoPotion, RuneBottle, HolyBottle, DarkBottle, Savory, Sage;
        27..=29: Lavender, Bellebane, Rosemary;
        30..=36: Saffron, RedSavory, RedSage, RedLavender, RedBellebane, RedRosemary, RedSaffron;
        37..=39: MagicLens, AllDivide, Hourglass;
        40..=42: EXGemLv1 = "ex-gem-lv1", EXGemLv2 = "ex-gem-lv2", EXGemLv3 = "ex-gem-lv3";
        43..=47: EXGemLv4 = "ex-gem-lv4", AquaQuartz, GreenQuartz, RedQuartz, YellowQuartz;
        48..=49: BlueQuartz, PurpleQuartz;
        50..=54: BlackQuartz, WhiteQuartz, UnicornHorn, BoltzmanSBook, MapOfBalacruf;
        55..=59: SorcererSRing, TowerKey, CardKey, WingPack, InhibitorOre;
        60..=65: Pass, ColetteSNecklace, LylaSLetter, SpirituaStatue, DesianOrb, ManaFragment;
        66..=69: ManaLeafHerb, Zircon, TetheAllaMap, SylvarantMap;
        70..=74: CollectorSBook, MonsterList, FigurineBook, TrainingManual, EternalRing;
        75..=79: MetalSphere, MagicalCloth, Mythril, BeastFang, Brass;
        80..=86: BeastHide, WhiteSilver, BlackSilver, MysticHerb, MermaidSTear, Pork, Beef;
        87..=89: Chicken, JuicyMeat, BeefStrips;
        90..=98: Snapper, Tuna, Cod, Squid, Shrimp, Octopus, Tomato, BellPepper, Cucumber;
        99: Cabbage;
        100..=108: Lettuce, Mushroom, Potato, Onion, Radish, Carrot, Strawberry, Banana, Grapes;
        109: Apple;
        110..=119: Lemon, Peach, Pear, Melon, Pineapple, Kirima, Amango, Rice, BarleyRice, Pasta;
        120..=127: Panyan, Bread, Roll, PurpleSatay, WhiteSatay, RedSatay, BlackSatay, Egg;
        128..=129: Cheese, Milk;
        130..=138: Seaweed, Kelp, Tofu, Konjac, Miso, WoodenBlade, Rapier, Mumei, KnightSSaber;
        139: Masamune;
        140..=146: Osafune, Sinclaire, NimbleRapier, OgreSword, Kotetsu, Shiden, SaintRapier;
        147..=149: DragonTooth, Defenser, ElementalBrand;
        150..=155: Muramasa, WasierRapier, AngelSTear, NinjaSword, MaterialBlade, KusanagiBlade;
        156..=159: ValkyrieSaber, PaperFan, Nebilim, Chakram;
        160..=165: FlyingDisk, DuelRing, SlicerRing, MysticRing, StingerRing, RayThrust;
        166..=169: MythrilRing, Shuriken, SolarSpinner, LunarRing;
        170..=177: Toroid, Stardust, AngelSHalo, Tambourine, EvilEye, Nova, FineStar, DuelStar;
        178..=179: FallingStar, CoolOrbit;
        180..=184: Thunderbolt, ShiningStar, ShadowDancer, CorLeonis, NorthernLights;
        185..=189: SouthernCross, FinalPlayer, OneWorld, Phantasmagoria, Disaster;
        190..=196: Rod, BattleStaff, GemRod, EarthRod, RubyWand, RuneStaff, GaleStaff;
        197..=199: PhoenixRod, HolyStaff, ThunderScepter;
        200..=205: AncientRod, HanumanSStaff, CrystalRod, DeckBrush, HeartOfChaos, SpellCard;
        206..=209: CardOfWater, CardOfEarth, CardOfFire, CardOfLightning;
        210..=216: CardOfWind, CardOfIce, Vajra, Yaksa, Asura, Acalanatha, DivineJudgment;
        217..=219: MoneyBag, GatesOfHell, Stiletto;
        220..=225: EarthDagger, HydraDagger, AssaultDagger, FlameDagger, Gladius, CrystalDagger;
        226..=229: ToyDagger, Fafnir, LongSword, SteelSword;
        230..=235: SilverSword, AquaBrand, SandSaber, LightningSword, IceCoffin, EtherSword;
        236..=239: Flamberge, LaserBlade, Excalibur, LastFencer;
        240..=245: BaseballBat, SoulEater, Francesca, BattleAx, GreatAx, CrescentAx;
        246..=249: TomahawkLance, Halberd, Bardiche, MythrilAx;
        250..=255: WarHammer, BattlePick, StrikeAx, OgreAx, BahamutSTear, GaiaCleaver;
        256..=259: PowHammerDX = "pow-hammer-dx", Diablos, LeatherGreaves, IronGreaves;
        260..=265: PowerGreaves, Venom, BearClaw, GhostShell, MythrilGreaves, AquaGreaves;
        266..=269: CrystalShell, FlareGreaves, DragonFang, DiamondShell;
        270..=275: KaiserGreaves, Dynast, GloryArts, Apocalypse, SoftLeather, ChainMail;
        276..=279: RingMail, IronMail, SplintMail, Breastplate;
        280..=285: Battlesuit, SilverMail, MythrilArmor, RuneMail, Brunnhilde, Reflect;
        286..=289: RarePlate, DragonMail, GoldenArmor, StarMail;
        290..=295: Mumbane, LeatherGuard, FineGuard, IronGuard, ElvenProtector, LunarGuard;
        296..=299: RuneGuard, StarGuard, PrismGuard, ManaProtector;
        300..=305: ElementalGuard, Cloak, WhiteCloak, AmberCloak, SilkCloak, RuneCloak;
        306..=309: HolyCloak, MythrilMesh, StarCloak, PhoenixCloak;
        310..=316: MortalityCloak, Robe, FeatherRobe, MistyRobe, WitchSRobe, SilkRobe, RuneRobe;
        317..=319: HolyRobe, SpiritRobe, ShamanDress;
        320..=326: Kannazuki, LeatherHelm, IronHelm, ArmetHelm, CrossHelm, DuelHelm, RuneHelm;
        327..=329: Sigurd, RareHelm, StarHelm;
        330..=335: GoldenHelm, UnclassifiedHelm, Ribbon, BlueRibbon, StripedRibbon, TartanRibbon;
        336..=339: PrettyRibbon, Hairpin, MaidSHairband, MagicalRibbon;
        340..=346: Beret, ClericSHat, StrawHat, PointedHat, RuneHat, Headband, StarCap;
        347..=349: AifreadSHat, Circlet, SilverCirclet;
        350..=354: GoldCirclet, MythrilCirclet, RuneCirclet, HolyCirclet, StarCirclet;
        355..=359: ElementalCirclet, LidShield, WoodenShield, OmegaShield, MythrilShield;
        360..=365: RuneShield, RedShield, RareShield, Arredoval, StarShield, BeamShield;
        366..=369: BlueShield, LeatherGlove, IronGauntlet, ClawGauntlet;
        370..=374: MythrilGauntlet, RuneGauntlet, PenguinistGloves, RareGauntlet, StarGauntlet;
        375..=379: HyperGauntlet, Bracelet, IronBracelet, MythrilBracelet, LapisBracelet;
        380..=385: StarBracelet, AngelBracelet, Draupnir, ShieldRing, Gloves, KitchenMittens;
        386..=389: PrettyMittens, BridalGloves, SilkGloves, CuteMittens;
        390..=394: LovelyMittens, KatzMittens, PoisonCharm, DrainCharm, StoneCharm;
        395..=399: ParalysisCharm, StunCharm, Amulet, Talisman, BlueTalisman;
        400..=404: ManjiSeal, StunBracelet, HealBracelet, SpiritBangle, YasakaniJewel;
        405..=409: YataMirror, EmeraldRing, FaerieRing, ProtectRing, ForceRing;
        410..=415: ResistRing, ReflectRing, HolyRing, SpiritRing, ReviveRing, AttackRing;
        416..=419: DefenseRing, MagicRing, WarriorSymbol, GuardianSymbol;
        420..=425: RabbitSFoot, HolySymbol, SpiritSymbol, DarkSeal, DemonSSeal, ExtremeSymbol;
        426..=429: MysticSymbol, KronaSymbol, AttackSymbol, Cape;
        430..=435: LeatherCape, ThiefSCape, ElvenCape, AquaCape, FlareCape, ThunderCape;
        436..=439: RuneCape, Boots, LeatherBoots, ElvenBoots;
        440..=445: WaterSpider, HeavyBoots, RuneBoots, PersianBoots, JetBoots, Aquamarine;
        446..=449: Amethyst, Opal, Garnet, Sapphire;
        450..=457: Diamond, Topaz, Ruby, Sardonyx, BlackOnyx, Moonstone, MagicMist, ReverseDoll;
        458..=459: Sephira, BlueSephira;
        460..=465: HardLeather, LamellarLeather, SilverGuard, RareGuard, MageCloak, DruidCloak;
        466..=469: WarlockGarb, BattleCloak, WhiteRobe, Yayoi;
        470..=475: Minazuki, Nagazuki, MirrorShard, SpiderFigurine, ChippedDagger, DerrisEmblem;
        476..=479: StrikeRing, TechnicalRing, ElevatorKey, MithosPanpipe;
        480..=484: LinkiteOcarina, SnowHare, TheChosenSOrb, KratosLocket, ElfElderSStaff;
        485..=489: MythrilGuard, SolarGuard, ElderCloak, MoonRobe, AncientRobe;
        490..=494: HeavenlyRobe, MemoryGem, EmployeeID = "employee-id", PastStone, FutureStone;
        495..=499: YmirFruit, EXGemMax = "ex-gem-max", KingSLetter, CorrineSBell, RenameGem;
        500..=504: LinkiteNut, ExsphereShard, BlueCandle, CelsiusTear, KuchinawaSCharm;
        505..=509: PurpleCard, RedCard, BlueCard, BlueSeed, WhiteSeed;
        510..=514: TheChosenSBible, SacredStone, StepRing, PenguinistQuill, SheenaSLetter;
        515..=519: Pellets, FinePellets, SuperPellets, RarePellets, AssassinSRing;
        520..=524: Turquoise, VirginiaSDiary, AifreadSLetter, NebilimSKey, SecretNotebook;
        525..=527: PinkPearlRing, SpirituaSRing, VinheimKey;
    }
}

asset_schema_derive::catalogue! {
    /// Item categories follow the order of the menu captions.
    /// The inventory sprites use the same order starting at Gel.
    #[cfg_attr(feature = "serde", serde(try_from = "String", into = "String"))]
    #[index_base(0)]
    pub enum ItemCategory: u8 named {
        0..=9: Unclassified, Gel, Medicine, Bottle, Herb, Utility, Quartz, Meat, Fish, Vegetable;
        10..=12: Fruit, Carbs, MiscellaneousFood = "miscellaneous_food";
        13..=20: DualBlades = "dual_blades", Dagger, Chakram, Bow, Kendama, Staff, Card, Sword;
        21..=29: Axe, LegGuard = "leg_guard", Armor, Guard, Cloak, Robe, Helmet, Hat, Ribbon;
        30..=39: Circlet, Shield, Gauntlet, Bracelet, Gloves, Charm, Ring, Symbol, Cape, Boots;
        40..=44: Jewel, Doll, Article, Collectible, BattleItem = "battle_item";
        45..=47: KeyItem = "key_item", TradeMaterial = "trade_material", Other;
    }
}

impl TryFrom<String> for ItemCategory {
    type Error = crate::UnknownName;
    fn try_from(name: String) -> Result<Self, Self::Error> {
        Self::ALL
            .into_iter()
            .find(|value| value.resource_name() == Some(name.as_str()))
            .ok_or(crate::UnknownName("ItemCategory", name))
    }
}

impl From<ItemCategory> for String {
    fn from(value: ItemCategory) -> Self {
        value
            .resource_name()
            .expect("item category wire name")
            .into()
    }
}

ids! {
    /// Item rule classes. The two accessory slots accept the same class.
    #[cfg_attr(feature = "serde", serde(try_from = "u8", into = "u8"))]
    pub enum EquipmentClass: u8 {
        Weapon = 0, Body = 1, Head = 2, Arm = 3, Accessory = 4, Narikiri = 5,
    }
}

impl crate::EquipmentSlot {
    pub const fn equipment_class(self) -> EquipmentClass {
        match self {
            Self::Weapon => EquipmentClass::Weapon,
            Self::Body => EquipmentClass::Body,
            Self::Head => EquipmentClass::Head,
            Self::Arm => EquipmentClass::Arm,
            Self::Accessory1 | Self::Accessory2 => EquipmentClass::Accessory,
        }
    }
}

ids! {
    /// Inventory tabs, including the unsorted recent items view.
    #[index_base(0)]
    pub enum InventoryTab: u8 {
        Recent = 0, Items = 1, Weapons = 2, Body = 3, Head = 4,
        Arm = 5, Accessories = 6, Food = 7, KeyItems = 8,
    }
}

impl ItemCategory {
    pub const fn inventory_tab(self) -> Option<InventoryTab> {
        use ItemCategory::*;
        Some(match self {
            Unclassified => return None,
            Gel | Medicine | Bottle | Herb | Utility | Quartz | Collectible | BattleItem
            | TradeMaterial | Other => InventoryTab::Items,
            Meat | Fish | Vegetable | Fruit | Carbs | MiscellaneousFood => InventoryTab::Food,
            DualBlades | Dagger | Chakram | Bow | Kendama | Staff | Card | Sword | Axe
            | LegGuard => InventoryTab::Weapons,
            Armor | Guard | Cloak | Robe => InventoryTab::Body,
            Helmet | Hat | Ribbon | Circlet => InventoryTab::Head,
            Shield | Gauntlet | Bracelet | Gloves => InventoryTab::Arm,
            Charm | Ring | Symbol | Cape | Boots | Jewel | Doll | Article => {
                InventoryTab::Accessories
            }
            KeyItem => InventoryTab::KeyItems,
        })
    }

    pub const fn equipment_kind(self) -> Option<EquipmentClass> {
        match self.inventory_tab() {
            Some(InventoryTab::Weapons) => Some(EquipmentClass::Weapon),
            Some(InventoryTab::Body) => Some(EquipmentClass::Body),
            Some(InventoryTab::Head) => Some(EquipmentClass::Head),
            Some(InventoryTab::Arm) => Some(EquipmentClass::Arm),
            Some(InventoryTab::Accessories) => Some(EquipmentClass::Accessory),
            _ => None,
        }
    }
}

asset_schema_derive::catalogue! {
    /// Primary and active item effects. Only effects with a description
    /// key have published text. Other effects take their names from the
    /// equipment that carries them or remain unassigned.
    pub enum EquipmentEffectId: u8 named {
        0..=4: None = "", PoisonImmunity, StunImmunity, ParalysisImmunity, WeaknessImmunity;
        5..=7: PetrificationImmunity, Unassigned6 = "", CurseImmunity;
        9..=10: ReducedItemEffectImmunity, HeavyImmunity;
        12..=14: PhysicalAilmentImmunity, PhysicalAilmentResistance, ShorterStun;
        33: Venom = "";
        38..=39: GhostShell = "", HeavyBoots = "";
        47..=51: FasterCasting, ThirdTpCost, HalfTpCost, SmallHpRegeneration, SmallTpRegeneration;
        52..=53: LargeHpRegeneration, LargeTpRegeneration;
        60..=61: HpOnDefeat, TpOnDefeat;
        64..=65: IncreasedPhysicalDamage, ReducedPhysicalDamage;
        68: IncreasedMagicDamage;
        73..=74: FasterMovement, SlowerMovement;
        79..=81: ExperienceBonus50Percent, ExperienceBonus100Percent, GaldBonus50Percent;
        82..=85: GaldBonus100Percent, FasterEscape, RabbitsFootFirst = "", RabbitsFootSecond = "";
        86..=87: DarkSeal = "", DemonsSeal = "";
        97..=101: PlantDamage, UndeadDamage, BeastDamage, MagicalDamage, MachineDamage;
        102..=106: HumanDamage, BirdDamage, InsectDamage, AquaticDamage, ImmaterialDamage;
        107..=108: DragonDamage, AngelDamage;
    }
}
