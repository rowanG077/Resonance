//! Scenario drawing roles. Script selectors, editable field names and the
//! schema's closed set of names are projections of the same role list.
use symphonia_constants::ParticleRecipe;

pub const DEBRIS_SPRITES: [u16; 3] = [52, 53, 54];
pub const PLANE_LIGHT_SPRITES: [u16; 4] = [75, 76, 77, 78];
pub const COOKING_CLOUDS: std::ops::RangeInclusive<u16> = 501..=505;

macro_rules! sprite_roles {
    ($($name:literal => $value:expr $(, $constant:ident)?;)+) => {
        $($(pub const $constant: u16 = $value;)?)+
        const NAMES: &[(&str, u16)] = &[$(($name, $value)),+];
    };
}

sprite_roles! {
    "glow" => ParticleRecipe::Glow.raw(), GLOW_SPRITE;
    "smoke" => ParticleRecipe::Smoke.raw(), SMOKE_SPRITE;
    "station-glow" => ParticleRecipe::StationGlow.raw(), STATION_GLOW_SPRITE;
    "camera-disc" => ParticleRecipe::CameraDisc.raw(), CAMERA_DISC_SPRITE;
    "world-glow" => ParticleRecipe::WorldGlow.raw(), WORLD_GLOW_SPRITE;
    "star" => ParticleRecipe::Star.raw(), STAR_SPRITE;
    "spinning-star" => ParticleRecipe::SpinningStar.raw(), SPINNING_STAR_SPRITE;
    "orb" => ParticleRecipe::Orb.raw(), ORB_SPRITE;
    "flame" => ParticleRecipe::Flame.raw(), FLAME_SPRITE;
    "trail-glow" => ParticleRecipe::TrailGlow.raw(), TRAIL_GLOW_SPRITE;
    "burst" => ParticleRecipe::Burst.raw(), BURST_SPRITE;
    "electric-arc" => ParticleRecipe::ElectricArc.raw(), ELECTRIC_ARC_SPRITE;
    "swirl" => ParticleRecipe::Swirl.raw(), SWIRL_SPRITE;
    "sparkle-cluster" => ParticleRecipe::SparkleCluster.raw(), SPARKLE_CLUSTER_SPRITE;
    "station-halo" => ParticleRecipe::StationHalo.raw(), STATION_HALO_SPRITE;
    "streak" => ParticleRecipe::Streak.raw(), STREAK_SPRITE;
    "ring" => ParticleRecipe::Ring.raw(), RING_SPRITE;
    "electric-spark" => ParticleRecipe::ElectricSpark.raw(), ELECTRIC_SPARK_SPRITE;
    "rising-light" => 44, RISING_LIGHT_SPRITE;
    "debris-1" => DEBRIS_SPRITES[0];
    "debris-2" => DEBRIS_SPRITES[1];
    "debris-3" => DEBRIS_SPRITES[2];
    "seal-star" => 68, SEAL_STAR_SPRITE;
    "seal-spark" => ParticleRecipe::SealSpark.raw(), SEAL_SPARK_SPRITE;
    "square-glow" => ParticleRecipe::SquareGlow.raw(), SQUARE_GLOW_SPRITE;
    "lightning-bolt" => ParticleRecipe::LightningBolt.raw(), LIGHTNING_BOLT_SPRITE;
    "plane-light-1" => PLANE_LIGHT_SPRITES[0];
    "plane-light-2" => PLANE_LIGHT_SPRITES[1];
    "plane-light-3" => PLANE_LIGHT_SPRITES[2];
    "plane-light-4" => PLANE_LIGHT_SPRITES[3];
    "flame-plume" => ParticleRecipe::FlamePlume.raw(), FLAME_PLUME_SPRITE;
    "cylinder-ray" => 82, CYLINDER_RAY_SPRITE;
    "light-sheet" => 95, LIGHT_SHEET_SPRITE;
}

pub fn all() -> impl ExactSizeIterator<Item = u16> {
    NAMES.iter().map(|&(_, id)| id)
}

pub fn name(id: u16) -> Option<&'static str> {
    NAMES
        .iter()
        .find_map(|&(name, value)| (value == id).then_some(name))
}

pub(super) mod named {
    use serde::{Deserialize, Deserializer, Serialize, Serializer, ser::SerializeMap};
    use std::collections::BTreeMap;

    use symphonia_script::schema::{AssetSchema, Graph, TypeId};

    #[derive(Eq, Ord, PartialEq, PartialOrd, Deserialize)]
    #[serde(try_from = "String")]
    struct Role(u16);

    impl TryFrom<String> for Role {
        type Error = String;
        fn try_from(name: String) -> Result<Self, Self::Error> {
            super::NAMES
                .iter()
                .find_map(|&(label, id)| (name == label).then_some(Self(id)))
                .ok_or_else(|| format!("unknown field sprite role {name}"))
        }
    }
    impl AssetSchema for Role {
        fn register(graph: &mut Graph) -> TypeId {
            graph.unit_enum::<Self>(super::NAMES.iter().map(|&(name, _)| name))
        }
    }

    pub struct Wire;
    impl<V: AssetSchema> symphonia_script::schema::Wire<BTreeMap<u16, V>> for Wire {
        fn register(graph: &mut Graph) -> TypeId {
            graph.register::<BTreeMap<Role, V>>()
        }
    }
    pub fn serialize<S: Serializer, V: Serialize>(
        values: &BTreeMap<u16, V>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(values.len()))?;
        for (&id, value) in values {
            let name = super::name(id).ok_or_else(|| {
                serde::ser::Error::custom(format!("unknown field sprite role {id}"))
            })?;
            map.serialize_entry(name, value)?;
        }
        map.end()
    }

    pub fn deserialize<'de, D: Deserializer<'de>, V: Deserialize<'de>>(
        deserializer: D,
    ) -> Result<BTreeMap<u16, V>, D::Error> {
        Ok(BTreeMap::<Role, V>::deserialize(deserializer)?
            .into_iter()
            .map(|(Role(id), value)| (id, value))
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};

    #[derive(serde::Serialize, serde::Deserialize)]
    struct Roles(#[serde(with = "named")] BTreeMap<u16, u16>);

    #[test]
    fn named_roles_preserve_every_engine_selector() -> anyhow::Result<()> {
        let roles = Roles(all().map(|id| (id, id)).collect());
        let names: BTreeSet<_> = all().map(|id| name(id).unwrap()).collect();
        assert_eq!(names.len(), 33);
        let serialized = serde_json::to_value(&roles)?;
        assert_eq!(serialized["electric-spark"], ELECTRIC_SPARK_SPRITE);
        assert_eq!(serde_json::from_value::<Roles>(serialized)?.0, roles.0);
        assert!(serde_json::from_str::<Roles>(r#"{"42":42}"#).is_err());
        assert!(serde_json::from_str::<Roles>(r#"{"sparrk":42}"#).is_err());
        Ok(())
    }
}
