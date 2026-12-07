//! An action selects one named schedule in a shared effect bank.
use super::*;
use crate::{
    action::EffectKey,
    resources::{Catalogue, Resource},
};

/// Keep child references editable as ordinary strings in typed patches.
/// The link index qualifies each one with the name of its enclosing bank.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChildProgram(String);

impl symphonia_script::schema::AssetSchema for ChildProgram {
    fn register(graph: &mut symphonia_script::schema::Graph) -> symphonia_script::schema::TypeId {
        graph.declare::<Self>(|graph| symphonia_script::schema::Shape::StringReference {
            family: Effect::FAMILY.into(),
            string: graph.register::<String>(),
        })
    }
}

type Named = Authored<BTreeMap<String, Vec<programs::Entry<String>>>, ChildProgram>;

#[derive(Debug, Clone, Deserialize, symphonia_script::AssetSchema)]
#[serde(try_from = "Named")]
pub struct Effect(pub Definition<ChildProgram>, Vec<String>);

impl TryFrom<Named> for Effect {
    type Error = anyhow::Error;
    fn try_from(bank: Named) -> Result<Self> {
        ensure!(
            (1..=65_536).contains(&bank.programs.len()),
            "expected 1 to 65536 effect programs"
        );
        for name in bank.programs.keys() {
            validate_name(name)?;
        }
        let (names, schedules) = bank.programs.into_iter().unzip();
        let definition = Authored {
            programs: programs::Programs(schedules),
            templates: bank.templates,
            artwork: bank.artwork,
        };
        Ok(Self(definition.try_into()?, names))
    }
}

impl Serialize for Effect {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let bank = self.0.authored().map_err(serde::ser::Error::custom)?;
        Named {
            programs: self.1.iter().cloned().zip(bank.programs.0).collect(),
            templates: bank.templates,
            artwork: bank.artwork,
        }
        .serialize(serializer)
    }
}

impl Effect {
    pub(crate) fn program_names(&self) -> &[String] {
        &self.1
    }

    pub fn capture(
        snapshot: &mut Snapshot,
        key: &EffectKey,
        cancelled: &impl Fn() -> bool,
    ) -> Result<SourceBank> {
        let bank = snapshot.resource(key)?;
        let definition = bank
            .0
            .clone()
            .try_map(|child| bank.member(key, &child.0), Ok)?;
        capture_definition(
            definition,
            snapshot,
            &key.entry_path(),
            &Diagnostics::new(true),
            cancelled,
        )
    }

    fn member(&self, key: &EffectKey, name: &str) -> Result<u16> {
        self.1
            .binary_search_by(|n| n.as_str().cmp(name))
            .map(|index| index as u16)
            .map_err(|_| anyhow::anyhow!("unknown effect program {key}#{name}"))
    }
}

impl Resource for Effect {
    const FAMILY: &'static str = "battle_effect";
    const ROOT: &'static str = "battle/effects";
    const ENTRY: &'static str = "effect.jsonc";
    fn validate(&self) -> Result<()> {
        ensure!(
            self.0.programs.iter().flatten().all(|event| !matches!(
                event.operation,
                crate::battle_effect::EffectOperation::Sound { .. }
                    | crate::battle_effect::EffectOperation::Unsupported { .. }
            )),
            "named effects use action Sound events; native sound selectors and unsupported operations are not authored effects"
        );
        Ok(())
    }

    fn validate_links(&self, bank: &EffectKey, library: &crate::library::Library) -> Result<()> {
        for program in self.program_names() {
            let name = format!("{bank}#{program}");
            if library.media(&name).is_some() {
                let source = library
                    .provenance(&name, "$")
                    .context("missing media owner")?;
                anyhow::bail!(
                    "{name} names both an effect program and media from {source}. Give the media its own bank, for example {bank}/sprites#{program}"
                );
            }
        }
        Ok(())
    }
}

fn validate_name(name: &str) -> Result<()> {
    requirements!("invalid effect program name {name:?}" =>
        (1..=128).contains(&name.len()),
        name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    );
    Ok(())
}

#[derive(Debug, Clone, Eq, PartialEq, symphonia_script::AssetSchema)]
#[asset_schema(as = "EffectKey")]
pub struct EffectRef {
    pub bank: EffectKey,
    pub(crate) program: String,
}

impl EffectRef {
    pub fn new(reference: &str) -> Result<Self> {
        let (bank, name) = reference
            .split_once('#')
            .context("expected effect bank#program")?;
        validate_name(name)?;
        Ok(Self {
            bank: EffectKey::new(bank)?,
            program: name.to_owned(),
        })
    }

    pub fn member(&self, catalogue: &Catalogue<Effect>) -> Result<u16> {
        catalogue.get(&self.bank)?.member(&self.bank, &self.program)
    }
}

impl Serialize for EffectRef {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(&format_args!("{}#{}", self.bank, self.program))
    }
}

impl<'de> Deserialize<'de> for EffectRef {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::new(&String::deserialize(deserializer)?).map_err(serde::de::Error::custom)
    }
}
