asset_schema_derive::catalogue! {
    pub enum FigurineId: u16 numbered {
        0..=5: LloydIrving, ColetteBrunel, GenisSage, RaineSage, SheenaFujibayashi, ZelosWilder;
        6..=9: PreseaCombatir, RegalBryant, KratosAurion, Noishe;
        10..=13: LloydFormalDress, ColetteFormalDress, GenisFormalDress, RaineFormalDress;
        14..=17: SheenaFormalDress, ZelosFormalDress, PreseaFormalDress, RegalFormalDress;
        18..=19: LloydPirate, ColetteMaid;
        20..=25: GenisKatz, RaineMaiden, SheenaNextChief, ZelosMasked, PreseaKlonoa, RegalChef;
        26..=29: KratosCruxis, LloydSwimsuit, ColetteSwimsuit, GenisSwimsuit;
        30..=34: RaineSwimsuit, SheenaSwimsuit, ZelosSwimsuit, PreseaSwimsuit, RegalSwimsuit;
        35..=39: Yggdrasill, Mithos, Martel, Yuan, Botta;
        40..=48: Altessa, Tabatha, Remiel, Magnius, Kvar, Rodyle, Forcystus, Pronyma, Dirk;
        49: PhaidraBrunel;
        50..=57: FrankBrunel, Sebastian, Seles, Tokunaga, Virginia, ChiefIgaguri, Tiga, Orochi;
        58..=59: Kuchinawa, George;
        60..=66: AliciaCombatir, RegalYoung, Vharley, Abyssion, MayorOfIselia, Marble, Chocolat;
        67..=69: Cacao, Dorr, Kilia;
        70..=77: Clara, Neil, KingOfTetheAlla, Hilda, Pope, Kate, Undine, SylphSephie;
        78..=79: SylphYutis, SylphFairess;
        80..=89: Efreet, Gnome, Volt, Celsius, Luna, Aska, Shadow, Maxwell, Origin, Corrine;
        90..=95: Verius, LloydSImposter, ColetteSImposter, GenisImposter, RaineSImposter, Nova;
        96..=99: Sarah, Alduin, May, Max;
        100..=108: Lyla, Aifread, Koton, Harley, Linar, Aisha, Sophia, Pietro, ElvenElder;
        109: Storyteller;
        110..=115: Gnomelette, Unicorn, WonderChef, DarkChef, AliciaMonster, ClaraMonster;
        116..=119: RaineDesian, SheenaDesian, PastorMarche, Candy;
        120..=123: MayorOfAsgard, NewMayorOfLuin, NewMayorSDaughter, DoctorOfFlanoir;
        124..=129: ElderOfExire, HighPastorAuguste, Mighty, Holess, Janet, Levin;
        130..=139: Vice, Noah, Grace, Joshua, Rosa, Norton, Ralph, Wells, MotherOfFour, Beth;
        140..=148: Diana, Mary, Jo, Crawly, Ricardo, Aaron, DesianMale, DesianRanger, DesianMage;
        149: DesianFemale;
        150..=154: Renegade, MilitiaIselia, FarmerIselia, PastorIselia, RanchPrisoner1;
        155..=159: RanchPrisoner2, RanchPrisoner3, BoyTriet, GirlTriet, ManTriet;
        160..=164: WomanTriet, FishermanIzoold, SoldierPalmacosta, Receptionist, TourGuide;
        165..=168: UniversityDean, UniversityStudent1, UniversityStudent2, UniversityScholar;
        169: SteamshipCaptain;
        170..=174: SteamshipCrewman, AdventurerKatz, Katz, JuniorKatz, BusinessmanKatz;
        175..=179: ElderKatz, BoySylvarant, GirlSylvarant, ManSylvarant, Woman1Sylvarant;
        180..=183: Woman2Sylvarant, Man2Sylvarant, Man3Sylvarant, Woman3Sylvarant;
        184..=187: OldManSylvarant, OldWomanSylvarant, TravelerSylvarant, PeddlerSylvarant;
        188..=189: ChefSylvarant, DoctorSylvarant;
        190..=193: MaidSylvarant, SwordsmanSylvarant, MageSylvarant, AdventurerSylvarant;
        194..=197: Pastor1Sylvarant, Pastor2Sylvarant, MinisterTetheAlla, CommanderTetheAlla;
        198..=199: SoldierTetheAlla, PapalCommander;
        200..=203: PapalKnight, ZelosGroupie1, ZelosGroupie2, ColiseumReceptionist;
        204..=207: ColiseumAnnouncer, Nobleman1Meltokio, Noblewoman1Meltokio, Nobleman2Meltokio;
        208..=209: Noblewoman2Meltokio, PeasantBoyMeltokio;
        210..=213: Peasant1Meltokio, Peasant2Meltokio, PrisonerAssassin, LaboratoryDirector;
        214..=216: LaboratoryStudent1, LaboratoryStudent2, LaboratoryScholar1;
        217..=219: LaboratoryScholar2, LaboratoryGraduate1, LaboratoryGraduate2;
        220..=223: HalfElfScholar1, HalfElfScholar2, LaboratoryScholar3, LaboratoryResearcher;
        224..=229: Kage, BoyMizuho, GirlMizuho, ManMizuho, WomanMizuho, LumberjackOzette;
        230..=235: BoyOzette, GirlOzette, Man1Ozette, Woman1Ozette, Man2Ozette, Woman2Ozette;
        236..=239: BoyFlanoir, GirlFlanoir, Man1Flanoir, Woman1Flanoir;
        240..=244: Man2Flanoir, Woman2Flanoir, OldManFlanoir, CompanyEmployee, CompanySecurity;
        245..=249: Manager, BunnyGirl, MascotCharacter, MaleStaffAltamira, BoyAltamira;
        250..=255: VacationingMan, VacationingWoman, ElfGuard, ElfMan1, ElfWoman1, ElfMan2;
        256..=259: ElfWoman2, HalfElfBoy, HalfElfMan1, HalfElfWoman1;
        260..=264: HalfElfMan2, HalfElfOldMan, HalfElfOldWoman, MaleAngel, FemaleAngel;
        265..=269: BoyTetheAlla, GirlTetheAlla, Man1TetheAlla, Man2TetheAlla, Woman1TetheAlla;
        270..=273: Woman2TetheAlla, Man3TetheAlla, Woman3TetheAlla, OldManTetheAlla;
        274..=277: OldWomanTetheAlla, TravelerTetheAlla, PeddlerTetheAlla, ChefTetheAlla;
        278..=279: NurseTetheAlla, MaidTetheAlla;
        280..=284: SwordsmanTetheAlla, MageTetheAlla, Pastor1TetheAlla, Pastor2TetheAlla, Dog;
        285..=287: Cat, Pigeon, BushBaby;
    }
}

// Each operation returns whether the figurine was already owned.
// The party can own at most one of each figurine.
ids! { pub enum FigurineOperation: u8 {
    SetOwned = 0, ClearOwned = 1, QueryOwned = 2,
} }
