asset_schema_derive::catalogue! {
    pub enum FieldId: u16 named {
        0: TestMap*;
        1..=4, 86..=88, 94, 101, 103, 107..=110, 113..=114, 119..=122, 191, 238, 240..=242: Field*;
        244..=246, 248..=250, 360, 522, 532, 537..=543: Field*;
        5: NewGameSettings;
        6..=10: ThodaGeyser*;
        11..=28, 533: Altamira*;
        29..=53: Asgard*;
        54..=74: Palmacosta*;
        75..=78: TetheallaBridge*;
        79..=80, 222..=232: IslandRanch*;
        81, 83..=84, 95..=96, 99..=100: HouseOfSalvation*;
        82, 97..=98: ThodaDock*;
        85: VirginiasHouse*;
        89: HotSpring*;
        90..=91, 93, 111..=112: HouseOfGuidance*;
        92, 115..=118: SeAbbey*;
        102, 104: PilgrimLodging*;
        105..=106: HouseOfTheGoddess*;
        123..=124: HakonesiaPeak*;
        125..=127: TempleOfDarkness*;
        128..=136, 530: DerrisKharlan*;
        137: FlyingDragon*;
        138..=146: AltessasHouse*;
        147..=184: TowerOfSalvation*;
        185..=190: Exire*;
        192, 233: IseliaForest*;
        193..=197: IseliaHumanRanch*;
        198..=207: PalmacostaRanch*;
        208..=209, 211..=217: AsgardRanch*;
        /// Asgard Ranch room fac_d02 connects to 0208, 0211 and 0215.
        /// Its phase record uses Sylvarant Base (world location 15).
        210: SylvarantBase*;
        218..=221: TrietRuins*;
        234: OtherworldlyGate*;
        235..=237: TempleOfEarth*;
        239, 243, 247: NovasCaravan*;
        251..=266: TetheallaBase*;
        267..=281: SylvarantBase*;
        282..=299: Heimdall*;
        300..=305: Hima*;
        306..=309: MartelTemple*;
        310..=322: Flanoir*;
        323..=325: TempleOfIce*;
        326..=329: Mizuho*;
        330..=346: Iselia*;
        347..=352: OssaTrail*;
        353..=358: Izoold*;
        359: LakeUmacy*;
        361..=369: TowerOfMana*;
        370..=375: DirksHouse*;
        376..=411, 466..=473: Meltokio*;
        412..=415: ToizeValleyMine*;
        416..=418: FoojiMountains*;
        419..=424: KatzVillage*;
        425..=433: Ozette*;
        434..=446: Sybak*;
        447..=465: Luin*;
        474: TitleDay;
        475..=478: TempleOfLightning*;
        /// Fields 0479–0484 are Torent Forest. They share Heimdall's world
        /// location (265) and connect to the village through room 0479.
        479..=484: Heimdall*;
        485..=491, 525..=529: Triet*;
        492..=499: LatheonGorge*;
        /// Fields 0500–0506 are Welgaia, starting with the prison in 0500.
        /// Their phase records use the Tower of Salvation (world location 280).
        500..=506: TowerOfSalvation*;
        507..=510: BalacrufMausoleum*;
        511..=518: GaoracchiaForest*;
        519..=521: YmirForest*;
        523: LinkiteTree*;
        524: Niflheim*;
        531: TitleNight;
        534: GreatSeedAwakening;
        535..=536: TowerOfSalvation*;
        544: FieldDebugMenu;
        545: ModelDebugMenu;
    }
}
