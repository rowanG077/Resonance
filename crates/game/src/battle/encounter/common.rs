//! Immutable playable battle inputs. Scene snapshots share their startup bytes;
//! no dependency adoption or encounter state is stored here.
use super::assets::Loader;
use super::*;
use symphonia_constants::EquipmentClass;
#[path = "common_audio.rs"]
mod audio;
use crate::battle::model;
use anyhow::{Context, Result, ensure};
use resonance_content::{
    ScenePart,
    battle_audio::Selection,
    battle_effect::{EffectImage, SourceBank, TINTS_PATH, Tints, document as effects},
    battle_model::{self, document as models},
    battle_victory::document::{Selection as VictorySelection, capture as capture_victory},
    characters::Key as CharacterKey,
    costumes::Key as CostumeKey,
    diagnostics::Diagnostics,
    items::Key as ItemKey,
    library::Snapshot,
    media::StorageKey,
    preparation::{ASSET_LIMIT, JSON_LIMIT},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::RwLock,
};

pub struct Body {
    pub character: CharacterKey,
    pub costume: CostumeKey,
    pub files: Arc<Files>,
    inputs: Vec<String>,
    pub(super) victory_motions: Arc<crate::battle::victory::PreparedMotions>,
    pub source: Arc<battle_model::Party>,
    /// Shared until an actor installs action-specific clips on its private model.
    pub motions: Arc<model::Motions>,
}

/// One equipped item's captured inputs; retired when no party member selects it.
pub struct Equipment {
    pub item: ItemKey,
    pub files: Arc<Files>,
    pub attachment: Arc<battle_model::Attachment>,
    inputs: Vec<String>,
}

