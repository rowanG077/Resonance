//! Catalogue bodies and selected idle clips use the shared model writer.
use crate::prelude::*;
use crate::{
    actor_model,
    animation::{ActorRig, Clips},
    model,
};
use resonance_content::{
    ScenePart,
    animation::Skeleton,
    model_preview::{ModelPreview, PreviewPart},
};

/// Select the original catalogue identity before numbering differences
/// between releases can affect the cooked model key.
#[derive(PartialEq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Subject {
    Monster(symphonia_constants::MonsterId),
    Figurine(symphonia_constants::FigurineId),
}

impl Subject {
    pub fn behavior(self) -> Result<Option<String>> {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Rule {
            select: Vec<Subject>,
            function: String,
        }
        static RULES: crate::source::Cached<Vec<Rule>> = std::sync::OnceLock::new();
        let rules = crate::source::cached(&RULES, || {
            Ok(serde_json::from_str(
                resonance_script_content::PREVIEW_BINDINGS,
            )?)
        })?;
        let mut selected = rules.iter().filter(|rule| rule.select.contains(&self));
        let function = selected.next().map(|rule| rule.function.clone());
        selected
            .next()
            .is_none()
            .require("duplicate model preview behavior")?;
        Ok(function)
    }
}

/// Keep the source slot even when other entries in the directory are empty.
pub(crate) fn motions<'a>(
    count: usize,
    mut reference: impl FnMut(usize) -> Result<Option<&'a str>>,
) -> Result<Vec<(u16, &'a str)>> {
    let mut motions = Vec::new();
    for slot in 0..count {
        if let Some(name) = reference(slot)? {
            motions.push((slot.try_into()?, name));
        }
    }
    Ok(motions)
}

impl model::Writer<'_> {
    pub fn part(
        self,
        descriptor: &str,
        label: &str,
        motions: &[(u16, &str)],
    ) -> Result<(ScenePart, model::Model, Skeleton)> {
        let (mut scene, native, skeleton) = self.cook(descriptor, label)?;
        if motions.is_empty() {
            return Ok((scene, native, skeleton));
        }
        let rig = ActorRig::new(&native.rig, &skeleton, &scene.secondary_motion);
        let mut clips = Clips::new(format!("{}/motions/{label}", self.owner));
        for &(slot, name) in motions {
            scene.clips.push(rig.member(
                &mut clips,
                &slot.to_string(),
                slot,
                extension(name, "toanmb"),
                &self.job.source.require(name)?,
            )?);
        }
        clips.write(self.job.output)?;
        Ok((scene, native, skeleton))
    }

    pub fn preview(
        self,
        bodies: [&str; 2],
        motions: &[(u16, &str)],
    ) -> Result<(ModelPreview, model::Model)> {
        self.preview_with_outline(bodies, motions, |_, _| Ok(true))
    }

    /// An explicit outline always wins. Only synthesize a missing shell when
    /// the caller needs one for this body and its bound motions.
    pub fn preview_with_outline(
        self,
        bodies: [&str; 2],
        motions: &[(u16, &str)],
        synthesize: impl FnOnce(&model::Model, &ScenePart) -> Result<bool>,
    ) -> Result<(ModelPreview, model::Model)> {
        let (mut body, native, _) = self.part(bodies[0], "body", motions)?;
        let mut outline = if !bodies[1].is_empty() {
            Some(self.part(bodies[1], "outline", motions)?.0)
        } else if synthesize(&native, &body)? {
            actor_model::synthesize_outline(self.job.output, self.owner, &body, &native)?
        } else {
            None
        };
        if let Some(outline) = &mut outline {
            actor_model::style_outline(outline, resonance_content::CullFace::Front);
        }
        actor_model::style_body(&mut body, &native)?;
        let hidden_geometry = native.rig.hidden_geometry(None);
        let parts = map_rows(std::iter::once(body).chain(outline), |mut scene| {
            scene.autoplay = !scene.clips.is_empty();
            PreviewPart {
                animation: scene.clips.first().map(|clip| clip.resource_slot),
                scene,
                attached_to: None,
                additive: false,
                uv_offsets: Vec::new(),
            }
        });
        let preview = ModelPreview {
            scale: 1.,
            elevation: 0.,
            parts,
            hidden_geometry,
            behavior: None,
        };
        preview.validate_definition()?;
        Ok((preview, native))
    }
}
