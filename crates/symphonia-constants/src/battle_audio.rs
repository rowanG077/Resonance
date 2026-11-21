//! Battle sound IDs. Bindings supply the audio resources.
use crate::EffectId;

ids! {
    /// Keys in bindings/sounds.jsonc, including short actor voices.
    pub enum BattleCue: u16 {
        CookingSuccess = EffectId::TreasureReward as u16,
        CookingFailure = 7,
        GuardBreak = 46,
        EnemyContact = 54,
        KratosDuelOpening = 60,
        Guard = 65,
        OverLimit = 66,
        Knockdown = 72,
        Defeat = 73,
        ItemUse = 76,
        Acquisition = 77,
        ResultAdvancement = EffectId::SuccessFanfare as u16,
        FireBall = 81,
        GnomeOpening = 93,
        FreezeLancer = 95,
        TargetChanged = 108,
        CastingStart = 109,
        StunChirp = 117,
        StoredSpellRelease = 122,
        SpellRelease = 123,
        IceImpact = 126,
        Backstep = 137,
        RisingFalconLanding = 138,
        ColetteStunned = 725,
        RaineLearnedArte = 878,
        PreseaChargeFailed = 1258,
    }
}

asset_schema_derive::catalogue! {
    /// Keys in bindings/voices.jsonc for streamed battle speech.
    pub enum BattleStream: u16 plain {
        179..=180: ColetteStealSuccess, ColetteStealFailure;
        231..=232: ColetteJudgmentFallback, ColetteHolySongFallback;
        753: PreseaCharge;
        1291: UndineSummon;
        1308: SephieSummon;
        1323: YutisSummon;
        1331: FairessWindBlade;
        1347: EfreetSummon;
        1364: GnomeSummon;
        1380: CelsiusSummon;
        1400: ShadowDarkSphere;
        1412: LunaSummon;
        1428: MaxwellMeteorStorm;
        1437: OriginSummon;
        1946: PhotonTempest;
        1950..=1951: MirageThrust, PowerThrust;
        1956: DarkSerpent;
        1960..=1962: CrossThrustLloydZelos, CrossThrustLloydKratos, CrossThrustZelosKratos;
        1969: LPunishment;
        1971: PhotonBlastOrPlasmaBlade;
        1978..=1979: Mjollnir, StardustRain;
        1985..=1987: ArchWindZelos, ArchWindKratos, PrismStars;
        1998..=2000: ZelosOpening, LloydZelosReply, ZelosOpeningFollowup;
        2008..=2009: KratosDuelOpening, KratosDuelFollowup;
        2035..=2037: LloydMithosReply, MithosLloydResponse, LloydMithosFollowup;
        2038..=2040: ColetteMithosReply, LloydMithosWithColette, MithosColetteResponse;
        2041: ColetteMithosFollowup;
        2047..=2049: YggdrasillOpening, LloydYggdrasillReply, YggdrasillOpeningFollowup;
        2050..=2052: MithosHalfHpFirst, MithosHalfHpSecond, MithosHalfHpThird;
        2064..=2067: AbyssionFirst, AbyssionSecond, AbyssionThird, AbyssionFourth;
        2075: GnomeOpening;
        2077: CelsiusOpening;
    }
}
