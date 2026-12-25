//! Battle effect IDs are local to each group of effects.

ids! {
    /// Common effect programs.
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
    /// Technique effect programs.
    pub enum TechniqueEffect: u16 {
        Hammer = 14,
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
        LightningBurst = 75,
        EagleLanding = 92,
        ImpactBurst = 108,
    }
}

ids! {
    /// Projectile templates.
    pub enum ResidentProjectile: u16 {
        SpellContact = 1,
        FireBall = 3,
        Lightning = 4,
        AquaEdge = 8,
        Rock = 9,
        EagleFallLanding = 16,
    }
}
