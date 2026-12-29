//! Named stored choreography. Scene models and native texture bank 6 are owned
//! by the effect bank, which supplies them directly to effect preparation.
use super::*;
use crate::{
    battle_effect::{SourceBank, document as effects},
    battle_model::document as models,
    diagnostics::Diagnostics,
    library::Snapshot,
    media::Reader,
    preparation::{ASSET_LIMIT, JSON_LIMIT},
};

pub const TECHNIQUES: &str = "bindings/scenes.jsonc";
pub const SKILLS: &str = "bindings/skills.jsonc";

pub type Definition = Scene<models::WeaponDefinition>;

pub type Key = crate::resources::Key<Definition>;

impl Definition {
    pub(crate) fn validate_spell_release(&self) -> Result<()> {
        ensure!(
            self.spell_recipe.is_some() || !self.recovery.is_empty(),
            "spell release requires a spell_recipe or recovery"
        );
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
        ensure!(
            track
                .shockwaves
                .iter()
                .all(|pulse| pulse.at <= track.duration),
            "Unison actions[{phase}].shockwaves contains a late release"
        );
        // A stored combination can have a trailing pose after its gameplay
        // deadline, as in Lightning Tiger Blade. The scene owns recovery.
        ensure!(
            track.duration > 0,
            "Unison actions[{phase}] requires a positive duration"
        );
        crate::action::validate_events(
            &format!("actions[{phase}].events"),
            &track.events,
            crate::battle_normal::Event::validate_unison,
        )?;
        Ok(track)
    }
}

impl crate::resources::Resource for Definition {
    const FAMILY: &'static str = "battle-scene";
    // Techniques and skills are the same actual stored choreography Rust type.
    const ROOT: &'static str = "battle";
    const ENTRY: &'static str = "scene.jsonc";
    fn validate(&self) -> Result<()> {
        Scene::validate(self)
    }
    fn validate_links(&self, _owner: &Key, library: &crate::library::Library) -> Result<()> {
        if let Some(cutin) = self.spell_recipe.as_ref().and_then(SpellRecipe::cutin) {
            for (_, voice) in &cutin.voices {
                crate::sound::require_role(library, voice, crate::sound::Role::ActionVoice)?;
            }
            if let Some(speaker) = &cutin.enemy_speaker {
                library
                    .catalogue::<crate::battle_enemy::document::Entry>()?
                    .get(speaker)?;
            }
            if let Some(EnemyPortrait::Alternate { except }) = &cutin.enemy_portrait {
                library
                    .catalogue::<crate::battle_enemy::document::Entry>()?
                    .get(except)?;
            }
        }
        Ok(())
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
    let bytes = read.read(&path)?;
    ensure!(
        bytes.len() <= JSON_LIMIT,
        "battle scene document exceeds size limit: {path}"
    );
    let definition =
        crate::library::decode(&bytes).with_context(|| format!("decode scene document {path}"))?;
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
    let scene =
        definition.try_map(|weapon| models::read_weapon(weapon, diagnostics, &mut read))?;
    scene.validate().with_context(|| path.to_owned())?;
    if let Some(cutin) = &scene.cutin {
        cutin.sampler.validate()?;
        ensure!(!cutin.images.is_empty(), "empty scene cut-in in {path}");
        for image in &cutin.images {
            diagnostics.attempt(
                path,
                crate::ui_art::prepare_image(image, |path| read.read(path)),
            )?;
        }
    }
    Ok((scene, bank))
}

pub fn capture(
    snapshot: &mut Snapshot,
    key: &Key,
    diagnostics: &Diagnostics,
    cancelled: &impl Fn() -> bool,
) -> Result<(Scene, Option<SourceBank>)> {
    ensure!(!cancelled(), "battle scene preparation cancelled");
    let definition = snapshot.capture_resource(key)?;
    let path = key.entry_path();
    let result = prepare(definition, &path, diagnostics, snapshot.reader(cancelled));
    ensure!(!cancelled(), "battle scene preparation cancelled");
    let (scene, bank) = result?;
    for texture in bank
        .iter()
        .flat_map(|bank| &bank.art)
        .flat_map(|art| art.models.values())
        .flat_map(|model| &model.layers)
        .chain(
            scene
                .weapon
                .iter()
                .flat_map(|weapon| weapon.parts.values())
                .flat_map(|model| &model.layers),
        )
        .flat_map(|layer| &layer.scene.textures)
    {
        ensure!(!cancelled(), "battle scene preparation cancelled");
        diagnostics.attempt(&path, snapshot.read(texture, ASSET_LIMIT))?;
    }
    ensure!(!cancelled(), "battle scene preparation cancelled");
    Ok((scene, bank))
}