/// Costumes and equipment retain only the paths added to resident inputs.
fn capture_extra<T>(
    common: &Files,
    library_error: &'static str,
    cancelled: &impl Fn() -> bool,
    capture: impl FnOnce(&mut Loader<'_>) -> Result<T>,
) -> Result<(T, Arc<Files>, Vec<String>)> {
    let mut snapshot = common
        .library()
        .context(library_error)?
        .snapshot_with(common)?;
    let diagnostics = common.diagnostics();
    let value = capture(&mut Loader {
        snapshot: &mut snapshot,
        diagnostics,
        cancelled,
        common: None,
    })?;
    let files = Arc::new(Files::from_snapshot(
        snapshot,
        cancelled,
        diagnostics.clone(),
    )?);
    let inputs = files
        .keys()
        .filter(|path| !common.contains_key(path))
        .cloned()
        .collect();
    Ok((value, files, inputs))
}

impl Equipment {
    fn capture(common: &Files, item: &ItemKey, cancelled: &impl Fn() -> bool) -> Result<Arc<Self>> {
        let (attachment, files, inputs) = capture_extra(
            common,
            "common equipment library missing",
            cancelled,
            |load| load.equipment(item),
        )?;
        Ok(Arc::new(Self {
            item: item.clone(),
            files,
            attachment,
            inputs,
        }))
    }
}

impl Loader<'_> {
    /// Reuse a resident item's bytes when present, for menus and combat alike.
    pub(super) fn equipment(&mut self, item: &ItemKey) -> Result<Arc<battle_model::Attachment>> {
        if let Some(ready) = self.common.and_then(|common| common.equipment(item)) {
            ready.adopt(self.snapshot, &self.cancelled)?;
            return Ok(ready.attachment.clone());
        }
        let entry = self.snapshot.capture_resource(item)?;
        let Some(key) = entry.model else {
            return Ok(Arc::new(battle_model::Attachment::Nonvisual));
        };
        let model =
            models::capture_equipment(self.snapshot, &key, self.diagnostics, &self.cancelled)?;
        Ok(Arc::new(match entry.category.equipment_kind() {
            Some(EquipmentClass::Arm) => battle_model::Attachment::Shield(model),
            _ => battle_model::Attachment::Weapon(model),
        }))
    }
}
impl Equipment {
    pub fn parts(&self) -> impl Iterator<Item = &ScenePart> {
        super::preparation::attachment(&self.attachment)
            .into_iter()
            .flat_map(|(weapon, _)| weapon.parts.values())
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
    pub bodies: BTreeMap<(CharacterKey, CostumeKey), Arc<Body>>,
    alternates: RwLock<BTreeMap<(CharacterKey, CostumeKey), Arc<Body>>>,
    equipment: RwLock<BTreeMap<ItemKey, Arc<Equipment>>>,
    pub banks: BTreeMap<String, Arc<SourceBank>>,
    // One captured public path per layer-qualified sheet, for this language.
    sprite_paths: BTreeMap<StorageKey, String>,
    pub scenes: assets::SceneSources,
    pub rules: resonance_content::battle_rules::Captured,
    pub audio: Arc<resonance_content::battle_audio::document::Catalogue>,
    pub actions: super::resources::SelectedActions,
    extra_sounds: Selection,
    pub(super) effect_models: Arc<model::EffectCache>,
    pub(super) effect_programs: Arc<resonance_battle::EffectLibrary>,
}

impl Common {
    pub fn common_music(&self) -> impl Iterator<Item = resonance_content::music::Key> + '_ {
        crate::battle::entry::COMMON_MUSIC
            .into_iter()
            .chain(std::iter::once(crate::battle::lifecycle::VICTORY_MUSIC))
            .filter_map(|id| self.audio.bindings.music.find(u32::from(id)).cloned())
    }
    pub fn body(&self, owner: &CharacterKey, costume: &CostumeKey) -> Option<Arc<Body>> {
        let appearance = costume.battle_costume(self.files.library()?).ok()?;
        let key = (owner.clone(), appearance.clone());
        self.bodies
            .get(&key)
            .cloned()
            .or_else(|| self.alternates.read().unwrap().get(&key).cloned())
    }
    pub fn prepare_costume(
        &self,
        character: &CharacterKey,
        costume: &CostumeKey,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Arc<Body>> {
        let ((captured, victory), files, inputs) = capture_extra(
            &self.files,
            "common battle library missing",
            cancelled,
            |load| {
                let body = load.costume(character, costume)?;
                let victory = capture_victory(
                    load.snapshot,
                    [body.victory()],
                    load.diagnostics,
                    &load.cancelled,
                )?;
                Ok((body, victory))
            },
        )?;
        captured.prepare(files, &victory, inputs, cancelled)
    }

    pub fn install_costume(&self, body: Arc<Body>) {
        self.alternates
            .write()
            .unwrap()
            .insert((body.character.clone(), body.costume.clone()), body);
    }
    pub fn retire_costume(&self, character: &CharacterKey) {
        self.alternates
            .write()
            .unwrap()
            .retain(|(owner, _), _| owner != character);
    }

    pub fn equipment(&self, item: &ItemKey) -> Option<Arc<Equipment>> {
        self.equipment.read().unwrap().get(item).cloned()
    }

    pub fn prepare_equipment(
        &self,
        item: &ItemKey,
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

    pub fn retire_equipment(&self, item: &ItemKey) {
        self.equipment.write().unwrap().remove(item);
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
                    render.members.entry(u16::from(member)).or_default();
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
        let rules = resonance_content::battle_rules::capture(snapshot, cancelled)?;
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
        let mut extra_sounds = Selection::default();
        let keys = resident_actions(snapshot, &rules)?;
        let mut load = Loader {
            snapshot,
            diagnostics,
            cancelled,
            common: None,
        };
        let (actions, effects) = load.actions(keys, &audio, &mut extra_sounds, true)?;
        for (effect, bank) in effects {
            banks.entry(effect.entry_path()).or_insert(bank);
        }
        let owners: Vec<_> = load
            .snapshot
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
                || load.costume(character, costume),
            )? {
                inputs.push(body);
            }
        }
        let learned = assets::learned_actions(
            load.snapshot.library(),
            &rules.techniques,
            owners.iter().map(|(key, _)| key),
        )?;
        let mut scene_keys = learned.scenes.into_values().collect::<BTreeSet<_>>();
        scene_keys.extend(
            rules
                .unison
                .combinations
                .iter()
                .map(|row| row.scene.clone()),
        );
        let common = banks.get(effects::COMMON).cloned();
        let scenes = load.scenes(scene_keys, common.as_deref(), Some(&mut banks))?;
        let victory = capture_victory(
            snapshot,
            inputs.iter().map(BodyInputs::victory),
            diagnostics,
            cancelled,
        )?;
        assets::victory_audio(&victory, &audio, &mut extra_sounds)?;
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
                || input.prepare(files.clone(), &victory, Vec::new(), cancelled),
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

    fn factories(
        &self,
        bank: &SourceBank,
        resource: impl Fn(u8) -> resonance_battle::ResourceId,
    ) -> BTreeMap<u8, resonance_battle::PreparedEffectModel> {
        bank.art
            .iter()
            .flat_map(|art| &art.models)
            .filter_map(|(&slot, part)| {
                let model = self
                    .effect_models
                    .prepare(&self.files, part, resource(slot), false)
                    .ok()?;
                Some((slot, model))
            })
            .collect()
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
        self.effect_models = Arc::new(models);
        let mut programs = resonance_battle::EffectLibrary::default();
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
            let factories = self.factories(bank, |_| resonance_battle::ResourceId(0));
            programs.warm(bank, &factories, cancelled);
        }
        ensure!(!cancelled(), "common effect program preparation cancelled");
        self.effect_programs = Arc::new(programs);
        Ok(())
    }
}

