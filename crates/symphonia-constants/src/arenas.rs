//! Known physical battle arenas. The mapping remains editable after cooking.
asset_schema_derive::catalogue! {
    pub enum ArenaId: u16 named {
        0..=3: SharedOpenGround, SylvarantGrassland, SylvarantForest, SylvarantBeach;
        5..=8: SylvarantDesert, TetheallaRoadAndBridge, TetheallaGrassland, TetheallaForest;
        9: TetheallaBeach;
        10..=13: TetheallaMountains, TetheallaWasteland, TetheallaSnowfield, IseliaClassroom;
        14..=19: Iselia, Triet, Palmacosta1, Palmacosta2, Asgard, Unidentified019;
        20..=21: Meltokio1, AltessasHouse;
        24..=28: HumanRanch, IseliaHumanRanch, MartelTemple1, MartelTemple2, SylvarantBase1;
        29: SylvarantBase2;
        30..=35: TrietRuins1, TrietRuins2, OssaTrail1, OssaTrail2, ThodaGeyser1, ThodaGeyser2;
        36..=39: BalacrufMausoleum1, BalacrufMausoleum2, AsgardRanch, Unidentified039;
        40..=41: TowerOfMana1, TowerOfMana2;
        43..=46: TowerOfSalvation5, FoojiMountains, TetheallaBridge, GaoracchiaForest;
        47..=49: TetheallaBase1, TetheallaBase2, FlyingDragon;
        50..=53: Unidentified050, ToizeValleyMine1, ToizeValleyMine2, YmirForest;
        54..=56: TowerOfSalvation1, TowerOfSalvation2, Heimdall1;
        58..=59: Unidentified058, Unidentified059;
        60..=63: MithosFinalBattle1, MithosFinalBattle2, TempleOfIce1, TempleOfIce2;
        64..=67: TempleOfLightning1, TempleOfLightning2, TempleOfEarth1, TempleOfEarth2;
        68..=69: TempleOfDarkness1, TempleOfDarkness2;
        70..=73: Unidentified070, TowerOfSalvation3, HumanRanches, Niflheim;
        76..=77: IseliaForest, Heimdall2;
        79: PalmacostaRanchAndSylvarantBase;
        83..=88: Meltokio2, Meltokio3, OtherworldlyGate, ThodaGeyser3, Mizuho, TowerOfSalvation4;
        89: IslandRanch1;
        90..=94: IslandRanch2, IslandRanch3, Unidentified092, LatheonGorge1, LatheonGorge2;
        95..=96: Ozette, TowerOfSalvation6;
    }
}
