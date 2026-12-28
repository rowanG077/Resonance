//! Named battle effect banks. Programs and particle declarations are editable
//! semantic data; artwork is reached through explicit model and image references.
use super::{Art, EffectTexture, SourceBank};
use crate::{
    diagnostics::Diagnostics,
    library::Snapshot,
    media::Reader,
    preparation::{ASSET_LIMIT, JSON_LIMIT},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const COMMON: &str = "battle/effects/common/effects.jsonc";
pub const TECHNIQUES: &str = "battle/effects/techniques/effects.jsonc";

mod action;
mod programs;
pub use action::{Effect, EffectRef};
mod templates;
#[cfg(test)]
mod tests;
pub use templates::STUN_BIRD;

#[derive(Debug, Clone, Deserialize, symphonia_script::AssetSchema, symphonia_script::TryMap)]
#[serde(try_from = "Authored<programs::Programs, Child>")]
pub struct Definition<Child = u16> {
    pub programs: Vec<Vec<super::ScheduledEvent>>,
    pub template_names: Vec<String>,
    pub templates: Vec<super::declaration::Declaration<Child>>,
    pub artwork: Option<Artwork>,
}

#[derive(Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(
    deny_unknown_fields,
    bound(deserialize = "P: Deserialize<'de> + Default, Child: Deserialize<'de>")
)]
struct Authored<P = programs::Programs, Child = u16> {
    #[serde(default)]
    programs: P,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    templates: BTreeMap<String, super::declaration::Declaration<Child>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    artwork: Option<Artwork>,
}
impl<Child: Clone> Definition<Child> {
    fn authored(&self) -> Result<Authored<programs::Programs, Child>> {
        templates::validate(&self.template_names, self.templates.len())?;
        Ok(Authored {
            programs: programs::Programs::from_runtime(&self.programs, &self.template_names)?,
            templates: self
                .template_names
                .iter()
                .cloned()
                .zip(self.templates.iter().cloned())
                .collect(),
            artwork: self.artwork.clone(),
        })
    }
}
impl Serialize for Definition {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.authored()
            .map_err(serde::ser::Error::custom)?
            .serialize(serializer)
    }
}
impl<Child> TryFrom<Authored<programs::Programs, Child>> for Definition<Child> {
    type Error = anyhow::Error;
    fn try_from(authored: Authored<programs::Programs, Child>) -> Result<Self> {
        let (template_names, templates): (Vec<_>, Vec<_>) = authored.templates.into_iter().unzip();
        templates::validate(&template_names, templates.len())?;
        Ok(Self {
            programs: authored.programs.prepare(&template_names)?,
            template_names,
            templates,
            artwork: authored.artwork,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Artwork {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[serde(with = "super::labels::atlas::bindings")]
    pub textures: BTreeMap<u8, Vec<EffectTexture>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub models: BTreeMap<u8, crate::battle_model::document::Model>,
}

impl Artwork {
    pub fn from_models(
        textures: BTreeMap<u8, Vec<EffectTexture>>,
        models: BTreeMap<u8, crate::battle_model::document::Model>,
    ) -> Result<Self> {
        Ok(Self { textures, models })
    }
}

/// Assemble a source bank from the captured documents.
pub fn read(path: &str, diagnostics: &Diagnostics, mut read: impl Reader) -> Result<SourceBank> {
    let definition: Definition = json(path, &mut read)?;
    prepare(definition, path, diagnostics, read)
}

fn prepare(
    definition: Definition,
    path: &str,
    diagnostics: &Diagnostics,
    mut read: impl Reader,
) -> Result<SourceBank> {
    let art = definition
        .artwork
        .map(|mut artwork| -> Result<_> {
            let mut models = BTreeMap::new();
            for (slot, model) in artwork.models {
                let candidate = model.prepare(&mut read);
                if let Some(model) =
                    diagnostics.attempt(&format!("{path} model {slot}"), candidate)?
                {
                    models.insert(slot, model);
                }
            }
            for texture in artwork.textures.values_mut().flatten() {
                for image in &mut texture.images {
                    diagnostics.attempt(path, image.prepare(&mut read))?;
                }
            }
            Ok(Art {
                textures: artwork.textures,
                models,
            })
        })
        .transpose()?;
    Ok(SourceBank {
        document: Some(path.to_owned()),
        programs: definition.programs,
        template_names: definition.template_names,
        actors: definition.templates,
        art,
    })
}

pub fn capture(
    snapshot: &mut Snapshot,
    path: &str,
    diagnostics: &Diagnostics,
    cancelled: &impl Fn() -> bool,
) -> Result<SourceBank> {
    let definition = json(path, &mut snapshot.reader(cancelled))?;
    capture_definition(definition, snapshot, path, diagnostics, cancelled)
}

fn capture_definition(
    definition: Definition,
    snapshot: &mut Snapshot,
    path: &str,
    diagnostics: &Diagnostics,
    cancelled: &impl Fn() -> bool,
) -> Result<SourceBank> {
    let result = prepare(definition, path, diagnostics, snapshot.reader(cancelled));
    ensure!(!cancelled(), "battle effect preparation cancelled");
    let bank = result?;
    if let Some(art) = &bank.art {
        for texture in art
            .models
            .values()
            .flat_map(|model| &model.layers)
            .flat_map(|layer| &layer.scene.textures)
        {
            ensure!(!cancelled(), "battle effect preparation cancelled");
            diagnostics.attempt(path, snapshot.read(texture, ASSET_LIMIT))?;
        }
    }
    ensure!(!cancelled(), "battle effect preparation cancelled");
    Ok(bank)
}

fn json<T: serde::de::DeserializeOwned>(path: &str, read: &mut impl Reader) -> Result<T> {
    crate::library::validate_path(path)?;
    let bytes = read.read(path)?;
    ensure!(
        bytes.len() <= JSON_LIMIT,
        "battle document exceeds size limit: {path}"
    );
    crate::library::decode(&bytes).with_context(|| format!("decode battle document {path}"))
}