/// Capture default and alternate bodies through the same path. Action-local
/// motions are installed only on the selected encounter's model clone.
pub(super) struct BodyInputs {
    character: CharacterKey,
    costume: CostumeKey,
    pub(super) source: battle_model::Party,
}

impl Loader<'_> {
    /// A preview and a battle both adopt the costume's files before taking a
    /// reference to resident geometry. A fresh capture installs its own clips.
    pub(super) fn body(
        &mut self,
        owner: &CharacterKey,
        costume: &CostumeKey,
    ) -> Result<(Arc<battle_model::Party>, Option<Arc<Body>>)> {
        if let Some(body) = self.common.and_then(|cache| cache.body(owner, costume)) {
            adopt_inputs(
                self.snapshot,
                &body.files,
                &body.inputs,
                "costume",
                &self.cancelled,
            )?;
            return Ok((body.source.clone(), Some(body)));
        }
        let fresh = self.costume(owner, costume)?;
        Ok((Arc::new(fresh.source), None))
    }

    pub(super) fn costume(
        &mut self,
        character: &CharacterKey,
        costume: &CostumeKey,
    ) -> Result<BodyInputs> {
        let snapshot = &mut *self.snapshot;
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
        let source = models::capture_party(snapshot, model, self.diagnostics, &self.cancelled)?;
        Ok(BodyInputs {
            character: character.clone(),
            costume: costume.clone(),
            source,
        })
    }
}
impl BodyInputs {
    fn victory(&self) -> (CharacterKey, CostumeKey, &VictorySelection) {
        (
            self.character.clone(),
            self.costume.clone(),
            &self.source.victory,
        )
    }

