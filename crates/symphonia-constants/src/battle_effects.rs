//! Battle effect IDs are local to each group of effects.

asset_schema_derive::catalogue! {
    /// Common effect programs.
    pub enum CommonEffect: u16 plain {
        0..=5: GuardBreak, Guard, RepeatedGuard, OffensiveChant, HealingChant, StandardChant;
        6..=9: ChargedSpell, SpellRelease, HealingRelease, ItemUse;
        11..=17: Impact, CompactImpact, Acquisition, Defeat, Breakfall, Critical, TakeoffLanding;
        19..=22: LethalRescue, ResultAdvancement, AdvancedAdmission, ArcaneAdmission;
        36..=37: SummonEntry, SpellOpening;
        42..=48: Revival, HolySong, Poison, OverLimit, OverLimitAura, OverLimitContact, Counter;
        50..=51: SkillReady, AngelOpening;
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
