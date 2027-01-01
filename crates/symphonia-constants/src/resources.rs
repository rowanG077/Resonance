//! Shared model and motion resources. Motion names identify the resource
//! independently of how an actor uses it.

/// Smaller keys depend on the scene's model bindings and standalone resources.
pub const FIRST_SHARED_FIELD_RESOURCE: u32 = 53;

// Shared images used as field overlays.
ids! { pub enum FieldOverlayId: u32 {
    RadialBurst = 68611 => "effects/overlays/radial-burst",
    OrnateRing = 68614 => "effects/overlays/ornate-ring",
} }

ids! { pub enum BuiltinFieldModelId: i32 {
    /// Built-in model with a single Sphere01 node. Field actors using it
    /// start hidden with shadows, collision and grounding disabled. Scripts
    /// can change those properties after spawning.
    Sphere = 24,
} }

asset_schema_derive::catalogue! {
    // A repeated model path has a separate NameIdN identity for each native ID.
    pub enum FieldModelId: u32 named {
        "props/";
        165, 361: alias EncounterBird;
        174: alias TreasureChest;
        324: alias RoastChicken;
        20: EncounterSkullIselia;
        31: SailboatSmall;
        162..=164: EncounterPlant, EncounterBeast, EncounterSkull;
        166..=167: EncounterMachine, EncounterSoldier;
        168..=169: EncounterAngel, EncounterDragon1;
        170..=173: EncounterWorm, EncounterFish, EncounterSlug, EncounterDragon2;
        175: RedCrystalMarker;
        177: SkyBox;
        267..=269: SealDoor, Sailboat, StoneBlock;
        270..=274: WoodenPillar1, WoodenPillar2, WoodenCrate, BlueSwitchBlock, SpikedWall1;
        275..=277: SpikedWall2, FloorSpikes1, FloorSpikes2;
        279: DoubleStoneDoor;
        280..=286: StoneDoor, StoneBridge, BlueStoneDoor, BlueFan, RedFan, WhiteFan, GreenFan;
        287..=288: YellowFan, StonePedestal;
        290: DarkBoulder;
        317..=319: Model317, Model318, Model319;
        320..=321: Model320, Model321;
        326: Model326;
        350: GenisKendamaField = "model-131310";
        // All ring stations share this model.
        131286: alias RoastChicken;
        2147418368: alias TreasureChest;
        363: SorcerersRingStation = "model-363";
        68192..=68193: BrownBookClosed, BrownBookOpen;
        68196..=68197: GreenBook, WoodenBucket;
        68199: BlueBookOpen;
        68200..=68203: PurpleBookOpen, GreenBookOpen, RedBookOpen, OrnateBookOpen;
        131074: Model131074;
        131082: Model131082;
        131166..=131168: Model131166, Model131167, Model131168;
        131201: Model131201;
        131278: Model131278;
        131285: Model131285;
        131288..=131289: Model131288, Mug;
        131307..=131309: Model131307, Model131308, ColetteChakram = "model-131309";
        131310..=131311: GenisKendama = "model-131310", RaineStaff = "model-131311";
        131312..=131313: SheenaCard = "model-131312", SheenaSecondCard = "model-131313";
        131314..=131315: ZelosSword = "model-131314", ZelosShield = "model-131315";
        131316..=131317: PreseaAxe = "model-131316", RegalGreave = "model-131317";
        131318: RegalSecondGreave = "model-131318";
        131329: Model131329;
        131355..=131356: LloydSword = "model-131355", LloydSecondSword = "model-131356";
        131357..=131358: KratosSword = "model-131357", KratosShield = "model-131315";
        131359: Model131359;
        131360: Model131360;
        131383: Model131383;
        131385: Model131385;
        131393: Model131393;
        131395: Model131395;
        131399: Model131399;
        131412..=131416: Model131412, Model131413, Model131414, Model131415, Model131416;
        131417..=131419: Model131417, Model131418, Model131419;
        131421..=131423: Model131421, Model131422, Model131423;
        131441..=131442: Model131441, Model131442;
        536870912: SavePoint;
        2147418369: ReinforcedTreasureChest;
        2147418370: TreasureBag;

        "characters/";
        33, 131159: alias HalfElfMan1;
        39, 131165: alias Renegade;
        43, 131169: alias DesianMale;
        45, 131171: alias DesianMage;
        47, 131173: alias BoySylvarant;
        48, 131174: alias GirlSylvarant;
        49, 131175: alias ManSylvarant;
        50, 131176: alias Woman1Sylvarant;
        51, 131177: alias Man2Sylvarant;
        52, 131178: alias Woman3Sylvarant;
        53, 131179: alias OldManSylvarant;
        54, 131180: alias OldWomanSylvarant;
        55, 131181: alias TravelerSylvarant;
        56, 131182: alias SwordsmanSylvarant;
        57, 131183: alias MageSylvarant;
        58, 131184: alias ChefSylvarant;
        60, 131186: alias FarmerIselia;
        61, 131187: alias PeddlerSylvarant;
        64, 131190: alias SteamshipCrewman;
        66, 131192: alias Pastor1SylvarantAndPastorIselia;
        69, 131195: alias ManTriet;
        70, 131196: alias WomanTriet;
        71, 131197: alias BoyTriet;
        74, 131200: alias UniversityStudent1;
        77, 131203: alias SoldierPalmacosta;
        88, 131213: alias Man1TetheAlla;
        89, 131214: alias Woman2TetheAlla;
        90, 131215: alias Man3TetheAlla;
        92, 131217: alias LevinAndOldManTetheAlla;
        93, 131218: alias OldWomanTetheAlla;
        96, 131221: alias MageTetheAlla;
        98, 131223: alias MaidTetheAlla;
        100, 131225: alias PeddlerTetheAlla;
        109, 131234: alias ColiseumReceptionist;
        132, 131255: alias LumberjackOzette;
        152, 131275: alias Katz;
        153, 131276: alias JuniorKatz;
        156, 131279: alias AdventurerKatz;
        159, 131361: alias Dog;
        160, 131362: alias DogWhite;
        161, 131363: alias DogBrown;
        195, 131087: alias MayorOfIselia;
        197, 131089: alias Chocolat;
        202, 131283: alias ElvenElder;
        208, 131100: alias MilitiaIselia;
        210, 131102: alias Max;
        216, 131108: alias Dorr;
        217, 131109: alias Neil;
        218, 131110: alias Kilia;
        219, 131111: alias Clara;
        235, 131127: alias DoctorOfFlanoir;
        250, 131142: alias Kage;
        251, 131143: alias Undine;
        254, 131146: alias Gnome;
        255, 131147: alias Volt;
        256, 131148: alias Celsius;
        260, 131152: alias Shadow;
        330, 131290: alias BoyGreenHair;
        331, 131291: alias GirlBrownHair;
        332, 131292: alias ManBlueHairGreenJacket;
        333, 131293: alias Woman2Sylvarant;
        334, 131294: alias Man3Sylvarant;
        335, 131295: alias ManGreenHair;
        340, 131300: alias Man2TetheAlla;
        343, 131303: alias Woman3TetheAlla;
        378, 131371: alias Man2Ozette;
        384, 131377: alias Pastor2TetheAlla;
        398, 131391: alias RaineDesian;
        410, 131403: alias BusinessmanKatz;
        416, 131425: alias Cat;
        32: Noishe;
        59: MaidSylvarant;
        82..=85: Nova, Sarah, Alduin, May;
        222..=225: MayorOfAsgard, Harley, Linar, Aisha;
        243: Koton;
        68194..=68195: LongNeckedDragon1, LongNeckedDragon2;
        68198: BlueWingedDragon;
        131072..=131073: Yggdrasill, Mithos;
        131076..=131079: Yuan, Remiel, Kvar, Magnius;
        131080..=131081: Rodyle, Forcystus;
        131083..=131086: Dirk, Marble, PhaidraBrunel, FrankBrunel;
        131088: Botta;
        131090..=131095: KingOfTetheAlla, Hilda, Altessa, Tabatha, HalfElfScholar1, ChiefIgaguri;
        131096..=131099: Martel, WonderChef, RegalYoung, Pope;
        131101: Lyla;
        131103..=131107: LloydSImposter, ColetteSImposter, GenisImposter, RaineSImposter, Cacao;
        131112: ClaraMonster;
        131113: TourGuide;
        131118..=131119: Sophia, Pietro;
        131120..=131121: ZelosGroupie1, ZelosGroupie2;
        131123: Kate;
        131125..=131126: Vharley, HalfElfScholar2;
        131128..=131129: CompanyEmployee, CompanySecurity;
        131130: George;
        131132: Virginia;
        131134: Candy;
        131136..=131139: Unicorn, HighPastorAugusteAndPastorMarche, Receptionist, Tiga;
        131140..=131141: Kuchinawa, Orochi;
        131144..=131145: SylphSephie, Efreet;
        131149: Luna;
        131150: Aska;
        131153..=131154: Maxwell, Origin;
        131160..=131162: HalfElfWoman1, ElfMan1, ElfWoman1;
        131164: Pastor2Sylvarant;
        131170, 131172: DesianRanger, DesianFemale;
        131188: UniversityScholar;
        131189: DoctorSylvarant;
        131191: SteamshipCaptain;
        131193..=131194: RanchPrisoner1, RanchPrisoner2;
        131198..=131199: GirlTriet, FishermanIzoold;
        131202: UniversityDean;
        131204..=131206: NewMayorOfLuin, NewMayorSDaughter, AdventurerSylvarant;
        131211..=131212: BoyAltamira, DianaAndGirlTetheAllaAndMary;
        131216: MotherOfFourAndWoman2Flanoir;
        131219: TravelerTetheAlla;
        131220: SwordsmanTetheAlla;
        131222: ChefTetheAlla;
        131226: LaboratoryScholar3;
        131227..=131228: LaboratoryResearcher, MaleStaffAltamira;
        131230..=131233: PrisonerAssassin, PapalKnight, PapalCommander, NurseTetheAlla;
        131235..=131238: ColiseumAnnouncer, Nobleman1Meltokio, Janet, Nobleman2Meltokio;
        131239: GraceAndNoblewoman2Meltokio;
        131240..=131242: NoahAndPeasant1Meltokio, PeasantBoyMeltokioAndVice, Peasant2Meltokio;
        131243..=131244: MinisterTetheAlla, CommanderTetheAlla;
        131246..=131248: SoldierTetheAlla, Tokunaga, JoshuaAndLaboratoryStudent1;
        131249: LaboratoryStudent2;
        131250..=131251: LaboratoryGraduate1AndLaboratoryScholar1, LaboratoryScholar2;
        131252..=131254: LaboratoryDirector, WomanMizuho, ManMizuho;
        131256..=131257: Aaron, ElfMan2;
        131258..=131259: ElfWoman2, Man1Flanoir;
        131260..=131263: Woman1Flanoir, BoyFlanoirAndGirlFlanoir, Man2Flanoir, OldManFlanoir;
        131264..=131268: VacationingMan, VacationingWoman, BunnyGirl, Sebastian, Manager;
        131269: HalfElfBoy;
        131270: HalfElfMan2;
        131273..=131274: HalfElfOldManAndHalfElfOldWoman, ElderOfExire;
        131277: ElderKatz;
        131280..=131281: MaleAngel, FemaleAngel;
        131284: ElfGuard;
        131287: Pronyma;
        131296..=131297: Mighty, UniversityStudent2;
        131298..=131299: BoyTetheAllaAndJo, BethAndGirlOzette;
        131301..=131302: Woman1TetheAlla, Ralph;
        131304: Rosa;
        131305: Noblewoman1Meltokio;
        131319: Corrine;
        131320..=131321: Gnomelette, Seles;
        131339: SheenaAlternateField = "sheena/alternate-field";
        131354: UnicornField = "unicorn/field";
        131364..=131365: Abyssion, ManGogglesBrownHair;
        131366..=131369: ManGogglesRedHair, RanchPrisoner3, BoyOzette, Man1OzetteAndWells;
        131370, 131372: Woman1Ozette, Woman2Ozette;
        131373..=131376: BoyMizuho, GirlMizuho, Norton, LaboratoryGraduate2;
        131378: Pastor1TetheAlla;
        131379: ManPurpleTopHat;
        131380..=131382: Holess, AliciaCombatir, AliciaMonster;
        131384: ManTowel;
        131388..=131389: CrawlyAndStoryteller, MascotCharacter;
        131392: SheenaDesian;
        131397..=131398: SylphYutis, SylphFairess;
        131400..=131402: DarkChef, Aifread, Ricardo;
        131420: Verius;
        131428: ColetteWingsId131428 = "colette/wings";
        570425344: ColetteWingsId570425344 = "colette/wings";

        "effects/";
        68592: LightRing;
        68596: GreenVortex;
        68599: LightningArc;
        68601..=68605: LightningSphere, YellowEnergyRing, CyanRing, LightCylinder, LightCone;
        68610: WhiteEnergyRing;
        68612..=68613: SigilSphere, LightPlume;
        69008..=69009: Model69008, Model69009;
        69010..=69014: BlueEnergyDisc, PurpleEnergyTrail, Model69012, Model69013, Model69014;
        131394: GreenRings;
        131396: GreenCrescent;
        131430: BlueSparkleWings;
        131432..=131435: BlueFeather, PinkSparkleWings1, PinkSparkleWings2, PurpleWings1;
        131436..=131437: PurpleWings2, PurpleWings3;
        131439: OrangeWings;
        131445: RainbowSparkleWings;
    }
}

