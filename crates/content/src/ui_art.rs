//! Small authoring adapters for named UI roles and direct image paths.
use crate::font::UiTexture;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
#[cfg(test)]
mod tests;

/// Capture and validate the selected image without changing authored coordinates.
pub fn prepare_image<B: AsRef<[u8]>>(
    image: &UiTexture,
    mut read: impl FnMut(&str) -> Result<B>,
) -> Result<()> {
    image.validate()?;
    read(&image.path)
        .and_then(|bytes| resonance_asset_writer::texture::dimensions(bytes.as_ref()))
        .with_context(|| format!("UI image {}", image.path))?;
    Ok(())
}
pub fn named<'a, T>(values: &'a [T], names: &'a [&str]) -> Result<BTreeMap<&'a str, &'a T>> {
    anyhow::ensure!(values.len() == names.len(), "incomplete named UI roles");
    Ok(names.iter().copied().zip(values).collect())
}
pub fn ordered<T>(mut values: BTreeMap<String, T>, names: &[&str]) -> Result<Vec<T>> {
    let result = names
        .iter()
        .map(|name| {
            values
                .remove(*name)
                .with_context(|| format!("missing UI role {name}"))
        })
        .collect::<Result<_>>()?;
    anyhow::ensure!(
        values.is_empty(),
        "unknown UI role: {}",
        values.keys().next().unwrap()
    );
    Ok(result)
}

macro_rules! roles {
    ($module:ident, [$($field:ident),+ $(,)?]) => {
        pub mod $module {
            use super::*;
            pub const NAMES: &[&str] = &[$(stringify!($field)),+];

            #[derive(Serialize, Deserialize, symphonia_script::AssetSchema)]
            #[serde(deny_unknown_fields)]
            struct Roles<T> { $($field: T),+ }

            pub struct Wire;
            impl<T: symphonia_script::schema::AssetSchema + Serialize>
                symphonia_script::schema::Wire<[T; NAMES.len()]> for Wire
            {
                fn register(graph: &mut symphonia_script::schema::Graph) -> symphonia_script::schema::TypeId {
                    graph.register::<Roles<T>>()
                }
            }

            pub fn serialize<S: serde::Serializer, T: Serialize>(
                values: &[T; NAMES.len()], serializer: S,
            ) -> Result<S::Ok, S::Error> {
                let [$($field),+] = values;
                Roles { $($field),+ }.serialize(serializer)
            }

            pub fn deserialize<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
                deserializer: D,
            ) -> Result<[T; NAMES.len()], D::Error> {
                let Roles { $($field),+ } = Roles::deserialize(deserializer)?;
                Ok([$($field),+])
            }
        }
    };
}

roles!(vitals, [hp, tp]);
roles!(worlds, [sylvarant, tethe_alla]);
roles!(sides, [left, right]);
roles!(damage_targets, [party, enemy]);
roles!(damage_sizes, [normal, guarded, critical]);
roles!(results, [experience, statistics, notice]);
roles!(
    commands,
    [techniques, unison, strategy, equipment, items, escape]
);
roles!(selectors, [user, target]);
roles!(vertical, [top, bottom]);
roles!(lines, [first_line, second_line]);
roles!(targets, [frame, player_1, player_2, player_3, player_4]);
roles!(
    status,
    [
        attack,
        defense,
        up,
        magic_attack,
        physical_barrier,
        magical_barrier,
        accuracy_curse,
        reduced_item_effect,
        holy_song,
        down
    ]
);
roles!(unison, [a_b, x_y]);
roles!(notices, [arte, spell, item, outcome]);
roles!(
    scan,
    [
        neutral, water, wind, fire, earth, lightning, ice, light, darkness, headings
    ]
);
roles!(escape, [frame, needle, fill]);
roles!(game_over_choices, [load, title]);
roles!(rename_commands, [confirm, restore, cancel]);

pub mod characters {
    use super::*;
    use symphonia_script::schema::{AssetSchema, Field, Graph, Shape, TypeId};

    pub(crate) use crate::characters::NATIVE_PARTY_NAMES as NAMES;

    // Portraits can omit party members. Other character tables require all nine.
    pub(super) fn record<W, T: AssetSchema>(graph: &mut Graph, optional: bool) -> TypeId {
        graph.declare::<W>(|graph| {
            let ty = graph.register::<T>();
            Shape::Record(
                NAMES
                    .iter()
                    .map(|name| Field {
                        name: (*name).into(),
                        aliases: vec![],
                        ty,
                        optional,
                        flatten: false,
                        default: None,
                    })
                    .collect(),
            )
        })
    }

    pub struct Wire;
    impl<T: AssetSchema> symphonia_script::schema::Wire<[T; NAMES.len()]> for Wire {
        fn register(graph: &mut Graph) -> TypeId {
            record::<(Wire, T), T>(graph, false)
        }
    }

    pub fn serialize<S: serde::Serializer, T: Serialize>(
        values: &[T; NAMES.len()],
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        named(values, NAMES)
            .map_err(serde::ser::Error::custom)?
            .serialize(serializer)
    }

    pub fn deserialize<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
        deserializer: D,
    ) -> Result<[T; NAMES.len()], D::Error> {
        let values = ordered(BTreeMap::<String, T>::deserialize(deserializer)?, NAMES)
            .map_err(serde::de::Error::custom)?;
        Ok(values.try_into().ok().unwrap())
    }
}

pub mod portraits {
    use super::*;
    pub struct Wire;
    impl symphonia_script::schema::Wire<[Option<UiTexture>; 9]> for Wire {
        fn register(
            graph: &mut symphonia_script::schema::Graph,
        ) -> symphonia_script::schema::TypeId {
            characters::record::<Wire, UiTexture>(graph, true)
        }
    }
    pub fn serialize<S: serde::Serializer>(
        values: &[Option<UiTexture>; 9],
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        characters::NAMES
            .iter()
            .zip(values)
            .filter_map(|(name, image)| image.as_ref().map(|image| (*name, image)))
            .collect::<BTreeMap<_, _>>()
            .serialize(serializer)
    }
    pub fn deserialize<'de, D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> Result<[Option<UiTexture>; 9], D::Error> {
        let mut values = BTreeMap::<String, UiTexture>::deserialize(deserializer)?;
        let result = std::array::from_fn(|i| values.remove(characters::NAMES[i]));
        if !values.is_empty() {
            return Err(serde::de::Error::custom("unknown portrait character"));
        }
        Ok(result)
    }
}
