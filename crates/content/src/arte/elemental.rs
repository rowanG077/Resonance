//! Element-dependent martial variants shared by battle, menus and saved parties.
use crate::menu_data::Element;
use symphonia_constants::TechniqueId;

pub const ACTIVATION_USES: u16 = 200;
pub const LEARNING_USES: u16 = 50;

pub const LIGHTNING_THRUST: u16 = TechniqueId::LightningThrust.raw();
pub const LIGHTNING_TIGER: u16 = TechniqueId::LightningTiger.raw();
pub const GRAVE_BLADE: u16 = TechniqueId::GraveBladeLloyd.raw();
pub const KNIGHT_GRAVE_BLADE: u16 = TechniqueId::GraveBladeZelosAndKratos.raw();
pub const ICE_HAMMER: u16 = TechniqueId::IceHammer.raw();
pub const SUPER_SWALLOW_DANCE: u16 = TechniqueId::SuperSwallowDance.raw();
pub const RISING_PHOENIX: u16 = TechniqueId::RisingPhoenix.raw();

#[derive(Debug, Clone, Copy)]
pub struct Variant {
    pub id: u16,
    pub base: u16,
    pub name: &'static str,
    pub element: Element,
}

pub const VARIANTS: &[Variant] = &[
    Variant {
        id: LIGHTNING_THRUST,
        base: TechniqueId::SonicThrustLloyd.raw(),
        name: "Lightning Thrust",
        element: Element::Lightning,
    },
    Variant {
        id: LIGHTNING_TIGER,
        base: TechniqueId::TigerBlade.raw(),
        name: "Lightning Tiger",
        element: Element::Lightning,
    },
    Variant {
        id: GRAVE_BLADE,
        base: TechniqueId::FierceDemonFangLloyd.raw(),
        name: "Grave Blade",
        element: Element::Earth,
    },
    Variant {
        id: KNIGHT_GRAVE_BLADE,
        base: TechniqueId::FierceDemonFangZelosAndKratos.raw(),
        name: "Grave Blade",
        element: Element::Earth,
    },
    Variant {
        id: ICE_HAMMER,
        base: TechniqueId::PowHammer.raw(),
        name: "Ice Hammer",
        element: Element::Ice,
    },
    Variant {
        id: SUPER_SWALLOW_DANCE,
        base: TechniqueId::SwallowDance.raw(),
        name: "Super Swallow Dance",
        element: Element::Wind,
    },
    Variant {
        id: RISING_PHOENIX,
        base: TechniqueId::RisingFalcon.raw(),
        name: "Rising Phoenix",
        element: Element::Fire,
    },
];

pub fn find(id: u16) -> Option<&'static Variant> {
    VARIANTS.iter().find(|variant| variant.id == id)
}