asset_schema_derive::catalogue! {
    // Unassigned motions retain their numeric names. In each playable
    // character bank B starts at 0, A at 39, and E at 72. List only slots
    // present in that bank. Irregular names stay explicit, including aliases.
    pub enum FieldAnimationId: u32 motion {
        Unassigned 8..=12, 33, 178..=179, 278, 301, 303, 305, 307, 309, 311..=312, 66075: _;
        Unassigned 68096..=68099: _;
        Unassigned 68186, 68240..=68241, 68528..=68529, 68688, 68706, 68960..=68964, 68976: _;
        Unassigned 68978: _;

        Lloyd 0x30000: B[0, 9, 13, 15, 17..=21, 23..=25, 27, 31, 33, 36..=37];
        Lloyd 0x30027: A[2, 9..=13, 16..=17, 20..=22, 24];
        Lloyd 0x30048: E[5..=6, 10, 22..=24, 27, 30..=32, 35, 44..=47, 49..=50, 56..=59, 61..=69];
        Lloyd 65536..=65545: E073, E074, E075, B008, E085, E088, E089, E106, E107, E110;
        Lloyd 65547..=65551: E086, E087, E115, E124, E097;
        Lloyd 65553..=65564: E135, E156, E213, E162, E218, E221, E222, E078, E150, E151, E155, E140;
        Lloyd 65565..=65576: E142, E148, E149, E157, E158, E159, E160, E196, E172, E143, E144, E145;
        Lloyd 65577..=65578: E146, E147;
        Lloyd 65580: E161;
        Lloyd 65582..=65585: E137, E138, E139, E163;
        Lloyd 65587..=65595: E102, E165, E177, E178, E219, E220, E215, E141, 15;
        Lloyd 65603..=65606: E094, E225, E217, E070;
        Lloyd 67842: E07367842 = "e073-67842";
        Lloyd 196616: B008196616 = "b008-196616";
        Lloyd 196630: B22;
        Lloyd 196673..=196676: 00, 26, 28, 16;
        Lloyd 196678..=196679: 43, 50;
        Lloyd 196697: B000196697 = "b000-196697";
        Lloyd 196750: 00196750 = "00-196750";
        Lloyd 196753..=196754: 03, 04;
        Lloyd 196757: 07;
        Lloyd 196764..=196766: 14, 15196765 = "15-196765", 16196766 = "16-196766";
        Lloyd 196768..=196769: 18, 19;
        Lloyd 196780: 30;
        Lloyd 196800: 50196800 = "50-196800";

        Colette 0x40000: B[3, 8, 15, 17, 31, 33, 37];
        Colette 0x40027: A[2, 8..=11, 13, 16..=17, 19, 21, 24];
        Colette 0x40048: E[22..=23, 25, 28, 33..=34, 39, 45..=46, 49, 51..=53, 55..=64, 66..=68];
        Colette 65792..=65801: 30, 91, B034, B035, E090, E091, E092, E093, E101, E102;
        Colette 65803..=65805: E108, E109, E110;
        Colette 65809..=65813: E135, E211, E212, E168, E100;
        Colette 65815..=65820: E171, E218, E169, E196, E197, E078;
        Colette 65821..=65826: E142, E145, E194, E167, E137, E166;
        Colette 65827..=65829: E177, E178, E219;
        Colette 65831: 15;
        Colette 65838..=65839: E255, Kamae;
        Colette 262178..=262179: B034262178 = "b034-262178", B035262179 = "b035-262179";
        Colette 262209..=262210: 00, 26;
        Colette 262288: 02;

        Genis 0x50000: B[9, 11..=12, 15, 18..=19, 27, 31..=33, 37];
        Genis 0x50027: A[2, 10..=11, 21];
        Genis 0x50048: E[6, 8, 18, 22..=23, 26, 29, 36, 45..=46, 49, 66..=68];
        Genis 66048..=66059: E076, E077, E078, E079, E080, 22, A008, A009, E094, E100, E097, E134;
        Genis 66060..=66069: E135, E089, E174, E146, E147, E176, E172, E175, E173, E137;
        Genis 66071: 15;
        Genis 327727: A008327727 = "a008-327727";
        Genis 327745..=327747: 00, 26, B000;
        Genis 327750: B000327750 = "b000-327750";
        Genis 327753: B000327753 = "b000-327753";
        Genis 327822: 00327822 = "00-327822";
        Genis 327831: 09;
        Genis 327834: 12;
        Genis 327866: Wp44 = "wp-44";

        Raine 0x60000: B[8, 17, 19, 28, 30, 33, 36..=37];
        Raine 0x60027: A[8..=11, 20..=21];
        Raine 0x60048: E[18, 22..=23, 37, 40..=41, 54, 65..=69];
        Raine 66304..=66315: E076, E081, E095, E096, E127, E128, E129, E130, E097, E134, E135, E179;
        Raine 66316..=66321: E180, E181, E078, E224, E172, E152;
        Raine 66323: E137;
        Raine 66325..=66326: E216, 15;
        Raine 66330: Kamae;
        Raine 393281..=393282: 00, 26;

        Sheena 0x70000: B[15, 17, 19, 31, 33, 37];
        Sheena 0x70027: A[5, 8, 10..=11, 21, 24];
        Sheena 0x70048: E[10, 13, 22..=23, 38, 42..=43, 66..=68];
        Sheena 66560..=66565: E082, E098, E111, E112, E113, E114;
        Sheena 66568..=66574: E097, E214, E161, E183, E184, E185, E078;
        Sheena 66576..=66579: E152, E172, E182, E137;
        Sheena 66581: 15;
        Sheena 66585: Kamae;
        Sheena 458757: B000;
        Sheena 458817..=458818: 00, 26;
        Sheena 458821: 12;
        Sheena 458838..=458839: B000458838 = "b000-458838", B000458839 = "b000-458839";
        Sheena 458894: 00458894 = "00-458894";
        Sheena 458908..=458910: 14, 15458909 = "15-458909", 16;
        Sheena 458924: 30;

        Zelos 0x80000: B[12, 17, 31, 33, 37];
        Zelos 0x80027: A[1, 8, 10..=11, 21, 24];
        Zelos 0x80048: E[22..=23, 66, 68..=69];
        Zelos 66816..=66823: E090, B008, E119, E120, E113, E114, E115, E124;
        Zelos 66826..=66837: E168, E187, E190, E189, E191, E192, E193, E194, E195, E137, E172, E188;
        Zelos 66839: 15;
        Zelos 66846: Kamae;
        Zelos 524296: B008524296 = "b008-524296";
        Zelos 524353..=524356: 00, 26, 28, 16;

        Presea 0x90000: B[31, 33, 37];
        Presea 0x90027: A[8..=11, 21, 30..=32];
        Presea 0x90048: E[22..=23, 33, 66..=68];
        Presea 67072..=67082: E099, E133, E198, E199, E200, E201, E202, E203, E204, E205, E137;
        Presea 67084: 15;
        Presea 67088..=67091: E152, E223, Kamae, E172;
        Presea 589833: B000;
        Presea 589889..=589890: 00, 26;

        Regal 0xa0000: B[31, 33, 37];
        Regal 0xa0027: A[8, 10..=11, 20..=21];
        Regal 0xa0048: E[22..=23, 66, 68];
        Regal 67328..=67335: B008, E090, E091, E099, E116, E256, E207, E172;
        Regal 67338: 15;
        Regal 67342: 40;
        Regal 67345: Kamae;
        Regal 655368: B008655368 = "b008-655368";
        Regal 655425..=655428: 00, 26, 28, 16;
        Regal 655532: 30;

        Kratos 0xb0000: B[17, 31, 33];
        Kratos 0xb0027: A[8, 10..=11, 21];
        Kratos 0xb0048: E[11, 22..=23, 66..=67, 69];
        Kratos 67584..=67586: E083, E084, E093;
        Kratos 67588: A009;
        Kratos 67591..=67595: E118, E027, E121, E122, E123;
        Kratos 67597..=67607: E135, E078, E152, E192, E194, E140, E141, E153, E079, E186, E190;
        Kratos 67610: 15;
        Kratos 67613: 22;
        Kratos 67617: Kamae;
        Kratos 720949: 30;
        Kratos 720961..=720964: 00, 26, 28, 16;
        Kratos 721038: 00721038 = "00-721038";
        Kratos 721068..=721069: 30721068 = "30-721068", 31;
        Kratos 721088: 50;

        Noishe 67840..=67841: A024, B017;
        Forcystus 68112..=68118: E005, E025, E026, E012, E013, E087, E094;
        PhaidraBrunel 68128..=68129: A008, E021;
        FrankBrunel 68144..=68145: A008, E021;
        Cacao 68160..=68161: BE015 = "b-e015", BB008 = "b-b008";
        Cacao 68163: BE014 = "b-e014";
        DesianMale 68176..=68184: B001, B002, B029, A013, E012, A016, A017, E011, E013;
        ManSylvarant 68208..=68210: B019, E028, E029;
        Magnius 68224..=68229: E030, E028, E029, B017, A020, E031;
        Magnius 68230..=68235: E011, E032, E033, E034, E035, E036;
        Magnius 68236..=68237: E104, E105;
        Renegade 68257..=68261: E016, E018, E019, E020, E021;
        Harley 68272..=68275: B001, B002, B008, E011;
        Linar 68288..=68290: B001, B008, E011;
        Mithos 68336..=68344: E034, E018, E110, E111, E112, E113, E107, E108, E106;
        Mithos 68346..=68349: E109, E045, E194, E195;
        Yuan 68352..=68353: E035, E048;
        Yuan 68355: E050;
        Yuan 68358..=68365: E115, E116, E036, E123, E124, E122, E125, E126;
        Yuan 68896..=68899: E118, E119, E117, E127;
        Dirk 68368: A010;
        Dirk 68371..=68373: A011, A012, A013;
        Dorr 68384..=68389: E014, E015, E019, E016, E018, E017;
        RanchPrisoner1 68400..=68401: B002, B001;
        PrisonerAssassin 68416: A020;
        Kuchinawa 68432..=68438: B017, E085, E081, E086, E084, E083, E082;
        Orochi 68448: B001;
        Tabatha 68464: B001;
        Tabatha 68466: E034;
        Tabatha 68468: E091;
        WonderChef 68496..=68498: E040, E041, E042;
        UniversityStudent1 68530..=68531: A008, E005;
        UniversityDean 68532..=68533: A008, E005;
        UniversityScholar 68534..=68535: A008, E005;
        ElfMan1 68544..=68545: E014, E015;
        Tiga 68560..=68561: BA010 = "b-a010", BE021 = "b-e021";
        RegalYoung 68576..=68582: E135, E136, E142, E143, E144, E145, E146;
        Kvar 68624..=68626: E079, E078, E080;
        Kvar 68628..=68629: B016, E140;
        Gnomelette 68656..=68657: E088, E089;
        Remiel 68673..=68678: B007, E036, E037, E017, E022, A013;
        Corrine 68689..=68692: E039, E040, E124, E125;
        Vharley 68720..=68723: E073, E076, E074, E072;
        Pronyma 68736..=68742: E096, E097, E098, E099, E100, E095, E048;
        Pronyma 68744: B019;
        Gnome 68752: E134;
        Rodyle 68768..=68770: E133, E134, B015;
        Altessa 68784..=68786: E069, E070, E07068786 = "e070-68786";
        Martel 68800: E103;
        PapalKnight 68816: E005;
        Yggdrasill 68832..=68836: E051, E052, E053, E054, E055;
        Yggdrasill 68838..=68842: E130, E131, E008, E009, E047;
        Origin 68848: E125;
        KingOfTetheAlla 68912..=68913: B034, E091;
        Botta 68928..=68929: E101, E102;
        ElfGuard 68944..=68945: B001, B004;
        ClaraMonster 68977: E012;
        Abyssion 68992..=68998: E012, Ehiza, Ehiza2, E117, E118, E124, E147;
    }
}

