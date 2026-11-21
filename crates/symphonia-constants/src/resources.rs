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
    pub enum FieldModelId: u32 named {
        "props/";
        20: EncounterSkullIselia;
        31: SailboatSmall;
        162..=164: EncounterPlant, EncounterBeast, EncounterSkull;
        165..=167: EncounterBirdId165 = "encounter-bird", EncounterMachine, EncounterSoldier;
        168..=169: EncounterAngel, EncounterDragon1;
        170..=173: EncounterWorm, EncounterFish, EncounterSlug, EncounterDragon2;
        174..=175: TreasureChestId174 = "treasure-chest", RedCrystalMarker;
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
        324: RoastChickenId324 = "roast-chicken";
        326: Model326;
        350: GenisKendamaField = "model-131310";
        361: EncounterBirdId361 = "encounter-bird";
        // All ring stations share this model.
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
        131285..=131286: Model131285, RoastChickenId131286 = "roast-chicken";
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
        2147418368: TreasureChestId2147418368 = "treasure-chest";
        2147418369: ReinforcedTreasureChest;
        2147418370: TreasureBag;

        "characters/";
        32..=33: Noishe, HalfElfMan1Id33 = "half-elf-man-1";
        39: RenegadeId39 = "renegade";
        43: DesianMaleId43 = "desian-male";
        45: DesianMageId45 = "desian-mage";
        47..=48: BoySylvarantId47 = "boy-sylvarant", GirlSylvarantId48 = "girl-sylvarant";
        49: ManSylvarantId49 = "man-sylvarant";
        50: Woman1SylvarantId50 = "woman-1-sylvarant";
        51: Man2SylvarantId51 = "man-2-sylvarant";
        52: Woman3SylvarantId52 = "woman-3-sylvarant";
        53: OldManSylvarantId53 = "old-man-sylvarant";
        54: OldWomanSylvarantId54 = "old-woman-sylvarant";
        55: TravelerSylvarantId55 = "traveler-sylvarant";
        56: SwordsmanSylvarantId56 = "swordsman-sylvarant";
        57..=58: MageSylvarantId57 = "mage-sylvarant", ChefSylvarantId58 = "chef-sylvarant";
        59: MaidSylvarant;
        60..=61: FarmerIseliaId60 = "farmer-iselia", PeddlerSylvarantId61 = "peddler-sylvarant";
        64: SteamshipCrewmanId64 = "steamship-crewman";
        66: Pastor1SylvarantAndPastorIseliaId66 = "pastor-1-sylvarant-and-pastor-iselia";
        69: ManTrietId69 = "man-triet";
        70..=71: WomanTrietId70 = "woman-triet", BoyTrietId71 = "boy-triet";
        74: UniversityStudent1Id74 = "university-student-1";
        77: SoldierPalmacostaId77 = "soldier-palmacosta";
        82..=85: Nova, Sarah, Alduin, May;
        88: Man1TetheAllaId88 = "man-1-tethe-alla";
        89: Woman2TetheAllaId89 = "woman-2-tethe-alla";
        90: Man3TetheAllaId90 = "man-3-tethe-alla";
        92: LevinAndOldManTetheAllaId92 = "levin-and-old-man-tethe-alla";
        93: OldWomanTetheAllaId93 = "old-woman-tethe-alla";
        96: MageTetheAllaId96 = "mage-tethe-alla";
        98: MaidTetheAllaId98 = "maid-tethe-alla";
        100: PeddlerTetheAllaId100 = "peddler-tethe-alla";
        109: ColiseumReceptionistId109 = "coliseum-receptionist";
        132: LumberjackOzetteId132 = "lumberjack-ozette";
        152..=153: KatzId152 = "katz", JuniorKatzId153 = "junior-katz";
        156: AdventurerKatzId156 = "adventurer-katz";
        159: DogId159 = "dog";
        160..=161: DogWhiteId160 = "dog-white", DogBrownId161 = "dog-brown";
        195: MayorOfIseliaId195 = "mayor-of-iselia";
        197: ChocolatId197 = "chocolat";
        202: ElvenElderId202 = "elven-elder";
        208: MilitiaIseliaId208 = "militia-iselia";
        210: MaxId210 = "max";
        216..=218: DorrId216 = "dorr", NeilId217 = "neil", KiliaId218 = "kilia";
        219: ClaraId219 = "clara";
        222..=225: MayorOfAsgard, Harley, Linar, Aisha;
        235: DoctorOfFlanoirId235 = "doctor-of-flanoir";
        243: Koton;
        250..=251: KageId250 = "kage", UndineId251 = "undine";
        254..=256: GnomeId254 = "gnome", VoltId255 = "volt", CelsiusId256 = "celsius";
        260: ShadowId260 = "shadow";
        330..=331: BoyGreenHairId330 = "boy-green-hair", GirlBrownHairId331 = "girl-brown-hair";
        332: ManBlueHairGreenJacketId332 = "man-blue-hair-green-jacket";
        333: Woman2SylvarantId333 = "woman-2-sylvarant";
        334..=335: Man3SylvarantId334 = "man-3-sylvarant", ManGreenHairId335 = "man-green-hair";
        340: Man2TetheAllaId340 = "man-2-tethe-alla";
        343: Woman3TetheAllaId343 = "woman-3-tethe-alla";
        378: Man2OzetteId378 = "man-2-ozette";
        384: Pastor2TetheAllaId384 = "pastor-2-tethe-alla";
        398: RaineDesianId398 = "raine-desian";
        410: BusinessmanKatzId410 = "businessman-katz";
        416: CatId416 = "cat";
        68194..=68195: LongNeckedDragon1, LongNeckedDragon2;
        68198: BlueWingedDragon;
        131072..=131073: Yggdrasill, Mithos;
        131076..=131079: Yuan, Remiel, Kvar, Magnius;
        131080..=131081: Rodyle, Forcystus;
        131083..=131086: Dirk, Marble, PhaidraBrunel, FrankBrunel;
        131087..=131088: MayorOfIseliaId131087 = "mayor-of-iselia", Botta;
        131089: ChocolatId131089 = "chocolat";
        131090..=131095: KingOfTetheAlla, Hilda, Altessa, Tabatha, HalfElfScholar1, ChiefIgaguri;
        131096..=131099: Martel, WonderChef, RegalYoung, Pope;
        131100..=131102: MilitiaIseliaId131100 = "militia-iselia", Lyla, MaxId131102 = "max";
        131103..=131107: LloydSImposter, ColetteSImposter, GenisImposter, RaineSImposter, Cacao;
        131108..=131109: DorrId131108 = "dorr", NeilId131109 = "neil";
        131110..=131112: KiliaId131110 = "kilia", ClaraId131111 = "clara", ClaraMonster;
        131113: TourGuide;
        131118..=131119: Sophia, Pietro;
        131120..=131121: ZelosGroupie1, ZelosGroupie2;
        131123: Kate;
        131125..=131127: Vharley, HalfElfScholar2, DoctorOfFlanoirId131127 = "doctor-of-flanoir";
        131128..=131129: CompanyEmployee, CompanySecurity;
        131130: George;
        131132: Virginia;
        131134: Candy;
        131136..=131139: Unicorn, HighPastorAugusteAndPastorMarche, Receptionist, Tiga;
        131140..=131143: Kuchinawa, Orochi, KageId131142 = "kage", UndineId131143 = "undine";
        131144..=131147: SylphSephie, Efreet, GnomeId131146 = "gnome", VoltId131147 = "volt";
        131148..=131149: CelsiusId131148 = "celsius", Luna;
        131150: Aska;
        131152..=131154: ShadowId131152 = "shadow", Maxwell, Origin;
        131159: HalfElfMan1Id131159 = "half-elf-man-1";
        131160..=131162: HalfElfWoman1, ElfMan1, ElfWoman1;
        131164..=131165: Pastor2Sylvarant, RenegadeId131165 = "renegade";
        131169: DesianMaleId131169 = "desian-male";
        131170..=131172: DesianRanger, DesianMageId131171 = "desian-mage", DesianFemale;
        131173: BoySylvarantId131173 = "boy-sylvarant";
        131174: GirlSylvarantId131174 = "girl-sylvarant";
        131175: ManSylvarantId131175 = "man-sylvarant";
        131176: Woman1SylvarantId131176 = "woman-1-sylvarant";
        131177: Man2SylvarantId131177 = "man-2-sylvarant";
        131178: Woman3SylvarantId131178 = "woman-3-sylvarant";
        131179: OldManSylvarantId131179 = "old-man-sylvarant";
        131180: OldWomanSylvarantId131180 = "old-woman-sylvarant";
        131181: TravelerSylvarantId131181 = "traveler-sylvarant";
        131182: SwordsmanSylvarantId131182 = "swordsman-sylvarant";
        131183: MageSylvarantId131183 = "mage-sylvarant";
        131184: ChefSylvarantId131184 = "chef-sylvarant";
        131186: FarmerIseliaId131186 = "farmer-iselia";
        131187..=131188: PeddlerSylvarantId131187 = "peddler-sylvarant", UniversityScholar;
        131189: DoctorSylvarant;
        131190..=131191: SteamshipCrewmanId131190 = "steamship-crewman", SteamshipCaptain;
        131192: Pastor1SylvarantAndPastorIseliaId131192 = "pastor-1-sylvarant-and-pastor-iselia";
        131193..=131195: RanchPrisoner1, RanchPrisoner2, ManTrietId131195 = "man-triet";
        131196..=131197: WomanTrietId131196 = "woman-triet", BoyTrietId131197 = "boy-triet";
        131198..=131199: GirlTriet, FishermanIzoold;
        131200: UniversityStudent1Id131200 = "university-student-1";
        131202..=131203: UniversityDean, SoldierPalmacostaId131203 = "soldier-palmacosta";
        131204..=131206: NewMayorOfLuin, NewMayorSDaughter, AdventurerSylvarant;
        131211..=131212: BoyAltamira, DianaAndGirlTetheAllaAndMary;
        131213: Man1TetheAllaId131213 = "man-1-tethe-alla";
        131214: Woman2TetheAllaId131214 = "woman-2-tethe-alla";
        131215: Man3TetheAllaId131215 = "man-3-tethe-alla";
        131216: MotherOfFourAndWoman2Flanoir;
        131217: LevinAndOldManTetheAllaId131217 = "levin-and-old-man-tethe-alla";
        131218..=131219: OldWomanTetheAllaId131218 = "old-woman-tethe-alla", TravelerTetheAlla;
        131220..=131221: SwordsmanTetheAlla, MageTetheAllaId131221 = "mage-tethe-alla";
        131222..=131223: ChefTetheAlla, MaidTetheAllaId131223 = "maid-tethe-alla";
        131225..=131226: PeddlerTetheAllaId131225 = "peddler-tethe-alla", LaboratoryScholar3;
        131227..=131228: LaboratoryResearcher, MaleStaffAltamira;
        131230..=131233: PrisonerAssassin, PapalKnight, PapalCommander, NurseTetheAlla;
        131234: ColiseumReceptionistId131234 = "coliseum-receptionist";
        131235..=131238: ColiseumAnnouncer, Nobleman1Meltokio, Janet, Nobleman2Meltokio;
        131239: GraceAndNoblewoman2Meltokio;
        131240..=131242: NoahAndPeasant1Meltokio, PeasantBoyMeltokioAndVice, Peasant2Meltokio;
        131243..=131244: MinisterTetheAlla, CommanderTetheAlla;
        131246..=131248: SoldierTetheAlla, Tokunaga, JoshuaAndLaboratoryStudent1;
        131249: LaboratoryStudent2;
        131250..=131251: LaboratoryGraduate1AndLaboratoryScholar1, LaboratoryScholar2;
        131252..=131254: LaboratoryDirector, WomanMizuho, ManMizuho;
        131255..=131257: LumberjackOzetteId131255 = "lumberjack-ozette", Aaron, ElfMan2;
        131258..=131259: ElfWoman2, Man1Flanoir;
        131260..=131263: Woman1Flanoir, BoyFlanoirAndGirlFlanoir, Man2Flanoir, OldManFlanoir;
        131264..=131268: VacationingMan, VacationingWoman, BunnyGirl, Sebastian, Manager;
        131269: HalfElfBoy;
        131270: HalfElfMan2;
        131273..=131275: HalfElfOldManAndHalfElfOldWoman, ElderOfExire, KatzId131275 = "katz";
        131276..=131277: JuniorKatzId131276 = "junior-katz", ElderKatz;
        131279: AdventurerKatzId131279 = "adventurer-katz";
        131280..=131281: MaleAngel, FemaleAngel;
        131283..=131284: ElvenElderId131283 = "elven-elder", ElfGuard;
        131287: Pronyma;
        131290: BoyGreenHairId131290 = "boy-green-hair";
        131291: GirlBrownHairId131291 = "girl-brown-hair";
        131292: ManBlueHairGreenJacketId131292 = "man-blue-hair-green-jacket";
        131293: Woman2SylvarantId131293 = "woman-2-sylvarant";
        131294: Man3SylvarantId131294 = "man-3-sylvarant";
        131295..=131297: ManGreenHairId131295 = "man-green-hair", Mighty, UniversityStudent2;
        131298..=131299: BoyTetheAllaAndJo, BethAndGirlOzette;
        131300..=131302: Man2TetheAllaId131300 = "man-2-tethe-alla", Woman1TetheAlla, Ralph;
        131303..=131304: Woman3TetheAllaId131303 = "woman-3-tethe-alla", Rosa;
        131305: Noblewoman1Meltokio;
        131319: Corrine;
        131320..=131321: Gnomelette, Seles;
        131339: SheenaAlternateField = "sheena/alternate-field";
        131354: UnicornField = "unicorn/field";
        131361..=131362: DogId131361 = "dog", DogWhiteId131362 = "dog-white";
        131363..=131365: DogBrownId131363 = "dog-brown", Abyssion, ManGogglesBrownHair;
        131366..=131369: ManGogglesRedHair, RanchPrisoner3, BoyOzette, Man1OzetteAndWells;
        131370..=131372: Woman1Ozette, Man2OzetteId131371 = "man-2-ozette", Woman2Ozette;
        131373..=131376: BoyMizuho, GirlMizuho, Norton, LaboratoryGraduate2;
        131377..=131378: Pastor2TetheAllaId131377 = "pastor-2-tethe-alla", Pastor1TetheAlla;
        131379: ManPurpleTopHat;
        131380..=131382: Holess, AliciaCombatir, AliciaMonster;
        131384: ManTowel;
        131388..=131389: CrawlyAndStoryteller, MascotCharacter;
        131391..=131392: RaineDesianId131391 = "raine-desian", SheenaDesian;
        131397..=131398: SylphYutis, SylphFairess;
        131400..=131402: DarkChef, Aifread, Ricardo;
        131403: BusinessmanKatzId131403 = "businessman-katz";
        131420: Verius;
        131425: CatId131425 = "cat";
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
    pub enum FieldAnimationId: u32 motion {
        UnassignedMotion "unassigned/motion-";
        8..=12: 8, 9, 10, 11, 12;
        33: 33;
        178..=179: 178, 179;
        278: 278;
        301: 301;
        303: 303;
        305: 305;
        307: 307;
        309: 309;
        311..=312: 311, 312;
        66075: 66075;
        68096..=68099: 68096, 68097, 68098, 68099;
        68186: 68186;
        68240..=68241: 68240, 68241;
        68528..=68529: 68528, 68529;
        68688: 68688;
        68706: 68706;
        68960..=68964: 68960, 68961, 68962, 68963, 68964;
        68976: 68976;
        68978: 68978;

        LloydMotion "characters/lloyd/motion-";
        65536..=65545: E073, E074, E075, B008, E085, E088, E089, E106, E107, E110;
        65547..=65551: E086, E087, E115, E124, E097;
        65553..=65564: E135, E156, E213, E162, E218, E221, E222, E078, E150, E151, E155, E140;
        65565..=65576: E142, E148, E149, E157, E158, E159, E160, E196, E172, E143, E144, E145;
        65577..=65578: E146, E147;
        65580: E161;
        65582..=65585: E137, E138, E139, E163;
        65587..=65595: E102, E165, E177, E178, E219, E220, E215, E141, 15;
        65603..=65606: E094, E225, E217, E070;
        67842: E07367842 = "e073-67842";
        196608: B000;
        196616..=196617: B008196616 = "b008-196616", B009;
        196621: B013;
        196623: B015;
        196625..=196633: B017, B018, B019, B020, B021, B22, B023, B024, B025;
        196635: B027;
        196639: B031;
        196641: B033;
        196644..=196645: B036, B037;
        196649: A002;
        196656..=196660: A009, A010, A011, A012, A013;
        196663..=196664: A016, A017;
        196667..=196669: A020, A021, A022;
        196671: A024;
        196673..=196676: 00, 26, 28, 16;
        196678..=196679: 43, 50;
        196685..=196686: E005, E006;
        196690: E010;
        196697: B000196697 = "b000-196697";
        196702..=196704: E022, E023, E024;
        196707: E027;
        196710..=196712: E030, E031, E032;
        196715: E035;
        196724..=196727: E044, E045, E046, E047;
        196729..=196730: E049, E050;
        196736..=196739: E056, E057, E058, E059;
        196741..=196749: E061, E062, E063, E064, E065, E066, E067, E068, E069;
        196750: 00196750 = "00-196750";
        196753..=196754: 03, 04;
        196757: 07;
        196764..=196766: 14, 15196765 = "15-196765", 16196766 = "16-196766";
        196768..=196769: 18, 19;
        196780: 30;
        196800: 50196800 = "50-196800";

        ColetteMotion "characters/colette/motion-";
        65792..=65801: 30, 91, B034, B035, E090, E091, E092, E093, E101, E102;
        65803..=65805: E108, E109, E110;
        65809..=65813: E135, E211, E212, E168, E100;
        65815..=65826: E171, E218, E169, E196, E197, E078, E142, E145, E194, E167, E137, E166;
        65827..=65829: E177, E178, E219;
        65831: 15;
        65838..=65839: E255, Kamae;
        262147: B003;
        262152: B008;
        262159: B015;
        262161: B017;
        262175: B031;
        262177..=262179: B033, B034262178 = "b034-262178", B035262179 = "b035-262179";
        262181: B037;
        262185: A002;
        262191..=262194: A008, A009, A010, A011;
        262196: A013;
        262199..=262200: A016, A017;
        262202: A019;
        262204: A021;
        262207: A024;
        262209..=262210: 00, 26;
        262238..=262239: E022, E023;
        262241: E025;
        262244: E028;
        262249..=262250: E033, E034;
        262255: E039;
        262261..=262262: E045, E046;
        262265: E049;
        262267..=262269: E051, E052, E053;
        262271..=262280: E055, E056, E057, E058, E059, E060, E061, E062, E063, E064;
        262282..=262284: E066, E067, E068;
        262288: 02;

        GenisMotion "characters/genis/motion-";
        66048..=66059: E076, E077, E078, E079, E080, 22, A008, A009, E094, E100, E097, E134;
        66060..=66069: E135, E089, E174, E146, E147, E176, E172, E175, E173, E137;
        66071: 15;
        327689: B009;
        327691..=327692: B011, B012;
        327695: B015;
        327698..=327699: B018, B019;
        327707: B027;
        327711..=327713: B031, B032, B033;
        327717: B037;
        327721: A002;
        327727: A008327727 = "a008-327727";
        327729..=327730: A010, A011;
        327740: A021;
        327745..=327747: 00, 26, B000;
        327750: B000327750 = "b000-327750";
        327753: B000327753 = "b000-327753";
        327758: E006;
        327760: E008;
        327770: E018;
        327774..=327775: E022, E023;
        327778: E026;
        327781: E029;
        327788: E036;
        327797..=327798: E045, E046;
        327801: E049;
        327818..=327820: E066, E067, E068;
        327822: 00327822 = "00-327822";
        327831: 09;
        327834: 12;
        327866: Wp44 = "wp-44";

        RaineMotion "characters/raine/motion-";
        66304..=66315: E076, E081, E095, E096, E127, E128, E129, E130, E097, E134, E135, E179;
        66316..=66321: E180, E181, E078, E224, E172, E152;
        66323: E137;
        66325..=66326: E216, 15;
        66330: Kamae;
        393224: B008;
        393233: B017;
        393235: B019;
        393244: B028;
        393246: B030;
        393249: B033;
        393252..=393253: B036, B037;
        393263..=393266: A008, A009, A010, A011;
        393275..=393276: A020, A021;
        393281..=393282: 00, 26;
        393306: E018;
        393310..=393311: E022, E023;
        393325: E037;
        393328..=393329: E040, E041;
        393342: E054;
        393353..=393357: E065, E066, E067, E068, E069;

        SheenaMotion "characters/sheena/motion-";
        66560..=66565: E082, E098, E111, E112, E113, E114;
        66568..=66574: E097, E214, E161, E183, E184, E185, E078;
        66576..=66579: E152, E172, E182, E137;
        66581: 15;
        66585: Kamae;
        458757: B000;
        458767: B015;
        458769: B017;
        458771: B019;
        458783: B031;
        458785: B033;
        458789: B037;
        458796: A005;
        458799: A008;
        458801..=458802: A010, A011;
        458812: A021;
        458815: A024;
        458817..=458818: 00, 26;
        458821: 12;
        458834: E010;
        458837..=458839: E013, B000458838 = "b000-458838", B000458839 = "b000-458839";
        458846..=458847: E022, E023;
        458862: E038;
        458866..=458867: E042, E043;
        458890..=458892: E066, E067, E068;
        458894: 00458894 = "00-458894";
        458908..=458910: 14, 15458909 = "15-458909", 16;
        458924: 30;

        ZelosMotion "characters/zelos/motion-";
        66816..=66823: E090, B008, E119, E120, E113, E114, E115, E124;
        66826..=66837: E168, E187, E190, E189, E191, E192, E193, E194, E195, E137, E172, E188;
        66839: 15;
        66846: Kamae;
        524296: B008524296 = "b008-524296";
        524300: B012;
        524305: B017;
        524319: B031;
        524321: B033;
        524325: B037;
        524328: A001;
        524335: A008;
        524337..=524338: A010, A011;
        524348: A021;
        524351: A024;
        524353..=524356: 00, 26, 28, 16;
        524382..=524383: E022, E023;
        524426: E066;
        524428..=524429: E068, E069;

        PreseaMotion "characters/presea/motion-";
        67072..=67082: E099, E133, E198, E199, E200, E201, E202, E203, E204, E205, E137;
        67084: 15;
        67088..=67091: E152, E223, Kamae, E172;
        589833: B000;
        589855: B031;
        589857: B033;
        589861: B037;
        589871..=589874: A008, A009, A010, A011;
        589884: A021;
        589889..=589890: 00, 26;
        589893..=589895: A030, A031, A032;
        589918..=589919: E022, E023;
        589929: E033;
        589962..=589964: E066, E067, E068;

        RegalMotion "characters/regal/motion-";
        67328..=67335: B008, E090, E091, E099, E116, E256, E207, E172;
        67338: 15;
        67342: 40;
        67345: Kamae;
        655368: B008655368 = "b008-655368";
        655391: B031;
        655393: B033;
        655397: B037;
        655407: A008;
        655409..=655410: A010, A011;
        655419..=655420: A020, A021;
        655425..=655428: 00, 26, 28, 16;
        655454..=655455: E022, E023;
        655498: E066;
        655500: E068;
        655532: 30;

        KratosMotion "characters/kratos/motion-";
        67584..=67586: E083, E084, E093;
        67588: A009;
        67591..=67595: E118, E027, E121, E122, E123;
        67597..=67607: E135, E078, E152, E192, E194, E140, E141, E153, E079, E186, E190;
        67610: 15;
        67613: 22;
        67617: Kamae;
        720913: B017;
        720927: B031;
        720929: B033;
        720943: A008;
        720945..=720946: A010, A011;
        720949: 30;
        720956: A021;
        720961..=720964: 00, 26, 28, 16;
        720979: E011;
        720990..=720991: E022, E023;
        721034..=721035: E066, E067;
        721037..=721038: E069, 00721038 = "00-721038";
        721068..=721069: 30721068 = "30-721068", 31;
        721088: 50;

        NoisheMotion "characters/noishe/motion-";
        67840..=67841: A024, B017;

        ForcystusMotion "characters/forcystus/motion-";
        68112..=68118: E005, E025, E026, E012, E013, E087, E094;

        PhaidraBrunelMotion "characters/phaidra-brunel/motion-";
        68128..=68129: A008, E021;

        FrankBrunelMotion "characters/frank-brunel/motion-";
        68144..=68145: A008, E021;

        CacaoMotion "characters/cacao/motion-";
        68160..=68161: BE015 = "b-e015", BB008 = "b-b008";
        68163: BE014 = "b-e014";

        DesianMaleMotion "characters/desian-male/motion-";
        68176..=68184: B001, B002, B029, A013, E012, A016, A017, E011, E013;

        ManSylvarantMotion "characters/man-sylvarant/motion-";
        68208..=68210: B019, E028, E029;

        MagniusMotion "characters/magnius/motion-";
        68224..=68235: E030, E028, E029, B017, A020, E031, E011, E032, E033, E034, E035, E036;
        68236..=68237: E104, E105;

        RenegadeMotion "characters/renegade/motion-";
        68257..=68261: E016, E018, E019, E020, E021;

        HarleyMotion "characters/harley/motion-";
        68272..=68275: B001, B002, B008, E011;

        LinarMotion "characters/linar/motion-";
        68288..=68290: B001, B008, E011;

        MithosMotion "characters/mithos/motion-";
        68336..=68344: E034, E018, E110, E111, E112, E113, E107, E108, E106;
        68346..=68349: E109, E045, E194, E195;

        YuanMotion "characters/yuan/motion-";
        68352..=68353: E035, E048;
        68355: E050;
        68358..=68365: E115, E116, E036, E123, E124, E122, E125, E126;
        68896..=68899: E118, E119, E117, E127;

        DirkMotion "characters/dirk/motion-";
        68368: A010;
        68371..=68373: A011, A012, A013;

        DorrMotion "characters/dorr/motion-";
        68384..=68389: E014, E015, E019, E016, E018, E017;

        RanchPrisoner1Motion "characters/ranch-prisoner-1/motion-";
        68400..=68401: B002, B001;

        PrisonerAssassinMotion "characters/prisoner-assassin/motion-";
        68416: A020;

        KuchinawaMotion "characters/kuchinawa/motion-";
        68432..=68438: B017, E085, E081, E086, E084, E083, E082;

        OrochiMotion "characters/orochi/motion-";
        68448: B001;

        TabathaMotion "characters/tabatha/motion-";
        68464: B001;
        68466: E034;
        68468: E091;

        WonderChefMotion "characters/wonder-chef/motion-";
        68496..=68498: E040, E041, E042;

        UniversityStudent1Motion "characters/university-student-1/motion-";
        68530..=68531: A008, E005;

        UniversityDeanMotion "characters/university-dean/motion-";
        68532..=68533: A008, E005;

        UniversityScholarMotion "characters/university-scholar/motion-";
        68534..=68535: A008, E005;

        ElfMan1Motion "characters/elf-man-1/motion-";
        68544..=68545: E014, E015;

        TigaMotion "characters/tiga/motion-";
        68560..=68561: BA010 = "b-a010", BE021 = "b-e021";

        RegalYoungMotion "characters/regal-young/motion-";
        68576..=68582: E135, E136, E142, E143, E144, E145, E146;

        KvarMotion "characters/kvar/motion-";
        68624..=68626: E079, E078, E080;
        68628..=68629: B016, E140;

        GnomeletteMotion "characters/gnomelette/motion-";
        68656..=68657: E088, E089;

        RemielMotion "characters/remiel/motion-";
        68673..=68678: B007, E036, E037, E017, E022, A013;

        CorrineMotion "characters/corrine/motion-";
        68689..=68692: E039, E040, E124, E125;

        VharleyMotion "characters/vharley/motion-";
        68720..=68723: E073, E076, E074, E072;

        PronymaMotion "characters/pronyma/motion-";
        68736..=68742: E096, E097, E098, E099, E100, E095, E048;
        68744: B019;

        GnomeMotion "characters/gnome/motion-";
        68752: E134;

        RodyleMotion "characters/rodyle/motion-";
        68768..=68770: E133, E134, B015;

        AltessaMotion "characters/altessa/motion-";
        68784..=68786: E069, E070, E07068786 = "e070-68786";

        MartelMotion "characters/martel/motion-";
        68800: E103;

        PapalKnightMotion "characters/papal-knight/motion-";
        68816: E005;

        YggdrasillMotion "characters/yggdrasill/motion-";
        68832..=68836: E051, E052, E053, E054, E055;
        68838..=68842: E130, E131, E008, E009, E047;

        OriginMotion "characters/origin/motion-";
        68848: E125;

        KingOfTetheAllaMotion "characters/king-of-tethe-alla/motion-";
        68912..=68913: B034, E091;

        BottaMotion "characters/botta/motion-";
        68928..=68929: E101, E102;

        ElfGuardMotion "characters/elf-guard/motion-";
        68944..=68945: B001, B004;

        ClaraMonsterMotion "characters/clara-monster/motion-";
        68977: E012;

        AbyssionMotion "characters/abyssion/motion-";
        68992..=68998: E012, Ehiza, Ehiza2, E117, E118, E124, E147;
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
