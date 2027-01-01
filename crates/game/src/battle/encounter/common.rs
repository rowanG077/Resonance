//! Immutable playable battle inputs. Scene snapshots share their startup bytes;
//! no dependency adoption or encounter state is stored here.
use super::assets::Loader;
use super::*;
#[path = "common_audio.rs"]
mod audio;
use crate::battle::model;
use crate::prelude::*;
use resonance_content::{
    ScenePart, action,
    battle_effect::{EffectImage, SourceBank, TINTS_PATH, Tints, document as effects},
    battle_model::document::PartyKey,
    battle_model::{self, document as models},
    battle_rules, battle_unison,
    characters::Key as CharacterKey,
    costumes::Key as CostumeKey,
    field_audio::Selection,
    items::Key as ItemKey,
    library::Cancelled,
    media::StorageKey,
    preparation::{ASSET_LIMIT, JSON_LIMIT},
};
use std::sync::{RwLock, Weak};

/// A rig is already playable when it leaves capture. Only an actor that
/// installs an action clip will copy its motion table.
#[derive(Clone)]
pub struct Body {
    pub(super) source: battle_model::Party,
    pub(super) motions: model::Motions,
    pub(super) victory_motions: Option<Arc<crate::battle::victory::PreparedMotions>>,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum PartyAsset {
    Model(PartyKey),
    Equipment(ItemKey),
}

enum Part {
    Model(Arc<Body>),
    Equipment(Arc<battle_model::Attachment>),
}

/// Only the GPU owner keeps a selection live. A reset or replacement drops
/// its strong reference, even if a different startup library is now active.
type Ready = Arc<RwLock<BTreeMap<PartyAsset, Weak<PreparedAsset>>>>;

pub struct PreparedAsset {
    ready: Ready,
    key: PartyAsset,
    pub files: Arc<Files>,
    part: Part,
}

impl PartyAsset {
    /// Background preparation follows all members, including reserves that
    /// might join or lend equipment before the next encounter.
    pub fn equipped(data: &SessionData, party: &Party) -> Result<BTreeSet<Self>> {
        let mut selected = BTreeSet::new();
        for member in &party.members {
            Self::select(data, member, &mut selected)?;
        }
        Ok(selected)
    }

    /// The renderer only waits for work shared with the active lineup. The
    /// encounter still captures its exact scene, transfers and victory clips.
    pub fn for_battle(
        data: &SessionData,
        party: &Party,
        lineup: &[CharacterKey],
    ) -> Result<BTreeSet<Self>> {
        let mut selected = BTreeSet::new();
        for key in lineup.iter().take(resonance_battle::PARTY_CAPACITY) {
            let member = party
                .member(key)
                .with_context(|| format!("selected party member {key} is missing"))?;
            Self::select(data, member, &mut selected)?;
        }
        Ok(selected)
    }

    fn select(data: &SessionData, member: &Member, selected: &mut BTreeSet<Self>) -> Result<()> {
        use symphonia_constants::EquipmentClass;
        let owner = &member.character;
        let base = &data
            .characters
            .get(owner)
            .with_context(|| format!("character {owner} is unavailable"))?
            .initial
            .costume;
        // A form replaces the combat rig. A scripted return to the native
        // body is an event dependency, never a second playable costume.
        let model = if let Some(form) = member.battle_form() {
            Some(&form.model)
        } else if &member.costume == base {
            None
        } else {
            let costume = data.namespace.entry(&member.costume)?;
            (&costume.character == owner).require("battle costume belongs to another character")?;
            costume.battle.as_ref()
        };
        if let Some(model) = model
            && data.namespace.entry(base)?.battle.as_ref() != Some(model)
        {
            selected.insert(Self::Model(model.clone()));
        }
        for item in member.carried_items().into_iter().flatten() {
            let definition = data
                .rules
                .items
                .get(item)
                .with_context(|| format!("equipped item {item} is unavailable"))?;
            if matches!(
                definition.equipment_kind(),
                Some(EquipmentClass::Weapon | EquipmentClass::Arm)
            ) {
                selected.insert(Self::Equipment(item.clone()));
            }
        }
        Ok(())
    }

