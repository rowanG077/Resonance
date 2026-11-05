//! Immutable playable battle inputs. Scene snapshots share their startup bytes;
//! no dependency adoption or encounter state is stored here.
use super::*;
use symphonia_constants::EquipmentClass;
#[path = "common_audio.rs"]
mod audio;
use crate::battle::model;
use anyhow::{Context, Result, ensure};
use resonance_content::{
    ScenePart,
    animation::Motion,
    battle_audio::Selection,
    battle_effect::{EffectImage, SourceBank, TINTS_PATH, Tints, document as effects},
    battle_model::{self, document as models},
    battle_scene::document as scenes,
    diagnostics::Diagnostics,
    library::Snapshot,
    media::StorageKey,
    preparation::{ASSET_LIMIT, JSON_LIMIT},
    sound::Role,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::RwLock,
};

pub struct Body {
    pub character: resonance_content::characters::Key,
    pub costume: resonance_content::costumes::Key,
    pub files: Arc<Files>,
    inputs: Vec<String>,
    pub(super) victory_motions: Arc<crate::battle::victory::PreparedMotions>,
    pub source: battle_model::Party,
    pub selection: resonance_content::battle_victory::document::Selection,
    pub motions: BTreeMap<u16, Arc<Motion>>,
}

/// One equipped item's captured inputs; retired when no party member selects it.
pub struct Equipment {
    pub item: resonance_content::items::Key,
    pub files: Arc<Files>,
    pub attachment: battle_model::Attachment,
    inputs: Vec<String>,
}