    fn prepare(
        self,
        files: Arc<Files>,
        victory: &resonance_content::battle_victory::Performances,
        inputs: Vec<String>,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Arc<Body>> {
        let motions = Arc::new(model::party_motions(
            &files,
            &self.source,
            "missing battle body",
        )?);
        let victory_motions = Arc::new(crate::battle::victory::prepare_motions(
            &files,
            victory,
            &self.character,
            &self.costume,
            &self.source.body.skeleton,
            cancelled,
        )?);
        ensure!(!cancelled(), "battle body preparation cancelled");
        Ok(Arc::new(Body {
            character: self.character,
            costume: self.costume,
            source: Arc::new(self.source),
            files,
            inputs,
            motions,
            victory_motions,
        }))
    }
}

fn resident_actions(
    snapshot: &Snapshot,
    rules: &resonance_content::battle_rules::Captured,
) -> Result<BTreeSet<resonance_content::action::Key>> {
    let mut keys = snapshot
        .catalogue::<resonance_content::arte::document::Entry>()?
        .iter()
        .map(|(_, entry)| entry.action.clone())
        .collect::<BTreeSet<_>>();
    for member in rules.party.members.values() {
        keys.extend(
            member
                .normal_attacks
                .values()
                .map(|normal| normal.action.clone()),
        );
    }
    for member in rules.unison.members.values() {
        keys.insert(member.opener.clone());
    }
    for combination in &rules.unison.combinations {
        for role in &combination.execution.roles {
            keys.extend(role.source.action().cloned());
        }
    }
    Ok(keys)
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
    use crate::menu_fixture::{publish, write};
    use resonance_content::{battle_scene::document as scenes, library};
    use serde_json::json;

    use resonance_content::{library::Library, preparation, session::SessionData};
    use resonance_events::party::Party;

    impl Common {
        /// Mirror the resident gameplay/UI capture that also powers detached previews.
        pub(in crate::battle::encounter) fn startup(
            library: &Library,
            diagnostics: &Diagnostics,
            ui: bool,
        ) -> Result<(Self, SessionData)> {
            let mut snapshot = library.snapshot();
            preparation::gameplay(&mut snapshot, diagnostics, &|| false)?;
            if ui {
                preparation::ui(&mut snapshot, diagnostics, &|| false)?;
            }
            let common = Common::capture(&mut snapshot, diagnostics, &|| false)?;
            let data = SessionData::load(&common.files)?;
            Ok((common, data))
        }

        fn encounter(
            &self,
            party: &Party,
            data: &SessionData,
            setup: &resonance_events::battle::Setup,
            cached: bool,
        ) -> Result<Assets> {
            let library = self.files.library().context("missing battle namespace")?;
            Assets::capture(
                &mut library.snapshot_with(&self.files)?,
                data,
                party,
                Capture::Battle(setup.clone(), cached.then_some(self)),
                self.files.diagnostics().clone(),
                &|| false,
            )
        }
    }

    resonance_content::scenarios! {
        setup {
            let dir = tempfile::tempdir()?;
            let root = dir.path();
            let open = || Library::open(root, &[]);
            write(root, library::DESCRIPTOR, &json!({
                "version": library::VERSION, "game": library::GAME
            }))?;
            open()?;
        }

        skill_artwork_does_not_redirect_shared_weapon_models {
            let key = resonance_content::arte::document::Key::new("battle/artes/test")?;
            let scene = scenes::Key::new("battle/scenes/test")?;
            publish(
                root,
                json!({
                    (scene.entry_path()): {"duration":1},
                    (key.entry_path()): {"action":key, "skill":scene, "rules":{}},
                }),
            )?;
            for (binding, expected) in [
                (json!({"techniques":0}), BTreeSet::from([(None, 0)])),
                (json!({"skill":0}), BTreeSet::new()),
            ] {
                write(
                    root,
                    "battle/artes/test/action.jsonc",
                    &json!({"execution":{"kind":"technique", "weapon_model":binding,
                        "track":{"duration":10,"recovery":2,"events":[]}}}),
                )?;
                let library = open()?;
                let catalogue = resonance_content::arte::Catalogue::from_library(&library)?;
                let mut selected = assets::SelectedArtes::default();
                selected.select(&library, &catalogue, &key)?;
                observe!("shared weapon scene";
                    selected.scenes[&resonance_battle::ArteScene::Skill(0)] => scene;
                    selected.weapon_models => expected;
                );
            }
            write(root, &key.entry_path(), &json!({"action":key, "rules":{}}))?;
            let error = format!("{:#}", open().unwrap_err());
        } => [error.contains("weapon_model.skill")];

        // Exercise the warm-up path with missing, broken, and healthy definitions.
        warmups_skip_bad_entries_unless_strict {
            publish(
                root,
                json!({
                    "battle/scenes/broken/scene.jsonc":{"effects":"battle/scenes/broken/missing.jsonc","duration":1},
                    "battle/scenes/healthy/scene.jsonc":{"duration":1}
                }),
            )?;
            let library = open()?;
            let key = |name| scenes::Key::new(format!("battle/scenes/{name}"));
            let keys = [key("missing")?, key("broken")?, key("healthy")?];
            let diagnostics = Diagnostics::default();
            let capture = |diagnostics| {
                let mut snapshot = library.snapshot();
                let mut load = Loader {
                    snapshot: &mut snapshot,
                    diagnostics,
                    cancelled: &|| false,
                    common: None,
                };
                load.scenes(keys.clone().into(), None, Some(&mut BTreeMap::new()))
            };
            let warmed = capture(&diagnostics)?;
        } => [
            warmed.keys().collect::<Vec<_>>() => [&key("healthy")?],
            warmed[&key("healthy")?].bank.is_none(),
            diagnostics.entries().len() => 2,
            capture(&Diagnostics::new(true)).is_err(),
        ];

        equipped_items_capture_only_the_selected_inputs_and_release_their_owner {
            let mesh = "meshes/equipment/selected/body.glb";
            let item = |name| ItemKey::new(format!("items/{name}"));
            for (name, model) in [
                ("selected", Some(mesh)),
                ("broken", Some("meshes/equipment/broken/missing.glb")),
                ("nonvisual", None),
            ] {
                let path = format!("meshes/equipment/{name}");
                if let Some(mesh) = model {
                    write(
                        root,
                        &format!("{path}/equipment.jsonc"),
                        &json!({
                            "parts":{"0":{"layers":[{"mesh":mesh}]}}
                        }),
                    )?;
                }
                write(
                    root,
                    &item(name)?.entry_path(),
                    &json!({
                        "category":"sword", "characters":"all", "model":model.map(|_| path)
                    }),
                )?;
            }
            std::fs::write(root.join(mesh), model::root_mesh()?)?;
            let library = open()?;
            let common = Files::from_snapshot(library.snapshot(), || false, Diagnostics::new(true))?;
            let equipment = Equipment::capture(&common, &item("selected")?, &|| false)?;
            observe!("equipped layers";
                equipment.parts().count() => 1;
                equipment.files.contains_key(mesh);
                !equipment.files.contains_key("meshes/equipment/broken/equipment.jsonc");
                !common.contains_key(mesh), "startup must not retain unselected equipment media";
                Equipment::capture(&common, &item("broken")?, &|| false).is_err();
                Equipment::capture(&common, &item("selected")?, &|| true).is_err();
            );
            assert!(matches!(
                *Equipment::capture(&common, &item("nonvisual")?, &|| false)?.attachment,
                battle_model::Attachment::Nonvisual
            ));

            let owner = Arc::downgrade(&equipment);
            let bytes = equipment.files.read(mesh)?;
            let mut snapshot = library.snapshot_with(&common)?;
            equipment.adopt(&mut snapshot, &|| false)?;
            let encounter = Files::from_snapshot(snapshot, || false, Diagnostics::new(true))?;
            drop(equipment);
        } => [
            owner.upgrade().is_none(),
            Arc::ptr_eq(&bytes, &encounter.read(mesh)?),
        ];
    }

    #[test]
    #[ignore = "requires RESONANCE_TEST_ASSETS; compares all nine playable characters with uncached capture"]
    fn common_inputs_match_fresh_encounters_and_share_curves() -> Result<()> {
        let library = crate::battle::fixtures::installed_assets()?;
        let diagnostics = Diagnostics::new(true);
        let (common, data) = Common::startup(&library, &diagnostics, true)?;
        assert_eq!(common.bodies.len(), 9);
        assert!(
            common
                .files
                .keys()
                .filter(|path| path.ends_with(".glb"))
                .all(|path| !path.starts_with("battle/arenas/")
                    && (!path.starts_with("battle/enemies/") || path.contains("-animation-")))
        );
        let mut party = Party::new(&data, Default::default())?;
        // Exercise all nine preloaded base bodies before Lloyd's alternate.
        for member in &mut party.members {
            member.costume = data.characters[&member.character].initial.costume.clone();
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
            ([1, 2, 3, 4], 0),
            ([5, 6, 7, 8], 0),
            ([9, 2, 3, 4], 0),
            ([1, 2, 3, 4], 1),
        ] {
            party.members[lloyd_index].costume = costumes[&lloyd].target(costume)?.clone();
            party.formation = formation.into_iter().map(owner).collect::<Result<_>>()?;
            party.field_leader = party.formation.first().cloned();
            let fresh = common.encounter(&party, &data, &setup, false)?;
            let cached = common.encounter(&party, &data, &setup, true)?;
            observe!("untransformed actor rules";
                fresh.party_actors.len() => cached.party_actors.len();
                Arc::ptr_eq(&cached.rules.party, &common.rules.party);
                Arc::ptr_eq(&cached.rules.techniques, &common.rules.techniques);
                Arc::ptr_eq(&cached.rules.unison, &common.rules.unison);
                Arc::ptr_eq(&cached.rules.projectiles, &common.rules.projectiles);
            );
            for (fresh, cached) in fresh.party_actors.iter().zip(&cached.party_actors) {
                observe!("cached body";
                    fresh.character => cached.character;
                    fresh.motions => cached.motions;
                    serde_json::to_value(&fresh.source)? => serde_json::to_value(&cached.source)?;
                );
                let costume = &party.member(&cached.character).unwrap().costume;
                let body = common.body(&cached.character, costume).unwrap();
                observe!("reused body and motions";
                    Arc::ptr_eq(cached.prepared_body.as_ref().unwrap(), &body);
                    Arc::ptr_eq(&cached.motions, &body.motions);
                );
                for (&clip, motion) in cached.motions.iter() {
                    assert!(Arc::ptr_eq(motion, &body.motions[&clip]));
                }
            }
            observe!("cached stage";
                serde_json::to_value(&fresh.stage)? => serde_json::to_value(&cached.stage)?;
                fresh.scenes.artes.keys().eq(cached.scenes.artes.keys());
            );
            let mut shared_banks = 0;
            for (&id, bank) in &cached.scenes.artes {
                let (key, _) = cached
                    .rules
                    .techniques
                    .entries()
                    .entry(usize::from(id.arte()))?;
                let mut selected = assets::SelectedArtes::default();
                selected.select(&library, &cached.rules.techniques, key)?;
                if let Some(warmed) = common.scenes.get(&selected.scenes[&id])
                    && let Some(shared) = &warmed.bank
                {
                    assert!(Arc::ptr_eq(&bank.choreography, &warmed.choreography));
                    assert!(Arc::ptr_eq(bank.bank.as_ref().unwrap(), shared));
                    shared_banks += 1;
                }
                assert_eq!(
                    serde_json::to_value(fresh.scenes.artes[&id].bank.as_deref())?,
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
        observe!("alternate costume";
            common.body(&lloyd, &alternate_costume).is_none();
            alternate_owner.upgrade().is_none(), "retired costume body leaked";
            common.body(&lloyd, &default_costume).is_some(), "default body was evicted";
        );
        let overlay = crate::common::temporary_mod()?;
        let reopen =
            || Library::open_paths(&crate::common::asset_root(), &[overlay.path().to_owned()]);
        // An unused broken character must remain a cache miss. A healthy
        // encounter still prepares, while selecting the broken character fails.
        let last_owner = owner(9)?;
        let last_costume = costumes[&last_owner].target(0)?;
        let broken = common.body(&last_owner, last_costume).unwrap().source.parts[0]
            .mesh
            .clone();
        let write_bytes = |path: &str, bytes: &[u8]| -> Result<()> {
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
        write_bytes(
            &effect.entry_path(),
            br#"{
            "templates":{"fire":{"kind":"unsupported","reason":"prototype"}},
            "programs":{"launch":[{"kind":"spawn","particle":"fire"}]}
        }"#,
        )?;
        write_bytes(
            &action.entry_path(),
            br#"{
            "execution":{"kind":"martial","duration":12,"recovery":2,
                "events":[[0,{"effect":"battle/effects/test#launch"}]]}
        }"#,
        )?;
        write_bytes(&broken, b"invalid unused party")?;
        let different = reopen()?;
        let tolerant = Diagnostics::default();
        let (warmed, data) = Common::startup(&different, &tolerant, false)?;
        assert_eq!(warmed.bodies.len(), 8);
        assert!(warmed.body(&last_owner, last_costume).is_none());
        setup.defeat = DefeatPolicy::ResumeEvent;
        let mismatch = Assets::capture(
            &mut different.snapshot(),
            &data,
            &party,
            Capture::Battle(setup.clone(), Some(&common)),
            diagnostics.clone(),
            &|| false,
        )
        .err()
        .context("reused battle inputs from another mod namespace")?;
        observe!("namespace isolation";
            mismatch.to_string() => "common battle inputs belong to a different content namespace";
            !diagnostics.has_errors();
        );
        party.members[lloyd_index].costume = default_costume.clone();
        party.formation = (1..=4).map(owner).collect::<Result<_>>()?;
        party.field_leader = party.formation.first().cloned();
        let cached = warmed.encounter(&party, &data, &setup, true)?;
        assert!(Arc::ptr_eq(
            &cached.scenes.authored[&effect],
            &warmed.banks[&effect.entry_path()]
        ));
        party.formation = vec![last_owner.clone()];
        party.field_leader = Some(last_owner.clone());
        let error = warmed
            .encounter(&party, &data, &setup, true)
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
            overlay.path(),
            &action.entry_path(),
            &json!({
                "motions":{"missing":{"file":missing}},
                "execution":{"kind":"martial","duration":1,"recovery":0,"events":[]}
            }),
        )?;
        let different = reopen()?;
        let warmed = Common::capture(&mut different.snapshot(), &Diagnostics::default(), &|| {
            false
        })?;
        observe!("invalid startup action";
            warmed.actions.get(action).is_err();
            warmed.body(&lloyd, &default_costume).is_some();
            warmed.prepare_costume(&lloyd, &alternate_costume, &|| false).is_ok();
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
        let library = crate::battle::fixtures::installed_assets()?;
        let common = Common::capture(&mut library.snapshot(), &Diagnostics::new(true), &|| false)?;
        let mut compared = 0;
        for source in common.effect_banks() {
            let models = common.factories(source, |slot| {
                resonance_battle::ResourceId(1000 + u32::from(slot))
            });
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
                let empty = resonance_battle::EffectLibrary::default();
                let outputs = [&empty, common.effect_programs.as_ref()].map(|library| {
                    let mut calls = Vec::new();
                    let mut sound = |id| {
                        calls.push(id);
                        Ok((id % 3 != 0).then_some(resonance_battle::Sound::Stream(id)))
                    };
                    let result = library.prepare(
                        source,
                        resource,
                        selected,
                        models.clone(),
                        &mut sound,
                        &Diagnostics::new(true),
                    );
                    (result, calls)
                });
                let [(fresh, fresh_calls), (cached, cached_calls)] = outputs;
                observe!(format_args!("{:?}:{member}", source.document);
                    fresh.is_ok() => cached.is_ok();
                    fresh_calls => cached_calls, "sound resolution order changed";
                );
                if let (Ok(fresh), Ok(cached)) = (fresh, cached) {
                    for &member in selected {
                        let a = fresh.member(member).unwrap();
                        let b = cached.member(member).unwrap();
                        assert_eq!(a.events(), b.events(), "effect member {member}");
                        for event in source.program(usize::from(member))? {
                            if let resonance_content::battle_effect::EffectOperation::Sound {
                                id,
                                ..
                            } = event.operation
                            {
                                assert_eq!(fresh.sound(id), cached.sound(id));
                            }
                        }
                        for (&slot, particle) in a.particles() {
                            let shared = &b.particles()[&slot];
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
