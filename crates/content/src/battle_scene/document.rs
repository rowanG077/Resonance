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
    prepared::Files,
};

pub const TECHNIQUES: &str = "bindings/scenes.jsonc";
pub const SKILLS: &str = "bindings/skills.jsonc";

#[derive(Debug, Clone, Copy)]
pub enum Kind {
    Technique,
    Skill,
}

impl Kind {
    pub fn mapping(self) -> &'static str {
        match self {
            Self::Technique => TECHNIQUES,
            Self::Skill => SKILLS,
        }
    }
}

pub type Definition = Scene<models::WeaponDefinition>;

pub type Key = crate::resources::Key<Definition>;

impl Definition {
    pub(crate) fn validate_spell_release(&self) -> Result<()> {
        ensure!(
            self.spell_recipe.is_some() || self.recovery.is_some(),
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
        crate::action::validate_track(
            &format!("actions[{phase}].events"),
            track.duration,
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
        if let Some(path) = &self.effects {
            crate::library::validate_path(path)?;
        }
        if let Some(camera) = self.camera {
            camera.validate()?;
        }
        if let Some(performance) = &self.unison {
            ensure!(
                self.duration > 0
                    && performance.roles.iter().all(|roles| !roles.is_empty()
                        && roles
                            .iter()
                            .map(|role| role.participant)
                            .collect::<std::collections::BTreeSet<_>>()
                            .len()
                            == roles.len()),
                "Unison choreography needs two nonempty roles with distinct local participants"
            );
            for (group, roles) in performance.roles.iter().enumerate() {
                ensure!(
                    roles
                        .iter()
                        .all(|role| usize::from(role.participant) == group),
                    "Unison choreography supports the matching ingredient role only"
                );
            }
            for role in performance.roles.iter().flatten() {
                if let Some(p) = role.placement {
                    ensure!(
                        p.direction
                            .iter()
                            .chain([&p.distance])
                            .all(|v| v.is_finite()),
                        "invalid Unison placement"
                    );
                }
            }
            ensure!(
                performance
                    .voices
                    .iter()
                    .all(|voice| voice.speaker < 2 && voice.participants == [0, 1]),
                "invalid Unison voice participants"
            );
        }
        Ok(())
    }
    fn validate_links(&self, owner: &Key, library: &crate::library::Library) -> Result<()> {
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
        if let Some(performance) = &self.unison {
            for role in performance.roles.iter().flatten() {
                ensure!(
                    matches!(
                        library
                            .catalogue::<crate::action::Definition>()?
                            .get(&role.action)?
                            .execution,
                        crate::action::Execution::Martial(_)
                    ),
                    "scene {owner} requires an ordinary martial action for a Unison role"
                );
            }
        }
        Ok(())
    }
}

pub fn read(
    path: &str,
    diagnostics: &Diagnostics,
    mut read: impl Reader,
) -> Result<(Scene, Option<SourceBank>)> {
    let definition = json(path, &mut read)?;
    prepare_bank(definition, path, diagnostics, read)
}

fn prepare_bank(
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
    Ok((prepare(definition, path, diagnostics, read)?, bank))
}

fn prepare(
    definition: Definition,
    path: &str,
    diagnostics: &Diagnostics,
    mut read: impl Reader,
) -> Result<Scene> {
    let scene = definition.try_map(|weapon| models::read_weapon(weapon, diagnostics, &mut read))?;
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
    Ok(scene)
}

pub fn capture(
    snapshot: &mut Snapshot,
    kind: Kind,
    id: u16,
    diagnostics: &Diagnostics,
    cancelled: &impl Fn() -> bool,
) -> Result<(Scene, SourceBank)> {
    ensure!(!cancelled(), "battle scene preparation cancelled");
    let key = snapshot
        .document::<crate::resources::NativeBindings<Definition>>(kind.mapping())?
        .target(id.into())?
        .clone();
    let (scene, bank) = capture_key(snapshot, &key, diagnostics, cancelled)?;
    Ok((
        scene,
        bank.with_context(|| format!("native scene {key} has no effects bank"))?,
    ))
}

pub fn capture_key(
    snapshot: &mut Snapshot,
    key: &Key,
    diagnostics: &Diagnostics,
    cancelled: &impl Fn() -> bool,
) -> Result<(Scene, Option<SourceBank>)> {
    let definition = snapshot.capture_resource(key)?;
    let path = key.entry_path();
    let result = prepare_bank(definition, &path, diagnostics, snapshot.reader(cancelled));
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

/// Runtime consumers read scene rules and cut-ins from the captured view. Effect
/// preparation owns the bank and its artwork; do not decode it again here.
pub fn load(files: &Files, kind: Kind, id: u16) -> Result<Scene> {
    let key = files
        .document::<crate::resources::NativeBindings<Definition>>(kind.mapping())?
        .target(id.into())?;
    load_key(files, key)
}

pub fn load_key(files: &Files, key: &Key) -> Result<Scene> {
    let path = key.entry_path();
    prepare(
        files.resource(key)?.clone(),
        &path,
        files.diagnostics(),
        files,
    )
}

fn json<T: serde::de::DeserializeOwned>(path: &str, read: &mut impl Reader) -> Result<T> {
    crate::library::validate_path(path)?;
    let bytes = read.read(path)?;
    ensure!(
        bytes.len() <= JSON_LIMIT,
        "battle scene document exceeds size limit: {path}"
    );
    crate::library::decode(&bytes).with_context(|| format!("decode scene document {path}"))
}