// The high word selects a voice archive and the low word selects a member.
// Preloading uses only the archive.
ids! { pub enum VoiceArchiveReference: u32 {
    EventScenes001Through009 = 0x000A0000 => "ev/sce_001_009.afs",
    EventScenes011Through020 = 0x000B0000 => "ev/sce_011_020.afs",
    EventScenes021Through030 = 0x000C0000 => "ev/sce_021_030.afs",
    EventScenes031Through040 = 0x000D0000 => "ev/sce_031_040.afs",
    EventScenes041Through050 = 0x000E0000 => "ev/sce_041_050.afs",
    EventScenes051Through060 = 0x000F0000 => "ev/sce_051_060.afs",
    EventScenes061Through070 = 0x00100000 => "ev/sce_061_070.afs",
    EventScenes071Through083 = 0x00110000 => "ev/sce_071_083.afs",
    EventScenes084Through090 = 0x00140000 => "ev/sce_084_090.afs",
    EventScenes091Through100 = 0x00150000 => "ev/sce_091_100.afs",
    EventScenes101Through110 = 0x00160000 => "ev/sce_101_110.afs",
    EventScenes111Through120 = 0x00170000 => "ev/sce_111_120.afs",
    EventScenes121Through132 = 0x00180000 => "ev/sce_121_132.afs",
    SkitCommon = 0x00030000 => "cv/cht_common.afs",
    SkitDisc1 = 0x00010000 => "cv/cht_disc_1.afs",
    SkitDisc2 = 0x00020000 => "cv/cht_disc_2.afs",
    BattleVoice = 0x001E0000 => "BTL/BTLvoice.afs",
} }