    pub fn prepare(self, common: &Common, cancelled: Cancelled<'_>) -> Result<PreparedAsset> {
        // A form may use another member's resident rig. Keep the upload
        // barrier without recapturing that model or its victory curves.
        if let Self::Model(model) = &self
            && let Some(body) = common.bodies.get(model)
        {
            (!cancelled()).require("party model preparation cancelled")?;
            return Ok(PreparedAsset {
                ready: common.selected.clone(),
                key: self,
                files: common.files.clone(),
                part: Part::Model(body.clone()),
            });
        }
        self.capture(&common.files, common.selected.clone(), cancelled)
    }

    fn capture(
        self,
        common: &Arc<Files>,
        ready: Ready,
        cancelled: Cancelled<'_>,
    ) -> Result<PreparedAsset> {
        let mut snapshot = common
            .namespace()?
            .prepare(common.diagnostics().clone(), cancelled);
        snapshot.reuse(common.clone())?;
        let mut load = Loader::uncached(&mut snapshot);
        let part = match &self {
            Self::Model(model) => Part::Model(load.preload_model(model)?),
            Self::Equipment(item) => Part::Equipment(load.equipment(item)?),
        };
        Ok(PreparedAsset {
            ready,
            key: self,
            files: Arc::new(Files::from_snapshot(snapshot)?),
            part,
        })
    }
}

impl PreparedAsset {
    pub fn parts(&self) -> Box<dyn Iterator<Item = &ScenePart> + '_> {
        match &self.part {
            Part::Model(body) => Box::new(body.source.parts.iter().chain(&body.source.wings)),
            Part::Equipment(item) => Box::new(
                item.model
                    .iter()
                    .flat_map(|weapon| weapon.parts.values())
                    .flat_map(|part| &part.layers)
                    .map(|layer| &layer.scene),
            ),
        }
    }

    /// Publish to the startup instance that requested the work. The returned
    /// handle belongs beside the uploaded batch, never in the lookup table.
    #[must_use]
    pub fn publish(self) -> Arc<Self> {
        let asset = Arc::new(self);
        {
            let mut ready = asset.ready.write().unwrap();
            ready.retain(|_, entry| entry.strong_count() > 0);
            ready.insert(asset.key.clone(), Arc::downgrade(&asset));
        }
        asset
    }
}

impl<'a, 'job> Loader<'a, 'job> {
    fn uncached(snapshot: &'a mut Snapshot<'job>) -> Self {
        Self {
            snapshot,
            common: None,
        }
    }

    pub(super) fn effect(&mut self, path: &str) -> Result<Option<Arc<SourceBank>>> {
        self.snapshot.preload(path, |snapshot| {
            effects::capture(snapshot, path).map(Arc::new)
        })
    }

    fn selected(&mut self, key: &PartyAsset) -> Result<Option<Arc<PreparedAsset>>> {
        let selected = self
            .common
            .and_then(|c| c.selected.read().unwrap().get(key).and_then(Weak::upgrade));
        if let Some(part) = &selected {
            self.snapshot.include(&part.files)?;
        }
        Ok(selected)
    }

