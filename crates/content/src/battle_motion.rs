//! Names for the battle body's established motion requests. Local action slots
//! remain explicit; the model's animation bindings still map requests to GLBs.
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};

// Slots appear both in editable clip labels and in native movement or reaction
// requests. Define each role once so playback cannot diverge from its label.
macro_rules! motion_roles {
    ($($role:ident = $slot:literal => $label:literal),+ $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum MotionRole { $($role = $slot),+ }

        impl MotionRole {
            pub const fn id(self) -> u16 { self as u16 }
        }

        const ROLES: &[(u16, &str)] = &[$(($slot, $label)),+];
    };
}

motion_roles! {
    Idle = 0 => "idle",
    Walk = 1 => "walk",
    Guard = 2 => "guard",
    Hurt = 3 => "hurt",
    AlternateHurt = 4 => "guard-and-alternate-hurt",
    Rising = 5 => "rising",
    Falling = 6 => "falling",
    Defeated = 7 => "defeated",
    Down = 8 => "knocked-down",
    Revival = 9 => "revival",
    GetUp = 10 => "get-up",
    Chant = 11 => "chant",
    Cast = 12 => "cast",
    CastOpening = 13 => "cast-opening",
    Jump = 14 => "jump",
    Fall = 15 => "airborne",
    Landing = 16 => "landing",
    Breakfall = 17 => "breakfall",
    Stop = 18 => "stop",
    Run = 19 => "run",
    Item = 20 => "item",
    Stunned = 21 => "stunned",
    EnemyVictory = 23 => "slot-23",
    Entry = 24 => "entry",
    WeakIdle = 26 => "weak-idle",
    Taunt = 27 => "taunt",
    Backstep = 28 => "backstep",
    Acquisition = 29 => "acquisition",
}

pub fn name(slot: u16) -> String {
    ROLES
        .iter()
        .find(|(id, _)| *id == slot)
        .map_or_else(|| format!("slot-{slot}"), |(_, name)| (*name).into())
}
fn parse(name: &str) -> Option<u16> {
    ROLES
        .iter()
        .find(|(_, role)| *role == name)
        .map(|(id, _)| *id)
        .or_else(|| name.strip_prefix("slot-")?.parse().ok())
}

/// Use the same slot spelling in an action's local motion map and its poses.
pub fn slot(label: &str) -> anyhow::Result<u16> {
    parse(label)
        .filter(|&slot| name(slot) == label)
        .ok_or_else(|| {
            anyhow::anyhow!("expected a motion role or canonical slot name, got {label}")
        })
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(transparent)]
struct Selector(#[serde(with = "self")] u16);

/// Native body roles and action-local names share spelling, never selector identity.
pub trait Label: Sized {
    fn label(&self) -> String;
    fn from_label(name: String) -> Option<Self>;
}
impl Label for u16 {
    fn label(&self) -> String {
        name(*self)
    }
    fn from_label(name: String) -> Option<Self> {
        parse(&name)
    }
}
impl Label for String {
    fn label(&self) -> String {
        self.clone()
    }
    fn from_label(name: String) -> Option<Self> {
        (!name.is_empty()).then_some(name)
    }
}
pub fn serialize<M: Label, S: Serializer>(slot: &M, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(&slot.label())
}
pub fn deserialize<'de, M: Label, D: Deserializer<'de>>(d: D) -> Result<M, D::Error> {
    let name = String::deserialize(d)?;
    M::from_label(name.clone())
        .ok_or_else(|| D::Error::custom(format!("unknown body motion {name}")))
}
pub mod byte {
    use super::*;
    pub(crate) type Wire = String;

    pub fn serialize<S: Serializer>(slot: &u8, s: S) -> Result<S::Ok, S::Error> {
        Selector(u16::from(*slot)).serialize(s)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<u8, D::Error> {
        u8::try_from(Selector::deserialize(d)?.0).map_err(D::Error::custom)
    }
}
pub mod optional {
    use super::*;
    pub(crate) type Wire = Option<String>;

    pub fn serialize<S: Serializer>(slot: &Option<u16>, s: S) -> Result<S::Ok, S::Error> {
        slot.map(Selector).serialize(s)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<u16>, D::Error> {
        Ok(Option::<Selector>::deserialize(d)?.map(|slot| slot.0))
    }
}
pub mod optional_byte {
    use super::*;
    pub(crate) type Wire = Option<String>;

    pub fn serialize<S: Serializer>(slot: &Option<u8>, s: S) -> Result<S::Ok, S::Error> {
        slot.map(|n| Selector(u16::from(n))).serialize(s)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<u8>, D::Error> {
        Option::<Selector>::deserialize(d)?
            .map(|n| u8::try_from(n.0).map_err(D::Error::custom))
            .transpose()
    }
}
pub mod pair {
    use super::*;
    pub(crate) type Wire = [String; 2];

    pub fn serialize<S: Serializer>(slots: &(u16, u16), s: S) -> Result<S::Ok, S::Error> {
        [Selector(slots.0), Selector(slots.1)].serialize(s)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<(u16, u16), D::Error> {
        let [a, b] = <[Selector; 2]>::deserialize(d)?;
        Ok((a.0, b.0))
    }
}
pub mod pairs {
    use super::*;
    pub(crate) type Wire = Vec<[String; 2]>;

    pub fn serialize<S: Serializer, C: Copy + Into<u16>>(
        slots: &[(u16, C)],
        s: S,
    ) -> Result<S::Ok, S::Error> {
        slots
            .iter()
            .map(|&(a, b)| [Selector(a), Selector(b.into())])
            .collect::<Vec<_>>()
            .serialize(s)
    }
    pub fn deserialize<'de, D: Deserializer<'de>, C: From<u16>>(
        d: D,
    ) -> Result<Vec<(u16, C)>, D::Error> {
        Ok(Vec::<[Selector; 2]>::deserialize(d)?
            .into_iter()
            .map(|[a, b]| (a.0, b.0.into()))
            .collect())
    }
}

/// The existing Label codec always writes a string; native selectors remain decoder input.
pub(crate) type Wire = String;
