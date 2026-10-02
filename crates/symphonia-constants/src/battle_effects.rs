//! Fixed resident battle resource selectors. A member number is local to
//! its archive directory. Stored scenes and authored programs own their slots.

ids! {
    /// Common effect programs, BTLusual member 2.
    pub enum CommonEffect: u16 {
        GuardBreak = 0,
        Guard = 1,
        RepeatedGuard = 2,
        OffensiveChant = 3,
        HealingChant = 4,
        StandardChant = 5,
        ChargedSpell = 6,
        SpellRelease = 7,
        HealingRelease = 8,
        ItemUse = 9,
        Impact = 11,
        CompactImpact = 12,
        Acquisition = 13,
        Defeat = 14,
        Breakfall = 15,
        Critical = 16,
        TakeoffLanding = 17,
        LethalRescue = 19,
        ResultAdvancement = 20,
        AdvancedAdmission = 21,
        ArcaneAdmission = 22,
        SummonEntry = 36,
        SpellOpening = 37,
        Revival = 42,
        HolySong = 43,
        Poison = 44,
        OverLimit = 45,
        OverLimitAura = 46,
        OverLimitContact = 47,
        Counter = 48,
        SkillReady = 50,
        AngelOpening = 51,
    }
}

ids! {
    /// Technique effect programs, BTLusual member 3.
    pub enum TechniqueEffect: u16 {
        SpecialGuard = 1,
        GenisForceField = 2,
        Hammer = 14,
        HammerFirst = 15,
        HammerIce = 16,
        HammerThird = 17,
        Healing = 20,
        StoneBlast = 21,
        Barrier = 22,
        FireBall = 23,
        WindBlade = 27,
        Icicle = 32,
        Charge = 35,
        Recover = 36,
        Sharpness = 41,
        Dispel = 42,
        ElementalSeal = 47,
        EvasionDown = 59,
        HammerRainFirst = 64,
        HammerRainSecond = 65,
        HammerRainThird = 66,
        ParaBallRebound = 74,
        LightningBurst = 75,
        ForceSealTalismans = 85,
        EagleLanding = 92,
        ImpactBurst = 107,
        CycloneSealMarker = 115,
        CycloneSealOpening = 116,
        CycloneSealFinisher = 117,
        DefenseDown = 134,
        AccuracyDown = 135,
    }
}

impl TechniqueEffect {
    pub const HAMMERS: [Self; 3] = [Self::HammerFirst, Self::HammerIce, Self::HammerThird];
    pub const HAMMER_RAIN: [Self; 3] = [
        Self::HammerRainFirst,
        Self::HammerRainSecond,
        Self::HammerRainThird,
    ];
}

ids! {
    /// Resident projectile templates, BTLusual member 7.
    pub enum ResidentProjectile: u16 {
        SpellContact = 1,
        FireBall = 3,
        Lightning = 4,
        TripleRayThrust = 6,
        Hammer = 7,
        AquaEdge = 8,
        Rock = 9,
        ParaBall = 10,
        TripleRaySatellite = 11,
        Pinion = 12,
        HammerRainOpening = 13,
        EagleFallLanding = 16,
        StardustCrossRain = 24,
        GrandChariotRay = 25,
    }
}
