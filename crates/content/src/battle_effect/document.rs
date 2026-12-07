//! Named battle effect banks. Programs and particle declarations are editable
//! semantic data; artwork is reached through explicit model and image references.
use super::{Art, EffectTexture, SourceBank};
use crate::{diagnostics::Diagnostics, library::Snapshot, media::Reader, preparation::JSON_LIMIT};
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

/// One indexed bank from import to playback. The media type changes when
/// capturing texture layers and models, while the schedules move intact.
#[derive(Debug, Clone, Deserialize, symphonia_script::AssetSchema, symphonia_script::TryMap)]
#[serde(try_from = "Authored<programs::Programs, Child, Media>")]
pub struct Definition<Child = u16, Media = Artwork> {
    /// Runtime ownership for diagnostics and oracle binding, never authored.
    pub document: Option<String>,
    pub programs: Vec<Vec<super::ScheduledEvent>>,
    pub template_names: Vec<String>,
    /// Unsupported declarations stay cold until selected by a program.
    pub actors: Vec<super::declaration::Declaration<Child>>,
    pub art: Option<Media>,
}

#[derive(Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(
    deny_unknown_fields,
    bound(
        deserialize = "P: Deserialize<'de> + Default, Child: Deserialize<'de>, Media: Deserialize<'de>"
    )
)]
struct Authored<P = programs::Programs, Child = u16, Media = Artwork> {
    #[serde(default)]
    programs: P,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    templates: BTreeMap<String, super::declaration::Declaration<Child>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    artwork: Option<Media>,
}
impl<Child: Clone> Definition<Child> {
    fn authored(&self) -> Result<Authored<programs::Programs, Child>> {
        templates::validate(&self.template_names, self.actors.len())?;
        Ok(Authored {
            programs: programs::Programs::from_runtime(&self.programs, &self.template_names)?,
            templates: self
                .template_names
                .iter()
                .cloned()
                .zip(self.actors.iter().cloned())
                .collect(),
            artwork: self.art.clone(),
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
/// Compare the selected, resolved bank in evidence without running the
/// editable program writer or losing prepared model and palette bindings.
impl Serialize for SourceBank {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut bank = serializer.serialize_struct("SourceBank", 4)?;
        bank.serialize_field("programs", &self.programs)?;
        bank.serialize_field("template_names", &self.template_names)?;
        bank.serialize_field("actors", &self.actors)?;
        bank.serialize_field("art", &self.art)?;
        bank.end()
    }
}
impl<Child, Media> TryFrom<Authored<programs::Programs, Child, Media>>
    for Definition<Child, Media>
{
    type Error = anyhow::Error;
    fn try_from(authored: Authored<programs::Programs, Child, Media>) -> Result<Self> {
        let (template_names, templates): (Vec<_>, Vec<_>) = authored.templates.into_iter().unzip();
        templates::validate(&template_names, templates.len())?;
        Ok(Self {
            programs: authored.programs.prepare(&template_names)?,
            template_names,
            actors: templates,
            document: None,
            art: authored.artwork,
        })
    }
}

#[symphonia_script::asset(sparse, strict)]
#[serde(bound(deserialize = "Model: Deserialize<'de>"))]
pub struct Artwork<Model = crate::battle_model::document::Model> {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[serde(with = "super::labels::atlas::bindings")]
    pub textures: BTreeMap<u8, Vec<EffectTexture>>,
    pub models: BTreeMap<u8, Model>,
}

/// Assemble a source bank from the captured documents.
pub fn read(path: &str, diagnostics: &Diagnostics, mut read: impl Reader) -> Result<SourceBank> {
    let definition = json(path, &mut read)?;
    prepare(definition, path, diagnostics, read)
}

fn prepare(
    definition: Definition,
    path: &str,
    diagnostics: &Diagnostics,
    mut read: impl Reader,
) -> Result<SourceBank> {
    let mut bank = definition.try_map(Ok, |mut artwork| -> Result<_> {
        let mut models = BTreeMap::new();
        for (slot, model) in artwork.models {
            let candidate = model.prepare(&mut read);
            if let Some(model) = diagnostics.attempt(&format!("{path} model {slot}"), candidate)? {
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
    })?;
    bank.document = Some(path.to_owned());
    Ok(bank)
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
    let models = bank.art.iter().flat_map(|art| art.models.values());
    crate::battle_model::document::ModelLoader::new(snapshot, diagnostics, cancelled).textures(
        path,
        models,
        "battle effect",
    )?;
    Ok(bank)
}

fn json(path: &str, read: &mut impl Reader) -> Result<Definition> {
    crate::library::validate_path(path)?;
    let bytes = read.read(path)?;
    requirements!("battle document exceeds size limit: {path}" => bytes.len() <= JSON_LIMIT);
    crate::library::decode_selected(read, path, &bytes)
        .map(std::sync::Arc::unwrap_or_clone)
        .with_context(|| format!("decode battle document {path}"))
}
