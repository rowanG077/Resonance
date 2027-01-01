//! Named stored choreography. Scene models and native texture bank 6 are owned
//! by the effect bank, which supplies them directly to effect preparation.
use super::*;
use crate::{
    battle_effect::{SourceBank, document as effects},
    battle_model::document as models,
    library::Documents,
    media::Reader,
};

pub const TECHNIQUES: &str = "bindings/scenes.jsonc";
pub const SKILLS: &str = "bindings/skills.jsonc";

pub type Definition = Scene<models::WeaponDefinition>;

pub type Key = crate::resources::Key<Definition>;

impl Definition {
    pub(crate) fn validate_spell_release(&self) -> Result<()> {
        (self.spell_recipe.is_some() || !self.recovery.is_empty())
            .require("spell release requires a spell_recipe or recovery")?;
        self.effects
            .as_ref()
            .context("missing spell effects bank")?;
        self.camera.context("missing spell camera bounds")?;
        self.stage_color.context("missing spell stage color")?;
        Ok(())
    }
}

impl<W> Scene<W> {
    /// Validate only selected phases. Other scene slots can contain unsupported native actions.
    pub fn unison_phase(&self, phase: u8) -> Result<&UnisonTrack> {
        let track = self
            .actions
            .get(&phase)
            .context("missing Unison scene phase")?
            .prepared()?;
        track
            .shockwaves
            .iter()
            .all(|pulse| pulse.at <= track.duration)
            .require_with(|| {
                format!("Unison actions[{phase}].shockwaves contains a late release")
            })?;
        // A stored combination can have a trailing pose after its gameplay
        // deadline, as in Lightning Tiger Blade. The scene owns recovery.
        (track.duration > 0)
            .require_with(|| format!("Unison actions[{phase}] requires a positive duration"))?;
        crate::action::validate_events(
            &format!("actions[{phase}].events"),
            &track.events,
            crate::battle_normal::Event::validate_unison,
        )?;
        Ok(track)
    }
}

impl crate::resources::Resource for Definition {
    // Techniques and skills are the same actual stored choreography Rust type.
    resource_paths!("battle-scene", "battle", "scene.jsonc");
    fn validate(&self) -> Result<()> {
        Scene::validate(self)
    }
}

/// Pinned oracle inputs have no library snapshot. Use the same scene key and
/// preparation as a selected library resource.
pub fn read(
    key: &Key,
    diagnostics: &Diagnostics,
    mut read: impl Reader,
) -> Result<(Scene, Option<SourceBank>)> {
    let path = key.entry_path();
    let definition = Arc::unwrap_or_clone(read.selected_json(&path, JSON_LIMIT)?);
    prepare(definition, &path, diagnostics, read)
}

fn prepare(
    definition: Definition,
    path: &str,
    diagnostics: &Diagnostics,
    mut read: impl Reader,
) -> Result<(Scene, Option<SourceBank>)> {
    let bank = definition
        .effects
        .as_ref()
        .map(|path| effects::read(path, diagnostics, &mut read))
        .transpose()?;
    let scene = definition.try_map(|weapon| models::read_weapon(weapon, diagnostics, &mut read))?;
    scene.validate().with_context(|| path.to_owned())?;
    if let Some(cutin) = &scene.cutin {
        cutin.sampler.validate()?;
        (!cutin.images.is_empty()).require_with(|| format!("empty scene cut-in in {path}"))?;
        for image in &cutin.images {
            diagnostics.attempt(
                path,
                crate::ui_art::prepare_image(image, |path| read.read(path)),
            )?;
        }
    }
    Ok((scene, bank))
}

pub fn capture(snapshot: &mut Snapshot, key: &Key) -> Result<(Scene, Option<SourceBank>)> {
    let definition = snapshot.capture_resource(key)?;
    let path = key.entry_path();
    let policy = snapshot.diagnostics.clone();
    let result = prepare(definition, &path, &policy, &mut *snapshot);
    snapshot.check()?;
    let (scene, bank) = result?;
    let models = bank
        .iter()
        .flat_map(|bank| &bank.art)
        .flat_map(|art| art.models.values())
        .chain(scene.weapon.iter().flat_map(|weapon| weapon.parts.values()));
    snapshot.textures(&path, models, &policy)?;
    Ok((scene, bank))
}