ids! {
    /// Scene-local models for Ymir Forest 0519. The same number can select
    /// different models in other fields. These IDs identify the models
    /// independently of the seed inventory or puzzle state.
    pub enum Field0519ModelId: i32 {
        /// Pink flowers present before the blue/white seed planting sequences.
        PinkFlower = -1179648,
        BlueFlower = -1179647,
        WhiteFlower = -1179646,
        /// Two copies of the white-flower geometry; not a story-stage number.
        WhiteFlowerPair = -1179645,
        SmallFish = -1179641,
        Boar = -1179638,
        Bird = -1179637,
    }
}

ids! {
    /// Reviewed scene-local models in Ymir Forest 0520. The first twelve
    /// original model packages are shared with 0519/0521, but aliases are still
    /// scene-owned. Boulder here selects package 7; 0521's Boulder selects package 10.
    pub enum Field0520ModelId: i32 {
        PinkFlower = -1179648,
        BlueFlower = -1179647,
        WhiteFlowerPair = -1179645,
        /// Four copies of the white-flower geometry; not a completed-growth flag.
        WhiteFlowerCluster = -1179643,
        Boulder = -1179642,
        SmallFish = -1179641,
        LargeFish = -1179640,
        Boar = -1179638,
        Bird = -1179637,
    }
}

ids! {
    /// Reviewed scene-local models in Ymir Forest 0521. These use the same
    /// original package set as 0519/0520, while each declared value selects this
    /// scene's resource table. The Boulder handle intentionally differs from 0520.
    pub enum Field0521ModelId: i32 {
        PinkFlower = -1179648,
        BlueFlower = -1179647,
        WhiteFlower = -1179646,
        WhiteFlowerCluster = -1179643,
        SmallFish = -1179641,
        LargeFish = -1179640,
        Boulder = -1179639,
        Boar = -1179638,
        Bird = -1179637,
    }
}
