//! Readable authoring names for artwork scopes.
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::BTreeMap;

pub mod atlas {
    use super::*;
    pub(crate) type Wire = String;
    fn name(slot: u8) -> String {
        match slot {
            2 => "actor".into(),
            6 => "scene".into(),
            9 => "arena".into(),
            14 => "actor-secondary".into(),
            _ => format!("bank-{slot}"),
        }
    }
    fn slot(name: &str) -> Result<u8, String> {
        match name {
            "actor" => Ok(2),
            "scene" => Ok(6),
            "arena" => Ok(9),
            "actor-secondary" => Ok(14),
            _ => name
                .strip_prefix("bank-")
                .and_then(|v| v.parse().ok())
                .ok_or_else(|| format!("unknown effect atlas {name}")),
        }
    }
    pub fn serialize<S: Serializer>(value: &u8, serializer: S) -> Result<S::Ok, S::Error> {
        name(*value).serialize(serializer)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u8, D::Error> {
        slot(&Wire::deserialize(deserializer)?).map_err(serde::de::Error::custom)
    }
    pub mod bindings {
        use super::*;
        pub struct Wire;
        impl<T: symphonia_script::schema::AssetSchema>
            symphonia_script::schema::Wire<BTreeMap<u8, T>> for Wire
        {
            fn register(
                graph: &mut symphonia_script::schema::Graph,
            ) -> symphonia_script::schema::TypeId {
                graph.register::<BTreeMap<String, T>>()
            }
        }
        pub fn serialize<T: Serialize, S: Serializer>(
            value: &BTreeMap<u8, T>,
            serializer: S,
        ) -> Result<S::Ok, S::Error> {
            value
                .iter()
                .map(|(&key, value)| (name(key), value))
                .collect::<BTreeMap<_, _>>()
                .serialize(serializer)
        }
        pub fn deserialize<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
            deserializer: D,
        ) -> Result<BTreeMap<u8, T>, D::Error> {
            let mut result = BTreeMap::new();
            for (name, value) in BTreeMap::<String, T>::deserialize(deserializer)? {
                let key = slot(&name).map_err(serde::de::Error::custom)?;
                if result.insert(key, value).is_some() {
                    return Err(serde::de::Error::custom("duplicate effect atlas binding"));
                }
            }
            Ok(result)
        }
    }
}