    pub(super) fn equipment(&mut self, item: &ItemKey) -> Result<Arc<battle_model::Attachment>> {
        if let Some(selected) = self.selected(&PartyAsset::Equipment(item.clone()))?
            && let Part::Equipment(ready) = &selected.part
        {
            return Ok(ready.clone());
        }
        self.snapshot.equipment(item).map(Arc::new)
    }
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
    bodies: BTreeMap<PartyKey, Arc<Body>>,
    selected: Ready,
    pub(super) banks: BTreeMap<String, Arc<SourceBank>>,
    pub(super) authored: assets::ActionBanks,
    // One captured public path per layer-qualified sheet, for this language.
    sprite_paths: BTreeMap<StorageKey, String>,
    pub scenes: assets::SceneSources,
    pub rules: resonance_content::battle_rules::Captured,
    pub audio: Arc<resonance_content::battle_audio::document::Catalogue>,
    pub actions: super::resources::SelectedActions,
    extra_sounds: Selection,
    action_cues: BTreeSet<resonance_content::battle_voice::Sound>,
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
    #[cfg(any(test, feature = "test-support"))]
    pub fn body(&self, owner: &CharacterKey, costume: &CostumeKey) -> Option<Arc<Body>> {
        let model = costume.battle_model(self.files.library()?, owner).ok()?;
        self.bodies.get(model).cloned().or_else(|| {
            let assets = self.selected.read().unwrap();
            let Part::Model(body) = &assets
                .get(&PartyAsset::Model(model.clone()))?
                .upgrade()?
                .part
            else {
                return None;
            };
            Some(body.clone())
        })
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

    fn model_parts(&self) -> impl Iterator<Item = (&battle_model::SharedPart, ModelKind)> {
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
        self.banks.values().chain(self.authored.values())
    }

    /// The checkpoint prepares all common declarations without a disposable encounter.
    /// Unsupported unused art remains subject to normal selected-encounter diagnostics.
    pub fn render_effects(&self) -> Vec<super::RenderEffect> {
        let diagnostics = Diagnostics::default();
        let tints = self.files.document_arc::<Tints>(TINTS_PATH).ok();
        self.effect_banks()
            .enumerate()
            .filter_map(|(index, bank)| {
                let count = bank.programs.len();
                u16::try_from(count.saturating_sub(1)).ok()?;
                let tinted = matches!(
                    bank.document.as_deref(),
                    Some(effects::COMMON | effects::TECHNIQUES)
                );
                let mut render = super::render::effects(
                    resonance_battle::ResourceId(u32::try_from(index + 1).ok()?),
                    bank,
                    (0..=u16::MAX).take(count),
                    self.effect_programs.lookup(bank),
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

    pub fn capture(snapshot: &mut Snapshot) -> Result<Self> {
        let ui = resonance_content::battle_ui::document::capture(snapshot)?;
        let rules = resonance_content::battle_rules::capture(snapshot)?;
        let audio =
            Arc::new(resonance_content::battle_audio::document::Catalogue::capture(snapshot)?);
        let mut load = Loader::uncached(snapshot);
        let mut banks = BTreeMap::new();
        for path in [effects::COMMON, effects::TECHNIQUES] {
            if let Some(bank) = load.effect(path)? {
                banks.insert(path.to_owned(), bank);
            }
        }
        let mut extra_sounds = Selection::default();
        let mut learned = action::Selection::default();
        // Menus may request any named action. Only the initially playable
        // characters need their learned choreography and rigs warmed up.
        for (_, arte) in rules.techniques.entries().iter() {
            learned.actions.insert(arte.action.clone());
        }
        let library = load.snapshot.library().clone();
        learned.actions.extend(
            library
                .referenced_resources::<action::Definition>(battle_unison::PATH)?
                .cloned(),
        );
        let mut scene_keys = library
            .referenced_resources(battle_unison::PATH)?
            .cloned()
            .collect::<BTreeSet<_>>();
        extra_sounds.include_named(&library, library.referenced_resources(battle_rules::PARTY)?)?;
        let mut bodies = BTreeMap::new();
        for (character, entry) in library
            .catalogue::<resonance_content::characters::Entry>()?
            .iter()
        {
            let Some(profile) = &entry.battle else {
                continue;
            };
            let path = profile.entry_path();
            extra_sounds.include_named(&library, library.referenced_resources(&path)?)?;
            learned.actions.extend(
                library
                    .referenced_resources::<action::Definition>(&path)?
                    .cloned(),
            );
            let Some(initial) = &entry.initial else {
                continue;
            };
            let costume = &initial.costume;
            for key in rules.techniques.learned_by(character)? {
                learned.include(&library, key, None)?;
            }
            load.snapshot.preload(
                &format!("common battle body {character}/{costume}"),
                |snapshot| {
                    let model = costume.battle_model(&library, character)?;
                    if let std::collections::btree_map::Entry::Vacant(slot) =
                        bodies.entry(model.clone())
                    {
                        slot.insert(Loader::uncached(snapshot).preload_model(model)?);
                    }
                    Ok(())
                },
            )?;
        }
        let (actions, authored) =
            load.actions(learned.actions, &mut extra_sounds, Some(&mut learned.cues))?;
        scene_keys.extend(learned.scenes.into_values());
        let common = banks.get(effects::COMMON).cloned();
        let scenes = load.scenes(scene_keys, common.as_deref(), Some(&mut banks))?;
        // Group voices are shared. Costume-specific performances belong to
        // the encounter that selected a celebrating formation.
        let victory = resonance_content::battle_victory::document::capture(snapshot, [])?;
        extra_sounds.include_named(&library, victory.group_voices())?;
        snapshot.read(TINTS_PATH, JSON_LIMIT)?;
        snapshot.read(
            resonance_content::model_preview::document::TOON_RAMP,
            ASSET_LIMIT,
        )?;
        let files = Arc::new(Files::capture_snapshot(snapshot)?);
        snapshot.check()?;
        let mut common = Self {
            files,
            ui,
            bodies,
            selected: Default::default(),
            banks,
            authored,
            sprite_paths: Default::default(),
            scenes,
            rules,
            audio,
            actions,
            extra_sounds,
            action_cues: learned.cues,
            effect_models: Default::default(),
            effect_programs: Default::default(),
        };
        common.prepare_effects(snapshot)?;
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

    fn prepare_effects(&mut self, snapshot: &Snapshot) -> Result<()> {
        let mut models = model::EffectCache::default();
        for (part, kind) in self.model_parts() {
            snapshot.check()?;
            models.warm(&self.files, part, false);
            if matches!(kind, ModelKind::Weapon) {
                models.warm(&self.files, part, true);
            }
        }
        self.effect_models = Arc::new(models);
        let mut programs = resonance_battle::EffectLibrary::default();
        let mut sprite_paths = BTreeMap::new();
        for bank in self.effect_banks() {
            snapshot.check()?;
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
                sprite_paths
                    .entry(key)
                    .or_insert_with(|| image.path.clone());
            }
            let factories = self.factories(bank, |_| resonance_battle::ResourceId(0));
            programs.warm(bank, &factories, &snapshot.cancelled());
        }
        snapshot.check()?;
        self.sprite_paths = sprite_paths;
        self.effect_programs = Arc::new(programs);
        Ok(())
    }
}

impl Loader<'_, '_> {
    pub(super) fn body(&mut self, owner: &CharacterKey, costume: &CostumeKey) -> Result<Arc<Body>> {
        let model = costume
            .battle_model(self.snapshot.library(), owner)?
            .clone();
        self.model(&model)
    }

    pub(super) fn model(&mut self, model: &PartyKey) -> Result<Arc<Body>> {
        if let Some(body) = self.common.and_then(|common| common.bodies.get(model)) {
            return Ok(body.clone());
        }
        if let Some(ready) = self.selected(&PartyAsset::Model(model.clone()))?
            && let Part::Model(body) = &ready.part
        {
            return Ok(body.clone());
        }
        self.capture_model(model).map(Arc::new)
    }

    fn preload_model(&mut self, model: &PartyKey) -> Result<Arc<Body>> {
        let mut body = self.capture_model(model)?;
        // A bad recording must fail the celebrating encounter that selects
        // it, never a costume change, scripted pose or ordinary menu preview.
        body.victory_motions =
            crate::battle::victory::PreparedMotions::preload(self.snapshot, &body.source)
                .ok()
                .map(Arc::new);
        self.snapshot.check()?;
        Ok(Arc::new(body))
    }

    fn capture_model(&mut self, model: &PartyKey) -> Result<Body> {
        let source = models::capture_party(self.snapshot, model)?;
        let scene = source.parts.first().context("missing party body scene")?;
        let motions = self.body_motions(scene, &source.body)?;
        Ok(Body {
            source,
            motions,
            victory_motions: None,
        })
    }

    pub(super) fn body_motions(
        &mut self,
        scene: &ScenePart,
        rig: &battle_model::Rig,
    ) -> Result<model::Motions> {
        rig.skeleton.validate()?;
        let diagnostics = self.snapshot.diagnostics().clone();
        model::read_motions(
            &mut *self.snapshot,
            scene,
            &rig.skeleton,
            "battle",
            Some(&diagnostics),
        )
    }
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
            let mut snapshot = library.prepare(diagnostics.clone(), &|| false);
            preparation::gameplay(&mut snapshot)?;
            if ui {
                preparation::ui(&mut snapshot)?;
            }
            let common = Common::capture(&mut snapshot)?;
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
                &mut library
                    .prepare(self.files.diagnostics().clone(), &|| false)
                    .with_common(&self.files)?,
                data,
                party.clone(),
                Capture::Battle(setup.clone(), cached.then_some(self)),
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
                let id = library.artes()?.technique_id(&key)?.0;
                let mut selected = action::Selection::default();
                selected.include(&library, &key, None)?;
                observe!("shared weapon scene";
                    id => 0;
                    selected.scenes[&resonance_battle::ArteScene::Skill(id)] => scene;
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
                let mut snapshot = library.prepare(diagnostics, &|| false);
                Loader::uncached(&mut snapshot).scenes(keys.clone().into(), None, Some(&mut BTreeMap::new()))
            };
            let warmed = capture(diagnostics.clone())?;
        } => [
            warmed.keys().collect::<Vec<_>>() => [&key("healthy")?],
            warmed[&key("healthy")?].bank.is_none(),
            diagnostics.entries().len() => 2,
            capture(Diagnostics::new(true)).is_err(),
        ];

        equipped_items_capture_only_the_selected_inputs_and_release_their_owner {
            let mesh = "meshes/equipment/selected/body.glb";
            let item = |name: &str| ItemKey::new(format!("items/{name}"));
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
            let common = Arc::new(Files::from_snapshot(library.prepare(Diagnostics::new(true), &|| false))?);
            let capture = |name: &str, cancelled| {
                PartyAsset::Equipment(item(name)?).capture(&common, Default::default(), &|| cancelled)
            };
            let equipment = capture("selected", false)?.publish();
            observe!("equipped layers";
                equipment.parts().count() => 1;
                equipment.files.contains_key(mesh);
                !equipment.files.contains_key("meshes/equipment/broken/equipment.jsonc");
                !common.contains_key(mesh), "startup must not retain unselected equipment media";
                capture("broken", false).is_err();
                capture("selected", true).is_err();
            );
            assert!(matches!(&capture("nonvisual", false)?.part,
                Part::Equipment(item) if item.model.is_none()));

            let owner = Arc::downgrade(&equipment);
            let bytes = equipment.files.read(mesh)?;
            let mut snapshot = library.prepare(Diagnostics::new(true), &|| false).with_common(&common)?;
            snapshot.include(&equipment.files)?;
            let encounter = Files::from_snapshot(snapshot)?;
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
        let alternate_key =
            PartyAsset::Model(alternate_costume.battle_model(&library, &lloyd)?.clone());
        let alternate = alternate_key.clone().prepare(&common, &|| false)?;
        assert!(
            alternate
                .files
                .keys()
                .any(|name| !common.files.contains_key(name))
        );
        assert!(!alternate.files.contains_key(TINTS_PATH));
        assert!(common.body(&lloyd, &alternate_costume).is_none());
        let previous = alternate.publish();
        let alternate = alternate_key.clone().prepare(&common, &|| false)?.publish();
        let alternate_owner = Arc::downgrade(&alternate);
        drop(previous); // A superseded upload cannot retire its replacement.
        for (formation, costume) in [
            ([1, 2, 3, 4], 0),
            ([5, 6, 7, 8], 0),
            ([9, 2, 3, 4], 0),
            ([1, 2, 3, 4], 1),
        ] {
            party.members[lloyd_index].costume = costumes[&lloyd].target(costume)?.clone();
            party.formation = formation.into_iter().map(owner).collect::<Result<_>>()?;
            party.field_leader = party.formation.first().cloned();
            if formation[0] == 1 && costume == 0 {
                // A reuse source alone must also yield a complete scene.
                Assets::capture(
                    &mut library.prepare(diagnostics.clone(), &|| false),
                    &data,
                    party.clone(),
                    Capture::Battle(setup.clone(), Some(&common)),
                )?
                .prepare_named(Default::default())?;
            }
            let fresh = common.encounter(&party, &data, &setup, false)?;
            let cached = common.encounter(&party, &data, &setup, true)?;
            observe!("untransformed actor rules";
                fresh.party_actors.len() => cached.party_actors.len();
                Arc::ptr_eq(&cached.rules.party, &common.rules.party);
                Arc::ptr_eq(&cached.rules.techniques, &common.rules.techniques);
                Arc::ptr_eq(&fresh.rules.techniques, &common.rules.techniques);
                Arc::ptr_eq(&cached.rules.unison, &common.rules.unison);
                Arc::ptr_eq(&cached.rules.projectiles, &common.rules.projectiles);
            );
            for (fresh, cached) in fresh.party_actors.iter().zip(&cached.party_actors) {
                observe!("cached body";
                    fresh.character => cached.character;
                    fresh.body.motions => cached.body.motions;
                    serde_json::to_value(&fresh.body.source)? => serde_json::to_value(&cached.body.source)?;
                );
                let costume = &party.member(&cached.character).unwrap().costume;
                let body = common.body(&cached.character, costume).unwrap();
                observe!("reused body and motions";
                    Arc::ptr_eq(&cached.body, &body);
                    std::ptr::eq(&cached.body.motions,&body.motions);
                );
                for (&clip, motion) in cached.body.motions.iter() {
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
                let mut selected = action::Selection::default();
                selected.include(&library, key, None)?;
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
        drop(alternate);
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
            &mut different.prepare(diagnostics.clone(), &|| false),
            &data,
            party.clone(),
            Capture::Battle(setup.clone(), Some(&common)),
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
            &warmed.authored[&effect]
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
        let warmed = Common::capture(&mut different.snapshot())?;
        observe!("invalid startup action";
            warmed.actions.get(action).is_err();
            warmed.body(&lloyd, &default_costume).is_some();
            alternate_key.prepare(&warmed, &||false).is_ok();
        );
        let error = resonance_content::action::capture(&mut different.snapshot(), action)
            .expect_err("selected action prepared with its motion file missing");
        assert!(format!("{error:#}").contains(missing), "{error:#}");
        Ok(())
    }
    #[test]
    #[ignore = "requires RESONANCE_TEST_ASSETS; compares every selected common recipe with ordinary preparation"]
    fn common_effect_libraries_match_uncached_selected_recipes() -> Result<()> {
        let library = crate::battle::fixtures::installed_assets()?;
        let common = Common::capture(&mut library.prepare(Diagnostics::new(true), &|| false))?;
        let mut compared = 0;
        for source in common.effect_banks() {
            let models = common.factories(source, |slot| {
                resonance_battle::ResourceId(1000 + u32::from(slot))
            });
            for member in 0..source.programs.len() {
                let resource = resonance_battle::ResourceId(77);
                let mut requests = crate::battle::EffectBanks::default();
                requests.bind(resource, Some(source.clone()))?;
                requests.effect_member(resource, member.try_into()?)?;
                let selected = requests.members(resource);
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
                                serde_json::to_value((&particle.model, particle.template()))?,
                                serde_json::to_value((&shared.model, shared.template()))?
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
