//! Native battle selectors, independent of catalogue row numbers and runtime handles.
use crate::TechniqueId;

/// The spell action directory starts here. Some spells have no stored sequence.
pub const FIRST_SPELL_ACTION: u16 = ResidentSpellId::AquaEdge.raw();

// The same physical action can have several character-specific techniques.
// The importer verifies each named selector against the first matching DOL row.
macro_rules! martial_actions {
    ($($name:ident = $id:literal => $primary:ident),* $(,)?) => {
        ids! {
            /// BTLusual common action directory slots with engine-specific behavior.
            pub enum MartialActionId: u16 { $($name = $id,)* }
        }
        impl MartialActionId {
            pub const fn primary_technique(self) -> TechniqueId {
                match self { $(Self::$name => TechniqueId::$primary,)* }
            }
        }
    };
}

martial_actions! {
    DemonFang = 1 => DemonFangLloyd,
    DoubleDemonFang = 2 => DoubleDemonFangLloyd,
    FierceDemonFang = 4 => FierceDemonFangLloyd,
    TigerBlade = 6 => TigerBlade,
    SonicThrust = 10 => SonicThrustLloyd,
    Guardian = 34 => Guardian,
    PowerSeal = 63 => PowerSeal,
    PowerSealPinion = 64 => PowerSealPinion,
    PowerSealAbsolute = 65 => PowerSealAbsolute,
    SerpentSeal = 66 => SerpentSeal,
    SerpentSealPinion = 67 => SerpentSealPinion,
    SSealAbsolute = 68 => SSealAbsolute,
    MirageSeal = 69 => MirageSeal,
    MirageSealPinion = 70 => MirageSealPinion,
    MSealAbsolute = 71 => MSealAbsolute,
    LightningBlade = 85 => LightningBlade,
    SLightningBlade = 87 => SLightningBlade,
    SwallowDance = 119 => SwallowDance,
    EagleDive = 121 => EagleDive,
}

impl MartialActionId {
    pub fn seal(self) -> Option<TechniqueId> {
        use MartialActionId::*;
        match self {
            PowerSeal | PowerSealPinion | PowerSealAbsolute | SerpentSeal | SerpentSealPinion
            | SSealAbsolute | MirageSeal | MirageSealPinion | MSealAbsolute => {
                Some(self.primary_technique())
            }
            _ => None,
        }
    }
}

// DOL technique rows select BTLusual spell parameters by action, not by
// catalogue number. Some characters have separate rows for the same action.
macro_rules! spell_actions {
    ($(#[$attr:meta])* $kind:ident { $($name:ident = $slot:literal => $($row:ident)|+),* $(,)? }) => {
        ids! {
            $(#[$attr])*
            pub enum $kind: u16 { $($name = $slot,)* }
        }
        impl $kind {
            pub const fn for_technique(id: TechniqueId) -> Option<Self> {
                match id {
                    $($(TechniqueId::$row)|+ => Some(Self::$name),)*
                    _ => None,
                }
            }
        }
    };
}

spell_actions! {
    /// Resident attacks with hit parameters in BTLusual member 9.
    ResidentSpellId {
        AquaEdge = 200 => AquaEdge,
        FireBall = 204 => FireBallGenis | FireBallZelosAndKratos,
        WindBlade = 208 => WindBladeGenis | WindBladeZelosAndKratos,
        StoneBlast = 212 => StoneBlastGenis | StoneBlastZelosAndKratos,
        Lightning = 216 => LightningGenis | LightningZelosAndKratos,
        Icicle = 220 => Icicle,
    }
}

spell_actions! {
    /// Support actions. Purgatory Seal revives immediately without a duration row.
    SupportSpellId {
        Recover = 239 => Recover,
        Dispel = 242 => Dispel,
        Sharpness = 245 => Sharpness,
        Barrier = 248 => Barrier,
        Charge = 254 => Charge,
        Healer = 273 => Healer,
        ChiHealer = 274 => ChiHealer,
        GrandHealer = 275 => GrandHealer,
        PurgatorySeal = 295 => PurgatorySeal,
    }
}

ids! {
    /// One-based rows in the Unison table at 0x802086c8. Mirage Thrust
    /// and Power Thrust have different voices but share a stored sequence.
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