impl Equipment {
    fn capture(
        common: &Files,
        item: &resonance_content::items::Key,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Arc<Self>> {
        let mut snapshot = common
            .library()
            .context("common equipment library missing")?
            .snapshot_with(common)?;
        let attachment =
            Self::capture_attachment(&mut snapshot, item, common.diagnostics(), cancelled)?;
        let files = Arc::new(Files::from_snapshot(
            snapshot,
            cancelled,
            common.diagnostics().clone(),
        )?);
        let inputs = files
            .keys()
            .filter(|path| !common.contains_key(path))
            .cloned()
            .collect();
        Ok(Arc::new(Self {
            item: item.clone(),
            files,
            attachment,
            inputs,
        }))
    }

    pub(super) fn capture_attachment(
        snapshot: &mut Snapshot,
        item: &resonance_content::items::Key,
        diagnostics: &Diagnostics,
        cancelled: &impl Fn() -> bool,
    ) -> Result<battle_model::Attachment> {
        let entry = snapshot.capture_resource(item)?;
        let Some(key) = entry.model else {
            return Ok(battle_model::Attachment::Nonvisual);
        };
        let model = models::capture_equipment(snapshot, &key, diagnostics, cancelled)?;
        Ok(
            if entry.category.equipment_kind() == Some(EquipmentClass::Arm) {
                battle_model::Attachment::Shield(model)
            } else {
                battle_model::Attachment::Weapon(model)
            },
        )
    }

    pub fn parts(&self) -> impl Iterator<Item = &ScenePart> {
        let weapon = match &self.attachment {
            battle_model::Attachment::Weapon(weapon) | battle_model::Attachment::Shield(weapon) => {
                Some(weapon)
            }
            battle_model::Attachment::Nonvisual => None,
        };
        weapon
            .into_iter()
            .flat_map(|weapon| weapon.parts.values())
            .flat_map(|part| &part.layers)
            .map(|layer| &layer.scene)
    }

    pub(super) fn adopt(
        &self,
        snapshot: &mut Snapshot,
        cancelled: &impl Fn() -> bool,
    ) -> Result<()> {
        adopt_inputs(snapshot, &self.files, &self.inputs, "equipment", cancelled)
    }
}

fn adopt_inputs(
    snapshot: &mut Snapshot,
    files: &Arc<Files>,
    inputs: &[String],
    scope: &str,
    cancelled: &impl Fn() -> bool,
) -> Result<()> {
    snapshot.reuse(files.clone())?;
    for path in inputs {
        ensure!(!cancelled(), "{scope} adoption cancelled");
        snapshot.read(path, ASSET_LIMIT)?;
    }
    Ok(())
}

/// Keep startup material preparation scoped to the model's live renderer.
#[derive(Clone, Copy)]
pub enum ModelKind {
    Body,
    Wings,
    Weapon,
    Particle,
}

pub struct Common {
    pub files: Arc<Files>,
    pub ui: resonance_content::battle_ui::Art,
    pub bodies: BTreeMap<
        (
            resonance_content::characters::Key,
            resonance_content::costumes::Key,
        ),
        Arc<Body>,
    >,
    alternates: RwLock<
        BTreeMap<
            (
                resonance_content::characters::Key,
                resonance_content::costumes::Key,
            ),
            Arc<Body>,
        >,
    >,
    equipment: RwLock<BTreeMap<resonance_content::items::Key, Arc<Equipment>>>,
    pub banks: BTreeMap<String, Arc<SourceBank>>,
    // One captured public path per layer-qualified sheet, for this language.
    sprite_paths: BTreeMap<StorageKey, String>,
    pub scenes: BTreeMap<scenes::Key, super::EncounterScene<Option<Arc<SourceBank>>>>,
    pub rules: resonance_content::battle_rules::Captured,
    pub audio: Arc<resonance_content::battle_audio::document::Catalogue>,
    pub actions: super::resources::SelectedActions,
    extra_sounds: Selection,
    pub(super) effect_models: Arc<model::EffectCache>,
    pub(super) effect_programs: Arc<crate::battle::effect_program::cache::Cache>,
}

impl Common {
    pub fn common_music(&self) -> impl Iterator<Item = resonance_content::music::Key> + '_ {
        crate::battle::entry::COMMON_MUSIC
            .into_iter()
            .chain(std::iter::once(crate::battle::lifecycle::VICTORY_MUSIC))
            .filter_map(|id| self.audio.bindings.music.find(u32::from(id)).cloned())
    }
    pub fn body(
        &self,
        owner: &resonance_content::characters::Key,
        costume: &resonance_content::costumes::Key,
    ) -> Option<Arc<Body>> {
        let appearance = costume.battle_costume(self.files.library()?).ok()?;
        let key = (owner.clone(), appearance.clone());
        self.bodies
            .get(&key)
            .cloned()
            .or_else(|| self.alternates.read().unwrap().get(&key).cloned())
    }
    pub fn prepare_costume(
        &self,
        character: &resonance_content::characters::Key,
        costume: &resonance_content::costumes::Key,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Arc<Body>> {
        let mut snapshot = self
            .files
            .library()
            .context("common battle library missing")?
            .snapshot_with(&self.files)?;
        let captured = BodyInputs::capture(
            &mut snapshot,
            character,
            costume,
            self.files.diagnostics(),
            cancelled,
        )?;
        let victory = resonance_content::battle_victory::document::capture(
            &mut snapshot,
            [(character.clone(), costume.clone(), &captured.selection)],
            self.files.diagnostics(),
            cancelled,
        )?;
        let files = Arc::new(Files::from_snapshot(
            snapshot,
            cancelled,
            self.files.diagnostics().clone(),
        )?);
        captured.prepare(files, &victory, Some(&self.files), cancelled)
    }

    pub fn install_costume(&self, body: Arc<Body>) {
        self.alternates
            .write()
            .unwrap()
            .insert((body.character.clone(), body.costume.clone()), body);
    }
    pub fn retire_costume(&self, character: &resonance_content::characters::Key) {
        self.alternates
            .write()
            .unwrap()
            .retain(|(owner, _), _| owner != character);
    }

    pub fn equipment(&self, item: &resonance_content::items::Key) -> Option<Arc<Equipment>> {
        self.equipment.read().unwrap().get(item).cloned()
    }

    pub fn prepare_equipment(
        &self,
        item: &resonance_content::items::Key,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Arc<Equipment>> {
        Equipment::capture(&self.files, item, cancelled)
    }

    pub fn install_equipment(&self, equipment: Arc<Equipment>) {
        self.equipment
            .write()
            .unwrap()
            .insert(equipment.item.clone(), equipment);
    }

    pub fn retire_equipment(&self, item: &resonance_content::items::Key) {
        self.equipment.write().unwrap().remove(item);
    }

    pub(super) fn adopt_body(
        &self,
        snapshot: &mut Snapshot,
        body: &Body,
        cancelled: &impl Fn() -> bool,
    ) -> Result<()> {
        adopt_inputs(snapshot, &body.files, &body.inputs, "costume", cancelled)
    }

    /// The same source geometry can have an additive layer recipe (notably
    /// Colette's wings). Preserve that recipe for renderer preparation too.
    pub fn render_layers(&self) -> Vec<(&ScenePart, bool, ModelKind)> {
        self.bodies
            .values()
            .flat_map(|body| {
                body.source
                    .parts
                    .iter()
                    .map(|part| (part, false, ModelKind::Body))
                    .chain(
                        body.source
                            .wings
                            .iter()
                            .map(|part| (part, true, ModelKind::Wings)),
                    )
            })
            .chain(self.model_parts().flat_map(|(model, kind)| {
                model
                    .layers
                    .iter()
                    .map(move |layer| (&layer.scene, layer.additive, kind))
            }))
            .collect()
    }

    fn model_parts(&self) -> impl Iterator<Item = (&battle_model::ModelPart, ModelKind)> {
        let weapons = self
            .scenes
            .values()
            .filter_map(|scene| scene.choreography.weapon.as_ref());
        self.effect_banks()
            .flat_map(|bank| bank.art.iter().flat_map(|art| art.models.values()))
            .map(|part| (part, ModelKind::Particle))
            .chain(
                weapons
                    .flat_map(|weapon| weapon.parts.values())
                    .map(|part| (part, ModelKind::Weapon)),
            )
    }

    pub fn render_images(&self) -> impl Iterator<Item = &str> {
        self.sprite_paths
            .values()
            .map(String::as_str)
            .chain(std::iter::once(
                resonance_content::model_preview::document::TOON_RAMP,
            ))
    }

    /// An encounter may use only one page of a sheet that startup already loaded.
    pub fn sprite_path<'a>(&'a self, page: &'a EffectImage) -> &'a str {
        page.source
            .as_ref()
            .and_then(|key| self.sprite_paths.get(key))
            .unwrap_or(&page.path)
    }

    pub fn effect_banks(&self) -> impl Iterator<Item = &Arc<SourceBank>> {
        self.banks.values()
    }

    /// The checkpoint prepares all common declarations without a disposable encounter.
    /// Unsupported unused art remains subject to normal selected-encounter diagnostics.
    pub fn render_effects(&self) -> Vec<super::RenderEffect> {
        let diagnostics = Diagnostics::default();
        let tints = self.files.document_arc::<Tints>(TINTS_PATH).ok();
        self.banks
            .iter()
            .map(|(path, bank)| (bank, path == effects::COMMON || path == effects::TECHNIQUES))
            .enumerate()
            .filter_map(|(index, (bank, tinted))| {
                let programs = (0..bank.programs.len())
                    .map(u16::try_from)
                    .collect::<std::result::Result<Vec<_>, _>>()
                    .ok()?;
                let mut render = super::render::effects(
                    resonance_battle::ResourceId(u32::try_from(index + 1).ok()?),
                    bank,
                    &programs,
                    tints.as_deref().filter(|_| tinted),
                    &diagnostics,
                )
                .ok()?;
                if bank.document.as_deref() == Some(effects::COMMON)
                    && let Ok((member, _)) = bank.named_particle(effects::STUN_BIRD)
                {
                    render.members.insert(u16::from(member));
                }
                Some(render)
            })
            .collect()
    }

    #[cfg(feature = "test-support")]
    pub fn factory_reuse(&self) -> (u64, u64, u64) {
        (
            self.effect_models.hits(),
            self.effect_programs.hits(),
            self.effect_programs.validations(),
        )
    }

    pub fn capture(
        snapshot: &mut Snapshot,
        diagnostics: &Diagnostics,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Self> {
        let ui = resonance_content::battle_ui::document::capture(snapshot, diagnostics, cancelled)?;
        let mut rules = resonance_content::battle_rules::capture(snapshot, cancelled)?;
        let audio = Arc::new(
            resonance_content::battle_audio::document::Catalogue::capture(snapshot, cancelled)?,
        );
        let mut banks = BTreeMap::new();
        for path in [effects::COMMON, effects::TECHNIQUES] {
            if let Some(bank) = diagnostics.preload(path, cancelled, || {
                effects::capture(snapshot, path, diagnostics, cancelled)
            })? {
                banks.insert(path.to_owned(), Arc::new(bank));
            }
        }
        let (actions, mut extra_sounds) = capture_actions(
            snapshot,
            &mut rules,
            &mut banks,
            &audio,
            diagnostics,
            cancelled,
        )?;
        let owners: Vec<_> = snapshot
            .catalogue::<resonance_content::characters::Entry>()?
            .iter()
            .filter_map(|(key, entry)| {
                entry
                    .initial
                    .as_ref()
                    .filter(|_| entry.battle.is_some())
                    .map(|initial| (key.clone(), initial.costume.clone()))
            })
            .collect();
        let mut inputs = Vec::new();
        for (character, costume) in &owners {
            if let Some(body) = diagnostics.preload(
                &format!("common battle body {character}/{costume}"),
                cancelled,
                || BodyInputs::capture(snapshot, character, costume, diagnostics, cancelled),
            )? {
                inputs.push(body);
            }
        }
        let learned = assets::learned_actions(
            snapshot.library(),
            &rules.techniques,
            owners.iter().map(|(key, _)| key),
        )?;
        let scene_keys = learned
            .scenes
            .into_values()
            .chain(
                rules
                    .unison
                    .combinations
                    .iter()
                    .map(|row| row.scene.clone()),
            )
            .collect();
        let scenes = capture_scenes(snapshot, scene_keys, &mut banks, diagnostics, cancelled)?;
        let victory = resonance_content::battle_victory::document::capture(
            snapshot,
            inputs.iter().map(|body| {
                (
                    body.character.clone(),
                    body.costume.clone(),
                    &body.selection,
                )
            }),
            diagnostics,
            cancelled,
        )?;
        for key in victory
            .groups
            .iter()
            .filter_map(|group| group.voice.as_ref())
        {
            audio.select_key(&mut extra_sounds, key, Role::ActionVoice)?;
        }
        snapshot.read(TINTS_PATH, JSON_LIMIT)?;
        snapshot.read(
            resonance_content::model_preview::document::TOON_RAMP,
            ASSET_LIMIT,
        )?;
        let files = Arc::new(Files::capture_snapshot(
            snapshot,
            cancelled,
            diagnostics.clone(),
        )?);
        let mut bodies = BTreeMap::new();
        for input in inputs {
            let character = (input.character.clone(), input.costume.clone());
            if let Some(body) = diagnostics.preload(
                &format!("common battle character {character:?}"),
                cancelled,
                || input.prepare(files.clone(), &victory, None, cancelled),
            )? {
                bodies.insert(character, body);
            }
        }
        ensure!(!cancelled(), "common battle preparation cancelled");
        let mut common = Self {
            files,
            ui,
            bodies,
            alternates: Default::default(),
            equipment: Default::default(),
            banks,
            sprite_paths: Default::default(),
            scenes,
            rules,
            audio,
            actions,
            extra_sounds,
            effect_models: Default::default(),
            effect_programs: Default::default(),
        };
        common.prepare_effects(cancelled)?;
        Ok(common)
    }

    fn prepare_effects(&mut self, cancelled: &impl Fn() -> bool) -> Result<()> {
        let mut models = model::EffectCache::default();
        for (part, kind) in self.model_parts() {
            ensure!(!cancelled(), "common effect model preparation cancelled");
            models.warm(&self.files, part, false);
            if matches!(kind, ModelKind::Weapon) {
                models.warm(&self.files, part, true);
            }
        }
        let models = Arc::new(models);
        let mut programs = crate::battle::effect_program::cache::Cache::default();
        for bank in self.banks.values() {
            ensure!(!cancelled(), "common effect program preparation cancelled");
            for image in bank
                .art
                .iter()
                .flat_map(|art| art.textures.values().flatten())
                .flat_map(|texture| &texture.images)
            {
                let key = image
                    .source
                    .clone()
                    .unwrap_or_else(|| image.path.as_str().into());
                self.sprite_paths
                    .entry(key)
                    .or_insert_with(|| image.path.clone());
            }
            let factories = bank
                .art
                .iter()
                .flat_map(|art| &art.models)
                .filter_map(|(&slot, part)| {
                    models
                        .prepare(&self.files, part, resonance_battle::ResourceId(0), false)
                        .ok()
                        .map(|model| (slot, model))
                })
                .collect();
            programs.warm(bank, &factories, cancelled);
        }
        ensure!(!cancelled(), "common effect program preparation cancelled");
        self.effect_models = models;
        self.effect_programs = Arc::new(programs);
        Ok(())
    }
}

/// Capture default and alternate bodies through the same path. Action-local
/// motions are installed only on the selected encounter's model clone.
pub(super) struct BodyInputs {
    character: resonance_content::characters::Key,
    costume: resonance_content::costumes::Key,
    pub(super) source: battle_model::Party,
    pub(super) selection: resonance_content::battle_victory::document::Selection,
}

impl BodyInputs {
    pub(super) fn capture(
        snapshot: &mut Snapshot,
        character: &resonance_content::characters::Key,
        costume: &resonance_content::costumes::Key,
        diagnostics: &Diagnostics,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Self> {
        let appearance = costume.battle_costume(snapshot.library())?.clone();
        let variant = snapshot.capture_resource(&appearance)?;
        ensure!(
            &variant.character == character,
            "battle costume belongs to another character"
        );
        let model = variant
            .battle
            .as_ref()
            .context("costume has no battle model")?;
        let (selection, source) = models::capture_party(snapshot, model, diagnostics, cancelled)?;
        Ok(Self {
            character: character.clone(),
            costume: costume.clone(),
            source,
            selection,
        })
    }

    fn prepare(
        self,
        files: Arc<Files>,
        victory: &resonance_content::battle_victory::Performances,
        common: Option<&Files>,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Arc<Body>> {
        let motions = model::motions(
            &files,
            self.source.parts.first().context("missing battle body")?,
            &self.source.body.skeleton,
        )?;
        let victory_motions = Arc::new(crate::battle::victory::prepare_motions(
            &files,
            victory,
            &self.character,
            &self.costume,
            &self.source.body.skeleton,
            cancelled,
        )?);
        let inputs = common.map_or_else(Vec::new, |common| {
            files
                .keys()
                .filter(|path| !common.contains_key(path))
                .cloned()
                .collect()
        });
        ensure!(!cancelled(), "battle body preparation cancelled");
        Ok(Arc::new(Body {
            character: self.character,
            costume: self.costume,
            source: self.source,
            selection: self.selection,
            files,
            inputs,
            motions,
            victory_motions,
        }))
    }
}

fn capture_actions(
    snapshot: &mut Snapshot,
    rules: &mut resonance_content::battle_rules::Captured,
    reserved: &mut BTreeMap<String, Arc<SourceBank>>,
    audio: &resonance_content::battle_audio::document::Catalogue,
    diagnostics: &Diagnostics,
    cancelled: &impl Fn() -> bool,
) -> Result<(super::resources::SelectedActions, Selection)> {
    let mut keys = snapshot
        .catalogue::<resonance_content::arte::document::Entry>()?
        .iter()
        .map(|(_, entry)| entry.action.clone())
        .collect::<BTreeSet<_>>();
    keys.extend(rules.party.members.values().flat_map(|member| {
        member
            .normal_attacks
            .values()
            .map(|normal| normal.action.clone())
    }));
    keys.extend(
        rules
            .unison
            .members
            .values()
            .map(|member| member.opener.clone()),
    );
    keys.extend(rules.unison.combinations.iter().flat_map(|row| {
        row.execution
            .roles
            .iter()
            .filter_map(|role| role.source.action().cloned())
    }));
    let mut actions = BTreeSet::new();
    let mut sounds = Selection::default();
    for key in keys {
        if let Some(captured) =
            diagnostics.preload(&format!("common action {key}"), cancelled, || {
                resonance_content::action::capture_additional(snapshot, &key, cancelled, |effect| {
                    reserved.contains_key(&effect.entry_path())
                })
            })?
        {
            for sound in captured.sounds {
                audio.select_key(&mut sounds, &sound, Role::ActionVoice)?;
            }
            for (effect, bank) in captured.effects {
                reserved
                    .entry(effect.entry_path())
                    .or_insert_with(|| Arc::new(bank));
            }
            actions.insert(key);
        }
    }
    Ok((snapshot.catalogue()?.select(actions)?, sounds))
}
fn capture_scenes(
    snapshot: &mut Snapshot,
    keys: BTreeSet<scenes::Key>,
    banks: &mut BTreeMap<String, Arc<SourceBank>>,
    diagnostics: &Diagnostics,
    cancelled: &impl Fn() -> bool,
) -> Result<BTreeMap<scenes::Key, super::EncounterScene<Option<Arc<SourceBank>>>>> {
    let common = banks.get(effects::COMMON).cloned();
    let mut result = BTreeMap::new();
    for key in keys {
        if let Some(mut scene) =
            diagnostics.preload(&format!("common scene {key}"), cancelled, || {
                super::EncounterScene::capture(snapshot, &key, diagnostics, cancelled)
            })?
        {
            if let Some(bank) = &mut scene.bank {
                inherit_textures(bank, common.as_deref());
                if let Some(path) = &bank.document {
                    banks.entry(path.clone()).or_insert_with(|| bank.clone());
                }
            }
            result.insert(key, scene);
        }
    }
    Ok(result)
}

pub(super) fn inherit_textures(bank: &mut Arc<SourceBank>, common: Option<&SourceBank>) {
    if let (Some(art), Some(common)) = (&bank.art, common.and_then(|bank| bank.art.as_ref()))
        && common
            .textures
            .keys()
            .any(|slot| !art.textures.contains_key(slot))
    {
        let art = Arc::make_mut(bank).art.as_mut().unwrap();
        for (&slot, textures) in &common.textures {
            art.textures.entry(slot).or_insert_with(|| textures.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library() -> Result<(tempfile::TempDir, resonance_content::library::Library)> {
        let root = tempfile::tempdir()?;
        std::fs::write(
            root.path().join(resonance_content::library::DESCRIPTOR),
            serde_json::to_vec(&serde_json::json!({
                "version": resonance_content::library::VERSION,
                "game": resonance_content::library::GAME,
            }))?,
        )?;
        let library = resonance_content::library::Library::open(root.path(), &[])?;
        Ok((root, library))
    }

    #[test]
    fn skill_artwork_does_not_redirect_shared_weapon_models() -> Result<()> {
        use resonance_content::{arte, library::Library};
        use serde_json::json;

        let (root, _) = library()?;
        let key = arte::document::Key::new("battle/artes/test")?;
        let scene = scenes::Key::new("battle/scenes/test")?;
        let publish = |path: &str, value| -> Result<()> {
            let path = root.path().join(path);
            std::fs::create_dir_all(path.parent().unwrap())?;
            std::fs::write(path, serde_json::to_vec(&value)?)?;
            Ok(())
        };
        publish(&scene.entry_path(), json!({"duration":1}))?;
        publish(
            &key.entry_path(),
            json!({"action":key, "skill":scene, "rules":{}}),
        )?;
        for (binding, expected) in [
            (json!({"techniques":0}), BTreeSet::from([(None, 0)])),
            (json!({"skill":0}), BTreeSet::new()),
        ] {
            publish(
                "battle/artes/test/action.jsonc",
                json!({"execution":{"kind":"technique", "weapon_model":binding,
                    "track":{"duration":10,"recovery":2,"events":[]}}}),
            )?;
            let library = Library::open(root.path(), &[])?;
            let catalogue = arte::Catalogue::from_library(&library)?;
            let mut selected = assets::SelectedArtes::default();
            selected.select(&library, &catalogue, &key)?;
            assert_eq!(
                selected.scenes[&resonance_battle::ArteScene::Skill(0)],
                scene
            );
            assert_eq!(selected.weapon_models, expected);
        }
        publish(&key.entry_path(), json!({"action":key, "rules":{}}))?;
        let error = format!("{:#}", Library::open(root.path(), &[]).unwrap_err());
        assert!(error.contains("weapon_model.skill"), "{error}");
        Ok(())
    }

    // `Diagnostics::preload` owns the tolerant/strict/cancelled policy and its
    // tests. These check only that each warmup is wired through it.
    #[test]
    fn warmups_skip_bad_entries_unless_strict() -> Result<()> {
        let (root, _) = library()?;
        let scenes = root.path().join("battle/scenes");
        std::fs::create_dir_all(scenes.join("broken"))?;
        std::fs::create_dir(scenes.join("healthy"))?;
        std::fs::write(
            scenes.join("broken/scene.jsonc"),
            br#"{"effects":"battle/scenes/broken/missing.jsonc","duration":1}"#,
        )?;
        std::fs::write(scenes.join("healthy/scene.jsonc"), br#"{"duration":1}"#)?;
        let library = resonance_content::library::Library::open(root.path(), &[])?;
        let key = |name| scenes::Key::new(format!("battle/scenes/{name}"));
        let selections = || -> Result<BTreeSet<scenes::Key>> {
            [key("missing"), key("broken"), key("healthy")]
                .into_iter()
                .collect()
        };

        let diagnostics = Diagnostics::default();
        let warmed = capture_scenes(
            &mut library.snapshot(),
            selections()?,
            &mut BTreeMap::new(),
            &diagnostics,
            &|| false,
        )?;
        assert_eq!(warmed.keys().collect::<Vec<_>>(), [&key("healthy")?]);
        assert!(warmed[&key("healthy")?].bank.is_none());
        assert_eq!(diagnostics.entries().len(), 2);

        let strict = Diagnostics::new(true);
        assert!(
            capture_scenes(
                &mut library.snapshot(),
                selections()?,
                &mut BTreeMap::new(),
                &strict,
                &|| false
            )
            .is_err()
        );
        Ok(())
    }

    #[test]
    fn equipped_items_capture_only_the_selected_inputs_and_release_their_owner() -> Result<()> {
        let (root, _) = library()?;
        let directory = root.path().join("meshes/equipment");
        std::fs::create_dir_all(directory.join("selected"))?;
        std::fs::create_dir(directory.join("broken"))?;
        std::fs::write(
            directory.join("broken/equipment.jsonc"),
            br#"{"parts":{"0":{"layers":[{"mesh":"meshes/equipment/broken/missing.glb"}]}}}"#,
        )?;
        let mesh = "meshes/equipment/selected/body.glb";
        std::fs::write(
            root.path().join(mesh),
            resonance_formats::gltf::pack_glb(
                &serde_json::json!({"asset":{"version":"2.0"},"nodes":[{"name":"root","extras":{"resonance_bone":0}}]}),
                &[],
            )?,
        )?;
        std::fs::write(
            directory.join("selected/equipment.jsonc"),
            serde_json::to_vec(&serde_json::json!({
                "parts":{"0":{"layers":[{"mesh":mesh}]}}
            }))?,
        )?;
        let item = |name| resonance_content::items::Key::new(format!("items/{name}"));
        for name in ["selected", "broken", "nonvisual"] {
            let path = root.path().join(item(name)?.entry_path());
            std::fs::create_dir_all(path.parent().unwrap())?;
            std::fs::write(
                path,
                serde_json::to_vec(&serde_json::json!({
                    "category":"sword", "characters":"all",
                    "model": (name != "nonvisual").then(|| format!("meshes/equipment/{name}"))
                }))?,
            )?;
        }
        let library = resonance_content::library::Library::open(root.path(), &[])?;
        let common = Files::from_snapshot(library.snapshot(), || false, Diagnostics::new(true))?;
        let equipment = Equipment::capture(&common, &item("selected")?, &|| false)?;
        assert_eq!(equipment.parts().count(), 1);
        assert!(equipment.files.contains_key(mesh));
        assert!(
            !equipment
                .files
                .contains_key("meshes/equipment/broken/equipment.jsonc")
        );
        assert!(
            !common.contains_key(mesh),
            "startup must not retain unselected equipment media"
        );
        assert!(Equipment::capture(&common, &item("broken")?, &|| false).is_err());
        assert!(Equipment::capture(&common, &item("selected")?, &|| true).is_err());
        assert!(matches!(
            Equipment::capture(&common, &item("nonvisual")?, &|| false)?.attachment,
            battle_model::Attachment::Nonvisual
        ));

        let owner = Arc::downgrade(&equipment);
        let bytes = equipment.files.read(mesh)?;
        let mut snapshot = library.snapshot_with(&common)?;
        equipment.adopt(&mut snapshot, &|| false)?;
        let encounter = Files::from_snapshot(snapshot, || false, Diagnostics::new(true))?;
        drop(equipment);
        assert!(
            owner.upgrade().is_none(),
            "encounter retained the equipment preload owner"
        );
        assert!(Arc::ptr_eq(&bytes, &encounter.read(mesh)?));
        Ok(())
    }

    #[test]
    #[ignore = "requires RESONANCE_TEST_ASSETS; compares all nine playable characters with uncached capture"]
    fn common_inputs_match_fresh_encounters_and_share_curves() -> Result<()> {
        let root = std::env::var_os("RESONANCE_TEST_ASSETS").context("assets required")?;
        let library = resonance_content::library::Library::open(std::path::Path::new(&root), &[])?;
        let diagnostics = Diagnostics::new(true);
        let mut snapshot = library.snapshot();
        resonance_content::preparation::gameplay(&mut snapshot, &diagnostics, &|| false)?;
        resonance_content::preparation::ui(&mut snapshot, &diagnostics, &|| false)?;
        let common = Common::capture(&mut snapshot, &diagnostics, &|| false)?;
        assert_eq!(common.bodies.len(), 9);
        assert!(
            common
                .files
                .keys()
                .filter(|path| path.ends_with(".glb"))
                .all(|path| !path.starts_with("battle/arenas/")
                    && (!path.starts_with("battle/enemies/") || path.contains("-animation-")))
        );
        let data = resonance_content::session::SessionData::load(&common.files)?;
        let menus = data.rules.as_ref().context("menu rules missing")?;
        let mut party = resonance_events::party::Party::new(&data, Default::default())?;
        // Exercise all nine preloaded base bodies before Lloyd's alternate.
        for member in &mut party.members {
            member.costume = data.characters[&member.character].costume.clone();
        }
        let owner = |id| library.native_key::<resonance_content::characters::Entry>(id);
        let lloyd = owner(1)?;
        let lloyd_index = party.member_index(&lloyd).map_err(anyhow::Error::msg)?;
        let costumes = library.document::<BTreeMap<
            resonance_content::characters::Key,
            resonance_content::resources::NativeBindings<resonance_content::costumes::Entry>,
        >>("bindings/costumes.jsonc")?;
        let default_costume = costumes[&lloyd].target(0)?.clone();
        let alternate_costume = costumes[&lloyd].target(1)?.clone();
        use crate::battle::encounter::fixtures::native_formation;
        use resonance_events::battle::DefeatPolicy;
        let mut setup = native_formation(&library, 1, 13, DefeatPolicy::GameOver)?;
        let alternate = common.prepare_costume(&lloyd, &alternate_costume, &|| false)?;
        assert!(!alternate.inputs.is_empty());
        let alternate_owner = Arc::downgrade(&alternate);
        common.install_costume(alternate);
        for (formation, costume) in [
            (vec![1, 2, 3, 4], 0),
            (vec![5, 6, 7, 8], 0),
            (vec![9, 2, 3, 4], 0),
            (vec![1, 2, 3, 4], 1),
        ] {
            party.members[lloyd_index].costume = costumes[&lloyd].target(costume)?.clone();
            party.formation = formation.into_iter().map(owner).collect::<Result<_>>()?;
            party.field_leader = party.formation.first().cloned();
            let fresh = Assets::capture(
                &mut library.snapshot_with(&common.files)?,
                menus,
                &data,
                &party,
                setup.clone(),
                diagnostics.clone(),
                &|| false,
            )?;
            let cached = Assets::capture(
                &mut library.snapshot_with(&common.files)?,
                menus,
                &data,
                &party,
                Capture::Battle(setup.clone(), Some(&common)),
                diagnostics.clone(),
                &|| false,
            )?;
            assert_eq!(fresh.party_actors.len(), cached.party_actors.len());
            for (fresh, cached) in fresh.party_actors.iter().zip(&cached.party_actors) {
                assert_eq!(fresh.character, cached.character);
                assert_eq!(fresh.motions, cached.motions);
                assert_eq!(
                    serde_json::to_value(&fresh.source)?,
                    serde_json::to_value(&cached.source)?
                );
                let body = common
                    .body(
                        &cached.character,
                        &party.member(&cached.character).unwrap().costume,
                    )
                    .unwrap();
                assert!(Arc::ptr_eq(cached.prepared_body.as_ref().unwrap(), &body));
                for (&clip, motion) in &cached.motions {
                    assert!(Arc::ptr_eq(motion, &body.motions[&clip]));
                }
            }
            assert_eq!(
                serde_json::to_value(&fresh.stage)?,
                serde_json::to_value(&cached.stage)?
            );
            assert!(fresh.arte_scenes.keys().eq(cached.arte_scenes.keys()));
            let mut shared_banks = 0;
            for (&id, bank) in &cached.arte_scenes {
                let (key, _) = cached.catalogue.entries().entry(usize::from(id.arte()))?;
                let mut selected = assets::SelectedArtes::default();
                selected.select(&library, &cached.catalogue, key)?;
                if let Some(warmed) = common.scenes.get(&selected.scenes[&id])
                    && let Some(shared) = &warmed.bank
                {
                    assert!(Arc::ptr_eq(&bank.choreography, &warmed.choreography));
                    assert!(Arc::ptr_eq(bank.bank.as_ref().unwrap(), shared));
                    shared_banks += 1;
                }
                assert_eq!(
                    serde_json::to_value(fresh.arte_scenes[&id].bank.as_deref())?,
                    serde_json::to_value(bank.bank.as_deref())?
                );
            }
            assert!(
                shared_banks > 0,
                "formation did not exercise a warmed scene"
            );
            for (path, bytes) in fresh.files.iter() {
                assert_eq!(
                    bytes.as_ref(),
                    cached.files.read(path)?.as_ref(),
                    "changed input {path}"
                );
            }
        }
        common.retire_costume(&lloyd);
        assert!(common.body(&lloyd, &alternate_costume).is_none());
        assert!(
            alternate_owner.upgrade().is_none(),
            "retired costume body leaked"
        );
        assert!(
            common.body(&lloyd, &default_costume).is_some(),
            "default body was evicted"
        );
        let overlay = tempfile::tempdir()?;
        resonance_content::library::init_mod(overlay.path())?;
        let reopen = || {
            resonance_content::library::Library::open_paths(
                std::path::Path::new(&root),
                &[overlay.path().to_owned()],
            )
        };
        // An unused broken character must remain a cache miss. A healthy
        // encounter still prepares, while selecting the broken character fails.
        let last_owner = owner(9)?;
        let last_costume = costumes[&last_owner].target(0)?;
        let broken = common.body(&last_owner, last_costume).unwrap().source.parts[0]
            .mesh
            .clone();
        let write = |path: &str, bytes: &[u8]| -> Result<()> {
            let path = overlay.path().join(path);
            std::fs::create_dir_all(path.parent().unwrap())?;
            Ok(std::fs::write(path, bytes)?)
        };
        let arte = common
            .rules
            .techniques
            .learned_by(&lloyd)?
            .first()
            .context("party technique missing")?;
        let action = &library
            .catalogue::<resonance_content::arte::document::Entry>()?
            .get(arte)?
            .action;
        let effect = resonance_content::action::EffectKey::new("battle/effects/test")?;
        write(
            &effect.entry_path(),
            br#"{
            "templates":{"fire":{"kind":"unsupported","reason":"prototype"}},
            "programs":{"launch":[{"kind":"spawn","particle":"fire"}]}
        }"#,
        )?;
        write(
            &action.entry_path(),
            br#"{
            "execution":{"kind":"martial","duration":12,"recovery":2,
                "events":[[0,{"effect":"battle/effects/test#launch"}]]}
        }"#,
        )?;
        write(&broken, b"invalid unused party")?;
        let different = reopen()?;
        let tolerant = Diagnostics::default();
        let mut snapshot = different.snapshot();
        resonance_content::preparation::gameplay(&mut snapshot, &tolerant, &|| false)?;
        let warmed = Common::capture(&mut snapshot, &tolerant, &|| false)?;
        let data = resonance_content::session::SessionData::load(&warmed.files)?;
        let menus = data.rules.as_ref().context("overlay menu rules missing")?;
        assert_eq!(warmed.bodies.len(), 8);
        assert!(warmed.body(&last_owner, last_costume).is_none());
        setup.defeat = DefeatPolicy::ResumeEvent;
        let mismatch = Assets::capture(
            &mut different.snapshot(),
            menus,
            &data,
            &party,
            Capture::Battle(setup.clone(), Some(&common)),
            diagnostics.clone(),
            &|| false,
        )
        .err()
        .context("reused battle inputs from another mod namespace")?;
        assert_eq!(
            mismatch.to_string(),
            "common battle inputs belong to a different content namespace"
        );
        assert!(!diagnostics.has_errors());
        party.members[lloyd_index].costume = default_costume.clone();
        party.formation = (1..=4).map(owner).collect::<Result<_>>()?;
        party.field_leader = party.formation.first().cloned();
        let cached = Assets::capture(
            &mut different.snapshot_with(&warmed.files)?,
            menus,
            &data,
            &party,
            Capture::Battle(setup.clone(), Some(&warmed)),
            tolerant.clone(),
            &|| false,
        )?;
        assert!(Arc::ptr_eq(
            &cached.authored_effects[&effect],
            &warmed.banks[&effect.entry_path()]
        ));
        party.formation = vec![last_owner.clone()];
        party.field_leader = Some(last_owner.clone());
        let error = Assets::capture(
            &mut different.snapshot_with(&warmed.files)?,
            menus,
            &data,
            &party,
            Capture::Battle(setup, Some(&warmed)),
            tolerant,
            &|| false,
        )
        .err()
        .context("encounter prepared the deliberately corrupted party mesh")?;
        assert!(
            format!("{error:#}").contains("unsupported GLB header"),
            "{error:#}"
        );

        // Action-local media is selected independently of immutable body inputs.
        std::fs::remove_file(overlay.path().join(&broken))?;
        let missing = "battle/artes/broken-test/missing.glb";
        write(
            &action.entry_path(),
            &serde_json::to_vec(&serde_json::json!({
                "motions":{"missing":{"file":missing}},
                "execution":{"kind":"martial","duration":1,"recovery":0,"events":[]}
            }))?,
        )?;
        let different = reopen()?;
        let warmed = Common::capture(&mut different.snapshot(), &Diagnostics::default(), &|| {
            false
        })?;
        assert!(warmed.actions.get(action).is_err());
        assert!(warmed.body(&lloyd, &default_costume).is_some());
        assert!(
            warmed
                .prepare_costume(&lloyd, &alternate_costume, &|| false)
                .is_ok()
        );
        let error =
            resonance_content::action::capture(&mut different.snapshot(), action, &|| false)
                .expect_err("selected action prepared with its motion file missing");
        assert!(format!("{error:#}").contains(missing), "{error:#}");
        Ok(())
    }
    #[test]
    #[ignore = "requires RESONANCE_TEST_ASSETS; compares every selected common recipe with ordinary preparation"]
    fn common_effect_libraries_match_uncached_selected_recipes() -> Result<()> {
        let root = std::env::var_os("RESONANCE_TEST_ASSETS").context("assets required")?;
        let library = resonance_content::library::Library::open(std::path::Path::new(&root), &[])?;
        let common = Common::capture(&mut library.snapshot(), &Diagnostics::new(true), &|| false)?;
        let mut compared = 0;
        for source in common.effect_banks() {
            let models: BTreeMap<_, _> = source
                .art
                .iter()
                .flat_map(|art| &art.models)
                .filter_map(|(&slot, part)| {
                    common
                        .effect_models
                        .prepare(
                            &common.files,
                            part,
                            resonance_battle::ResourceId(1000 + u32::from(slot)),
                            false,
                        )
                        .ok()
                        .map(|model| (slot, model))
                })
                .collect();
            for member in 0..source.programs.len() {
                let resource = resonance_battle::ResourceId(77);
                let mut requests = crate::battle::ActionResources::default();
                requests.effect(crate::battle::EffectResource {
                    bank: Some(source.clone()),
                    resource,
                    members: vec![u16::try_from(member)?],
                    models: models.clone(),
                })?;
                let selected = &requests.effects[&resource].members;
                let outputs = [false, true].map(|cached| {
                    let mut calls = Vec::new();
                    let mut sound = |id| {
                        calls.push(id);
                        Ok((id % 3 != 0).then_some(resonance_battle::Sound::Stream(id)))
                    };
                    let result = if cached {
                        common.effect_programs.prepare(
                            source,
                            resource,
                            selected,
                            models.clone(),
                            &mut sound,
                            &Diagnostics::new(true),
                        )
                    } else {
                        crate::battle::effect_program::prepare(
                            source,
                            resource,
                            selected,
                            models.clone(),
                            &mut sound,
                            &Diagnostics::new(true),
                        )
                    };
                    (result, calls)
                });
                let [(fresh, fresh_calls), (cached, cached_calls)] = outputs;
                assert_eq!(
                    fresh.is_ok(),
                    cached.is_ok(),
                    "{:?}:{member}",
                    source.document
                );
                assert_eq!(fresh_calls, cached_calls, "sound resolution order changed");
                if let (Ok(fresh), Ok(cached)) = (fresh, cached) {
                    for &member in selected {
                        assert_eq!(
                            fresh.member(member).unwrap().events,
                            cached.member(member).unwrap().events
                        );
                        for event in source.program(usize::from(member))? {
                            if let resonance_content::battle_effect::EffectOperation::Sound {
                                id,
                                ..
                            } = event.operation
                            {
                                assert_eq!(fresh.sound(id), cached.sound(id));
                            }
                        }
                        for (&slot, particle) in &fresh.member(member).unwrap().particles {
                            let shared = &cached.member(member).unwrap().particles[&slot];
                            assert_eq!(particle.member, shared.member);
                            assert_eq!(
                                serde_json::to_value((&particle.model, &particle.data))?,
                                serde_json::to_value((&shared.model, &shared.data))?
                            );
                        }
                    }
                }
                compared += 1;
            }
        }
        assert!(compared > 100 && common.effect_programs.hits() > 0);
        eprintln!(
            "Compared {compared} selected common recipes, including child closure, model validation, missing sounds and sound order"
        );
        Ok(())
    }
}
