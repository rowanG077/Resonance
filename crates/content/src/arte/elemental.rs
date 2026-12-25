//! Element-dependent martial variants shared by battle, menus and saved parties.
#[cfg(feature = "test-support")]
use crate::menu_data::Element;
use symphonia_constants::TechniqueId;

pub const LEARNING_USES: u16 = 50;

pub const LIGHTNING_THRUST: u16 = TechniqueId::LightningThrust.raw();
pub const LIGHTNING_TIGER: u16 = TechniqueId::LightningTiger.raw();
pub const GRAVE_BLADE: u16 = TechniqueId::GraveBladeLloyd.raw();
pub const KNIGHT_GRAVE_BLADE: u16 = TechniqueId::GraveBladeZelosAndKratos.raw();
pub const ICE_HAMMER: u16 = TechniqueId::IceHammer.raw();
pub const SUPER_SWALLOW_DANCE: u16 = TechniqueId::SuperSwallowDance.raw();
pub const RISING_PHOENIX: u16 = TechniqueId::RisingPhoenix.raw();
pub const BLAZING_TEMPEST: u16 = TechniqueId::BlazingTempest.raw();
pub const DECISIVE_SLICE: u16 = TechniqueId::DecisiveSlice.raw();
pub const PUNISHING_GALE: u16 = TechniqueId::PunishingGale.raw();
pub const DECIMATING_STORM: u16 = TechniqueId::DecimatingStorm.raw();
pub const BLAZING_STRIKE: u16 = TechniqueId::BlazingStrike.raw();
pub const STORM_DANCE: u16 = TechniqueId::StormDance.raw();

// Retail expectations for encounter fixtures. Production uses the imported
// arte entries for selection, owner availability, and activation thresholds.
#[cfg(feature = "test-support")]
#[derive(Debug, Clone, Copy)]
pub struct Variant {
    pub id: u16,
    pub base: u16,
    pub name: &'static str,
    pub element: Element,
}

#[cfg(feature = "test-support")]
const fn variant(id: TechniqueId, base: TechniqueId, element: Element) -> Variant {
    Variant {
        id: id.raw(),
        base: base.raw(),
        name: id.name(),
        element,
    }
}

#[cfg(feature = "test-support")]
pub const VARIANTS: &[Variant] = {
    use TechniqueId::*;
    &[
        variant(LightningThrust, SonicThrustLloyd, Element::Lightning),
        variant(LightningTiger, TigerBlade, Element::Lightning),
        variant(GraveBladeLloyd, FierceDemonFangLloyd, Element::Earth),
        variant(
            GraveBladeZelosAndKratos,
            FierceDemonFangZelosAndKratos,
            Element::Earth,
        ),
        variant(IceHammer, PowHammer, Element::Ice),
        variant(SuperSwallowDance, SwallowDance, Element::Wind),
        variant(RisingPhoenix, RisingFalcon, Element::Fire),
        variant(BlazingTempest, Tempest, Element::Fire),
        variant(DecisiveSlice, LightSpear, Element::Wind),
        variant(PunishingGale, Punishment, Element::Wind),
        variant(DecimatingStorm, Devastation, Element::Lightning),
        variant(BlazingStrike, SpinKick, Element::Fire),
        variant(StormDance, SwallowDance, Element::Lightning),
    ]
};
