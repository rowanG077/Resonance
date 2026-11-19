//! Battle action IDs are independent of catalogue row numbers and runtime handles.

/// The spell action directory starts here. Some spells have no stored sequence.
pub const FIRST_SPELL_ACTION: u16 = ResidentSpellId::AquaEdge.raw();

ids! {
    /// Common martial actions with special combat behavior.
    pub enum MartialActionId: u16 {
        DemonFang = 1,
        DoubleDemonFang = 2,
        FierceDemonFang = 4,
        TigerBlade = 6,
        SonicThrust = 10,
        Guardian = 34,
        LightningBlade = 85,
        SLightningBlade = 87,
        SwallowDance = 119,
        EagleDive = 121,
    }
}

ids! {
    /// Resident attacks with their own hit parameters.
    pub enum ResidentSpellId: u16 {
        AquaEdge = 200,
        FireBall = 204,
        WindBlade = 208,
        StoneBlast = 212,
        Lightning = 216,
        Icicle = 220,
    }
}

ids! {
    /// Support actions. Purgatory Seal revives immediately without a duration row.
    pub enum SupportSpellId: u16 {
        FirstAid = 236,
        Recover = 239,
        Dispel = 242,
        Sharpness = 245,
        Barrier = 248,
        Charge = 254,
        Inspect = 264,
        Healer = 273,
        ChiHealer = 274,
        GrandHealer = 275,
        SSeal = 276,
        TSeal = 277,
        PurgatorySeal = 295,
    }
}

ids! {
    /// One-based Unison recipes. Mirage Thrust and Power Thrust have different
    /// voices but share a stored sequence.
    pub enum UnisonRecipeId: u8 {
        PowBlade = 1,
        CrossThrust = 2,
        MirageThrust = 3,
        PowerThrust = 4,
        DarkSerpent = 5,
        StardustRain = 6,
        InnocentEdge = 7,
        LPunishment = 8,
        ArchWind = 9,
        PhotonTempest = 10,
        Mjollnir = 11,
        PrismStars = 12,
        PowDevastation = 13,
        LTigerBlade = 14,
        PowSpear = 15,
        FieryBeast = 16,
        PhotonBlast = 17,
        TTigerBlade = 18,
        PlasmaBlade = 19,
    }
}
